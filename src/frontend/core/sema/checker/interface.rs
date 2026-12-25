//! RFC-011a 接口实例化链与 RFC-004 外部方法绑定登记。
//!
//! - **接口实例化链**（阶段 1 识别 → 阶段 2 完整性检查）：`is_interface_application`
//!   （类型体应用项是否接口形态）、[`PendingInterfaceInstantiation`]（待决队列条目）、
//!   `finalize_interface_instantiations`（阶段 2 驱动）、`check_interface_instantiation`
//!   （Self 替换展开 + 签名匹配 + ImplementationProof 登记）、`expand_interface_members`
//!   （成员展开，递归支持接口继承）、`interface_template_methods` 与 `type_mentions_type`
//!   （模板条目的成员名与 Self 位判定）。
//! - **外部方法绑定**（`Type.method = function[pos]`）：`register_external_method_binding`
//!   与 `binding_position_total` / `register_external_method_slots`（位置判据与 E1113
//!   槽位事实登记）。
//!
//! 状态全走 `&mut self` 的既有字段（`pending_interface_instantiations` / `env` /
//! `declared_call_site_params` 等），不新增字段、不新增判据。可见面：
//! `finalize_interface_instantiations` 保持 `pub`（迁出前即为 `pub`），其余入口
//! `pub(super)`——与迁出前「`checker` 模块内私有」的有效可见面等价。

use super::*;

use std::collections::HashSet;

use crate::frontend::core::sema::task_safe::{
    check_task_safe_with_context, is_task_safe_bound, lexical_params_from_type_def,
    LexicalTypeParam, TaskSafeVerdict,
};

/// 类型体约束遍历共享的诊断累积器，避免逐层透传两个平行输出参数。
struct BoundWalkOutput<'a> {
    diagnostics: &'a mut Vec<Diagnostic>,
    reported: &'a mut HashSet<String>,
}

/// RFC-011a: 类型体应用项 `Animal(Dog)` 的待决接口实例化。
pub(super) struct PendingInterfaceInstantiation {
    pub(super) impl_type: String,
    pub(super) interface_name: String,
    pub(super) args: Vec<crate::ast::Type>,
    pub(super) span: crate::util::span::Span,
}

impl TypeChecker {
    /// RFC-011a 阶段1: 判断类型体应用项是否为接口实例化形态——
    /// head 命中已注册类型构造器（generic_type_defs）且实参全为类型形态。
    pub(super) fn is_interface_application(
        &self,
        ty: &crate::ast::Type,
    ) -> bool {
        use crate::ast::Type;
        if let Type::Generic {
            name: head, args, ..
        } = ty
        {
            let all_type_args = args.iter().all(|a| {
                matches!(
                    a,
                    Type::Name { .. }
                        | Type::Generic { .. }
                        | Type::MetaType { .. }
                        | Type::Ref { .. }
                )
            });
            return all_type_args
                && (matches!(head.as_str(), "Dup" | "Drop") || self.env.has_generic_def(head));
        }
        false
    }

    /// RFC-011a 阶段2: 接口实例化完整性检查（须在 pass2 与类型体绑定登记之后调用）。
    /// 五步流程（§1）：识别（pass1 已记录）→ Self 替换展开 → 签名匹配 →
    /// 通过则登记 ImplementationProof → 失败报编译错误。
    pub fn finalize_interface_instantiations(&mut self) {
        let pending = std::mem::take(&mut self.pending_interface_instantiations);
        for inst in pending {
            let args: Vec<MonoType> = inst
                .args
                .iter()
                .map(|a| self.mono_from_annotation(&a.clone()))
                .collect();
            let _ = self.check_interface_instantiation(
                &inst.impl_type,
                &inst.interface_name,
                &args,
                inst.span,
            );
        }
    }

    /// B-01：类型参数约束的模块尾校验（须在 finalize_interface_instantiations 之后）。
    ///
    /// 声明期 `GenericTypeDef::type_param_bounds` 只登记约束，不立即判：用户类型的接口
    /// 实现条目在 finalize 阶段才齐，提前判会把合法的 `Pair(Vec3)` 误杀。本方法在实现
    /// 登记完整后遍历本模块的类型体与顶层函数签名，对每个泛型应用检查实参是否满足被应用
    /// 模板的约束；未解出的类型（TypeVar/裸参数）跳过——宁可少报，不可错猜。
    ///
    /// 约束来源是声明本身（`(T: Add)`），不是调用点推断；因此本校验只改变「非法
    /// 实例化在 check 期被拒」的可观察行为，不改变任何合法程序。
    pub fn finalize_type_param_bounds(
        &mut self,
        fallback_span: crate::util::span::Span,
    ) {
        let mut roots: Vec<(MonoType, crate::util::span::Span, Vec<LexicalTypeParam>)> = Vec::new();
        let type_names: Vec<String> = self.type_definition_bodies.keys().cloned().collect();
        for name in type_names {
            if let Some(poly) = self.env.types.get(&name) {
                let span = self
                    .type_definition_spans
                    .get(&name)
                    .copied()
                    .unwrap_or(fallback_span);
                let lexical = self
                    .env
                    .generic_def(&name)
                    .map(lexical_params_from_type_def)
                    .unwrap_or_default();
                roots.push((poly.body.clone(), span, lexical));
            }
        }
        let mut diagnostics = Vec::new();
        let mut reported: HashSet<String> = HashSet::new();
        let mut output = BoundWalkOutput {
            diagnostics: &mut diagnostics,
            reported: &mut reported,
        };
        for (root, span, lexical) in &roots {
            let mut visited: HashSet<Nominal> = HashSet::new();
            self.validate_bounds_in_type(root, *span, lexical, &mut visited, 0, &mut output);
        }
        for diagnostic in diagnostics {
            self.add_error(diagnostic);
        }
    }

