use super::*;

/// 语义 token 收集期的局部上下文：把 `collect_stmt_tokens` / `collect_expr_tokens` /
/// `collect_call_target_tokens` 递归族逐层穿线的五个参数收拢为一处。
///
/// - `declared` 以 `&mut` 共享：跨分支、跨语句累积「已声明名」，
///   Declaration 与 Mutable 修饰符的判定依赖这个全局状态；
/// - `imported_module_roots` 是**分支私有副本**：经 [`TokenCollectCtx::branch`]
///   派生时克隆，分支内的 use root 变更不回写主链——与收拢前逐分支
///   `clone()` 的语义一致。
struct TokenCollectCtx<'a> {
    file_path: &'a str,
    scope_idx: usize,
    declared: &'a mut HashMap<usize, HashSet<String>>,
    constructor_names: &'a HashSet<String>,
    imported_module_roots: HashSet<String>,
}

impl<'a> TokenCollectCtx<'a> {
    /// 派生分支上下文：`scope_idx` 可换（lambda 进入新作用域）；其余字段见类型注释。
    fn branch(
        &mut self,
        scope_idx: usize,
    ) -> TokenCollectCtx<'_> {
        TokenCollectCtx {
            file_path: self.file_path,
            scope_idx,
            declared: &mut *self.declared,
            constructor_names: self.constructor_names,
            imported_module_roots: self.imported_module_roots.clone(),
        }
    }
}

impl TypeChecker {
    fn semantic_token_type_for_export(
        export: &crate::frontend::module::Export
    ) -> semantic_db::SemanticTokenType {
        match export.kind {
            crate::frontend::module::ExportKind::Function => {
                semantic_db::SemanticTokenType::Function
            }
            crate::frontend::module::ExportKind::SubModule => {
                semantic_db::SemanticTokenType::Namespace
            }
            crate::frontend::module::ExportKind::Type => semantic_db::SemanticTokenType::Type,
            crate::frontend::module::ExportKind::Constant => {
                semantic_db::SemanticTokenType::Variable
            }
        }
    }

    fn collect_use_stmt_tokens(
        &mut self,
        file_path: &str,
        path: &str,
        path_parts: &[crate::ast::SpannedIdent],
        items: &Option<Vec<crate::ast::SpannedIdent>>,
        alias: &Option<Vec<crate::ast::SpannedIdent>>,
    ) {
        // use path.{...} 的 path 部分始终是模块命名空间
        if items.is_some() {
            for part in path_parts {
                self.semantic_db.add_token(
                    file_path,
                    semantic_db::SemanticToken {
                        name: part.name.clone(),
                        token_type: semantic_db::SemanticTokenType::Namespace,
                        modifiers: vec![],
                        span: part.span,
                    },
                );
            }
            return;
        }

        // use path as alias：path 是命名空间，alias 是目标符号名（由别名决定）
        if alias.is_some() {
            for part in path_parts {
                self.semantic_db.add_token(
                    file_path,
                    semantic_db::SemanticToken {
                        name: part.name.clone(),
                        token_type: semantic_db::SemanticTokenType::Namespace,
                        modifiers: vec![],
                        span: part.span,
                    },
                );
            }
            return;
        }

        if self.env.module_registry.has_module(path) {
            for part in path_parts {
                self.semantic_db.add_token(
                    file_path,
                    semantic_db::SemanticToken {
                        name: part.name.clone(),
                        token_type: semantic_db::SemanticTokenType::Namespace,
                        modifiers: vec![],
                        span: part.span,
                    },
                );
            }
            return;
        }

        if let Ok(export) = self.env.module_registry.resolve_export(path) {
            for (idx, part) in path_parts.iter().enumerate() {
                let token_type = if idx + 1 == path_parts.len() {
                    Self::semantic_token_type_for_export(export)
                } else {
                    semantic_db::SemanticTokenType::Namespace
                };
                self.semantic_db.add_token(
                    file_path,
                    semantic_db::SemanticToken {
                        name: part.name.clone(),
                        token_type,
                        modifiers: vec![],
                        span: part.span,
                    },
                );
            }
            return;
        }

        // fallback
        for part in path_parts {
            self.semantic_db.add_token(
                file_path,
                semantic_db::SemanticToken {
                    name: part.name.clone(),
                    token_type: semantic_db::SemanticTokenType::Namespace,
                    modifiers: vec![],
                    span: part.span,
                },
            );
        }
    }

