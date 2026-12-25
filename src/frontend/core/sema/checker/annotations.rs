use super::*;

use crate::frontend::core::sema::task_safe::{
    check_task_safe_with_context, is_task_safe_bound, LexicalTypeParam, TaskSafeVerdict,
};

/// 注解递归下钻时继承的类型名与 TaskSafe 词法泛型声明。
#[derive(Default)]
struct AnnotationInherited {
    names: Vec<String>,
    task_safe_scope: Vec<LexicalTypeParam>,
}

impl TypeChecker {
    /// 名是否是「返回 `Type` 的函数」（精化谓词 / 证明函数）或是内置谓词 `Terminates`。
    ///
    /// 这类名字在类型位置合法：`val: IsPositive(5)`、`acc: Terminates(n)`——
    /// 其实参是**值表达式/度量**，不是类型引用（RFC-028 §6.9、RFC-027a）。
    /// 判定与 `body_checker` 的 `proof_fn_bases` 同源（`Fn` 且返回 `MetaType`）。
    fn is_type_returning_fn(
        &self,
        name: &str,
    ) -> bool {
        if crate::frontend::core::sema::is_builtin_predicate_name(name) {
            return true;
        }
        self.env.vars.get(name).is_some_and(|poly| {
            matches!(
                &poly.body,
                MonoType::Fn { return_type, .. }
                    if matches!(return_type.as_ref(), MonoType::MetaType { .. })
            )
        })
    }

    /// 从一条语句里抽出所有类型注解并校验（#371/#372）。
    ///
    /// 覆盖位置：绑定/函数的类型注解（含返回位）、各层形参、类型定义体。
    /// 泛型参数名（`(A: Type)` 形态）先剔出来置顶跳过。
    pub(super) fn check_annotation_type_names(
        &mut self,
        stmt: &crate::ast::Stmt,
    ) {
        self.check_annotation_type_names_with(stmt, &AnnotationInherited::default());
    }