    fn validate_bounds_in_type(
        &self,
        ty: &MonoType,
        span: crate::util::span::Span,
        lexical: &[LexicalTypeParam],
        visited: &mut HashSet<Nominal>,
        depth: usize,
        output: &mut BoundWalkOutput<'_>,
    ) {
        const MAX_BOUNDS_WALK_DEPTH: usize = 64;
        if depth > MAX_BOUNDS_WALK_DEPTH {
            return;
        }
        match ty {
            MonoType::Generic { name, args } => {
                self.check_type_application_bounds(
                    name,
                    args,
                    lexical,
                    span,
                    output.diagnostics,
                    output.reported,
                );
                for arg in args {
                    self.validate_bounds_in_type(arg, span, lexical, visited, depth + 1, output);
                }
            }
            MonoType::Struct(structure) => {
                // 名义类型只展开一次：自引用记录（`Node { next: Box(Node) }`）不得递归
                // 展开成无限树。字段表按实例实参现算，故实例的类型实参也要校验。
                if !visited.insert(structure.identity.clone()) {
                    return;
                }
                if structure.is_instance() {
                    self.check_type_application_bounds(
                        &structure.identity,
                        &structure.args,
                        lexical,
                        span,
                        output.diagnostics,
                        output.reported,
                    );
                }
                for field in structure.instantiated_fields() {
                    self.validate_bounds_in_type(
                        &field.ty,
                        span,
                        lexical,
                        visited,
                        depth + 1,
                        output,
                    );
                }
            }
            _ => {
                for child in ty.type_children() {
                    self.validate_bounds_in_type(child, span, lexical, visited, depth + 1, output);
                }
            }
        }
    }

    fn check_type_application_bounds(
        &self,
        name: &Nominal,
        args: &[MonoType],
        lexical: &[LexicalTypeParam],
        span: crate::util::span::Span,
        diagnostics: &mut Vec<Diagnostic>,
        reported: &mut HashSet<String>,
    ) {
        let Some(def) = self
            .env
            .generic_type_def_by_nominal(name)
            .or_else(|| self.env.generic_def(name.bare()))
        else {
            return;
        };
        for (index, arg) in args.iter().enumerate() {
            let Some(bounds) = def.type_param_bounds.get(index) else {
                // 实参数多于模板登记的类型参数：arity 由既有诊断负责，这里不重复。
                break;
            };
            for bound in bounds {
                let status = self.type_param_bound_status(arg, bound, lexical);
                let task_safe_bound = is_task_safe_bound(bound);
                if status == Some(true) || (status.is_none() && !task_safe_bound) {
                    continue;
                }
                let head = self.arg_head_name(arg).unwrap_or_else(|| arg.type_name());
                let bound_name = Self::mono_head_name(bound).unwrap_or_else(|| bound.type_name());
                let key = format!("{head}|{bound_name}|{status:?}");
                if !reported.insert(key) {
                    continue;
                }
                match status {
                    Some(false) => diagnostics.push(
                        ErrorCodeDefinition::trait_bound_not_satisfied(&head, &bound_name)
                            .at(span)
                            .build(),
                    ),
                    None => {
                        let reason = match check_task_safe_with_context(arg, &self.env, lexical) {
                            TaskSafeVerdict::Unproven { reason } => reason,
                            other => format!("TaskSafe bound is not proven: {other:?}"),
                        };
                        diagnostics.push(
                            ErrorCodeDefinition::unproven_general(
                                &format!("{head}: {bound_name}"),
                                &reason,
                            )
                            .at(span)
                            .build(),
                        );
                    }
                    Some(true) => {}
                }
            }
        }
    }

    /// 实参是否满足一条声明约束：`Some(true/false)` 为确定结论，`None` 为「无法判定」。
    ///
    /// 判定源与接口实现登记表同源（`InterfaceImplEntry.impl_type`）；Clone/Debug 等
    /// 内建可派生 trait 由 `TraitTable::satisfies` 兜底。约束名本身未登记任何实现
    /// （既不在接口登记表、也不是已知 trait）时返回 `None`——规范未定义该接口，
    /// 不在这里发明错误。
    pub(super) fn type_param_bound_status(
        &self,
        arg: &MonoType,
        bound: &MonoType,
        lexical: &[LexicalTypeParam],
    ) -> Option<bool> {
        if is_task_safe_bound(bound) {
            return match check_task_safe_with_context(arg, &self.env, lexical) {
                TaskSafeVerdict::Safe => Some(true),
                TaskSafeVerdict::Unsafe { .. } => Some(false),
                TaskSafeVerdict::Unproven { .. } => None,
            };
        }
        // 裸 TypeRef 有两种来源：未解出的类型参数（T）与尚未解析成 Struct 的
        // 已声明类型（NoAdd）。前者查不到声明表、必须跳过；后者要按声明体取
        // 名义头继续判定。判据 = 名字在 env.types 是否有声明。
        let head = self.arg_head_name(arg)?;
        let bound_name = Self::mono_head_name(bound).unwrap_or_else(|| bound.type_name());
        // 带实参的约束（如 `T: Iterator(Int)`）需要按接口实参维度匹配；当前
        // 实现登记表只按 impl_type 头查，无法区分同一接口的不同实例化——返回
        // 无法判定，交给后续按实参维度实现，不在本批误杀合法类型。
        if !bound.type_children().is_empty() {
            return None;
        }
        let known = self.env.interface_impl_registry.contains_key(&bound_name)
            || self.env.has_trait(&bound_name);
        if !known {
            return None;
        }
        if self
            .env
            .interface_impl_registry
            .get(&bound_name)
            .is_some_and(|entries| entries.iter().any(|entry| entry.impl_type == head))
        {
            return Some(true);
        }
        if self.env.trait_table.satisfies(&bound_name, arg) {
            return Some(true);
        }
        Some(false)
    }

