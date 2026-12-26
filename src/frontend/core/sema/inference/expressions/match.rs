//! 模式匹配与模式族：`check_match_expr`、备选式与模式的检查、
//! 守卫条件、字面量模式的类型判定。
//!
//! 与 `super`（`expressions/mod.rs`）的分界：本文件只放「match 与模式」；语句级
//! 模式在 `inference/patterns.rs`，两套实现的语义面不同（issue #596 另行立项）。

//! 除调用裁决族以外的全部方法（甲案）。
//!
//! 方法体与文档注释逐字搬自原 `inference/expressions.rs`，语义未改；仅补跨模块可见性
//! （`pub(super)`）与相对路径（`super::` 改指 crate 路径）。调用裁决族见 `super::call`。

use crate::ast::{Literal, Pattern};
use crate::frontend::core::sema::judgement::decide;
use crate::frontend::core::types::{MonoType, PolyType};
use crate::util::diagnostic::{ErrorCodeDefinition, Result};
use std::collections::HashSet;

use super::local_pattern_label;
use super::ExpressionInferrer;

impl<'a> ExpressionInferrer<'a> {
    /// RFC-010b: match 变体解构检查（和类型 scrutinee）。
    ///
    /// - 变体集按 scrutinee 的和类型消歧（裸变体名 `ok(v)` 无歧义）；
    /// - 载荷绑定进臂作用域（单载荷 Identifier；多载荷/复杂载荷暂 E3008）；
    /// - 穷尽性：Union 臂完整覆盖全部变体（载荷子模式不可驳斥），或存在
    ///   不可驳斥的兜底臂，否则 E1030（列出缺失变体）；兜底臂之后的臂、
    ///   被前臂完整覆盖的变体、结构相同的重复模式 → E1031；
    /// - 各臂 body 类型 unify 为 match 表达式的结果类型。
    pub(super) fn check_match_expr(
        &mut self,
        scrutinee: &crate::ast::Expr,
        arms: &[crate::ast::MatchArm],
        match_span: crate::util::span::Span,
    ) -> Result<MonoType> {
        let scrutinee_ty = self.infer_expr(scrutinee)?;
        let scrutinee_ty = self.solver.resolve_type(&scrutinee_ty);
        let mut resolved = scrutinee_ty.clone();
        while let MonoType::Ref { inner, .. } = resolved {
            resolved = *inner;
        }
        let resolved = self.solver.resolve_type(&resolved);

        // #389：scrutinee 推断类型按 match 节点 span 落表——IR 生成期
        // generate_match_expr_ir 的 AST 猜测器（get_expr_mono_type）对
        // 调用/内联构造/字段访问形态返回 None，Union 模式解析随之失败
        // 被 #330 安全网误拦（E3008）；checker 的推断结果是唯一权威。
        self.match_scrutinee_types
            .insert(match_span, resolved.clone());

        // 和类型判定（Generic 形态 / scope 镜像 Struct 形态）
        // 名义头保留**身份**（不是裸名）：后续变体表/穷尽性都按身份取；
        // 裸名只用于显示与 import 用途记账（类型身份：同名和类型不串味）。
        let sum_nominal: Option<crate::frontend::core::types::identity::Nominal> = match &resolved {
            MonoType::Generic { name, .. } if self.sum_variants(name).is_some() => {
                Some(name.clone())
            }
            MonoType::Struct(st) if self.sum_variants(&st.identity).is_some() => {
                Some(st.identity.clone())
            }
            // 非泛型和类型的方法体（`self: &Maybe`）：Ref 剥离后是 TypeRef，
            // 名义命中 sum_types 即和类型（经类型镜像复核）
            MonoType::TypeRef(n) => {
                if self.sum_variants(n).is_some() {
                    Some(n.clone())
                } else {
                    match self.type_def(n).map(|p| &p.body) {
                        Some(MonoType::Struct(st)) if self.sum_variants(&st.identity).is_some() => {
                            Some(st.identity.clone())
                        }
                        _ => None,
                    }
                }
            }
            _ => None,
        };
        let sum_name = sum_nominal.as_ref().map(|n| n.bare().to_string());
        // RFC-010b：统一模式检查——非和类型 scrutinee 走同一条臂循环
        //（字面量/元组/结构体/或模式/守卫/标识符绑定全部可用），Union
        // 模式仅在和类型上有定义（check_pattern 内按类型自足解析）
        let variants = sum_nominal
            .as_ref()
            .and_then(|n| self.sum_variants(n))
            .cloned()
            .unwrap_or_default();
        let param_names = sum_nominal
            .as_ref()
            .and_then(|n| self.generic_def(n))
            .map(|d| d.type_param_names.clone())
            .unwrap_or_default();
        let _ = (&variants, &param_names);
        let concrete = match &resolved {
            MonoType::Generic { args, .. } if sum_name.is_some() => args.clone(),
            _ => Vec::new(),
        };
        let _ = &concrete;

        let mut seen_variants: HashSet<String> = HashSet::new();
        let mut seen_literals: HashSet<String> = HashSet::new();
        // issue #405：范围臂的精确重复检测（同端点 ⇒ E1031）。重叠/包含
        // 分析（如 80..89 与 85）首版不做——E1031 的语义保持「精确重复」，
        // 区间覆盖证明登记为后续扩展。
        let mut seen_ranges: HashSet<(i128, i128)> = HashSet::new();
        // 结构相同的无守卫模式（变体/元组/结构体）——重复臂的 E1031 判定。
        // 字面量与范围由 seen_literals / seen_ranges 判重，不进本表。
        let mut seen_structural: Vec<&Pattern> = Vec::new();
        let mut fallback_seen = false;
        let mut result_ty: Option<MonoType> = None;
        let target_baseline = self.scope.function_target_baseline();
        let target_scan_start = self.scope.function_target_checkpoint();
        let mut target_segments = Vec::new();

        for arm in arms {
            // RFC-010b：守卫解包——`pat if cond => body`，绑定对守卫可见
            let (pat, guard): (&Pattern, Option<&crate::ast::Expr>) = match &arm.pattern {
                Pattern::Guard { pattern, condition } => (pattern, Some(condition)),
                p => (p, None),
            };

            // 兜底臂之后的任何臂都不可达（E1031）。兜底 = 未带守卫且
            // 不可驳斥的模式；不可驳斥按子模式递归判定（pattern_is_irrefutable）。
            if fallback_seen {
                return Err(
                    ErrorCodeDefinition::unreachable_pattern(&local_pattern_label(pat))
                        .at(arm.span)
                        .build(),
                );
            }

            // 无守卫臂的可达性：只有全部备选都已被前臂覆盖才报 E1031。
            // 或模式只要有一个备选可达，该臂就可达——单个备选被覆盖不报。
            // 覆盖来源：完整覆盖的变体、重复字面量/范围、结构相同的模式。
            if guard.is_none() {
                let mut any_reachable = false;
                let mut first_unreachable: Option<&Pattern> = None;
                for alt in pattern_alts(pat) {
                    let unreachable = match alt {
                        Pattern::Union { variant, .. } => {
                            seen_variants.contains(variant)
                                || seen_structural.iter().any(|prev| patterns_same(prev, alt))
                        }
                        Pattern::Literal(lit) => {
                            seen_literals.contains(&Self::literal_seen_key(lit))
                        }
                        // issue #405：同端点的重复范围臂不可达（E1031）。
                        // 端点已由 check_pattern 限定 Int——此处折叠 i128 判重；
                        // 非整数字面量端点走下方空臂（check_pattern 已先行报错）。
                        Pattern::Range {
                            lo: Literal::Int(lo),
                            hi: Literal::Int(hi),
                        } => seen_ranges.contains(&(*lo, *hi)),
                        Pattern::Tuple(_) | Pattern::Struct { .. } => {
                            seen_structural.iter().any(|prev| patterns_same(prev, alt))
                        }
                        _ => false,
                    };
                    if unreachable {
                        first_unreachable.get_or_insert(alt);
                    } else {
                        any_reachable = true;
                    }
                }
                if !any_reachable {
                    let unreachable = first_unreachable.unwrap_or(pat);
                    return Err(
                        ErrorCodeDefinition::unreachable_pattern(&local_pattern_label(unreachable))
                            .at(arm.span)
                            .build(),
                    );
                }
            }

            let target_start = self.scope.function_target_checkpoint();
            self.scope.enter_block();
            let arm_ty = {
                let mut binds: Vec<(String, MonoType)> = Vec::new();
                let checked = match self.check_pattern_alts(pat, &resolved, &mut binds, arm.span) {
                    Err(e) => Err(e),
                    // 绑定先注册再查守卫——守卫表达式对模式绑定可见
                    Ok(()) => {
                        for (bn, bty) in &binds {
                            self.scope.add_var(
                                bn.clone(),
                                PolyType::mono(bty.clone()),
                                false,
                                arm.span,
                            );
                        }
                        Ok(())
                    }
                };
                match checked {
                    Err(e) => Err(e),
                    Ok(()) => {
                        // F-1（6.9.4 修复）：臂的模式绑定**遮蔽**同名外层绑定。Γ 的等式
                        // 读取口按**绑定身份**校验（`const_equalities_resolved` 逐名比对
                        // 注入时的 `VarInfo::definition_span`，与值环境同一条解析链），
                        // 故这里不需要额外动作：臂内的 `y` 解析到臂绑定，外层守卫事实
                        // 自然不产值；出臂后解析回外层绑定，事实照旧可用（不误杀）。
                        match guard {
                            Some(cond) => self.check_guard_condition(cond),
                            None => Ok(()),
                        }
                        .and_then(|()| self.infer_block(&arm.body, true, None))
                    }
                }
            };
            self.scope.exit_block();
            if !super::super::function_alias::block_definitely_terminates(&arm.body) {
                target_segments.push((target_start, self.scope.function_target_checkpoint()));
            }
            if guard.is_some() {
                // 守卫可能不成立：补一条未执行该臂的基线路径，避免把条件写入当必达。
                target_segments.push((target_start, target_start));
            }
            let arm_ty = arm_ty?;

            // 穷尽性记账：带守卫的臂不计入（守卫可能不命中，Rust 同规）。
            // 变体只在载荷子模式不可驳斥时才算完整覆盖；兜底只由真正
            // 不可驳斥的模式置位。结构相同的模式登记进 seen_structural，
            // 供后续臂的重复可达性判定。
            if guard.is_none() {
                for alt in pattern_alts(pat) {
                    match alt {
                        Pattern::Union {
                            variant, pattern, ..
                        } => {
                            if pattern.as_deref().is_none_or(pattern_is_irrefutable) {
                                seen_variants.insert(variant.clone());
                            }
                        }
                        Pattern::Literal(lit) => {
                            seen_literals.insert(Self::literal_seen_key(lit));
                        }
                        Pattern::Range {
                            lo: Literal::Int(lo),
                            hi: Literal::Int(hi),
                        } => {
                            seen_ranges.insert((*lo, *hi));
                        }
                        _ => {}
                    }
                    if pattern_is_irrefutable(alt) {
                        fallback_seen = true;
                    }
                    if matches!(
                        alt,
                        Pattern::Union { .. } | Pattern::Tuple(_) | Pattern::Struct { .. }
                    ) {
                        seen_structural.push(alt);
                    }
                }
            }

            // 各臂类型必须互相兼容，否则报错——此前 `let _ = unify(...)` 丢掉
            // 错误，`match o { some(v) => v, none() => "str" }` 能编译通过，
            // 与实际声明的返回类型不一致，拖到运行时才炸（E6007）。
            // 与函数尾表达式/if-else 的纪律一致：类型层不认的组合宁拒不静默。
            result_ty = Some(match result_ty {
                None => arm_ty,
                Some(prev) => {
                    if let Err(failure) = decide(
                        self.solver,
                        &prev,
                        &arm_ty,
                        Some(match_span),
                        self.type_defs,
                        self.dep_env,
                    ) {
                        let prev_r = self.solver.resolve_type(&prev);
                        let arm_r = self.solver.resolve_type(&arm_ty);
                        return Err(failure.or_site({
                            let names = crate::frontend::core::types::mono::render_type_names(&[
                                &prev_r, &arm_r,
                            ]);
                            ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                                .at(arm.span)
                                .build()
                        }));
                    }
                    self.solver.resolve_type(&prev)
                }
            });
        }

        // 穷尽性（全类型，2026-09-27 定案：不该隐式的地方不隐式）。
        // 和类型：无兜底臂时变体集必须被 Union 臂全覆盖；
        // 非和类型：无兜底臂时，字面量臂必须覆盖全部可居留值——仅 Bool
        //（true+false）可枚举；Int/String/Char 等值域开放，必须有兜底臂。
        // Void 空类型无可居留值，vacuously 穷尽。
        if let Some(sum_nominal) = &sum_nominal {
            if !fallback_seen {
                let missing: Vec<String> = self
                    .sum_variants(sum_nominal)
                    .map(|variants| {
                        variants
                            .iter()
                            .filter(|v| !seen_variants.contains(&v.name))
                            .map(|v| v.name.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                if !missing.is_empty() {
                    return Err(
                        ErrorCodeDefinition::pattern_non_exhaustive(&missing.join(", ")).build(),
                    );
                }
            }
        } else if !fallback_seen {
            let is_void = matches!(resolved, MonoType::Void);
            let bool_covered = resolved == MonoType::Bool
                && ["bool:Bool(true)", "bool:Bool(false)"]
                    .iter()
                    .all(|k| seen_literals.contains(*k));
            if !is_void && !bool_covered {
                return Err(ErrorCodeDefinition::pattern_non_exhaustive("`_`").build());
            }
        }

        self.scope.merge_function_target_branches(
            &target_baseline,
            &target_segments,
            target_scan_start,
        );
        Ok(result_ty.unwrap_or_else(|| self.solver.new_var()))
    }
    /// RFC-010b：或模式检查——各备选逐一检查，绑定名集必须一致（E1033）。
    /// 首个备选的绑定进入 `binds`（同名绑定的类型必然一致：同一被匹配类型）。
    fn check_pattern_alts(
        &mut self,
        pattern: &crate::ast::Pattern,
        ty: &MonoType,
        binds: &mut Vec<(String, MonoType)>,
        span: crate::util::span::Span,
    ) -> Result<()> {
        let alts: Vec<&Pattern> = match pattern {
            Pattern::Or(ps) => ps.iter().collect(),
            p => vec![p],
        };
        let mut consensus: Option<HashSet<String>> = None;
        for alt in &alts {
            let mut scratch: Vec<(String, MonoType)> = Vec::new();
            self.check_pattern(alt, ty, &mut scratch, span)?;
            let names: HashSet<String> = scratch.iter().map(|(n, _)| n.clone()).collect();
            match &consensus {
                None => {
                    consensus = Some(names);
                    *binds = scratch;
                }
                Some(prev) if *prev != names => {
                    return Err(ErrorCodeDefinition::or_pattern_binding_mismatch()
                        .at(span)
                        .build());
                }
                _ => {}
            }
        }
        Ok(())
    }
    /// RFC-010b：单备选模式检查——按被匹配类型递归。Union 的和类型上下文
    /// 从 `ty` 自足解析（载荷位可能是另一和类型，如 `ok(some(v))`）。
    fn check_pattern(
        &mut self,
        pattern: &crate::ast::Pattern,
        ty: &MonoType,
        binds: &mut Vec<(String, MonoType)>,
        span: crate::util::span::Span,
    ) -> Result<()> {
        let resolved = self.solver.resolve_type(ty);
        match pattern {
            Pattern::Wildcard => Ok(()),
            Pattern::Identifier(bn) => {
                if binds.iter().any(|(n, _)| n == bn) {
                    return Err(ErrorCodeDefinition::duplicate_pattern_binding(bn)
                        .at(span)
                        .build());
                }
                binds.push((bn.clone(), resolved.clone()));
                Ok(())
            }
            Pattern::Literal(lit) => {
                let lit_ty = Self::literal_pattern_type(lit);
                if let Err(failure) = decide(
                    self.solver,
                    &resolved,
                    &lit_ty,
                    Some(span),
                    self.type_defs,
                    self.dep_env,
                ) {
                    return Err(failure.or_site({
                        let names = crate::frontend::core::types::mono::render_type_names(&[
                            &resolved, &lit_ty,
                        ]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                            .at(span)
                            .build()
                    }));
                }
                Ok(())
            }
            Pattern::Range { lo, hi } => {
                // issue #405：范围模式——端点必须都是整数字面量（负端点已在
                // parser 归一化为负 Int；Float/Bool 等端点语法成立、在此拒绝），
                // 端点类型与被匹配值一致（同 Literal 模式的 decide 判据）。
                // 端点是编译期字面量，倒序范围（lo > hi）在此判空：空范围
                // 恒不命中，该臂不可达（E1031）。
                let lo_ty = Self::literal_pattern_type(lo);
                let hi_ty = Self::literal_pattern_type(hi);
                if lo_ty != MonoType::Int(64) {
                    return Err(ErrorCodeDefinition::type_mismatch(
                        "Int (range pattern bound)",
                        &lo_ty.to_string(),
                    )
                    .at(span)
                    .build());
                }
                if hi_ty != MonoType::Int(64) {
                    return Err(ErrorCodeDefinition::type_mismatch(
                        "Int (range pattern bound)",
                        &hi_ty.to_string(),
                    )
                    .at(span)
                    .build());
                }
                let (Literal::Int(lo_v), Literal::Int(hi_v)) = (lo, hi) else {
                    return Err(ErrorCodeDefinition::type_mismatch(
                        "Int (range pattern bound)",
                        "non-int literal",
                    )
                    .at(span)
                    .build());
                };
                if let Err(failure) = decide(
                    self.solver,
                    &resolved,
                    &MonoType::Int(64),
                    Some(span),
                    self.type_defs,
                    self.dep_env,
                ) {
                    return Err(failure.or_site({
                        let names = crate::frontend::core::types::mono::render_type_names(&[
                            &resolved,
                            &MonoType::Int(64),
                        ]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                            .at(span)
                            .build()
                    }));
                }
                if lo_v > hi_v {
                    return Err(ErrorCodeDefinition::unreachable_pattern(&format!(
                        "{}..{}",
                        lo_v, hi_v
                    ))
                    .at(span)
                    .build());
                }
                Ok(())
            }
            Pattern::Tuple(ps) => {
                let args: Vec<MonoType> = match &resolved {
                    MonoType::Generic { name, args } if name == "Tuple" => args.clone(),
                    other => {
                        return Err(
                            ErrorCodeDefinition::type_mismatch("元组", &other.to_string())
                                .at(span)
                                .build(),
                        );
                    }
                };
                if args.len() != ps.len() {
                    return Err(ErrorCodeDefinition::argument_count_mismatch(
                        "元组模式",
                        args.len(),
                        ps.len(),
                    )
                    .at(span)
                    .build());
                }
                for (p, t) in ps.iter().zip(args.iter()) {
                    self.check_pattern(p, t, binds, span)?;
                }
                Ok(())
            }
            Pattern::Struct { name, fields, rest } => {
                // 解析结构体类型。三种 scrutinee 形态（RFC-010b 泛型结构体模式）：
                // - `Struct`：实例（args 非空）由 `instantiated_fields()` 按实参代入；
                // - `Generic`：泛型记录尚未实例化的值类型（`Box(Int)`），查泛型定义
                //   体的 Struct 模板，按实参实例化后再递归检查字段子模式；
                // - `TypeRef`：非泛型定义 / 类型镜像，经类型定义表复核。
                // 和类型名的 Generic 不在此列（struct 模式不投入和类型变体集）。
                let struct_ty: crate::frontend::core::types::mono::StructType = match &resolved {
                    MonoType::Struct(s) if &s.identity == name => s.clone(),
                    MonoType::Generic {
                        name: generic_name,
                        args,
                    } if generic_name == name && self.sum_variants(generic_name).is_none() => {
                        let body = self
                            .generic_def(generic_name)
                            .map(|definition| &definition.poly.body);
                        match body {
                            Some(MonoType::Struct(template)) if &template.identity == name => {
                                crate::frontend::core::types::mono::instantiate_struct(
                                    template, args,
                                )
                            }
                            _ => {
                                return Err(ErrorCodeDefinition::type_mismatch(
                                    name,
                                    &resolved.to_string(),
                                )
                                .at(span)
                                .build());
                            }
                        }
                    }
                    MonoType::TypeRef(n) if n == name => match self.type_def(n).map(|p| &p.body) {
                        Some(MonoType::Struct(s)) => s.clone(),
                        _ => {
                            return Err(ErrorCodeDefinition::type_mismatch(
                                name,
                                &resolved.to_string(),
                            )
                            .at(span)
                            .build());
                        }
                    },
                    other => {
                        return Err(ErrorCodeDefinition::type_mismatch(name, &other.to_string())
                            .at(span)
                            .build());
                    }
                };
                // 字段覆盖：不带 `..` 时声明字段必须被完整覆盖（E1034）；带 `..`
                // 时允许省略（省略字段不读取、不绑定）。未知字段仍拒绝（E1042），
                // 同一字段写两次仍报重复绑定（E1032）。
                for field_info in struct_ty.instantiated_fields() {
                    let fname = &field_info.name;
                    let fty = &field_info.ty;
                    let matched: Vec<&(String, bool, Box<Pattern>)> =
                        fields.iter().filter(|(n, _, _)| n == fname).collect();
                    if matched.is_empty() {
                        if *rest {
                            continue;
                        }
                        return Err(
                            ErrorCodeDefinition::struct_pattern_missing_field(name, fname)
                                .at(span)
                                .build(),
                        );
                    }
                    if matched.len() > 1 {
                        return Err(ErrorCodeDefinition::duplicate_pattern_binding(fname)
                            .at(span)
                            .build());
                    }
                    self.check_pattern(&matched[0].2, fty, binds, span)?;
                }
                for (fname, _, _) in fields {
                    if !struct_ty
                        .instantiated_fields()
                        .iter()
                        .any(|f| &f.name == fname)
                    {
                        return Err(ErrorCodeDefinition::field_not_found(fname, name)
                            .at(span)
                            .build());
                    }
                }
                Ok(())
            }
            Pattern::Union {
                name,
                variant,
                pattern,
            } => {
                let (sum_name, variants, param_names, concrete) = match &resolved {
                    MonoType::Generic { name, args } if self.sum_variants(name).is_some() => {
                        let param_names = self
                            .generic_type_defs
                            .get(name)
                            .map(|d| d.type_param_names.clone())
                            .unwrap_or_default();
                        (
                            name.clone(),
                            self.sum_variants(name).cloned().unwrap_or_default(),
                            param_names,
                            args.clone(),
                        )
                    }
                    MonoType::Struct(s) if self.sum_variants(&s.identity).is_some() => (
                        s.identity.clone(),
                        self.sum_variants(&s.identity).cloned().unwrap_or_default(),
                        Vec::new(),
                        Vec::new(),
                    ),
                    MonoType::TypeRef(n) if self.sum_variants(n).is_some() => (
                        n.clone(),
                        self.sum_variants(n).cloned().unwrap_or_default(),
                        Vec::new(),
                        Vec::new(),
                    ),
                    other => {
                        return Err(ErrorCodeDefinition::type_mismatch(
                            "和类型（变体解构要求 scrutinee 实现该变体集）",
                            &other.to_string(),
                        )
                        .at(span)
                        .build());
                    }
                };
                // 限定变体模式（`Result.ok(v)` / `result.Result.ok(v)`）：`name` 非空即带限定路径，
                // 校验限定类型名（及可选模块前缀）与 scrutinee 和类型一致，防止 `Option.ok(v)` 或
                // 同名限定 `some.some(v)` 在和类型上静默通过。
                if !name.is_empty() {
                    let (module_prefix, qual_type) = match name.rsplit_once('.') {
                        Some((prefix, ty_name)) => (Some(prefix), ty_name),
                        None => (None, name.as_str()),
                    };
                    let qualifier_matches = if module_prefix.is_some() {
                        qual_type == sum_name.bare()
                    } else {
                        self.type_identity(qual_type)
                            .map(|identity| identity == sum_name)
                            .unwrap_or(qual_type == sum_name.bare())
                    };
                    if !qualifier_matches {
                        return Err(
                            ErrorCodeDefinition::type_mismatch(sum_name.bare(), qual_type)
                                .at(span)
                                .build(),
                        );
                    }
                    if let Some(prefix) = module_prefix {
                        self.note_import_use(prefix);
                        let resolved_mod = self
                            .import_face
                            .and_then(|face| face.namespace_module(prefix));
                        let module_matches = match resolved_mod {
                            Some(m) => !sum_name.module().is_empty() && m == sum_name.module(),
                            None => !sum_name.module().is_empty() && prefix == sum_name.module(),
                        };
                        if !module_matches {
                            return Err(ErrorCodeDefinition::type_mismatch(
                                &sum_name.project(),
                                &format!("{prefix}.{qual_type}"),
                            )
                            .at(span)
                            .build());
                        }
                    }
                }
                // 变体解构消费的是该类型的**变体集**——变体集
                // 随 use 导入成文（register_type_payload 写入 sum_types），
                // 和类型名经成员监视集回指到导入（note_import_use），于是
                // `match some(v) / none()` 算作消费了 `use std.option`，
                // 不再误报 W1003（docs/src/reference/stdlib/weak.md 自然
                // 写法；变体名不走 Var 解析臂，此臂是它唯一的语义消费点）
                self.note_import_use(sum_name.bare());
                let Some(vdef) = variants.iter().find(|v| &v.name == variant) else {
                    return Err(
                        ErrorCodeDefinition::field_not_found(variant, sum_name.bare())
                            .at(span)
                            .build(),
                    );
                };
                match pattern.as_deref() {
                    // 零载荷模式（`none()`）：变体必须真的无参数
                    None => {
                        if !vdef.params.is_empty() {
                            return Err(ErrorCodeDefinition::argument_count_mismatch(
                                variant,
                                vdef.params.len(),
                                0,
                            )
                            .at(span)
                            .build());
                        }
                        Ok(())
                    }
                    Some(p) => {
                        if vdef.params.is_empty() {
                            return Err(ErrorCodeDefinition::argument_count_mismatch(
                                variant, 0, 1,
                            )
                            .at(span)
                            .build());
                        }
                        let substituted: Vec<MonoType> = vdef
                            .params
                            .iter()
                            .map(|pty| {
                                crate::frontend::core::sema::TypeEnvironment::replace_type_params(
                                    pty,
                                    &param_names,
                                    &concrete,
                                )
                            })
                            .collect();
                        // 载荷类型：1 参原样；多参 Tuple（与构造打包对称）
                        let payload_ty = match substituted.len() {
                            1 => substituted.into_iter().next().unwrap(),
                            _ => MonoType::make_tuple(substituted),
                        };
                        self.check_pattern(p, &payload_ty, binds, span)
                    }
                }
            }
            Pattern::Or(_) => self.check_pattern_alts(pattern, ty, binds, span),
            Pattern::Guard { .. } => Err(ErrorCodeDefinition::ir_unsupported_pattern("guard")
                .at(span)
                .build()),
        }
    }
    /// 守卫条件检查：必须产出 Bool（绑定已在臂作用域内，check_expr 期间可见）
    fn check_guard_condition(
        &mut self,
        cond: &crate::ast::Expr,
    ) -> Result<()> {
        let cond_ty = self.infer_expr(cond)?;
        let cond_ty = self.solver.resolve_type(&cond_ty);
        if !matches!(cond_ty, MonoType::Bool) {
            return Err(ErrorCodeDefinition::type_mismatch("Bool", &cond_ty.to_string()).build());
        }
        Ok(())
    }
    /// 字面量模式的去重键（类型 + 字面量值）。可达性与穷尽性记账共用。
    fn literal_seen_key(lit: &Literal) -> String {
        let key = Self::literal_pattern_type(lit).to_string();
        format!("{key}:{lit:?}")
    }
    /// 字面量模式的类型（模式位置的字面量按字面类型对齐 scrutinee）
    fn literal_pattern_type(lit: &crate::frontend::core::lexer::tokens::Literal) -> MonoType {
        match lit {
            crate::frontend::core::lexer::tokens::Literal::Int(_) => MonoType::Int(64),
            crate::frontend::core::lexer::tokens::Literal::Float(_) => MonoType::Float(64),
            crate::frontend::core::lexer::tokens::Literal::Bool(_) => MonoType::Bool,
            crate::frontend::core::lexer::tokens::Literal::String(_) => MonoType::make_string(),
            crate::frontend::core::lexer::tokens::Literal::Char(_) => MonoType::Char,
            crate::frontend::core::lexer::tokens::Literal::Void => MonoType::Void,
        }
    }
}

/// 无守卫臂的备选展开：`p1 | p2` 展开为两个备选，其余模式是一个备选。
fn pattern_alts(pattern: &Pattern) -> Vec<&Pattern> {
    match pattern {
        Pattern::Or(patterns) => patterns.iter().collect(),
        p => vec![p],
    }
}

/// 模式是否为不可驳斥（匹配被匹配类型的任意值）。
///
/// 按结构递归判定：`_` 与标识符绑定是；元组/结构体当且仅当全部子模式是；
/// 或模式只要有一个备选是；字面量、范围、变体模式不是。变体模式对**变体集**
/// 的覆盖单独判定（见 `check_match_expr` 的记账），不把整个和类型当成兜底。
fn pattern_is_irrefutable(pattern: &Pattern) -> bool {
    match pattern {
        Pattern::Wildcard | Pattern::Identifier(_) => true,
        Pattern::Tuple(patterns) => patterns.iter().all(pattern_is_irrefutable),
        Pattern::Struct { fields, .. } => fields
            .iter()
            .all(|(_, _, field_pattern)| pattern_is_irrefutable(field_pattern)),
        Pattern::Or(patterns) => patterns.iter().any(pattern_is_irrefutable),
        Pattern::Literal(_)
        | Pattern::Range { .. }
        | Pattern::Union { .. }
        | Pattern::Guard { .. } => false,
    }
}

/// 结构相等：重复臂的 E1031 判定。
///
/// 只比较匹配形状：结构体字段按名字对齐（忽略书写顺序与 `mut` 标志），
/// 变体模式只比较变体名与载荷（忽略限定名），或模式按备选顺序比较。
/// `Guard` 不参与（带守卫的臂不计入覆盖）。
fn patterns_same(
    a: &Pattern,
    b: &Pattern,
) -> bool {
    match (a, b) {
        (Pattern::Wildcard, Pattern::Wildcard) => true,
        (Pattern::Identifier(x), Pattern::Identifier(y)) => x == y,
        (Pattern::Literal(x), Pattern::Literal(y)) => x == y,
        (Pattern::Tuple(xs), Pattern::Tuple(ys)) => {
            xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| patterns_same(x, y))
        }
        (
            Pattern::Struct {
                name: n1,
                fields: f1,
                rest: r1,
            },
            Pattern::Struct {
                name: n2,
                fields: f2,
                rest: r2,
            },
        ) => {
            // RFC-010b：`..` 只做保守判重——rest 标志相同且字段形状相同才算
            // 结构相同（`Point { x, .. }` 与 `Point { x, y }` 视作不同形状，
            // 宁可漏报不误报）。
            n1 == n2
                && r1 == r2
                && f1.len() == f2.len()
                && f1.iter().all(|(name, _, x)| {
                    f2.iter()
                        .find(|(other, _, _)| other == name)
                        .is_some_and(|(_, _, y)| patterns_same(x, y))
                })
        }
        (
            Pattern::Union {
                variant: v1,
                pattern: p1,
                ..
            },
            Pattern::Union {
                variant: v2,
                pattern: p2,
                ..
            },
        ) => {
            v1 == v2
                && match (p1.as_deref(), p2.as_deref()) {
                    (None, None) => true,
                    (Some(x), Some(y)) => patterns_same(x, y),
                    _ => false,
                }
        }
        (Pattern::Or(xs), Pattern::Or(ys)) => {
            xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| patterns_same(x, y))
        }
        (Pattern::Range { lo: l1, hi: h1 }, Pattern::Range { lo: l2, hi: h2 }) => {
            l1 == l2 && h1 == h2
        }
        _ => false,
    }
}