    fn collect_type_tokens(
        &mut self,
        file_path: &str,
        ty: &crate::ast::Type,
    ) {
        use crate::ast::Type;

        match ty {
            // RFC-004：括号在语义上透明，仅 formatter/split_curry 可见
            Type::Paren(inner) => {
                self.collect_type_tokens(file_path, inner);
            }
            // RFC-027 §3：具名括号的 binder 名不是类型引用（它是返回值形式
            // 参数），故只下钻内层——与 `Paren` 同款透明。
            Type::NamedParen { inner, .. } => {
                self.collect_type_tokens(file_path, inner);
            }
            Type::Name { name, span } => {
                self.semantic_db.add_token(
                    file_path,
                    semantic_db::SemanticToken {
                        name: name.clone(),
                        token_type: semantic_db::SemanticTokenType::Type,
                        modifiers: vec![],
                        span: *span,
                    },
                );
            }
            Type::Generic {
                name,
                name_span,
                args,
            } => {
                self.semantic_db.add_token(
                    file_path,
                    semantic_db::SemanticToken {
                        name: name.clone(),
                        token_type: semantic_db::SemanticTokenType::Type,
                        modifiers: vec![],
                        span: *name_span,
                    },
                );
                for arg in args {
                    self.collect_type_tokens(file_path, arg);
                }
            }
            Type::NamedStruct {
                name,
                name_span,
                fields,
            } => {
                self.semantic_db.add_token(
                    file_path,
                    semantic_db::SemanticToken {
                        name: name.clone(),
                        token_type: semantic_db::SemanticTokenType::Type,
                        modifiers: vec![],
                        span: *name_span,
                    },
                );
                for f in fields {
                    self.collect_type_tokens(file_path, &f.ty);
                }
            }
            Type::Struct { body } => {
                for item in body {
                    match item {
                        crate::ast::TypeBodyItem::Field(f) => {
                            self.collect_type_tokens(file_path, &f.ty);
                        }
                        crate::ast::TypeBodyItem::Binding(b) => match &b.kind {
                            crate::ast::BindingKind::Anonymous {
                                params,
                                return_type,
                                ..
                            } => {
                                for p in params {
                                    if let Some(t) = &p.ty {
                                        self.collect_type_tokens(file_path, t);
                                    }
                                }
                                self.collect_type_tokens(file_path, return_type);
                            }
                            crate::ast::BindingKind::External { .. }
                            | crate::ast::BindingKind::DefaultExternal { .. } => {}
                        },
                        _ => {}
                    }
                }
            }
            Type::Tuple(types) => {
                for t in types {
                    self.collect_type_tokens(file_path, t);
                }
            }
            Type::Fn {
                params,
                return_type,
            } => {
                for p in params {
                    if let Some(t) = &p.ty {
                        self.collect_type_tokens(file_path, t);
                    }
                }
                self.collect_type_tokens(file_path, return_type);
            }
            Type::Literal {
                name,
                name_span,
                base_type,
            } => {
                self.semantic_db.add_token(
                    file_path,
                    semantic_db::SemanticToken {
                        name: name.clone(),
                        token_type: semantic_db::SemanticTokenType::Type,
                        modifiers: vec![],
                        span: *name_span,
                    },
                );
                self.collect_type_tokens(file_path, base_type);
            }
            Type::Ptr(inner) => self.collect_type_tokens(file_path, inner),
            Type::MetaType { name_span, args } => {
                self.semantic_db.add_token(
                    file_path,
                    semantic_db::SemanticToken {
                        name: "Type".to_string(),
                        token_type: semantic_db::SemanticTokenType::Type,
                        modifiers: vec![],
                        span: *name_span,
                    },
                );
                for t in args {
                    self.collect_type_tokens(file_path, t);
                }
            }
            Type::ConstExpr(_) => {}
            Type::Ref { inner, .. } => self.collect_type_tokens(file_path, inner),
        }
    }

    fn is_struct_binding(
        &self,
        name: &str,
    ) -> bool {
        self.env
            .get_var(name)
            .is_some_and(|poly| matches!(poly.body, MonoType::Struct(_)))
    }