    /// 校验函数体内记录的泛型调用点：被调函数声明的 TaskSafe 形参约束必须由
    /// 实际类型实参满足；Unsafe → E4001，缺少闭合事实 → E4023。
    pub(super) fn validate_recorded_task_safe_calls(&mut self) {
        let calls = match self.body_checker.as_mut() {
            Some(body_checker) => body_checker.take_task_safe_calls(),
            None => return,
        };
        let mut diagnostics = Vec::new();
        for call in calls {
            for (index, bounds) in call.type_param_bounds.iter().enumerate() {
                let Some(arg) = call.type_args.get(index) else {
                    for bound in bounds {
                        if !is_task_safe_bound(bound) {
                            continue;
                        }
                        let bound_name =
                            Self::mono_head_name(bound).unwrap_or_else(|| bound.type_name());
                        diagnostics.push(
                            ErrorCodeDefinition::unproven_general(
                                &format!("<unresolved>: {bound_name}"),
                                "no concrete type argument is available for this TaskSafe bound",
                            )
                            .at(call.span)
                            .build(),
                        );
                    }
                    continue;
                };
                for bound in bounds {
                    if !is_task_safe_bound(bound) {
                        continue;
                    }
                    let status = self.type_param_bound_status(arg, bound, &call.caller_scope);
                    let head = self.arg_head_name(arg).unwrap_or_else(|| arg.type_name());
                    let bound_name =
                        Self::mono_head_name(bound).unwrap_or_else(|| bound.type_name());
                    match status {
                        Some(true) => {}
                        Some(false) => diagnostics.push(
                            ErrorCodeDefinition::trait_bound_not_satisfied(&head, &bound_name)
                                .at(call.span)
                                .build(),
                        ),
                        None => {
                            let reason = match check_task_safe_with_context(
                                arg,
                                &self.env,
                                &call.caller_scope,
                            ) {
                                TaskSafeVerdict::Unproven { reason } => reason,
                                other => format!("TaskSafe bound is not proven: {other:?}"),
                            };
                            diagnostics.push(
                                ErrorCodeDefinition::unproven_general(
                                    &format!("{head}: {bound_name}"),
                                    &reason,
                                )
                                .at(call.span)
                                .build(),
                            );
                        }
                    }
                }
            }
        }
        for diagnostic in diagnostics {
            self.add_error(diagnostic);
        }
    }

    /// 校验任务边界实际捕获的外层绑定：逐项交给唯一 TaskSafe 三态入口。
    /// Safe 通过；Unsafe 报 E4001（help 带类型与字段路径）；Unproven 报 E4023。
    pub(super) fn validate_recorded_task_boundary_captures(&mut self) {
        let captures = match self.body_checker.as_mut() {
            Some(body_checker) => body_checker.take_task_boundary_captures(),
            None => return,
        };
        let mut seen = HashSet::new();
        for capture in captures {
            let key = format!(
                "{}|{}|{}|{}",
                capture.variable,
                capture.span.start.offset,
                capture.span.end.offset,
                capture.ty.type_name()
            );
            if !seen.insert(key) {
                continue;
            }
            let type_name = capture.ty.type_name();
            match check_task_safe_with_context(&capture.ty, &self.env, &capture.caller_scope) {
                TaskSafeVerdict::Safe => {}
                TaskSafeVerdict::Unsafe { reason } => {
                    self.add_error(
                        ErrorCodeDefinition::trait_bound_not_satisfied(&type_name, "TaskSafe")
                            .at(capture.span)
                            .with_help(format!(
                                "task boundary capture '{}' of type {} is not TaskSafe: {}",
                                capture.variable, type_name, reason
                            ))
                            .build(),
                    );
                }
                TaskSafeVerdict::Unproven { reason } => {
                    self.add_error(
                        ErrorCodeDefinition::unproven_general(
                            &format!(
                                "task capture '{}': {}: TaskSafe",
                                capture.variable, type_name
                            ),
                            &reason,
                        )
                        .at(capture.span)
                        .with_help(format!(
                            "task boundary capture '{}' lacks a closed TaskSafe fact: {}",
                            capture.variable, reason
                        ))
                        .build(),
                    );
                }
            }
        }
    }

    /// 实参的名义头：TypeRef 先经声明表解析成实际声明体；查不到声明的 TypeRef
    /// 是类型参数，返回 `None`（无法判定）。其余形态与 [Self::mono_head_name] 同口径。
    fn arg_head_name(
        &self,
        ty: &MonoType,
    ) -> Option<String> {
        let mut current = ty;
        while let MonoType::Ref { inner, .. } = current {
            current = inner;
        }
        if let MonoType::TypeRef(name) = current {
            let body = self.env.types.get(name.bare())?;
            return Self::mono_head_name(&body.body).or_else(|| Some(name.bare().to_string()));
        }
        Self::mono_head_name(current)
    }