    /// `check_annotation_type_names` 的带继承参数版（B6）。
    ///
    /// `inherited`：外层作用域已声明的类型参数名（如外层函数的 `T`/`N`）。
    /// 函数体内的绑定/lambda 形参注解可以引用它们，不能当未知名报错。
    fn check_annotation_type_names_with(
        &mut self,
        stmt: &crate::ast::Stmt,
        inherited: &AnnotationInherited,
    ) {
        use crate::ast::{StmtKind, Type as T};

        // 形参从声明注解的 `Type::Fn` 链拍平（6.5.2：不再有并行形参表）。
        // `definition` 只对类型定义存在；其签名不做“顶层注解扫描”（保持 6.5.2
        // 之前的诊断面：类型定义只扫定义体）。
        let (annotation_for_params, definition) = match &stmt.kind {
            StmtKind::Assign {
                type_annotation, ..
            } => (type_annotation.as_ref(), None),
            StmtKind::TypeDefinition {
                type_annotation,
                definition,
                ..
            } => (type_annotation.as_ref(), Some(definition)),
            _ => return,
        };
        let params = annotation_for_params
            .map(crate::ast::Type::fn_params_flat)
            .unwrap_or_default();

        // B.3 §五注解面：谓词应用实参里的证据字段路径一律拒绝（V1 不支持把证据项当实参）。
        // 谓词声明的**体**不在本走查面（由声明面 validate_predicate_witness_paths 判定）。
        if let Some(ann) = annotation_for_params {
            self.reject_witness_path_args(ann);
        }
        for param in &params {
            if let Some(ty) = &param.ty {
                self.reject_witness_path_args(ty);
            }
        }
        let type_annotation: Option<&T> = match &stmt.kind {
            StmtKind::Assign {
                type_annotation, ..
            } => type_annotation.as_ref(),
            _ => None,
        };

        // 签名参数名：**类型参数**（`A: Type`）与**编译期值参数**（`N: Int`，靠
        // `(n: N)` 这种「形参被当类型用」的形态识别）都是声明处绑定的局部名字，
        // 在类型位置出现时不算未知名，先行剔除。
        //
        // ⚠ 不能只看「有注解」：那会把普通值形参（`x: Int` 的 `x`）也算作类型名，
        // 于是 `f: (bogus: Int) -> bogus = ...` 的返回位 `bogus` 被当合法类型
        // 放行，该函数的返回类型检查形同虚设（B5）。
        let generic_names: Vec<String> = {
            // 扫描面走 `const_param::used_as_const_in_annotation`（全仓唯一入口）——
            // 本站点回答的是「哪些形参名是声明处绑定的类型名」（E1003 的合法名集合），
            // 与 const 用途精筛是同一次「名字是否出现在类型位置」的判定，不许第二份遍历。
            //
            // 两个注入问答在此都注入「否」，与 6.4 之前**同判定**：
            // - `is_type_name`：本站点不查类型命名空间——解析到已声明类型的名字
            //   本来就不会被 `check_type_names_in` 报未知名，无需在此剔除；
            // - `is_predicate`：不做谓词短路——谓词应用的实参位由本文件的
            //   `is_predicate_head` 在别处单独排除，此处改动会改诊断发射面。
            let no = &|_: &str| false;
            let candidates: HashSet<String> = params
                .iter()
                .filter(|p| !matches!(p.ty, Some(T::MetaType { .. })))
                .map(|p| p.name.clone())
                .collect();
            // 「名字出现在**类型位置**」的唯一实现是 `ast::name_used_as_type`
            // （本文件避免第二份遍历）：三个扫描根逐名问，答案并入同一集合。
            let mut referenced: HashSet<String> = HashSet::new();
            let mut scan = |root: &T| {
                for name in &candidates {
                    if crate::ast::name_used_as_type(name, root, no) {
                        referenced.insert(name.clone());
                    }
                }
            };
            for p in &params {
                if let Some(ty) = p.ty.as_ref() {
                    scan(ty);
                }
            }
            if let Some(t) = type_annotation {
                scan(t);
            }
            if let Some(t) = definition {
                scan(t);
            }
            // 类型参数（`A: Type` 形态）直接计入；值参数则看其名是否在**签名注解或
            // 类型定义体的类型位**被引用（`(N: Int) -> (n: N) -> Int` 的内层 `N`；
            // `SafeArray: (T: Type, N: Int) -> Type = { data: Array(T, N) }` 的 `N`）。
            let mut names: Vec<String> = inherited.names.clone();
            for p in &params {
                let Some(ty) = p.ty.as_ref() else { continue };
                if matches!(ty, T::MetaType { .. }) || referenced.contains(&p.name) {
                    names.push(p.name.clone());
                }
            }
            names
        };

        // 当前签名的词法类型参数（含无约束形参）：范围只用于类型位约束判定，
        // 让裸 `TypeRef(T)` 在查环境全局同名类型之前先命中当前形参声明。
        let mut task_safe_scope = inherited.task_safe_scope.clone();
        let generic_params = crate::ast::classify_generic_params(
            &params,
            &|name| {
                crate::frontend::core::sema::is_trait_bound_name(name, |candidate| {
                    self.env.has_trait(candidate)
                })
            },
            &crate::frontend::core::sema::probe::SemanticProbe,
        );
        for generic_param in generic_params {
            if !matches!(generic_param.kind, crate::ast::GenericParamKind::Type) {
                continue;
            }
            let bounds = generic_param
                .constraints
                .iter()
                .map(|constraint| self.mono_from_annotation(constraint))
                .collect();
            task_safe_scope.push(LexicalTypeParam {
                name: generic_param.name,
                bounds,
                type_var: None,
            });
        }

        // 各层形参注解（`A: Type` 形态的类型参数位自身不引用类型，跳过）
        for p in &params {
            if let Some(ty) = p.ty.as_ref() {
                if !matches!(ty, T::MetaType { .. }) {
                    self.check_type_names_in(ty, &generic_names);
                    self.check_type_bounds_in(ty, &task_safe_scope);
                }
            }
        }
        // 顶层注解（含函数返回位）。函数形参已在上面逐项校验；这里只走返回位，
        // 否则同一形参注解会经 Type::Fn 遍历再发射一次相同诊断。
        if let Some(ty) = type_annotation {
            match ty {
                T::Fn { return_type, .. } => {
                    self.check_type_names_in(return_type, &generic_names);
                }
                other => self.check_type_names_in(other, &generic_names),
            }
            self.check_type_bounds_in(ty, &task_safe_scope);
        }
        // 类型定义体（字段类型就是 #372 的另一半）。
        //
        // 体内声明的**成员名**（RFC-011 §3.1 关联类型，如 `IteratorType: Iterator(Item)`）
        // 在本体内是合法的类型名：`iter: (Self) -> IteratorType` 要能引用它。
        // 这是体级作用域——不得溢出到其他类型体或形参（见 `collect_body_member_names`）。
        if let Some(def) = definition {
            let mut in_body = generic_names.clone();
            Self::collect_member_names(def, &mut in_body);
            self.check_type_names_in(def, &in_body);
        }

        // B6：体递归——本条语句的函数体/块/分支/循环里的绑定与 lambda
        // 形参注解同样受校验，且可引用外层已声明的类型参数（`inherited` +
        // 本条签名自身的 generic_names 向下传递）。
        //
        // 此前只扫 module.items，函数体内的错拼完全逃逸
        // （`main = { g: (a: BogusType) -> Int = ... }` 编译通过）。
        let mut nested_inherited = AnnotationInherited {
            names: inherited.names.clone(),
            task_safe_scope,
        };
        nested_inherited.names.extend(generic_names.iter().cloned());
        self.check_nested_annotations(stmt, &nested_inherited);
    }

