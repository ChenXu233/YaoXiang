//! 类型定义注册：`add_type_definition`、和类型判定与导出载荷。
//!
//! 职责边界见父模块 `checker` 的模块文档；状态全走 `&self` / `&mut self` 的既有字段。

use super::*;

impl TypeChecker {
    /// 构造类型定义导出载荷（跨模块类型传播）。
    ///
    /// 在**签名收集期**的 checker env 上读取三张表：泛型模板、和类型变体、
    /// 类型体接口应用。接口应用条目与 `pending_interface_instantiations`
    /// 同源同构（AST `Expr(Generic)` 应用项，`is_interface_application` 判定），
    /// 区别仅在签名期不做完整性检查（那要在方法绑定齐备后进行，属定义方
    /// 模块自身的 finalize 职责）——分发查询只匹配 impl_type + args，导入方
    /// 据此恢复登记表即可。三张表全空的普通记录类型返回 None（导出退化为
    /// 既有 mono_type 快照，零开销）。
    pub fn type_def_export_payload(
        &self,
        name: &str,
        definition: &crate::ast::Type,
    ) -> Option<crate::frontend::module::TypeDefPayload> {
        use crate::ast::{Type, TypeBodyItem};
        let type_def = self.env.generic_def(name).cloned();
        let sum_variants = self.env.sum_type(name).cloned().unwrap_or_default();
        let mut interface_impls: Vec<(
            String,
            crate::frontend::core::sema::environment::InterfaceImplEntry,
        )> = Vec::new();
        if let Type::Struct { body } = definition {
            for item in body {
                let TypeBodyItem::Expr(ty) = item else {
                    continue;
                };
                if !self.is_interface_application(ty) {
                    continue;
                }
                let Type::Generic {
                    name: head,
                    args: ast_args,
                    ..
                } = ty
                else {
                    continue;
                };
                let mono_args: Vec<MonoType> = ast_args
                    .iter()
                    .map(|a| self.mono_from_annotation(&a.clone()))
                    .collect();
                // 尽力收集成员名（接口模板体的函数字段名）；完整性检查
                // 仍由定义方 finalize 负责，分发查询只匹配 impl_type + args
                let methods = self
                    .env
                    .generic_def(head)
                    .map(|d| match &d.poly.body {
                        MonoType::Struct(s) => s
                            .instantiated_fields()
                            .iter()
                            .filter(|f| matches!(f.ty, MonoType::Fn { .. }))
                            .map(|f| f.name.clone())
                            .collect(),
                        _ => Vec::new(),
                    })
                    .unwrap_or_default();
                interface_impls.push((
                    head.clone(),
                    crate::frontend::core::sema::environment::InterfaceImplEntry {
                        impl_type: name.to_string(),
                        args: mono_args,
                        methods,
                        native: false,
                    },
                ));
            }
        }
        // B.4 §三.2：仅含证据字段或自引用精化字段的记录携带模型；纯数据记录 None。
        let carrier = self
            .env
            .record_model(name)
            .filter(|model| model.has_evidence() || !model.admission_fields.is_empty())
            .cloned();
        if type_def.is_none()
            && sum_variants.is_empty()
            && interface_impls.is_empty()
            && carrier.is_none()
        {
            return None;
        }
        let record_model = carrier.map(|mut model| {
            model.libraries = self.derive_libraries(&model);
            model
        });
        let signature_hash = record_model
            .as_ref()
            .map(|model| model.signature_hash())
            .unwrap_or_else(|| crate::util::content_hash::ContentHash::of_text(""));
        Some(crate::frontend::module::TypeDefPayload {
            type_def,
            sum_variants,
            interface_impls,
            trait_implementations: self
                .env
                .trait_table
                .all_implementations()
                .filter(|((trait_name, for_type), _)| {
                    matches!(trait_name.as_str(), "Dup" | "Drop") && for_type == name
                })
                .map(|(_, implementation)| implementation.clone())
                .collect(),
            record_model,
            signature_hash,
        })
    }
    /// 添加类型定义
    pub(super) fn add_type_definition(
        &mut self,
        name: &str,
        definition: &crate::ast::Type,
        type_annotation: Option<&crate::ast::Type>,
        span: crate::util::span::Span,
    ) {
        // 泛型形参从声明注解的 Type::Fn 链拍平（6.5.2：类型定义不再另存形参表）
        let signature = type_annotation
            .map(crate::ast::Type::fn_params_flat)
            .unwrap_or_default();
        let generic_params = classify_generic_params(
            &signature,
            // RFC-011b: 运算符接口名也是合法约束名（T: Add）——
            // 约束求解在实例化点查接口实现登记表
            &|name| {
                crate::frontend::core::sema::probe::is_trait_bound_name(name, |x| {
                    self.env.has_trait(x)
                })
            },
            // const 参数可接受的类型名：唯一权威在 L3 的探针
            &crate::frontend::core::sema::probe::SemanticProbe,
        );
        let param_names: Vec<String> = generic_params.iter().map(|p| p.name.clone()).collect();
        // RFC-010 Easter Egg: Type: Type = Type
        // 当用户尝试定义 Type 自身时，触发彩蛋
        if name == "Type" {
            // 检查 definition 是否引用了 Type
            let is_type_self_ref = match definition {
                // 情况1: definition 是 MetaType（Type: Type = ...）
                crate::ast::Type::MetaType { .. } => true,
                // 情况2: definition 是 Name("Type")（Type: Type = Type）
                crate::ast::Type::Name { name, .. } => name == "Type",
                // 情况3: definition 是 Generic { name: "Type", ... }（Type: Type = Type[T]）
                crate::ast::Type::Generic {
                    name: type_name, ..
                } => type_name == "Type",
                // 情况4: definition 是 NamedStruct { name: "Type", ... }
                crate::ast::Type::NamedStruct {
                    name: type_name, ..
                } => type_name == "Type",
                _ => false,
            };

            if is_type_self_ref {
                // 检查 type_annotation 是否有泛型参数（这表示 Type: Type[T] = ...）
                if !generic_params.is_empty() {
                    let decl = format!("Type: Type({}) = ...", param_names.join(", "));
                    self.add_error(
                        ErrorCodeDefinition::invalid_generic_self_reference(&decl)
                            .at(span)
                            .build(),
                    );
                    return;
                }
                // 无泛型参数 → 静默跳过（#161 宇宙分层决策）
                return;
            }
        }

        // 6.9.5-B.2 声明期一遍（RFC-027 §14.1）：space → position → category。
        // 记录模型是唯一产出；量词经 `apply_quantities` 写进 `poly`，命题只进模型
        // （字段的 `MonoType` 不改写——下游 unify/投影语义因此不受影响）。
        let record_model = self.classify_record(name, definition, &signature, span);
        let declared_fields: Vec<&crate::ast::StructField> = match definition {
            crate::ast::Type::Struct { .. } => definition.struct_fields(),
            crate::ast::Type::NamedStruct { fields, .. } => fields.iter().collect(),
            _ => Vec::new(),
        };
        // 6.9.5-B.1c / 5A：witness-bearing 记录整体不可变——声明面拒绝 mut 字段。
        // 判据读记录模型的量词（B.2 起生产路径产出 witness）。
        if let Some(model) = &record_model {
            if model.has_evidence() && declared_fields.iter().any(|field| field.is_mut) {
                self.add_error(
                    ErrorCodeDefinition::witness_record_immutable(name)
                        .at(span)
                        .build(),
                );
            }
        }

        // RFC-026 §2.1：不透明外部句柄类型 `Handle: Type = lib("c_sym")`——
        // 注册为无公开字段的名义结构体类型（按名义身份区分，不可构造字面量或访问字段）。
        let is_ffi_opaque_type = matches!(
            definition,
            crate::ast::Type::Generic { args, .. }
                if generic_params.is_empty()
                    && matches!(
                        args.as_slice(),
                        [crate::ast::Type::ConstExpr(expr)]
                            if matches!(
                                expr.as_ref(),
                                crate::ast::Expr::Lit(
                                    crate::frontend::core::lexer::tokens::Literal::String(_),
                                    _
                                )
                            )
                    )
        );
        let poly = if is_ffi_opaque_type {
            PolyType::mono(MonoType::Struct(StructType::new(
                Nominal::flat(name).expect("已声明类型的写名必须是合法裸名"),
                Vec::new(),
                Arc::new(StructBody::new(
                    Vec::new(),
                    Vec::new(),
                    std::collections::HashMap::new(),
                    Vec::new(),
                )),
                Shape::Nominal,
            )))
        } else {
            PolyType::mono(self.mono_from_annotation(&definition.clone()))
        };
        // 定义侧身份注入（类型身份）：本单元声明的类型名带 own_module 身份
        // （多文件 = 单元键，单文件 = 空串/平路径，与 ImportFace::build 同开关）。
        // 名义头是**定义侧**的唯一身份来源：Struct/Enum 记录名、以及泛型模板
        // 的头部都在这里定格，引用侧（注解/构造器/变体/运算符）经导入面解析到
        // 同一身份——两侧从同一个事实派生，不按名重绑。
        let own_module = if self.env.qualify_methods {
            self.env.unit_key.clone()
        } else {
            String::new()
        };
        // 仅把**平路径**升格为身份：`Type::NamedStruct` 等已带名字的形态保留
        // 原样（匿名引用位由导入面解析，见 resolve_nominal_identities 的幂等口径）。
        let identity = Nominal::from_def_path(
            &crate::frontend::core::types::identity::DefPath::item(&own_module, name),
        );
        let poly = PolyType::mono(match &poly.body {
            MonoType::Struct(s)
                if s.identity.bare().is_empty() || s.identity.module().is_empty() =>
            {
                MonoType::Struct(StructType::new(
                    identity.clone().unwrap_or_else(|| s.identity.clone()),
                    Vec::new(),
                    Arc::new(StructBody::new(
                        Vec::new(),
                        s.instantiated_fields().clone(),
                        s.methods().clone(),
                        s.interfaces().clone(),
                    )),
                    // 声明路径：body 随后由 add_type 登记进注册表，可按 args 实例化。
                    Shape::Nominal,
                ))
            }
            _ => poly.body.clone(),
        });
        let poly = PolyType::mono(crate::frontend::core::sema::record_model::apply_quantities(
            poly.body.clone(),
            record_model.as_ref(),
        ));
        // 身份由定义点显式给出（#623）：**类型别名**没有「体形状」可推身份
        // （`IntList: Type = List(Int)` 的体是一个容器类型，不带 Nominal），
        // 若只按 `Nominal::flat(写名)` 入表，带模块的引用（`nominal.module()` 非空，
        // 单元键如 `p_alias2`）就查不到它——别名在限定单元里对所有「按身份查」的
        // 消费者不可见（函数体检查器的字段/索引分发、δ 展开）。
        let declared_identity = identity
            .clone()
            .unwrap_or_else(|| Nominal::flat(name).expect("已声明类型的写名必须是合法裸名"));
        self.env
            .add_type_with_identity(name.to_string(), poly.clone(), declared_identity);
        // 记录模型的键 = 类型身份：必须在 add_type 之后登记（先有身份条目才解析得出）。
        if let Some(model) = record_model {
            self.env.add_record_model(name, model);
        }
        // 同时注册到 vars，使类型名可以在表达式中使用（如 Point(1.0, 2.0) 构造器调用）
        self.env.add_var(name.to_string(), poly.clone());

        // RFC-004: 类型体内的方法绑定登记到 method_bindings（与语句级 Type.method = fn[pos]
        // 同一语义）。此前类型体 Binding 项只有 IR 侧登记，方法调用在类型检查层报 E1042。
        if let crate::ast::Type::Struct { body } = definition {
            for item in body {
                if let crate::ast::TypeBodyItem::Binding(b) = item {
                    match &b.kind {
                        crate::ast::BindingKind::External { .. }
                        | crate::ast::BindingKind::DefaultExternal { .. } => {
                            // 被绑函数可能在其后定义，延迟到 pass2 之后登记
                            self.pending_body_bindings
                                .push((name.to_string(), b.clone(), span));
                        }
                        crate::ast::BindingKind::Anonymous {
                            params,
                            return_type,
                            positions,
                            ..
                        } => {
                            // 匿名绑定：函数类型来自内置声明的注解
                            let fn_ty = MonoType::Fn {
                                params: params
                                    .iter()
                                    .filter_map(|p| p.ty.as_ref())
                                    .map(|t| self.mono_from_annotation(&t.clone()))
                                    .collect(),
                                return_type: Box::new(
                                    self.mono_from_annotation(&(**return_type).clone()),
                                ),
                            };
                            if let Some(positions) =
                                self.normalize_binding_positions(positions, params.len(), span)
                            {
                                let method_ty = Self::method_type_after_binding(&fn_ty, &positions);
                                self.env.add_method_binding(name, &b.name, method_ty);
                            }
                        }
                    }
                }
            }
        }

        // RFC-027 Phase 2.5: 带约束表达式的类型定义同时注册为 proof 函数
        // IsPositive: (x: Int) -> Type = { x > 0 }
        // → 注册 `IsPositive` 为 `Fn { params: [Int], return_type: MetaType }`
        // #441：约束项判据单源 `probe::is_constraint_body_item`——内核形态
        // （ConstExpr）行为不变，调用形态（`{ check_nn(x) }` 纯断言体）同批
        // 登记 proof-fn 形态变量：单参数谓词的既有双登记形状（模板面 def +
        // 本变量）对调用形态与内核形态同构，`is_predicate_head`（注解实参位
        // 值/类型分类）、`proof_fn_bases`、导出 payload 三面因此同判。
        if let crate::ast::Type::Struct { body } = definition {
            let has_constraint = body.iter().any(|item| {
                crate::frontend::core::sema::probe::is_constraint_body_item(item, body)
            });
            if has_constraint && !signature.is_empty() {
                // 形参精化与 Assign 臂同一归一化管线（`resolve_type_annotation`）：
                // `Check: (n: Int, p: Eq(n, 0)) -> Type` 的 p 位必须正格化为
                // `Refined { constraint: Call Eq(n, 0) }`，否则嵌套义务的判定面
                // （证明执行器 `expand_callee_param_refinements` 读 `bindings`）
                // 看到的形参位是裸 `Generic`，义务链在第一层嵌套处断裂——
                // `Eq(7, 0)` 为假却零诊断（issue #537 的上游根因）。#263 口径
                // 同步生效：非法用法（元数不符 / 实参不可转）写诊断，不静默。
                let mut refined_diags = Vec::new();
                let param_types: Vec<MonoType> = signature
                    .iter()
                    .filter_map(|p| p.ty.as_ref().map(|t| self.mono_from_annotation(&t.clone())))
                    .map(|ty| self.resolve_type_annotation(&ty, &mut refined_diags))
                    .collect();
                self.env.errors.extend_errors(refined_diags);
                // 形态构造单源（#524）：与导入面 register_use_export 共用
                let fn_ty =
                    crate::frontend::core::sema::predicate_resolver::PredicateDef::proof_fn_type(
                        &param_types,
                    );
                self.env.add_var(name.to_string(), PolyType::mono(fn_ty));
            }
        }

        // RFC-011a 阶段1: 类型体 AST 项留存（接口展开需要原始应用项，MonoType 转换会丢弃）
        self.type_definition_spans.insert(name.to_string(), span);
        if let crate::ast::Type::Struct { body } = definition {
            self.type_definition_bodies
                .insert(name.to_string(), body.clone());
        }

        // RFC-011a 阶段1: 类型体应用项语义改判。
        // `Name(args)`（Expr(Generic)）命中已注册类型构造器且实参全为类型 → 接口实例化，
        // 记入待决队列，阶段 2 统一做 Self 替换 + 完整性检查；实参引用本声明的类型参数
        // （如接口继承体内的 Animal(Self)）为抽象链接，不记待检查（展开时延迟替换）。
        // 其余应用项维持 const 约束路径（Assert(N > 0) 等），行为不变。
        if let crate::ast::Type::Struct { body } = definition {
            let enclosing_params: Vec<String> =
                generic_params.iter().map(|p| p.name.clone()).collect();
            for item in body {
                if let crate::ast::TypeBodyItem::Expr(ty) = item {
                    if self.is_interface_application(ty) {
                        if let crate::ast::Type::Generic {
                            name: head, args, ..
                        } = ty
                        {
                            let abstract_ref = args
                                .iter()
                                .any(|a| Self::type_arg_references(a, &enclosing_params));
                            // Self 位引用类型自身名字（`Index(Box(T), Int, T)` 的
                            // `Box(T)`）→ 泛型类型**自身的**接口实例化：注册为模板
                            // 条目（TypeRef 形参原样保留，派发查询按 scrutinee
                            // 实参结构对齐绑定后替换）。abstract_ref 的原本判定
                            // 是为接口继承链接（`Animal(Self)`）设计的，会误伤
                            // 此形态——Box(T) index 端到端缺口（#341）的根因。
                            let self_is_own_shape = args
                                .first()
                                .is_some_and(|a| Self::type_mentions_type(a, name));
                            // 泛型生命周期实现也必须经过完整性与签名检查，产出生
                            // Dup/Drop 查询消费的 TraitImplementation。其它泛型接口
                            // 继续保留模板条目，由派发查询按实例实参绑定。
                            let lifecycle_self_shape =
                                self_is_own_shape && matches!(head.as_str(), "Dup" | "Drop");
                            if !abstract_ref || lifecycle_self_shape {
                                self.pending_interface_instantiations.push(
                                    interface::PendingInterfaceInstantiation {
                                        impl_type: name.to_string(),
                                        interface_name: head.clone(),
                                        args: args.clone(),
                                        span,
                                    },
                                );
                            } else if self_is_own_shape {
                                let mono_args: Vec<MonoType> = args
                                    .iter()
                                    .map(|a| self.mono_from_annotation(&a.clone()))
                                    .collect();
                                let methods = Self::interface_template_methods(head, &self.env);
                                self.env.add_interface_impl(
                                    head,
                                    crate::frontend::core::sema::environment::InterfaceImplEntry {
                                        impl_type: name.to_string(),
                                        args: mono_args,
                                        methods,
                                        native: false,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }

        // 如果是泛型类型构造器（有泛型参数），存储模板信息用于类型实例化
        if !generic_params.is_empty() {
            use crate::frontend::core::sema::environment::GenericTypeDef;
            use crate::frontend::core::types::var::TypeVar;

            let type_param_names: Vec<String> = generic_params
                .iter()
                .filter(|p| matches!(p.kind, GenericParamKind::Type))
                .map(|p| p.name.clone())
                .collect();
            // 约束随模板登记（B-01）：声明形参的 constraints 是「类型参数满足哪些
            // 接口」的唯一事实源；实例化/应用面消费它判 E4001，跨模块随 type_def
            // 导出。此处保持与 type_param_names 同序同长（同样的 Type 过滤）。
            let type_param_bounds: Vec<Vec<MonoType>> = generic_params
                .iter()
                .filter(|p| matches!(p.kind, GenericParamKind::Type))
                .map(|p| {
                    p.constraints
                        .iter()
                        .map(|c| self.mono_from_annotation(c))
                        .collect()
                })
                .collect();

            // 量词事实的唯一解析源（量词读数 / issue #533）：构造器面的扫描面 = 定义体
            // （SPEC §7.1 的「类型位置」在构造器面就是类型体里的全部 `Type` 子树），
            // 与函数三面**同一分类器**；命名空间问答同样注入 `is_declared_type_name`
            // （各处同源）。本面不做谓词短路：类型体里的应用项（`Assert(N > 0)` /
            // 接口实例化）不是谓词应用的实参位语义——历史判据也从不排除（`Assert`
            // 不是谓词），改动会平移 E1094 的发射面。
            let resolved_params = {
                let cls = crate::ast::ParamClassifier {
                    is_const_param_type: &|n| {
                        crate::frontend::core::sema::probe::is_const_param_type_name(n)
                    },
                    is_type_name: &|n| self.is_declared_type_name(n),
                    is_predicate: &|_| false,
                };
                crate::ast::resolve_param_quantities(&signature, &[definition], &cls)
            };

            let resolved_const = crate::frontend::core::sema::const_param::resolve_const_candidates(
                &generic_params,
                &resolved_params,
                type_param_names.len(),
            );

            // #297/F：落空 const 候选（标注具体类型但未在类型体任何类型位置引用）
            // 不能静默丢弃——否则实例化 arity 对不上，调用侧报风马牛不相及的 E1010。
            // 按 RFC-011 §4.1：声明侧直接报错。判据是**绑定事实**
            // （`quantity != Some(Zero)` 派生），不再有第二条「落空通道」。
            for p in crate::frontend::core::sema::const_param::fallen_const_candidates(
                &generic_params,
                &resolved_params,
            ) {
                self.add_error(
                    ErrorCodeDefinition::unused_const_param(&p.name, name)
                        .at(span)
                        .build(),
                );
            }

            let mut const_binders: Vec<ConstVarDef> = resolved_const.const_binders;

            // 从类型体收集待定证明义务到 const 参数
            // （接口实例化应用项已被分流，不走 const 约束路径）
            if let crate::ast::Type::Struct { body } = definition {
                for item in body {
                    match item {
                        TypeBodyItem::Expr(ty) if !self.is_interface_application(ty) => {
                            process_body_expr_item(ty, &mut const_binders);
                        }
                        TypeBodyItem::Expr(_) => {}
                        TypeBodyItem::Field(f) => {
                            process_body_expr_item(&f.ty, &mut const_binders);
                        }
                        _ => {}
                    }
                }
            }

            let type_binders: Vec<TypeVar> =
                (0..type_param_names.len()).map(TypeVar::new).collect();

            // S4 装配单例：把形参表（type 段 + const 段，与实参同序）装进**一份** body，
            // 让 generic_def 与 types/vars 登记共用同一个 `Arc<StructBody>`。
            //
            // 窗口化回写：只在槽里仍是**我们刚登记的那份 body**（`Arc::ptr_eq`）时才替换。
            // 2900 一带的 proof-fn 会把同一槽合法覆盖成函数类型——那种覆盖必须原样保留，
            // 否则「谓词类型」会被声明体顶掉（这正是上一轮尝试炸掉 20+ 条 proof 用例的原因）。
            let assembled = match &poly.body {
                MonoType::Struct(s) => {
                    let params: Vec<crate::frontend::core::types::mono::ParamSlot> =
                        type_param_names
                            .iter()
                            .cloned()
                            .map(crate::frontend::core::types::mono::ParamSlot::Type)
                            .chain(const_binders.iter().map(|b| {
                                crate::frontend::core::types::mono::ParamSlot::Const(b.name.clone())
                            }))
                            .collect();
                    if params.is_empty() {
                        None
                    } else {
                        Some(StructType::new(
                            s.identity.clone(),
                            s.args.clone(),
                            Arc::new(StructBody::new(
                                params,
                                s.instantiated_fields(),
                                s.methods().clone(),
                                s.interfaces().clone(),
                            )),
                            s.shape,
                        ))
                    }
                }
                _ => None,
            };
            let def_body = match (&assembled, &poly.body) {
                (Some(a), _) => MonoType::Struct(a.clone()),
                (None, b) => b.clone(),
            };
            if let Some(a) = &assembled {
                let orig = match &poly.body {
                    MonoType::Struct(s) => Arc::clone(&s.body),
                    _ => unreachable!("assembled 只可能来自 Struct"),
                };
                if let Some(slot) = self.env.types.get_mut(name) {
                    if let MonoType::Struct(cur) = &mut slot.body {
                        if Arc::ptr_eq(&cur.body, &orig) {
                            *cur = a.clone();
                        }
                    }
                }
                if let Some(slot) = self.env.vars.get_mut(name) {
                    if let MonoType::Struct(cur) = &mut slot.body {
                        if Arc::ptr_eq(&cur.body, &orig) {
                            *cur = a.clone();
                        }
                    }
                }
            }
            let def = GenericTypeDef {
                poly: PolyType {
                    type_binders,
                    const_binders,
                    body: def_body,
                },
                type_param_names,
                type_param_bounds,
            };
            // 装配后 generic_def 与（未被覆盖的）登记槽共用同一份 body。
            if let MonoType::Struct(def_s) = &def.poly.body {
                if let Some(reg) = self.env.types.get(name) {
                    if let MonoType::Struct(reg_s) = &reg.body {
                        debug_assert!(
                            Arc::ptr_eq(&def_s.body, &reg_s.body),
                            "装配后 generic_def 必须与 types 登记共用同一个 Arc<StructBody>"
                        );
                    }
                }
            }
            self.env.add_generic_type_def(name.to_string(), def);
        }

        // 自动为 Record 类型派生标准库 traits（evidence 字段不参与派生，SPEC §11.2）
        let derive_model = self.env.record_model(name).cloned();
        self.auto_derive_traits(name, definition, derive_model.as_ref());

        // RFC-010: 记录式和类型判定（全有或全无，见「变体构造（权威定义）」节）
        if let Some(variants) = self.detect_sum_type(name, &param_names, definition) {
            self.env.add_sum_type(name.to_string(), variants);
            // 和类型的泛型模板 body 归一化为 Generic 自身形态：值表示是
            // tagged union，不是函数字段 Struct——保留定义体会让注解实例化
            // `Option(Arc(Int))` 展开成构造器字段 Struct，与 Enum 值形态
            // 冲突（坑⑦，预置登记时代同一约定）。非泛型和类型无模板，跳过。
            if let Some(def) = self.env.generic_def_mut(name) {
                def.poly.body = MonoType::Generic {
                    // 身份与定义侧同一事实：模板头是**注解实例化**的来源，
                    // 平路径头会让 `Result(T, E)` 注解与变体构造产物分属两种身份。
                    name: identity.clone().unwrap_or_else(|| {
                        Nominal::flat(AsRef::<str>::as_ref(&(name)))
                            .expect("type name must be bare and non-empty")
                    }),
                    args: def
                        .type_param_names
                        .iter()
                        .map(|p| {
                            MonoType::TypeRef(
                                Nominal::flat(AsRef::<str>::as_ref(&(p.clone())))
                                    .expect("type name must be bare and non-empty"),
                            )
                        })
                        .collect(),
                };
            }
        }
    }
    /// RFC-010 记录式和类型判定：字段全为函数且返回自身 → 变体定义表（声明序）。
    /// 全有或全无——存在绑定项即不判定；任一字段返回非自身 → 普通记录（零诊断）。
    ///
    /// 变体载荷类型经**唯一有上下文的入口**（TypeChecker::mono_from_annotation）
    /// 转换（L3-1b）：载荷里的名义引用与注解/构造器同一身份；MonoType::from 的
    /// 平路径只服务无上下文的点，不得在这里当第二套转换。
    fn detect_sum_type(
        &self,
        name: &str,
        param_names: &[String],
        definition: &crate::ast::Type,
    ) -> Option<Vec<crate::frontend::core::sema::environment::SumVariantDef>> {
        use crate::ast::{Type, TypeBodyItem};
        let body = match definition {
            Type::Struct { body } => body,
            _ => return None,
        };
        let mut fields = Vec::new();
        for item in body {
            match item {
                TypeBodyItem::Field(f) => fields.push(f),
                // 方法绑定 = 携带行为的普通记录，不判定
                TypeBodyItem::Binding(_) => return None,
                _ => {}
            }
        }
        if fields.is_empty() {
            return None;
        }
        // ast 名字提取（只认裸名；形参引用在声明处即裸名）
        fn head_name(t: &Type) -> Option<&str> {
            match t {
                Type::Name { name, .. } => Some(name),
                _ => None,
            }
        }
        // 「返回自身」：return 的实参名字序列与形参表一致
        let returns_self = |ret: &Type| -> bool {
            let params_match = |args: &[Type]| -> bool {
                args.len() == param_names.len()
                    && args
                        .iter()
                        .zip(param_names.iter())
                        .all(|(a, p)| head_name(a) == Some(p.as_str()))
            };
            match ret {
                Type::Generic { name: n, args, .. } => n == name && params_match(args),
                // 非泛型：`Color` 或 `Self`
                Type::Name { name: n, .. } => param_names.is_empty() && (n == name || n == "Self"),
                _ => false,
            }
        };
        let mut variants = Vec::new();
        for f in fields {
            let Type::Fn {
                params,
                return_type,
            } = &f.ty
            else {
                return None;
            };
            if !returns_self(return_type) {
                return None;
            }
            variants.push(crate::frontend::core::sema::environment::SumVariantDef {
                name: f.name.clone(),
                params: params
                    .iter()
                    .filter_map(|p| p.ty.clone())
                    .map(|t| self.mono_from_annotation(&t))
                    .collect(),
            });
        }
        Some(variants)
    }
}

/// 处理类型体中的类型表达式项，收集 const 约束到对应的 const binder。
/// 遍历类型表达式中的 Generic 类型（如 Assert(N < 100)），
/// 将含自由 const 变量的 ConstExpr 参数关联到对应 const binder 的 constraints。
fn process_body_expr_item(
    ty: &crate::ast::Type,
    const_binders: &mut [ConstVarDef],
) {
    use crate::ast::Type;
    if let Type::Generic { args, .. } = ty {
        for arg in args {
            if let Type::ConstExpr(expr) = arg {
                if let Some(const_expr) = convert_expr_to_const_expr(expr) {
                    if let Some(cv) = find_const_var_in_expr(expr, const_binders) {
                        const_binders[cv.index()].constraints.push(const_expr);
                    }
                }
            }
        }
    }
}

/// 在 Expr 树中查找引用的 const 变量名，返回对应的 ConstVar index
fn find_const_var_in_expr(
    expr: &Expr,
    const_binders: &[ConstVarDef],
) -> Option<crate::frontend::core::types::var::ConstVar> {
    match expr {
        Expr::Var(name, _) => const_binders
            .iter()
            .position(|b| b.name == *name)
            .map(crate::frontend::core::types::var::ConstVar::new),
        Expr::BinOp { left, right, .. } => find_const_var_in_expr(left, const_binders)
            .or_else(|| find_const_var_in_expr(right, const_binders)),
        Expr::UnOp { expr, .. } => find_const_var_in_expr(expr, const_binders),
        _ => None,
    }
}