    /// 名义头显示名（约束判定口径）；无名义头的类型（TypeVar/MetaType 等）返回 `None`，
    /// 即「未解出 / 无法判定」。引用剥到底类型，与 `operator_type_display` 同口径。
    fn mono_head_name(ty: &MonoType) -> Option<String> {
        let mut current = ty;
        while let MonoType::Ref { inner, .. } = current {
            current = inner;
        }
        match current {
            MonoType::Struct(s) => Some(s.identity.bare().to_string()),
            MonoType::Enum(e) => Some(e.name.bare().to_string()),
            MonoType::TypeRef(n) => Some(n.bare().to_string()),
            MonoType::Generic { name, .. } => Some(name.bare().to_string()),
            MonoType::Int(_) => Some("Int".to_string()),
            MonoType::Float(_) => Some("Float".to_string()),
            MonoType::Bool => Some("Bool".to_string()),
            MonoType::Char => Some("Char".to_string()),
            MonoType::Void => Some("Void".to_string()),
            MonoType::Never => Some("Never".to_string()),
            _ => None,
        }
    }

    /// 类型表达式是否引用指定类型名（模板 Self 位判定：
    /// `Index(Box(T), Int, T)` 的 `Box(T)` 引用 Box 自身）
    pub(super) fn type_mentions_type(
        ty: &crate::ast::Type,
        name: &str,
    ) -> bool {
        use crate::ast::Type;
        match ty {
            Type::Name { name: n, .. } => n == name,
            Type::Generic { name: n, args, .. } => {
                n == name || args.iter().any(|a| Self::type_mentions_type(a, name))
            }
            Type::Ref { inner, .. } => Self::type_mentions_type(inner, name),
            _ => false,
        }
    }

    /// 模板条目的成员名：编译器侧规格接口取固定方法名，用户接口取
    /// 声明体的函数字段名（best-effort——完整性检查在方法定义处另行把关）
    pub(super) fn interface_template_methods(
        head: &str,
        env: &TypeEnvironment,
    ) -> Vec<String> {
        if let Some(spec) = super::super::operator_interfaces::spec(head) {
            return vec![spec.method.to_string()];
        }
        if matches!(head, "Dup" | "Drop") {
            let mut methods: Vec<String> = env
                .get_trait(head)
                .map(|definition| definition.methods.keys().cloned().collect())
                .unwrap_or_default();
            methods.sort();
            return methods;
        }
        env.generic_def(head)
            .map(|d| match &d.poly.body {
                MonoType::Struct(s) => s
                    .instantiated_fields()
                    .iter()
                    .filter(|f| matches!(f.ty, MonoType::Fn { .. }))
                    .map(|f| f.name.clone())
                    .collect(),
                _ => Vec::new(),
            })
            .unwrap_or_default()
    }

    /// RFC-011a: 展开接口成员列表（递归支持接口继承，Self 延迟替换）。
    /// 返回 (方法名, 替换后签名)；同名成员后者覆盖前者。
    fn expand_interface_members(
        &mut self,
        interface_name: &str,
        args: &[MonoType],
        visiting: &mut Vec<String>,
        span: crate::util::span::Span,
    ) -> Result<Vec<(String, MonoType)>, ()> {
        use crate::ast::Type;
        if visiting.iter().any(|v| v == interface_name) {
            // 循环继承：终止该分支展开
            return Ok(Vec::new());
        }
        visiting.push(interface_name.to_string());

        if matches!(interface_name, "Dup" | "Drop") {
            let Some(definition) = self.env.get_trait(interface_name).cloned() else {
                self.add_error(
                    ErrorCodeDefinition::unknown_interface(interface_name)
                        .at(span)
                        .build(),
                );
                return Err(());
            };
            if definition.generic_params.len() != args.len() {
                self.add_error(
                    ErrorCodeDefinition::interface_arity_mismatch(
                        interface_name,
                        definition.generic_params.len(),
                        args.len(),
                    )
                    .at(span)
                    .build(),
                );
                return Err(());
            }
            let mut members: Vec<(String, MonoType)> = definition
                .methods
                .values()
                .map(|method| {
                    let signature = MonoType::Fn {
                        params: method.params.clone(),
                        return_type: Box::new(method.return_type.clone()),
                    };
                    (
                        method.name.clone(),
                        TypeEnvironment::replace_type_params(
                            &signature,
                            &definition.generic_params,
                            args,
                        ),
                    )
                })
                .collect();
            members.sort_by(|left, right| left.0.cmp(&right.0));
            visiting.pop();
            return Ok(members);
        }

        // RFC-011b 阶段 2: Try 接口（四成员）编译器侧展开
        if interface_name == super::super::operator_interfaces::TRY_NAME {
            if args.len() != 3 {
                self.add_error(
                    ErrorCodeDefinition::interface_arity_mismatch(interface_name, 3, args.len())
                        .at(span)
                        .build(),
                );
                return Err(());
            }
            visiting.pop();
            return Ok(super::super::operator_interfaces::expand_try_members(args));
        }

        // RFC-011b: 七个运算符接口走编译器侧规格（成员签名模板），
        // 不依赖用户源码声明体；其余接口照旧从 generic_type_defs + 声明体展开
        if let Some(spec) = super::super::operator_interfaces::spec(interface_name) {
            let param_names: Vec<String> = spec.params.iter().map(|s| s.to_string()).collect();
            if param_names.len() != args.len() {
                self.add_error(
                    ErrorCodeDefinition::interface_arity_mismatch(
                        interface_name,
                        param_names.len(),
                        args.len(),
                    )
                    .at(span)
                    .build(),
                );
                return Err(());
            }
            let sig = super::super::operator_interfaces::member_signature(spec);
            let substituted = TypeEnvironment::replace_type_params(&sig, &param_names, args);
            visiting.pop();
            return Ok(vec![(spec.method.to_string(), substituted)]);
        }

        let Some(param_names) = self
            .env
            .generic_def(interface_name)
            .map(|d| d.type_param_names.clone())
        else {
            self.add_error(
                ErrorCodeDefinition::unknown_interface(interface_name)
                    .at(span)
                    .build(),
            );
            return Err(());
        };
        if param_names.len() != args.len() {
            self.add_error(
                ErrorCodeDefinition::interface_arity_mismatch(
                    interface_name,
                    param_names.len(),
                    args.len(),
                )
                .at(span)
                .build(),
            );
            return Err(());
        }
        let Some(body) = self.type_definition_bodies.get(interface_name).cloned() else {
            visiting.pop();
            return Ok(Vec::new());
        };

        let mut members: Vec<(String, MonoType)> = Vec::new();
        for item in &body {
            match item {
                TypeBodyItem::Field(f) => {
                    let ty = self.mono_from_annotation(&f.ty.clone());
                    let ty = TypeEnvironment::replace_type_params(&ty, &param_names, args);
                    if !matches!(ty, MonoType::Fn { .. }) {
                        // RFC-011a §1: 接口成员必须是方法（函数类型字段）
                        self.add_error(
                            ErrorCodeDefinition::interface_method_mismatch(
                                interface_name,
                                &f.name,
                                "函数类型",
                                &ty.to_string(),
                            )
                            .at(span)
                            .build(),
                        );
                        return Err(());
                    }
                    members.push((f.name.clone(), ty));
                }
                TypeBodyItem::Expr(Type::Generic {
                    name: head,
                    args: nested_args,
                    ..
                }) => {
                    // 接口继承：先替换当前接口类型参数再递归展开（Self 延迟替换）
                    let nested: Vec<MonoType> = nested_args
                        .iter()
                        .map(|a| {
                            let m = self.mono_from_annotation(&a.clone());
                            TypeEnvironment::replace_type_params(&m, &param_names, args)
                        })
                        .collect();
                    match self.expand_interface_members(head, &nested, visiting, span) {
                        Ok(sub) => members.extend(sub),
                        Err(()) => return Err(()),
                    }
                }
                _ => {}
            }
        }
        visiting.pop();
        Ok(members)
    }

