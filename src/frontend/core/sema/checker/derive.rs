//! 自动派生与证据来源：`auto_derive_traits`、`derive_libraries` 与 `proof_source_digest`。
//!
//! 职责边界见父模块 `checker` 的模块文档；状态全走 `&self` / `&mut self` 的既有字段。

use super::*;

impl TypeChecker {
    /// B.4 §八.1：从义务/证据槽的 `Call` 头派生证据来源清单。
    ///
    /// 过滤 proof family 参数与内置谓词（`probe::is_builtin_predicate_name` 单源），
    /// 按 id 字典序去重；来源规范文本由 `proof_source_digest`（与导入前置检查同源）。
    pub(super) fn derive_libraries(
        &self,
        model: &crate::frontend::core::sema::record_model::RecordModel,
    ) -> Vec<crate::frontend::core::sema::record_model::LibraryRef> {
        let mut heads: Vec<&str> = Vec::new();
        for obligation in &model.obligations {
            heads.extend(obligation.proposition.constraint.call_heads());
        }
        for slot in &model.evidence {
            if let Some(proposition) = &slot.proposition {
                heads.extend(proposition.constraint.call_heads());
            }
        }
        let family_params: std::collections::HashSet<&str> = model
            .type_params
            .iter()
            .filter(|param| {
                matches!(
                    param.kind,
                    crate::frontend::core::sema::record_model::RecordTypeParamKind::Family { .. }
                )
            })
            .map(|param| param.name.as_str())
            .collect();
        // 来源身份 = **(定义名, 规范文本指纹)**：同名不同绑定必须各自成条。
        // 按名去重（旧实现）会把第二条绑定静默丢掉——导入面于是看不到「同名不同
        // 绑定」，前置检查就只能按名字匹配（T23 的按名不按绑定，F-1 同病史）。
        let mut refs: Vec<crate::frontend::core::sema::record_model::LibraryRef> = Vec::new();
        for head in heads {
            if family_params.contains(head)
                || crate::frontend::core::sema::probe::is_builtin_predicate_name(head)
            {
                continue;
            }
            let hash = self.proof_source_digest(head).unwrap_or_else(|| {
                crate::util::content_hash::ContentHash::of_text(&format!("unresolved:{head}"))
            });
            refs.push(crate::frontend::core::sema::record_model::LibraryRef {
                kind: crate::frontend::core::sema::record_model::LibraryKind::Proof,
                id: head.to_string(),
                hash,
            });
        }
        refs.sort_by(|a, b| (a.id.as_str(), a.hash).cmp(&(b.id.as_str(), b.hash)));
        refs.dedup_by(|a, b| a.id == b.id && a.hash == b.hash);
        refs
    }
    /// B.4 §六.2：来源定义的规范文本指纹（导出口与导入构造前置检查的**单源**）。
    ///
    /// 谓词 → `PredicateDef` 三元；证明函数 → 形参/返回 + 约束体表达式。
    /// 无约束体可辨（Assign 形证明函数）⇒ `None`（导出登记 unresolved 哨兵）。
    pub(super) fn proof_source_digest(
        &self,
        name: &str,
    ) -> Option<crate::util::content_hash::ContentHash> {
        if let Some(def) = self.env.predicate_defs.get(name) {
            // 来源必须是**本地声明**的绑定：导入的谓词只并进 `predicate_defs`
            // （`register_use_export` 按 use 门控并入），没有本地定义体。用它的三元
            // 做指纹等于把「别处定义的同名绑定」当成自己的来源（按名不按绑定）——
            // 失败闭合，交给前置检查报 E4020。
            if !self.type_definition_bodies.contains_key(name) {
                return None;
            }
            return Some(crate::util::content_hash::ContentHash::of_text(&format!(
                "predicate {} {} {}",
                def.param_name, def.param_type, def.constraint
            )));
        }
        let var = self.env.vars.get(name)?;
        let crate::frontend::core::types::mono::MonoType::Fn {
            params,
            return_type,
            ..
        } = &var.body
        else {
            return None;
        };
        if !matches!(
            **return_type,
            crate::frontend::core::types::mono::MonoType::MetaType { .. }
        ) {
            return None;
        }
        let body = self.type_definition_bodies.get(name)?;
        let constraint = body.iter().find_map(|item| match item {
            crate::ast::TypeBodyItem::Expr(crate::ast::Type::ConstExpr(expr)) => {
                crate::frontend::core::types::eval::const_eval::convert_expr_to_const_expr(expr)
            }
            _ => None,
        })?;
        let params_text = params
            .iter()
            .map(|param| param.to_string())
            .collect::<Vec<_>>()
            .join(",");
        Some(crate::util::content_hash::ContentHash::of_text(&format!(
            "prooffn ({params_text}) -> {} body {}",
            return_type, constraint
        )))
    }
    /// 为 Record 类型自动派生标准库 traits
    ///
    /// 规则：
    /// 1. Record 的所有字段都实现了某 trait → 自动派生该 trait
    /// 2. 显式定义的方法会覆盖自动派生
    pub(super) fn auto_derive_traits(
        &mut self,
        type_name: &str,
        definition: &crate::ast::Type,
        record_model: Option<&crate::frontend::core::sema::record_model::RecordModel>,
    ) {
        // 提取字段列表
        let fields: Vec<crate::ast::StructField> = match definition {
            crate::ast::Type::NamedStruct { fields, .. } => fields.clone(),
            crate::ast::Type::Struct { body } => body
                .iter()
                .filter_map(|it| {
                    if let crate::ast::TypeBodyItem::Field(f) = it {
                        Some(f.clone())
                    } else {
                        None
                    }
                })
                .collect(),
            _ => return,
        };
        // SPEC §11.2：evidence 字段不参与 Dup 派生（派生视图只看数据字段）
        let fields: Vec<crate::ast::StructField> = match record_model {
            Some(model) => fields
                .into_iter()
                .enumerate()
                .filter(|(index, _)| !model.is_witness(*index))
                .map(|(_, field)| field)
                .collect(),
            None => fields,
        };

        // 获取 trait 表的引用（用于检查）
        let trait_table = &self.env.trait_table;

        // 为每个内置可派生 trait 尝试自动派生
        let mut impls_to_add = Vec::new();

        for trait_name in TraitTable::BUILTIN_DERIVES {
            // 检查是否可以自动派生
            let can_derive = trait_table.can_auto_derive(trait_name, &fields);

            if can_derive {
                // 检查是否已有显式实现
                if !self.env.has_trait_impl(trait_name, type_name) {
                    // 生成自动派生实现
                    if let Some(impl_) = TraitTable::generate_auto_derive(type_name, trait_name) {
                        impls_to_add.push(impl_);
                    }
                }
            }
        }

        // 批量添加实现（避免借用冲突）
        for impl_ in impls_to_add {
            // auto_derive 已有 has_trait_impl 前置检查，这里不会冲突
            let _ = self.env.add_trait_impl(impl_);
        }
    }
}