    fn collect_call_target_tokens(
        &mut self,
        expr: &Expr,
        ctx: &mut TokenCollectCtx<'_>,
        is_terminal: bool,
    ) {
        use semantic_db::SemanticTokenType;

        match expr {
            Expr::FieldAccess {
                expr: inner,
                field,
                span,
            } => {
                self.collect_call_target_tokens(inner, ctx, false);

                let is_module_path = Self::is_module_path_expr(inner, &ctx.imported_module_roots);
                let token_type = if is_terminal {
                    if is_module_path {
                        SemanticTokenType::Function
                    } else {
                        SemanticTokenType::Method
                    }
                } else if is_module_path {
                    SemanticTokenType::Namespace
                } else {
                    SemanticTokenType::Property
                };

                self.semantic_db.add_token(
                    ctx.file_path,
                    semantic_db::SemanticToken {
                        name: field.clone(),
                        token_type,
                        modifiers: vec![],
                        span: *span,
                    },
                );
            }
            Expr::Var(name, span) => {
                let token_type = if ctx.imported_module_roots.contains(name) {
                    SemanticTokenType::Namespace
                } else if ctx.constructor_names.contains(name) {
                    SemanticTokenType::EnumMember
                } else if self.is_struct_binding(name) {
                    SemanticTokenType::Type
                } else if is_terminal {
                    SemanticTokenType::Function
                } else if let Some(poly) = self.env.get_var(name) {
                    if matches!(poly.body, MonoType::Fn { .. }) {
                        SemanticTokenType::Function
                    } else {
                        SemanticTokenType::Variable
                    }
                } else {
                    SemanticTokenType::Variable
                };

                self.semantic_db.add_token(
                    ctx.file_path,
                    semantic_db::SemanticToken {
                        name: name.clone(),
                        token_type,
                        modifiers: vec![],
                        span: *span,
                    },
                );
            }
            _ => {
                self.collect_expr_tokens(expr, ctx);
            }
        }
    }

    fn is_module_path_expr(
        expr: &Expr,
        imported_module_roots: &HashSet<String>,
    ) -> bool {
        match expr {
            Expr::Var(name, _) => imported_module_roots.contains(name),
            Expr::FieldAccess { expr: inner, .. } => {
                Self::is_module_path_expr(inner, imported_module_roots)
            }
            _ => false,
        }
    }