    /// RFC-011a 阶段2: 对单个接口实例化做完整性检查并登记实现证明。
    fn check_interface_instantiation(
        &mut self,
        impl_type: &str,
        interface_name: &str,
        args: &[MonoType],
        span: crate::util::span::Span,
    ) -> Result<(), ()> {
        // RFC-011b 孤儿规则：实现跟随类型的定义模块。类型体内实例化的
        // impl_type 恒为外层类型，执法落点因此在 Self 位——运算符接口
        // `Add(X, R, O)` 的 X 必须与声明类型名义相同，用户无法借自己
        // 类型体的实例化给内建类型（Int/List 等）当 Self 补运算符。
        // （native 登记走 register_native_entries，不经此检查。）
        if super::super::operator_interfaces::spec(interface_name).is_some() {
            let self_head = args.first().and_then(|a| match a {
                MonoType::Struct(s) => Some(s.identity.clone()),
                MonoType::TypeRef(n) => Some(n.clone()),
                MonoType::Generic { name, .. } => Some(name.clone()),
                // 内建标量经 from_builtin_name 物化（Add(Int,..) 的 Int → Int(64)）
                MonoType::Int(_) => Some(
                    Nominal::flat(AsRef::<str>::as_ref(&("Int")))
                        .expect("type name must be bare and non-empty"),
                ),
                MonoType::Float(_) => Some(
                    Nominal::flat(AsRef::<str>::as_ref(&("Float")))
                        .expect("type name must be bare and non-empty"),
                ),
                MonoType::Bool => Some(
                    Nominal::flat(AsRef::<str>::as_ref(&("Bool")))
                        .expect("type name must be bare and non-empty"),
                ),
                MonoType::Char => Some(
                    Nominal::flat(AsRef::<str>::as_ref(&("Char")))
                        .expect("type name must be bare and non-empty"),
                ),
                MonoType::Void => Some(
                    Nominal::flat(AsRef::<str>::as_ref(&("Void")))
                        .expect("type name must be bare and non-empty"),
                ),
                _ => None,
            });
            if self_head.as_ref().map(|n| n.bare()) != Some(impl_type) {
                let shown = self_head.unwrap_or_else(|| {
                    Nominal::flat(AsRef::<str>::as_ref(&("?")))
                        .expect("type name must be bare and non-empty")
                });
                self.add_error(
                    ErrorCodeDefinition::interface_impl_outside_defining_module(
                        shown.bare(),
                        interface_name,
                    )
                    .at(span)
                    .build(),
                );
                return Err(());
            }
        }
        let mut visiting = Vec::new();
        let members = self.expand_interface_members(interface_name, args, &mut visiting, span)?;

        // §1.2 命名空间共享：接口方法名与实现类型已有字段同名 → 冲突
        let impl_field_names: Vec<String> = match self.env.types.get(impl_type) {
            Some(poly) => match &poly.body {
                MonoType::Struct(s) => s
                    .instantiated_fields()
                    .iter()
                    .map(|f| f.name.clone())
                    .collect(),
                _ => Vec::new(),
            },
            None => Vec::new(),
        };
        for (member, _) in &members {
            if impl_field_names.contains(member) {
                self.add_error(
                    ErrorCodeDefinition::interface_member_conflict(impl_type, member)
                        .at(span)
                        .build(),
                );
                return Err(());
            }
        }

        // 完整性检查：每个接口成员须有同名实现且 Self 替换后签名一致。
        // RFC-011b: 按重载候选集匹配——同名方法存在多个签名（实例化级重载）
        // 时任一匹配即可；method_bindings 单值表会互相覆盖，不可用。
        let mut methods: Vec<String> = Vec::new();
        let lifecycle = matches!(interface_name, "Dup" | "Drop");
        let mut callable_methods = std::collections::HashMap::new();
        for (member, expected) in &members {
            // 键由 env 单点解析（D-5）：接口成员是方法身份，不是拼出来的字符串
            let group = self
                .env
                .resolve_method_key(impl_type, member)
                .and_then(|key| self.env.overload_group(&key).cloned())
                .unwrap_or_default();
            let candidates = &group.candidates;
            if candidates.is_empty() {
                self.add_error(
                    ErrorCodeDefinition::interface_method_missing(
                        impl_type,
                        interface_name,
                        member,
                    )
                    .at(span)
                    .build(),
                );
                return Err(());
            }
            // impl 签名中的 Self 是 impl 类型的别名（RFC-011a §3）——
            // 两侧用同一实参替换后再比较，impl 写 &Self 或 &Dog 均匹配
            let mut matched = false;
            let mut last_found = None;
            for (ordinal, candidate) in candidates.iter().enumerate() {
                let found =
                    TypeEnvironment::replace_type_params(candidate, &["Self".to_string()], args);
                if &found == expected
                    || (lifecycle
                        && self.lifecycle_signature_alpha_equivalent(
                            impl_type, member, ordinal, expected, &found,
                        ))
                {
                    if lifecycle {
                        let Some(key) = self.env.resolve_method_key(impl_type, member) else {
                            self.add_error(
                                ErrorCodeDefinition::internal_error(
                                    "生命周期方法已有候选但缺少方法身份",
                                )
                                .at(span)
                                .build(),
                            );
                            return Err(());
                        };
                        let target = group
                            .targets
                            .get(ordinal)
                            .cloned()
                            .flatten()
                            .unwrap_or_else(|| {
                                super::super::environment::method_ir_name(&key, ordinal)
                            });
                        callable_methods.insert(
                            member.clone(),
                            crate::frontend::core::types::TraitMethodImplementation::proven(
                                target,
                                found.clone(),
                                span,
                            ),
                        );
                    }
                    matched = true;
                    break;
                }
                last_found = Some(found);
            }
            if !matched {
                let found = last_found.unwrap_or_else(|| candidates[0].clone());
                // 显示口径（类型身份补条款）：expected/found 都是函数类型、各含
                // 名义头，一次 `render_type_names` 取两串——同名不同身份（如 a.T vs
                // b.T）在签名内部也按身份限定。
                let names =
                    crate::frontend::core::types::mono::render_type_names(&[expected, &found]);
                self.add_error(
                    ErrorCodeDefinition::interface_method_mismatch(
                        impl_type, member, &names[0], &names[1],
                    )
                    .at(span)
                    .build(),
                );
                return Err(());
            }
            methods.push(member.clone());
        }

        if lifecycle {
            self.env
                .add_trait_impl(crate::frontend::core::types::TraitImplementation {
                    trait_name: interface_name.to_string(),
                    for_type_name: impl_type.to_string(),
                    methods: callable_methods,
                });
        }

        // 通过 → 生成实现证明（纯编译期概念，运行时擦除，§5.3/§6.4）
        self.env.implementation_proofs.push(ImplementationProof {
            type_name: impl_type.to_string(),
            interface_name: interface_name.to_string(),
            methods: methods.clone(),
        });

        // RFC-011b: 写入接口实现登记表（带类型实参维度）——
        // 运算符查询与约束求解的唯一判据，与 proof 同步落表
        self.env.add_interface_impl(
            interface_name,
            super::super::environment::InterfaceImplEntry {
                impl_type: impl_type.to_string(),
                args: args.to_vec(),
                methods,
                native: false,
            },
        );

        // 接口名追加进实现类型的 interfaces 面（LSP/阶段3 类型收集消费）。
        // types 与 vars 必须同步：构造器调用（Dog("Rex")）返回的是 vars 里的
        // StructType，只改 types 会让 structured-subtyping 臂（solver.rs:626）
        // 拿到空 interfaces，List(Animal)/标量存在类型赋值全部 E1002。
        let poly = self.env.types.get(impl_type);
        if let Some(poly) = poly {
            if let MonoType::Struct(s) = &poly.body {
                let mut s = s.clone();
                // 接口名是名义名位：与注解里的接口写法同一解析器升格为身份
                // （本单元声明的接口 = 本单元模块键；native 接口/幻名保持平路径）。
                // 只压平路径会让 Animal(Dog) 的实现面与 a: Animal 的注解面分属
                // 两种编码，结构化子型/存在类型成员判定判异（E1101）。
                let iface_identity = self
                    .env
                    .import_face
                    .type_identity(
                        crate::frontend::core::sema::import_face::WrittenTypeName::from_ast(
                            interface_name,
                        ),
                    )
                    .unwrap_or_else(|| {
                        Nominal::flat(AsRef::<str>::as_ref(&(interface_name)))
                            .expect("type name must be bare and non-empty")
                    });
                if !s.interfaces().iter().any(|i| i == &iface_identity) {
                    s.interfaces_mut().push(iface_identity);
                    let updated = PolyType {
                        type_binders: poly.type_binders.clone(),
                        const_binders: poly.const_binders.clone(),
                        body: MonoType::Struct(s),
                    };
                    self.env
                        .types
                        .insert(impl_type.to_string(), updated.clone());
                    self.env.vars.insert(impl_type.to_string(), updated);
                }
            }
        }
        Ok(())
    }