    /// 下钻语句的嵌套作用域校验注解（B6）。只下钻承载函数体/块的位置。
    fn check_nested_annotations(
        &mut self,
        stmt: &crate::ast::Stmt,
        inherited: &AnnotationInherited,
    ) {
        use crate::ast::StmtKind;
        match &stmt.kind {
            StmtKind::Assign { value, .. } => {
                if let Some(e) = value.as_deref() {
                    self.check_nested_annotations_in_expr(e, inherited);
                }
            }
            StmtKind::Expr(e) => self.check_nested_annotations_in_expr(e, inherited),
            StmtKind::Return(Some(e)) => self.check_nested_annotations_in_expr(e, inherited),
            StmtKind::If {
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => {
                for s in &then_branch.stmts {
                    self.check_annotation_type_names_with(s, inherited);
                }
                for (_, body) in else_if_branches {
                    for s in &body.stmts {
                        self.check_annotation_type_names_with(s, inherited);
                    }
                }
                if let Some(b) = else_branch {
                    for s in &b.stmts {
                        self.check_annotation_type_names_with(s, inherited);
                    }
                }
            }
            _ => {}
        }
    }

    /// 表达式内的嵌套作用域下钻（块 / lambda / 循环 / 分支）。
    fn check_nested_annotations_in_expr(
        &mut self,
        expr: &crate::ast::Expr,
        inherited: &AnnotationInherited,
    ) {
        use crate::ast::Expr;
        match expr {
            Expr::Block(b) => {
                for s in &b.stmts {
                    self.check_annotation_type_names_with(s, inherited);
                }
            }
            Expr::While {
                condition, body, ..
            } => {
                self.check_nested_annotations_in_expr(condition, inherited);
                for s in &body.stmts {
                    self.check_annotation_type_names_with(s, inherited);
                }
            }
            Expr::For { iterable, body, .. } => {
                self.check_nested_annotations_in_expr(iterable, inherited);
                for s in &body.stmts {
                    self.check_annotation_type_names_with(s, inherited);
                }
            }
            Expr::If {
                condition,
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => {
                self.check_nested_annotations_in_expr(condition, inherited);
                for s in &then_branch.stmts {
                    self.check_annotation_type_names_with(s, inherited);
                }
                for (c, body) in else_if_branches {
                    self.check_nested_annotations_in_expr(c, inherited);
                    for s in &body.stmts {
                        self.check_annotation_type_names_with(s, inherited);
                    }
                }
                if let Some(b) = else_branch {
                    for s in &b.stmts {
                        self.check_annotation_type_names_with(s, inherited);
                    }
                }
            }
            Expr::Lambda { params, body, .. } => {
                for param in params {
                    if let Some(param_ty) = param.ty.as_ref() {
                        self.check_type_bounds_in(param_ty, &inherited.task_safe_scope);
                    }
                }
                for s in &body.stmts {
                    self.check_annotation_type_names_with(s, inherited);
                }
            }
            _ => {}
        }
    }

    /// 收集类型体内声明的成员名（RFC-011 §3.1 关联类型）。
    ///
    /// 背景：类型体里的 `Name: Type` 在 AST 里**只有一种形态**
    /// （`TypeBodyItem::Field`），关联类型成员与运行时数据字段**同形**，无从区分。
    /// 因此这里把全部字段名都当作潜在的体内类型名——这是 AST 表达力所限，
    /// 不是偷懒（见下方「残留宽松」）。
    ///
    /// **作用域**：仅用于定义体自身的校验。调用方只把结果传给
    /// `check_type_names_in(def, ..)`，不会写入 `env`，所以不会溢出到
    /// 别的类型体、形参或返回值。
    ///
    /// 残留宽松：`S: Type = { a: Int, b: a }` 里的 `a` 会被当作合法类型名。
    /// 这拦不了——`a` 确实被引用，而「引用」正是 RFC-011 判定成员的依据；
    /// 要根治需给关联类型一个**区别于数据字段的语法形态**（如 `type Name: T`），
    /// 属语言设计变更，不在本修复范围。
    fn collect_member_names(
        ty: &crate::ast::Type,
        out: &mut Vec<String>,
    ) {
        use crate::ast::{Type as T, TypeBodyItem};
        match ty {
            T::Struct { body } => {
                for item in body {
                    if let TypeBodyItem::Field(f) = item {
                        out.push(f.name.clone());
                    }
                }
            }
            T::NamedStruct { fields, .. } => {
                for f in fields {
                    out.push(f.name.clone());
                }
            }
            _ => {}
        }
    }

    /// 若表达式是索引形态（`Name[...]`），返回被索引的名字与源码位置（#371）。
    ///
    /// 用于把 `List[Int]` 这类**错写法**变成一条指向注解本身的诊断：
    /// 它在类型位置无合法解释（编译期值参数不用下标），而默认路径会把它
    /// 静默变成一个名叫 `<const-expr>` 的占位类型，直到使用处才报出
    /// 完全无关的错误。
    fn index_expr_head(expr: &crate::ast::Expr) -> Option<(String, crate::util::span::Span)> {
        use crate::ast::Expr as E;
        match expr {
            E::Index { expr, .. } => match expr.as_ref() {
                E::Var(name, span) => Some((name.clone(), *span)),
                // 链式索引 `A[0][1]`：递归到最内层
                other => Self::index_expr_head(other),
            },
            _ => None,
        }
    }

    /// 点式限定路径调用（`a.b.C(x)`）的完整被调写名、类型实参列表与调用位置。
    /// 命名参数不是类型实参形态，不在此列。
    fn qualified_call(
        expr: &crate::ast::Expr
    ) -> Option<(String, &[crate::ast::Expr], crate::util::span::Span)> {
        use crate::ast::Expr as E;
        let E::Call {
            func,
            args,
            named_args,
            span,
            ..
        } = expr
        else {
            return None;
        };
        if !named_args.is_empty() {
            return None;
        }
        Some((Self::qualified_field_path(func)?.0, args.as_slice(), *span))
    }

    /// 纯字段访问路径 `a.b.c` 的完整写名与根名字源位置；调用/运算/索引不属于此形。
    fn qualified_field_path(expr: &crate::ast::Expr) -> Option<(String, crate::util::span::Span)> {
        use crate::ast::Expr as E;
        match expr {
            E::Var(name, span) => Some((name.clone(), *span)),
            E::FieldAccess { expr, field, .. } => {
                let (mut path, span) = Self::qualified_field_path(expr)?;
                path.push('.');
                path.push_str(field);
                Some((path, span))
            }
            _ => None,
        }
    }

    /// B-01：注解里泛型应用的约束校验（与类型定义面的 finalize 校验同一判据）。
    ///
    /// 只查**写出来的**泛型应用（Pair(NoAdd)），不查推断产物；类型参数（T）
    /// 与未声明类型跳过。类型定义体不在此面（由 finalize 的 MonoType 遍历统一判，
    /// 避免同一违规在声明面与注解面各发一次）。
    fn check_type_bounds_in(
        &mut self,
        ty: &crate::ast::Type,
        task_safe_scope: &[LexicalTypeParam],
    ) {
        use crate::ast::{BindingKind, Type as T, TypeBodyItem};
        match ty {
            T::Generic {
                name,
                name_span,
                args,
            } => {
                let bounds = self
                    .env
                    .generic_def(name)
                    .map(|def| def.type_param_bounds.clone())
                    .unwrap_or_default();
                if bounds.iter().any(|param_bounds| !param_bounds.is_empty()) {
                    for (index, arg) in args.iter().enumerate() {
                        let Some(param_bounds) = bounds.get(index) else {
                            break;
                        };
                        if param_bounds.is_empty() {
                            continue;
                        }
                        let arg_mono = self.mono_from_annotation(arg);
                        for bound in param_bounds {
                            let status =
                                self.type_param_bound_status(&arg_mono, bound, task_safe_scope);
                            let task_safe_bound = is_task_safe_bound(bound);
                            if status == Some(true) || (status.is_none() && !task_safe_bound) {
                                continue;
                            }
                            match status {
                                Some(false) => self.add_error(
                                    ErrorCodeDefinition::trait_bound_not_satisfied(
                                        &arg_mono.type_name(),
                                        &bound.type_name(),
                                    )
                                    .at(*name_span)
                                    .build(),
                                ),
                                None => {
                                    let reason = match check_task_safe_with_context(
                                        &arg_mono,
                                        &self.env,
                                        task_safe_scope,
                                    ) {
                                        TaskSafeVerdict::Unproven { reason } => reason,
                                        other => format!("TaskSafe bound is not proven: {other:?}"),
                                    };
                                    self.add_error(
                                        ErrorCodeDefinition::unproven_general(
                                            &format!(
                                                "{}: {}",
                                                arg_mono.type_name(),
                                                bound.type_name()
                                            ),
                                            &reason,
                                        )
                                        .at(*name_span)
                                        .build(),
                                    );
                                }
                                Some(true) => {}
                            }
                        }
                    }
                }
                for arg in args {
                    self.check_type_bounds_in(arg, task_safe_scope);
                }
            }
            T::Fn {
                params,
                return_type,
            } => {
                for param in params {
                    if let Some(param_ty) = param.ty.as_ref() {
                        self.check_type_bounds_in(param_ty, task_safe_scope);
                    }
                }
                self.check_type_bounds_in(return_type, task_safe_scope);
            }
            T::Tuple(items) => {
                for item in items {
                    self.check_type_bounds_in(item, task_safe_scope);
                }
            }
            T::MetaType { args, .. } => {
                for arg in args {
                    self.check_type_bounds_in(arg, task_safe_scope);
                }
            }
            T::Struct { body } => {
                for item in body {
                    match item {
                        TypeBodyItem::Field(field) => {
                            self.check_type_bounds_in(&field.ty, task_safe_scope);
                        }
                        TypeBodyItem::Expr(inner) => {
                            self.check_type_bounds_in(inner, task_safe_scope);
                        }
                        TypeBodyItem::Binding(binding) => {
                            if let BindingKind::Anonymous {
                                params,
                                return_type,
                                ..
                            } = &binding.kind
                            {
                                for param in params {
                                    if let Some(param_ty) = param.ty.as_ref() {
                                        self.check_type_bounds_in(param_ty, task_safe_scope);
                                    }
                                }
                                self.check_type_bounds_in(return_type, task_safe_scope);
                            }
                        }
                        TypeBodyItem::Interface(_) => {}
                    }
                }
            }
            T::NamedStruct { fields, .. } => {
                for field in fields {
                    self.check_type_bounds_in(&field.ty, task_safe_scope);
                }
            }
            T::Ptr(inner) | T::Paren(inner) => self.check_type_bounds_in(inner, task_safe_scope),
            T::NamedParen { inner, .. } => self.check_type_bounds_in(inner, task_safe_scope),
            T::Ref { inner, .. } => self.check_type_bounds_in(inner, task_safe_scope),
            T::Literal { base_type, .. } => self.check_type_bounds_in(base_type, task_safe_scope),
            T::Name { .. } | T::ConstExpr(_) => {}
        }
    }

    /// 校验注解引用的类型名是否都可解析（#371/#372）。
    ///
    /// 为何需要：`MonoType::from(ast::Type)` 对 `Type::Name` 不查表（直接包成
    /// `TypeRef(name)`）。于是形参/字段里错拼的类型名会静默成为一个「合法类型」，
    /// 而 solver 对两个不同的 `TypeRef` 判不等的分支根本走不到——**该参数上的
    /// 类型检查随之全部失效**（任意实参都能传）。
    ///
    /// 必须放在**所有注册完成之后**跑（见调用处）：`use` 导入的类型、接口、
    /// 泛型构造器、std 导出都陆续进 env，提前跑会把它们误判为未知。
    ///
    /// `generic_names` 是本签名的类型参数名（如 `(A: Type)` 里的 `A`）——
    /// 它们是声明处绑定的局部名字，不是可解析类型。
    fn check_type_names_in(
        &mut self,
        ty: &crate::ast::Type,
        generic_names: &[String],
    ) {
        let mut unknown: Vec<(String, crate::util::span::Span, bool)> = Vec::new();
        let mut arity_errors: Vec<(String, crate::util::span::Span, usize, usize)> = Vec::new();
        Self::collect_unknown_type_names(
            ty,
            generic_names,
            &self.env,
            &mut unknown,
            &mut arity_errors,
        );
        for (_name, span, expected, found) in arity_errors {
            self.add_error(
                ErrorCodeDefinition::type_argument_count_mismatch(expected, found)
                    .at(span)
                    .build(),
            );
        }
        for (name, span, was_bracket) in unknown {
            // 值空间兼容（合法形态三类）：
            //
            // 1. **编译期值函数**：`Array(Int, factorial(5))` 的 `factorial`。
            // 2. **精化谓词 / 证明函数**：`IsPositive(5)`、`Terminates(n)`——
            //    其类型位写的是「返回 Type 的函数名（类型宇宙）或内置谓词」，
            //    实参是值表达式或度量。 RFC-027 §6.9 / RFC-027a。
            // 3. **顶层值绑定**：pass2 只进 `early_value_bindings`（pass3 才入 env），
            //    模块级依赖精化 `mut s: SumUpTo(n, 6)` 的 `n` 由此容错（#379）。
            //
            // ⚠ 不放行「任何已声明值」（`env.vars` 通查）：那会让
            // `f: (x: println) -> Int` 通过（`println` 是值位置的函数名），
            // 该形参的类型检查形同虚设（B5）。#379 需要的是**用户顶层绑定**，
            // 由 `early_value_bindings` 精确覆盖，无需放宽到全量值的并集。
            if self.env.is_const_function(&name)
                || self.is_type_returning_fn(&name)
                || self.early_value_bindings.contains_key(&name)
            {
                continue;
            }
            // 方括号写法（`List[Int]`）→ 专用码，直接给出 `List(...)` 的写法；
            // 其余未知名 → E1003。两者都不再让错误拖到使用处（#371）。
            let code = if was_bracket {
                ErrorCodeDefinition::bracket_in_type_position(&name)
            } else {
                ErrorCodeDefinition::unknown_type(&name)
            };
            self.add_error(code.at(span).build());
        }
    }

    /// 注解面：拒绝类型位谓词应用实参中的证据字段路径（B.3 §五）。
    ///
    /// 只走注解位置（泛型实参/函数形参与返回/元组/括号/指针/引用）；类型体由声明面判。
    fn reject_witness_path_args(
        &mut self,
        ty: &crate::ast::Type,
    ) {
        use crate::ast::{Expr, Type as T};
        match ty {
            T::Generic { name, args, .. } => {
                for arg in args {
                    if let T::ConstExpr(expr) = arg {
                        if matches!(expr.as_ref(), Expr::FieldAccess { .. }) {
                            self.add_error(
                                ErrorCodeDefinition::refined_arg_not_const(name).build(),
                            );
                            continue;
                        }
                    }
                    self.reject_witness_path_args(arg);
                }
            }
            T::Fn {
                params,
                return_type,
            } => {
                for p in params {
                    if let Some(t) = &p.ty {
                        self.reject_witness_path_args(t);
                    }
                }
                self.reject_witness_path_args(return_type);
            }
            T::Tuple(items) => {
                for item in items {
                    self.reject_witness_path_args(item);
                }
            }
            T::Paren(inner) | T::Ptr(inner) => self.reject_witness_path_args(inner),
            T::NamedParen { inner, .. } => self.reject_witness_path_args(inner),
            T::Ref { inner, .. } => self.reject_witness_path_args(inner),
            _ => {}
        }
    }

    /// 递归收集注解中无法解析的类型名（#372）。
    fn collect_unknown_type_names(
        ty: &crate::ast::Type,
        generic_names: &[String],
        env: &crate::frontend::core::sema::environment::TypeEnvironment,
        out: &mut Vec<(String, crate::util::span::Span, bool)>,
        arity_errors: &mut Vec<(String, crate::util::span::Span, usize, usize)>,
    ) {
        use crate::ast::Type as T;
        match ty {
            T::Name { name, span } => {
                Self::collect_type_name_ref(name, *span, generic_names, env, out);
            }
            T::Generic {
                name,
                name_span,
                args,
            } => {
                Self::collect_type_application_head(
                    name,
                    *name_span,
                    args.len(),
                    generic_names,
                    env,
                    out,
                    arity_errors,
                );
                // 精化谓词 / 证明函数的**实参位是值**（`Terminates(n)` 的测度 n、
                // `IsPositive(5)` 的 5），不是类型引用——不下钻，否则测度里的
                // 局部变量名会被误报为未知名类型（RFC-027a）。
                if is_predicate_head(name, env) {
                    return;
                }
                for a in args {
                    Self::collect_unknown_type_names(a, generic_names, env, out, arity_errors);
                }
            }
            T::Fn {
                params,
                return_type,
            } => {
                for p in params {
                    if let Some(ty) = &p.ty {
                        Self::collect_unknown_type_names(ty, generic_names, env, out, arity_errors);
                    }
                }
                Self::collect_unknown_type_names(
                    return_type,
                    generic_names,
                    env,
                    out,
                    arity_errors,
                );
            }
            T::Tuple(items) => {
                for i in items {
                    Self::collect_unknown_type_names(i, generic_names, env, out, arity_errors);
                }
            }
            T::Ptr(inner) => {
                Self::collect_unknown_type_names(inner, generic_names, env, out, arity_errors);
            }
            T::Ref { inner, .. } => {
                Self::collect_unknown_type_names(inner, generic_names, env, out, arity_errors);
            }
            T::MetaType { args, .. } => {
                for a in args {
                    Self::collect_unknown_type_names(a, generic_names, env, out, arity_errors);
                }
            }
            T::Literal { base_type, .. } => {
                Self::collect_unknown_type_names(base_type, generic_names, env, out, arity_errors);
            }
            T::Struct { body } => {
                for item in body {
                    if let crate::ast::TypeBodyItem::Field(f) = item {
                        Self::collect_unknown_type_names(
                            &f.ty,
                            generic_names,
                            env,
                            out,
                            arity_errors,
                        );
                    }
                }
            }
            T::NamedStruct { fields, .. } => {
                for f in fields {
                    Self::collect_unknown_type_names(&f.ty, generic_names, env, out, arity_errors);
                }
            }
            // ConstExpr（RFC-027 编译期值参数）：合法形态是**值表达式**
            // （`Assert(N > 0)`、`Array(Int, factorial(5))`）。
            //
            // 但 `List[Int]` 这类**误解**也会落到这里：类型位置的标识符后跟 `[`
            // 会被当索引表达式，于是注解变成一个「名字叫 `<const-expr>` 的类型」。
            // 那是个凭空造出的占位类型，谁也认不出（#371）。
            //
            // 索引形态的表达式在**类型位置**没有任何合法解释（编译期值参数
            // 不用下标），所以一律报未知名——指向被索引的名字，并给出正确写法。
            T::ConstExpr(expr) => {
                if let Some((name, span)) = Self::index_expr_head(expr) {
                    // 下标形态在**类型位置**无任何合法解释（编译期值参数不用下标），
                    // 一律报专用码，指向注解并给出正确写法。
                    out.push((name, span, true));
                } else if let Some((path, span)) = Self::qualified_field_path(expr) {
                    // 纯限定路径：原生不透明类型漏写实参报 E1060；已声明类型（如
                    // `std.json.Json`）放行；命名空间下既非类型也非值导出的错名
                    // 报 E1003；普通证据字段豁免。
                    Self::collect_type_path(&path, span, env, out, arity_errors);
                } else if let Some((path, args, span)) = Self::qualified_call(expr) {
                    let resolves_type = env.resolves_type_name(&path);
                    let visible_type = env.import_face.is_visible_qualified_type(&path);
                    let mistyped_type = !resolves_type
                        && !visible_type
                        && env.is_known_namespace_path(&path)
                        && !env.is_qualified_value_reference(&path);
                    Self::collect_qualified_call_head(
                        &path,
                        span,
                        args.len(),
                        env,
                        out,
                        arity_errors,
                    );
                    // `Call.args` 是表达式实参：类型实参递归走同一套名字解析/元数
                    // 判定；普通值依赖调用（命名空间值导出或证据字段调用）保持原
                    // ConstExpr 通道，不把值表达式里的名字当类型名。
                    if (resolves_type || visible_type || mistyped_type)
                        && !is_predicate_head(&path, env)
                    {
                        for arg in args {
                            Self::collect_unknown_type_names_in_expr(
                                arg,
                                generic_names,
                                env,
                                out,
                                arity_errors,
                            );
                        }
                    }
                }
            }
            // 括号类型、Range、字面量类型、通配等：不引用具名类型。
            _ => {}
        }
    }

    /// 记录一个裸类型名引用（`Type::Name` / 表达式里的类型名变量）。
    fn collect_type_name_ref(
        name: &str,
        span: crate::util::span::Span,
        generic_names: &[String],
        env: &crate::frontend::core::sema::environment::TypeEnvironment,
        out: &mut Vec<(String, crate::util::span::Span, bool)>,
    ) {
        if generic_names.iter().any(|g| g == name) || env.resolves_type_name(name) {
            return;
        }
        out.push((name.to_string(), span, false));
    }

    /// 记录一个类型构造应用头：未解析报 E1003；已解析的原生类型校验元数。
    fn collect_type_application_head(
        name: &str,
        name_span: crate::util::span::Span,
        arg_count: usize,
        generic_names: &[String],
        env: &crate::frontend::core::sema::environment::TypeEnvironment,
        out: &mut Vec<(String, crate::util::span::Span, bool)>,
        arity_errors: &mut Vec<(String, crate::util::span::Span, usize, usize)>,
    ) {
        if generic_names.iter().any(|g| g == name) {
            return;
        }
        if env.resolves_type_name(name) {
            if let Some(expected) = env.native_type_arity(name) {
                if expected != arg_count {
                    arity_errors.push((name.to_string(), name_span, expected, arg_count));
                }
            }
        } else if !env.import_face.is_visible_qualified_type(name)
            && (!env.is_known_namespace_path(name) || !env.is_qualified_value_reference(name))
        {
            out.push((name.to_string(), name_span, false));
        }
    }

    /// 类型位纯限定路径（无实参）：原生类型缺实参报 E1060；已声明类型放行；
    /// 命名空间下既非类型也非值导出的错名报 E1003；其余普通路径（证据字段）豁免。
    fn collect_type_path(
        path: &str,
        span: crate::util::span::Span,
        env: &crate::frontend::core::sema::environment::TypeEnvironment,
        out: &mut Vec<(String, crate::util::span::Span, bool)>,
        arity_errors: &mut Vec<(String, crate::util::span::Span, usize, usize)>,
    ) {
        if let Some(expected) = env.native_type_arity(path) {
            arity_errors.push((path.to_string(), span, expected, 0));
        } else if !env.resolves_type_name(path)
            && !env.import_face.is_visible_qualified_type(path)
            && env.is_known_namespace_path(path)
            && !env.is_qualified_value_reference(path)
        {
            out.push((path.to_string(), span, false));
        }
    }

    /// 类型位限定调用头（`a.b.C(args)`）：已解析的原生类型校验元数；
    /// 命名空间下既非类型也非值导出的错名报 E1003；其它调用保留值通道。
    fn collect_qualified_call_head(
        path: &str,
        span: crate::util::span::Span,
        arg_count: usize,
        env: &crate::frontend::core::sema::environment::TypeEnvironment,
        out: &mut Vec<(String, crate::util::span::Span, bool)>,
        arity_errors: &mut Vec<(String, crate::util::span::Span, usize, usize)>,
    ) {
        if env.resolves_type_name(path) {
            if let Some(expected) = env.native_type_arity(path) {
                if expected != arg_count {
                    arity_errors.push((path.to_string(), span, expected, arg_count));
                }
            }
        } else if env.import_face.is_visible_qualified_type(path) {
            // 幻名/类型族在已导入命名空间里合法可见，但不获类型身份。
        } else if env.is_known_namespace_path(path) && !env.is_qualified_value_reference(path) {
            // 点式调用的词性是命名空间事实，不按大小写猜测；合法的小写
            // 值依赖调用命中 namespace_values 并保留原 ConstExpr 通道。
            out.push((path.to_string(), span, false));
        }
    }

    /// 类型位实参表达式里的类型名校验：`Call.args` 是 `Expr`，形状分发后
    /// 复用上列同一组名字解析/元数 helper；常量值表达式（字面量、运算）
    /// 不走本函数，保持既有 `Type::ConstExpr` 的校验面。
    fn collect_unknown_type_names_in_expr(
        expr: &crate::ast::Expr,
        generic_names: &[String],
        env: &crate::frontend::core::sema::environment::TypeEnvironment,
        out: &mut Vec<(String, crate::util::span::Span, bool)>,
        arity_errors: &mut Vec<(String, crate::util::span::Span, usize, usize)>,
    ) {
        use crate::ast::Expr as E;
        match expr {
            E::Var(name, span) => {
                Self::collect_type_name_ref(name, *span, generic_names, env, out);
            }
            E::FieldAccess { .. } => {
                if let Some((path, span)) = Self::qualified_field_path(expr) {
                    Self::collect_type_path(&path, span, env, out, arity_errors);
                }
            }
            E::Call {
                func,
                args,
                named_args,
                span,
                ..
            } => {
                if !named_args.is_empty() {
                    return;
                }
                let Some((path, _root_span)) = Self::qualified_field_path(func) else {
                    return;
                };
                let type_like = if path.contains('.') {
                    let resolves_type = env.resolves_type_name(&path);
                    let visible_type = env.import_face.is_visible_qualified_type(&path);
                    let mistyped_type = !resolves_type
                        && !visible_type
                        && env.is_known_namespace_path(&path)
                        && !env.is_qualified_value_reference(&path);
                    Self::collect_qualified_call_head(
                        &path,
                        *span,
                        args.len(),
                        env,
                        out,
                        arity_errors,
                    );
                    resolves_type || visible_type || mistyped_type
                } else {
                    Self::collect_type_application_head(
                        &path,
                        *span,
                        args.len(),
                        generic_names,
                        env,
                        out,
                        arity_errors,
                    );
                    true
                };
                if !type_like || is_predicate_head(&path, env) {
                    return;
                }
                for arg in args {
                    Self::collect_unknown_type_names_in_expr(
                        arg,
                        generic_names,
                        env,
                        out,
                        arity_errors,
                    );
                }
            }
            E::Tuple(items, _) => {
                for item in items {
                    Self::collect_unknown_type_names_in_expr(
                        item,
                        generic_names,
                        env,
                        out,
                        arity_errors,
                    );
                }
            }
            E::Index { .. } => {
                if let Some((name, span)) = Self::index_expr_head(expr) {
                    out.push((name, span, true));
                }
            }
            _ => {}
        }
    }
}

/// 精化谓词 / 证明函数的头名判定：`Terminates` 或「返回 `Type` 的函数」。
///
/// 这类应用（`Terminates(n)`、`IsPositive(5)`）的**实参位是值**，解析器与
/// 谓词解析器都按值处理；注解类型名校验因此不得下钻其实参，否则测度里的
/// 局部变量名会被误报为未知名类型（RFC-027 §6.9 / RFC-027a）。
fn is_predicate_head(
    name: &str,
    env: &crate::frontend::core::sema::environment::TypeEnvironment,
) -> bool {
    if crate::frontend::core::sema::is_builtin_predicate_name(name) {
        return true;
    }
    env.get_var(name).is_some_and(|poly| {
        matches!(
            &poly.body,
            crate::frontend::core::types::MonoType::Fn { return_type, .. }
                if matches!(return_type.as_ref(), crate::frontend::core::types::MonoType::MetaType { .. })
        )
    })
}