    pub(super) fn collect_semantic_tokens(
        &mut self,
        module: &Module,
    ) {
        use crate::ast::StmtKind;
        use semantic_db::{
            ScopeInfo, ScopeKind, SemanticToken, SemanticTokenModifier, SemanticTokenType,
        };

        let fp = self.env.module_name.clone();

        let mut declared: HashMap<usize, HashSet<String>> = HashMap::new();
        declared.insert(0, HashSet::new());
        let constructor_names = Self::constructor_names_from_module(module);
        let mut ctx = TokenCollectCtx {
            file_path: &fp,
            scope_idx: 0,
            declared: &mut declared,
            constructor_names: &constructor_names,
            imported_module_roots: HashSet::new(),
        };
        ctx.imported_module_roots.insert("std".to_string());

        // 添加全局作用域
        self.semantic_db.add_scope(
            &fp,
            ScopeInfo {
                span: module.span,
                parent: None,
                symbols: Vec::new(),
                kind: ScopeKind::Global,
            },
        );

        let mut global_symbols = Vec::new();

        for stmt in &module.items {
            match &stmt.kind {
                StmtKind::Assign {
                    target,
                    type_annotation,
                    value,
                    ..
                } => {
                    let Some((name, type_name)) = target.receiver_parts() else {
                        continue;
                    };
                    // RFC-010a 附录D：非 Fn 注解的块绑定是**块值**而非函数
                    let is_fn_binding = crate::ast::Expr::block_binding_is_function(
                        type_annotation.as_ref(),
                        value.as_deref(),
                    );
                    let (params, body): (Vec<_>, Vec<_>) = if is_fn_binding {
                        match value {
                            Some(v) => v.callable_parts(),
                            None => (Vec::new(), Vec::new()),
                        }
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    // 形参从注解的 Type::Fn 链拍平（6.5.2：不再有并行形参表）
                    let signature = type_annotation
                        .as_ref()
                        .map(crate::ast::Type::fn_params_flat)
                        .unwrap_or_default();
                    // 扫描面 = 整棵声明注解（形参标注 ∪ 返回位）：语义高亮的
                    // Generic 修饰符与 IR 的 generic_params 必须同一判据面。
                    let type_positions: Vec<&crate::ast::Type> = type_annotation.iter().collect();
                    let generic_params = crate::ast::extract_generic_param_names(
                        &signature,
                        &type_positions,
                        &crate::frontend::core::sema::SemanticProbe,
                    );
                    let is_method = type_name.is_some();
                    if is_method {
                        self.semantic_db.add_token(
                            &fp,
                            SemanticToken {
                                name: name.clone(),
                                token_type: SemanticTokenType::Method,
                                modifiers: vec![SemanticTokenModifier::Declaration],
                                span: stmt.span,
                            },
                        );
                        for param in &params {
                            // 未命名形参（裸类型项的裸类型项）没有标识符可高亮：
                            // 空名字 token 在 LSP 侧无位置语义，跳过。
                            if !param.is_named() {
                                continue;
                            }
                            self.semantic_db.add_token(
                                &fp,
                                SemanticToken {
                                    name: param.name.clone(),
                                    token_type: SemanticTokenType::Parameter,
                                    modifiers: vec![SemanticTokenModifier::Declaration],
                                    span: param.span,
                                },
                            );
                        }
                        if let Some(mt) = type_annotation {
                            self.collect_type_tokens(&fp, mt);
                        }
                    } else if !params.is_empty() || !body.is_empty() {
                        let mut modifiers = vec![SemanticTokenModifier::Declaration];
                        if !generic_params.is_empty() {
                            modifiers.push(SemanticTokenModifier::Generic);
                        }
                        self.semantic_db.add_token(
                            &fp,
                            SemanticToken {
                                name: name.clone(),
                                token_type: SemanticTokenType::Function,
                                modifiers,
                                span: stmt.span,
                            },
                        );
                        global_symbols.push(name.clone());
                        for param in &params {
                            // 未命名形参（裸类型项的裸类型项）没有标识符可高亮：
                            // 空名字 token 在 LSP 侧无位置语义，跳过。
                            if !param.is_named() {
                                continue;
                            }
                            self.semantic_db.add_token(
                                &fp,
                                SemanticToken {
                                    name: param.name.clone(),
                                    token_type: SemanticTokenType::Parameter,
                                    modifiers: vec![SemanticTokenModifier::Declaration],
                                    span: param.span,
                                },
                            );
                        }
                        for gp in &generic_params {
                            let gp_name = gp.name.clone();
                            self.semantic_db.add_token(
                                &fp,
                                SemanticToken {
                                    name: gp_name,
                                    token_type: SemanticTokenType::TypeParameter,
                                    modifiers: vec![SemanticTokenModifier::Declaration],
                                    span: stmt.span,
                                },
                            );
                        }
                        for gp in &generic_params {
                            for c in &gp.constraints {
                                self.collect_type_tokens(&fp, c);
                            }
                        }
                        if let Some(ty) = type_annotation {
                            self.collect_type_tokens(&fp, ty);
                        }
                        let scope_idx = self
                            .semantic_db
                            .get_scopes(&fp)
                            .map(|s| s.len())
                            .unwrap_or(0);
                        ctx.declared
                            .insert(scope_idx, params.iter().map(|p| p.name.clone()).collect());
                        self.semantic_db.add_scope(
                            &fp,
                            ScopeInfo {
                                span: stmt.span,
                                parent: Some(0),
                                symbols: params.iter().map(|p| p.name.clone()).collect(),
                                kind: ScopeKind::Function,
                            },
                        );
                        let mut fn_ctx = ctx.branch(scope_idx);
                        for body_stmt in &body {
                            self.collect_stmt_tokens(body_stmt, &mut fn_ctx);
                        }
                    } else {
                        // 变量名 → Variable (定义)
                        let name_span = match target.as_ref() {
                            Expr::Var(_, s) => *s,
                            _ => stmt.span,
                        };
                        let is_declaration =
                            ctx.declared.entry(0).or_default().insert(name.clone());
                        let modifiers = if is_declaration {
                            vec![SemanticTokenModifier::Declaration]
                        } else {
                            vec![SemanticTokenModifier::Mutable]
                        };
                        self.semantic_db.add_token(
                            &fp,
                            SemanticToken {
                                name: name.clone(),
                                token_type: SemanticTokenType::Variable,
                                modifiers,
                                span: name_span,
                            },
                        );
                        if is_declaration {
                            global_symbols.push(name.clone());
                        }
                        if let Some(ty) = type_annotation {
                            self.collect_type_tokens(&fp, ty);
                        }
                        if let Some(init) = value {
                            self.collect_expr_tokens(init, &mut ctx);
                        }
                    }
                }
                StmtKind::Use {
                    path,
                    path_parts,
                    items,
                    alias,
                    ..
                } => {
                    self.collect_use_stmt_tokens(&fp, path, path_parts, items, alias);
                    self.add_use_module_root(&mut ctx.imported_module_roots, path, items, alias);
                }
                StmtKind::Expr(expr) => {
                    self.collect_expr_tokens(expr, &mut ctx);
                }
                StmtKind::For {
                    var,
                    var_span,
                    iterable,
                    body,
                    ..
                } => {
                    ctx.declared.entry(0).or_default().insert(var.clone());
                    self.semantic_db.add_token(
                        &fp,
                        SemanticToken {
                            name: var.clone(),
                            token_type: SemanticTokenType::Variable,
                            modifiers: vec![SemanticTokenModifier::Declaration],
                            span: *var_span,
                        },
                    );
                    self.collect_expr_tokens(iterable, &mut ctx);
                    for body_stmt in &body.stmts {
                        self.collect_stmt_tokens(body_stmt, &mut ctx);
                    }
                }
                StmtKind::DestructureAssign { names, rhs, .. } => {
                    for name in names {
                        let is_declaration =
                            ctx.declared.entry(0).or_default().insert(name.name.clone());
                        let modifiers = if is_declaration {
                            vec![SemanticTokenModifier::Declaration]
                        } else {
                            vec![SemanticTokenModifier::Mutable]
                        };
                        self.semantic_db.add_token(
                            &fp,
                            SemanticToken {
                                name: name.name.clone(),
                                token_type: SemanticTokenType::Variable,
                                modifiers,
                                span: name.span,
                            },
                        );
                        if is_declaration {
                            global_symbols.push(name.name.clone());
                        }
                    }
                    self.collect_expr_tokens(rhs, &mut ctx);
                }
                StmtKind::If { .. } | StmtKind::Error(_) => {}
                StmtKind::TypeDefinition {
                    name,
                    type_annotation,
                    definition,
                    ..
                } => {
                    // 形参从注解的 Type::Fn 链拍平（6.5.2：不再有并行形参表）
                    let signature = type_annotation
                        .as_ref()
                        .map(crate::ast::Type::fn_params_flat)
                        .unwrap_or_default();
                    // 扫描面 = 整棵声明注解（形参标注 ∪ 返回位）：语义高亮的
                    // Generic 修饰符与 IR 的 generic_params 必须同一判据面。
                    let type_positions: Vec<&crate::ast::Type> = type_annotation.iter().collect();
                    let generic_params = crate::ast::extract_generic_param_names(
                        &signature,
                        &type_positions,
                        &crate::frontend::core::sema::SemanticProbe,
                    );
                    // 类型定义 → Type (定义)
                    let mut modifiers = vec![SemanticTokenModifier::Declaration];
                    if !generic_params.is_empty() {
                        modifiers.push(SemanticTokenModifier::Generic);
                    }
                    self.semantic_db.add_token(
                        &fp,
                        SemanticToken {
                            name: name.clone(),
                            token_type: SemanticTokenType::Type,
                            modifiers,
                            span: stmt.span,
                        },
                    );
                    global_symbols.push(name.clone());

                    // 类型定义体中的类型引用
                    self.collect_type_tokens(&fp, definition);
                }
                StmtKind::Return(expr_opt) => {
                    if let Some(expr) = expr_opt {
                        self.collect_expr_tokens(expr, &mut ctx);
                    }
                }
            }
        }
    }

    /// 收集语句中的语义 tokens（递归）
    fn collect_stmt_tokens(
        &mut self,
        stmt: &crate::ast::Stmt,
        ctx: &mut TokenCollectCtx<'_>,
    ) {
        use crate::ast::StmtKind;
        use semantic_db::SemanticTokenModifier;

        match &stmt.kind {
            StmtKind::Assign {
                target,
                type_annotation,
                value,
                ..
            } => {
                let name = match target.as_ref() {
                    Expr::Var(n, _) => n.clone(),
                    _ => return,
                };
                let name_span = match target.as_ref() {
                    Expr::Var(_, s) => *s,
                    _ => stmt.span,
                };
                // 非 Lambda value → 变量
                let is_lambda = value
                    .as_ref()
                    .is_some_and(|v| matches!(v.as_ref(), Expr::Lambda { .. } | Expr::Block(..)));
                if !is_lambda {
                    let is_declaration = ctx
                        .declared
                        .entry(ctx.scope_idx)
                        .or_default()
                        .insert(name.clone());
                    let modifiers = if is_declaration {
                        vec![SemanticTokenModifier::Declaration]
                    } else {
                        vec![SemanticTokenModifier::Mutable]
                    };
                    self.semantic_db.add_token(
                        ctx.file_path,
                        semantic_db::SemanticToken {
                            name: name.clone(),
                            token_type: semantic_db::SemanticTokenType::LocalVariable,
                            modifiers,
                            span: name_span,
                        },
                    );
                    if let Some(ty) = type_annotation {
                        self.collect_type_tokens(ctx.file_path, ty);
                    }
                    if let Some(init) = value {
                        self.collect_expr_tokens(init, ctx);
                    }
                    return;
                }
                // Lambda/Block value → 嵌套函数
                let (params, body_stmts) = if let Some(v) = value {
                    if let Expr::Lambda { params, body, .. } = v.as_ref() {
                        (params.clone(), body.stmts.clone())
                    } else if let Expr::Block(block) = v.as_ref() {
                        (Vec::new(), block.stmts.clone())
                    } else {
                        (Vec::new(), Vec::new())
                    }
                } else {
                    (Vec::new(), Vec::new())
                };
                self.semantic_db.add_token(
                    ctx.file_path,
                    semantic_db::SemanticToken {
                        name: name.clone(),
                        token_type: semantic_db::SemanticTokenType::Function,
                        modifiers: vec![semantic_db::SemanticTokenModifier::Declaration],
                        span: stmt.span,
                    },
                );
                for param in &params {
                    self.semantic_db.add_token(
                        ctx.file_path,
                        semantic_db::SemanticToken {
                            name: param.name.clone(),
                            token_type: semantic_db::SemanticTokenType::Parameter,
                            modifiers: vec![semantic_db::SemanticTokenModifier::Declaration],
                            span: param.span,
                        },
                    );
                }
                if let Some(ty) = type_annotation {
                    self.collect_type_tokens(ctx.file_path, ty);
                }
                let mut fn_ctx = ctx.branch(ctx.scope_idx);
                for body_stmt in &body_stmts {
                    self.collect_stmt_tokens(body_stmt, &mut fn_ctx);
                }
            }
            StmtKind::Expr(expr) => {
                self.collect_expr_tokens(expr, ctx);
            }
            StmtKind::Use {
                path,
                path_parts,
                items,
                alias,
                ..
            } => {
                self.collect_use_stmt_tokens(ctx.file_path, path, path_parts, items, alias);
                self.add_use_module_root(&mut ctx.imported_module_roots, path, items, alias);
            }
            StmtKind::For {
                var,
                var_span,
                iterable,
                body,
                ..
            } => {
                ctx.declared
                    .entry(ctx.scope_idx)
                    .or_default()
                    .insert(var.clone());
                self.semantic_db.add_token(
                    ctx.file_path,
                    semantic_db::SemanticToken {
                        name: var.clone(),
                        token_type: semantic_db::SemanticTokenType::Variable,
                        modifiers: vec![semantic_db::SemanticTokenModifier::Declaration],
                        span: *var_span,
                    },
                );
                self.collect_expr_tokens(iterable, ctx);
                for body_stmt in &body.stmts {
                    self.collect_stmt_tokens(body_stmt, ctx);
                }
            }
            StmtKind::If {
                condition,
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => {
                self.collect_expr_tokens(condition, ctx);

                let mut then_ctx = ctx.branch(ctx.scope_idx);
                for s in &then_branch.stmts {
                    self.collect_stmt_tokens(s, &mut then_ctx);
                }

                for (else_if_cond, else_if_block) in else_if_branches {
                    self.collect_expr_tokens(else_if_cond, ctx);

                    let mut else_if_ctx = ctx.branch(ctx.scope_idx);
                    for s in &else_if_block.stmts {
                        self.collect_stmt_tokens(s, &mut else_if_ctx);
                    }
                }

                if let Some(else_block) = else_branch {
                    let mut else_ctx = ctx.branch(ctx.scope_idx);
                    for s in &else_block.stmts {
                        self.collect_stmt_tokens(s, &mut else_ctx);
                    }
                }
            }
            StmtKind::DestructureAssign { names, rhs, .. } => {
                for name in names {
                    let is_declaration = ctx
                        .declared
                        .entry(ctx.scope_idx)
                        .or_default()
                        .insert(name.name.clone());
                    let modifiers = if is_declaration {
                        vec![SemanticTokenModifier::Declaration]
                    } else {
                        vec![SemanticTokenModifier::Mutable]
                    };
                    self.semantic_db.add_token(
                        ctx.file_path,
                        semantic_db::SemanticToken {
                            name: name.name.clone(),
                            token_type: semantic_db::SemanticTokenType::LocalVariable,
                            modifiers,
                            span: name.span,
                        },
                    );
                }
                self.collect_expr_tokens(rhs, ctx);
            }
            _ => {}
        }
    }

    /// 收集表达式中的语义 tokens（递归）
    fn collect_expr_tokens(
        &mut self,
        expr: &Expr,
        ctx: &mut TokenCollectCtx<'_>,
    ) {
        match expr {
            Expr::Var(name, span) => {
                // 判断是函数引用还是变量引用
                let token_type = if ctx.imported_module_roots.contains(name) {
                    semantic_db::SemanticTokenType::Namespace
                } else if ctx.constructor_names.contains(name) {
                    semantic_db::SemanticTokenType::EnumMember
                } else if let Some(poly) = self.env.get_var(name) {
                    if matches!(poly.body, MonoType::Fn { .. }) {
                        semantic_db::SemanticTokenType::Function
                    } else {
                        semantic_db::SemanticTokenType::Variable
                    }
                } else {
                    semantic_db::SemanticTokenType::Variable
                };
                self.semantic_db.add_token(
                    ctx.file_path,
                    semantic_db::SemanticToken {
                        name: name.clone(),
                        token_type,
                        modifiers: vec![],
                        span: *span,
                    },
                );
            }
            Expr::Call { func, args, .. } => {
                self.collect_call_target_tokens(func, ctx, true);
                for arg in args {
                    self.collect_expr_tokens(arg, ctx);
                }
            }
            Expr::FieldAccess {
                expr: inner,
                field,
                span,
            } => {
                let is_module_path = Self::is_module_path_expr(inner, &ctx.imported_module_roots);
                self.collect_expr_tokens(inner, ctx);
                self.semantic_db.add_token(
                    ctx.file_path,
                    semantic_db::SemanticToken {
                        name: field.clone(),
                        token_type: if is_module_path {
                            semantic_db::SemanticTokenType::Namespace
                        } else {
                            semantic_db::SemanticTokenType::Property
                        },
                        modifiers: vec![],
                        span: *span,
                    },
                );
            }
            Expr::Cast {
                expr: inner,
                target_type,
                span: _,
            } => {
                self.collect_expr_tokens(inner, ctx);
                // Cast 目标类型 → Type (引用)
                self.collect_type_tokens(ctx.file_path, target_type);
            }
            Expr::BinOp { left, right, .. } => {
                self.collect_expr_tokens(left, ctx);
                self.collect_expr_tokens(right, ctx);
            }
            Expr::UnOp { expr: inner, .. } => {
                self.collect_expr_tokens(inner, ctx);
            }
            Expr::If {
                condition,
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => {
                self.collect_expr_tokens(condition, ctx);
                let mut then_ctx = ctx.branch(ctx.scope_idx);
                for s in &then_branch.stmts {
                    self.collect_stmt_tokens(s, &mut then_ctx);
                }
                for (cond, block) in else_if_branches {
                    self.collect_expr_tokens(cond, ctx);
                    let mut else_if_ctx = ctx.branch(ctx.scope_idx);
                    for s in &block.stmts {
                        self.collect_stmt_tokens(s, &mut else_if_ctx);
                    }
                }
                if let Some(block) = else_branch {
                    let mut else_ctx = ctx.branch(ctx.scope_idx);
                    for s in &block.stmts {
                        self.collect_stmt_tokens(s, &mut else_ctx);
                    }
                }
                // 后续还有其他类似的块...
            }
            Expr::While {
                condition, body, ..
            } => {
                self.collect_expr_tokens(condition, ctx);
                let mut while_ctx = ctx.branch(ctx.scope_idx);
                for s in &body.stmts {
                    self.collect_stmt_tokens(s, &mut while_ctx);
                }
            }
            Expr::For {
                iterable,
                body,
                var,
                span,
                ..
            } => {
                ctx.declared
                    .entry(ctx.scope_idx)
                    .or_default()
                    .insert(var.clone());
                self.semantic_db.add_token(
                    ctx.file_path,
                    semantic_db::SemanticToken {
                        name: var.clone(),
                        token_type: semantic_db::SemanticTokenType::Variable,
                        modifiers: vec![semantic_db::SemanticTokenModifier::Declaration],
                        span: *span,
                    },
                );
                self.collect_expr_tokens(iterable, ctx);
                let mut for_ctx = ctx.branch(ctx.scope_idx);
                for s in &body.stmts {
                    self.collect_stmt_tokens(s, &mut for_ctx);
                }
            }
            Expr::Lambda {
                params, body, span, ..
            } => {
                // Lambda 参数
                for param in params {
                    self.semantic_db.add_token(
                        ctx.file_path,
                        semantic_db::SemanticToken {
                            name: param.name.clone(),
                            token_type: semantic_db::SemanticTokenType::Parameter,
                            modifiers: vec![semantic_db::SemanticTokenModifier::Declaration],
                            span: param.span,
                        },
                    );
                }
                // Lambda 作用域
                let lambda_scope_idx = self
                    .semantic_db
                    .get_scopes(ctx.file_path)
                    .map(|s| s.len())
                    .unwrap_or(0);
                ctx.declared.insert(
                    lambda_scope_idx,
                    params.iter().map(|p| p.name.clone()).collect(),
                );
                self.semantic_db.add_scope(
                    ctx.file_path,
                    semantic_db::ScopeInfo {
                        span: *span,
                        parent: None, // 简化：不追踪精确父级
                        symbols: params.iter().map(|p| p.name.clone()).collect(),
                        kind: semantic_db::ScopeKind::Lambda,
                    },
                );
                let mut lambda_ctx = ctx.branch(lambda_scope_idx);
                for s in &body.stmts {
                    self.collect_stmt_tokens(s, &mut lambda_ctx);
                }
            }
            Expr::Block(block) => {
                let mut block_ctx = ctx.branch(ctx.scope_idx);
                for s in &block.stmts {
                    self.collect_stmt_tokens(s, &mut block_ctx);
                }
            }
            Expr::Return(Some(inner), _) => {
                self.collect_expr_tokens(inner, ctx);
            }
            Expr::Match {
                expr: inner, arms, ..
            } => {
                self.collect_expr_tokens(inner, ctx);
                for arm in arms {
                    let mut arm_ctx = ctx.branch(ctx.scope_idx);
                    for s in &arm.body.stmts {
                        self.collect_stmt_tokens(s, &mut arm_ctx);
                    }
                }
            }
            Expr::Tuple(elements, _) | Expr::List(elements, _) => {
                for elem in elements {
                    self.collect_expr_tokens(elem, ctx);
                }
            }
            Expr::Dict(pairs, _) => {
                for (k, v) in pairs {
                    self.collect_expr_tokens(k, ctx);
                    self.collect_expr_tokens(v, ctx);
                }
            }
            Expr::Index {
                expr: inner, index, ..
            } => {
                self.collect_expr_tokens(inner, ctx);
                self.collect_expr_tokens(index, ctx);
            }
            Expr::Try { expr: inner, .. } | Expr::Ref { expr: inner, .. } => {
                self.collect_expr_tokens(inner, ctx);
            }
            Expr::ListComp {
                element,
                generators,
                ..
            } => {
                for gen in generators {
                    ctx.declared
                        .entry(ctx.scope_idx)
                        .or_default()
                        .insert(gen.var.clone());
                    self.semantic_db.add_token(
                        ctx.file_path,
                        semantic_db::SemanticToken {
                            name: gen.var.clone(),
                            token_type: semantic_db::SemanticTokenType::Variable,
                            modifiers: vec![semantic_db::SemanticTokenModifier::Declaration],
                            span: gen.span,
                        },
                    );
                    self.collect_expr_tokens(&gen.iterable, ctx);
                    if let Some(cond) = &gen.condition {
                        self.collect_expr_tokens(cond, ctx);
                    }
                }
                self.collect_expr_tokens(element, ctx);
            }
            Expr::FString { segments, .. } => {
                for seg in segments {
                    if let crate::ast::FStringSegment::Interpolation { expr, .. } = seg {
                        self.collect_expr_tokens(expr, ctx);
                    }
                }
            }
            Expr::Unsafe { body, .. } => {
                for s in &body.stmts {
                    self.collect_stmt_tokens(s, ctx);
                }
            }
            Expr::Spawn { body, .. } => {
                for s in &body.stmts {
                    self.collect_stmt_tokens(s, ctx);
                }
            }
            // 字面量、Error、Break、Continue 等不需要收集
            _ => {}
        }
    }
}

impl TypeChecker {
    // ============ 语义信息收集 ============

    /// 构造器名集合的占位实现。
    ///
    /// Variant 语法已废弃（RFC-010，issue #203）：类型定义的构造器识别由下游类型
    /// 系统统一处理，本函数恒返回空集合，只为保持 semantic_tokens 的 EnumMember
    /// 识别链路有一个稳定入口。
    fn constructor_names_from_module(_module: &Module) -> HashSet<String> {
        // Variant 语法已废弃（RFC-010，issue #203）。
        // 类型定义的构造器识别由下游类型系统统一处理，此处保留空集合作占位，
        // 避免破坏 semantic_tokens 中 EnumMember 识别链路。
        HashSet::new()
    }
}