    /// 泛型生命周期方法的声明参数名与 freshen TypeVar 做 α 等价比较。
    ///
    /// 签名收集按声明序为每个类型参数创建 TypeVar；这里用同一声明序把两侧
    /// 归一到占位变量。参数数目、出现位置或具体类型不同仍判不匹配，不能用
    /// unify 把本应独立的生命周期参数合并；重载元数按当前 ordinal 读取。
    fn lifecycle_signature_alpha_equivalent(
        &self,
        impl_type: &str,
        method_name: &str,
        ordinal: usize,
        expected: &MonoType,
        found: &MonoType,
    ) -> bool {
        fn collect_type_vars(
            ty: &MonoType,
            out: &mut std::collections::BTreeSet<usize>,
        ) {
            if let MonoType::TypeVar(var) = ty {
                out.insert(var.index());
            }
            for child in ty.type_children() {
                collect_type_vars(child, out);
            }
        }

        fn structure_matches(
            expected: &MonoType,
            found: &MonoType,
            const_bases: &std::collections::HashMap<String, MonoType>,
        ) -> bool {
            if let MonoType::TypeRef(name) = expected {
                if const_bases
                    .get(name.bare())
                    .is_some_and(|base| base == found)
                {
                    return true;
                }
            }
            match (expected, found) {
                (
                    MonoType::Generic {
                        name: expected_name,
                        args: expected_args,
                    },
                    MonoType::Generic {
                        name: found_name,
                        args: found_args,
                    },
                ) => {
                    expected_name == found_name
                        && expected_args.len() == found_args.len()
                        && expected_args
                            .iter()
                            .zip(found_args)
                            .all(|(expected, found)| {
                                structure_matches(expected, found, const_bases)
                            })
                }
                (MonoType::Struct(expected), MonoType::Struct(found)) => {
                    expected.identity == found.identity
                        && expected.args.len() == found.args.len()
                        && expected
                            .args
                            .iter()
                            .zip(&found.args)
                            .all(|(expected, found)| {
                                structure_matches(expected, found, const_bases)
                            })
                }
                (
                    MonoType::Fn {
                        params: expected_params,
                        return_type: expected_return,
                    },
                    MonoType::Fn {
                        params: found_params,
                        return_type: found_return,
                    },
                ) => {
                    expected_params.len() == found_params.len()
                        && expected_params
                            .iter()
                            .zip(found_params)
                            .all(|(expected, found)| {
                                structure_matches(expected, found, const_bases)
                            })
                        && structure_matches(expected_return, found_return, const_bases)
                }
                (
                    MonoType::Ref {
                        mutable: expected_mutable,
                        inner: expected_inner,
                    },
                    MonoType::Ref {
                        mutable: found_mutable,
                        inner: found_inner,
                    },
                ) => {
                    expected_mutable == found_mutable
                        && structure_matches(expected_inner, found_inner, const_bases)
                }
                _ => expected == found,
            }
        }

        let Some(definition) = self.env.generic_def(impl_type).cloned() else {
            return false;
        };
        let param_names = definition.type_param_names;
        if param_names.is_empty() {
            return false;
        }
        let Some(method_key) = self.env.resolve_method_key(impl_type, method_name) else {
            return false;
        };
        let method_key = method_key.project();
        let declared_arity = self
            .declared_method_type_params
            .get(&method_key)
            .and_then(|candidates| candidates.get(ordinal))
            .map(Vec::len);
        if declared_arity != Some(param_names.len()) {
            return false;
        }
        let canonical: Vec<MonoType> = (0..param_names.len())
            .map(|index| MonoType::TypeVar(crate::frontend::core::types::TypeVar::new(index)))
            .collect();
        let expected = TypeEnvironment::replace_type_params(expected, &param_names, &canonical);
        let mut vars = std::collections::BTreeSet::new();
        collect_type_vars(found, &mut vars);
        if vars.len() != canonical.len() {
            return false;
        }
        let substitutions: std::collections::HashMap<usize, MonoType> =
            vars.into_iter().zip(canonical).collect();
        let found = crate::frontend::core::types::substitute::Substituter::new()
            .substitute_with_map(found, &substitutions);
        let const_bases = definition
            .poly
            .const_binders
            .iter()
            .map(|binder| {
                let base = match binder.kind {
                    crate::frontend::core::types::const_data::ConstKind::Int(_) => {
                        MonoType::Int(64)
                    }
                    crate::frontend::core::types::const_data::ConstKind::Bool => MonoType::Bool,
                    crate::frontend::core::types::const_data::ConstKind::Float(_) => {
                        MonoType::Float(64)
                    }
                };
                (binder.name.clone(), base)
            })
            .collect();
        structure_matches(&expected, &found, &const_bases)
    }

    /// RFC-004: 将 `Type.method = fn[pos]` 形态的绑定登记到 method_bindings。
    /// 函数尚未注册（前向引用）时静默跳过——与既有宽松行为一致。
    pub(super) fn register_external_method_binding(
        &mut self,
        type_name: &str,
        method_name: &str,
        func_name: &str,
        positions: &[i64],
        span: crate::util::span::Span,
    ) {
        let found = self.env.get_var(func_name).map(|poly| poly.body.clone());
        let Some(fn_ty) = found else {
            return;
        };
        // #321 W1003：类型体外部绑定解析的导入函数视为已使用（pass2 解析）
        self.note_import_use(func_name);
        let total = self.binding_position_total(func_name, &fn_ty);
        if let Some(positions) = self.normalize_binding_positions(positions, total, span) {
            let method_ty = Self::method_type_after_binding(&fn_ty, &positions);
            self.env
                .add_method_binding(type_name, method_name, method_ty.clone());
            // E1113（6.9.2-B / issue #553 形态③）：类型体外部绑定的槽位事实
            self.register_external_method_slots(type_name, method_name, func_name, &positions);
            // RFC-011b: 绑定形态同样进重载候选表（接口完整性检查按候选集匹配）。
            // #452：外部绑定的形参名在 typecheck 侧拿不到（被绑函数只留签名、
            // 不留名字），留空 = 调用点不按名匹配（不冒充「名字已核对」）。
            // 外部绑定不生成方法体 IR，没有定义身份可登记——只维护调用侧候选表。
            let _ = self.env.add_external_method_overload(
                type_name,
                method_name,
                method_ty,
                func_name.to_string(),
            );
        }
    }

    /// RFC-004 绑定位置范围判定的元数基数（#563 甲案：total=0 窗口的事实源修正）。
    ///
    /// 被绑函数的 MonoType 参数个数在 RFC-007 无标注形参（`ty: None`，如
    /// `(Int, Int) -> Int` 的匿名风格）下会被签名登记期的 `filter_map(|p| p.ty)`
    /// 丢弃而虚减为 0——该 0 不是真零元，此时以 `declared_call_site_params`
    /// 的声明序值形参名表（**同一注解 AST** 的 `runtime_value_params`，签名
    /// 收集阶段登记于此——collect_function_signature，宿主循环即 pass2）为
    /// 元数事实源。仍取到 0 = 真零元 / 非 Fn 值 / 元数未知，交
    /// `normalize_binding_positions` 的窗口收口臂判 E1064。
    pub(super) fn binding_position_total(
        &self,
        func_name: &str,
        mono_body: &MonoType,
    ) -> usize {
        let mono_total = match mono_body {
            MonoType::Fn { params, .. } => params.len(),
            _ => 0,
        };
        if mono_total > 0 {
            return mono_total;
        }
        self.declared_call_site_params
            .get(func_name)
            .map(|slots| slots.names.len())
            .unwrap_or(0)
    }

    /// E1113（6.9.2-B / issue #553 形态③）：外部绑定方法的**槽位事实**登记。
    ///
    /// 两条方法绑定登记口——顶层 `Type.method = f[pos]`（`collect_function_signature`
    /// 的 Assign 臂）与类型体 External/DefaultExternal（`register_external_method_
    /// binding`）——此前只登记 `method_bindings`，调用点槽位查表缺项 ⇒ 静默不判。
    /// 本帮助函数把事实补进 `declared_call_site_params`：键与 `add_method_binding`
    /// 同一构造（`{type}.{method}`），`names` 直读被绑函数**签名收集期已登记**的
    /// 槽位条目、q=0 子集直读其 `PolyType::const_binders`（定义方已登记形态直读，
    /// 不从签名形态反推——#539 同纪律），判定函数零改动。
    ///
    /// 名字集合同步 `method_type_after_binding` 的挖位规则：单位绑定保留全签名
    /// （实例占住被绑位——接收者位由判定侧 `recv_offset` 对齐 `method_binding_
    /// call_key` 的接收者校验），多位绑定挖掉被绑位。q=0 名单与名字集合求交
    /// （被绑位恰是 q=0 槽的多位绑定语义归 6.6.x 绑定面，不在此猜）。
    /// 被绑函数无 q=0 事实（`const_binders` 空）时不登记——空 `const_params`
    /// 条目在判定侧恒 `NotTarget`，登记了也无行为面。条目按**首登记为准**
    ///（`or_insert`，与方法声明口 #538 的登记同口径：重载方法不互相覆盖槽位事实）。
    pub(super) fn register_external_method_slots(
        &mut self,
        type_name: &str,
        method_name: &str,
        func_name: &str,
        positions: &[i64],
    ) {
        let Some(slots) = self.declared_call_site_params.get(func_name) else {
            return;
        };
        let Some(poly) = self.env.get_var(func_name) else {
            return;
        };
        let q0_names: Vec<String> = poly.const_binders.iter().map(|b| b.name.clone()).collect();
        if q0_names.is_empty() {
            return;
        }
        let names: Vec<String> = if positions.len() <= 1 {
            slots.names.clone()
        } else {
            slots
                .names
                .iter()
                .enumerate()
                .filter(|(i, _)| !positions.contains(&(*i as i64)))
                .map(|(_, n)| n.clone())
                .collect()
        };
        let const_params: Vec<String> =
            q0_names.into_iter().filter(|n| names.contains(n)).collect();
        if const_params.is_empty() {
            return;
        }
        // 键 = 方法身份的投影（与 `add_method_binding` 同一解析入口）
        let Some(key) = self.env.resolve_method_key(type_name, method_name) else {
            return;
        };
        self.declared_call_site_params
            .entry(key.project())
            .or_insert(CallSiteSlots {
                names,
                const_params,
            });
    }
}
