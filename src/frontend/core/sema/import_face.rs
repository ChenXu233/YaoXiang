//! 导入面——本单元可见的**类型名 → 提供模块**（方法面接入 D-5）。
//!
//! 方法身份的解析只需要一个问题：「这个被写出来的类型名，定义在哪个模块？」。
//! 答案的**唯一来源**是本模块：本单元声明（自有）、花括号导入（含内联别名）、
//! 整体导入的命名空间前缀，加上 std 的类型基线。此前这四种来源分散在五处
//! 各自判定（driver 的候选注入、lower 的 `imported_type_owner`、
//! `std_method_binding_qualified_map`、typecheck 的两张改绑表），任一处判错都
//! 表现为**静默错配**——调用名与定义名分属不同单元却同名。
//!
//! 本表按 D-5 只做**一张表**：不做优先级推理、不做相容判断。
//! - `use lib` 整体导入只登记**命名空间前缀**（`lib.Temp` 这种写法要从前缀解析），
//!   裸类型名不入表——`use lib` 后的裸 `Temp` 仍按 E1001 响亮拒绝；
//! - 同一个裸名被多个模块带进作用域 = 源程序名字层已歧义，本表记入
//!   `conflicted` 并**不给来源**（调用点因此不产身份，保持拒绝面不变）。
//!
//! 表在 `TypeChecker::check_module` 入口建一次（`ImportFace::build`），
//! 之后 method key 的构造点只问 `TypeEnvironment::resolve_method_key`。

use std::collections::{HashMap, HashSet};

use crate::ast::{Module, StmtKind};
use crate::frontend::core::sema::passes::dead_code::DeadCodeAnalyzer;
use crate::frontend::core::types::identity::{DefPath, Nominal};
use crate::frontend::core::types::MonoType;
use crate::frontend::module::registry::ModuleRegistry;
use crate::frontend::module::{Export, ExportKind, FunctionBorrowSummary};
use crate::util::span::Span;

/// 一个类型名在导入面上的来源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeOrigin {
    /// 提供模块键（本单元类型 = 本单元键；单文件形态下为空串，见 `build`）
    pub module: String,
    /// 定义侧类型裸名（内联别名时与本地名不同）
    pub target: String,
    /// 该名字是否**经 TypeDefinition 声明**：只有已声明类型构成类型
    /// 身份；幻名（std 的 File / Error 等类型族导出）不是身份，保持平路径。
    pub declared: bool,
}

/// 写出类型名（**域**）：只承载 AST/导入面/构造器**写出来的**名字。
///
/// 身份投影（[`DefPath::project`] 的产物）与「命名空间限定写名」文本同形
/// （`a.T` vs `lib.T`），投影串没有可判来源的上下文——一旦进到写名解析，
/// 按点切分只能猜模块（§2.5 执行口径：身份不得从名字串反解）。本类型
/// 因此**只**在确知是写名的边界构造、不实现 `From<&str>`/`Deref`；
/// debug 构建下构造器只拒绝**投影指纹**——`#N` 消歧后缀与空名；它不做
/// 全字符校验（本域同时承载类型层的平坦名：幻名、内建、合成名，它们不是
/// 标识符但确是写名/合成名）。
#[derive(Clone, Copy, Debug)]
pub struct WrittenTypeName<'a>(&'a str);

impl<'a> WrittenTypeName<'a> {
    /// 从**写名**构造（AST 类型位置 / 导入面表 / 构造器写出名）。
    ///
    /// 调用点审计：全仓调用只允许出现在这三类来源上；不得传
    /// `Nominal::project()`/`DefPath::project()` 的结果。
    pub fn from_ast(written: &'a str) -> Self {
        debug_assert!(
            is_written_type_name(written),
            "写名域拒绝投影指纹（消歧后缀 #N / 空名）：{written}"
        );
        Self(written)
    }

    pub fn as_str(&self) -> &'a str {
        self.0
    }
}

/// 写名形态守卫：只拒绝**投影指纹**——`DefPath::project` 的重载消歧后缀
/// `#N` 与空名。
///
/// 为什么不做全字符校验：本构造器同时服务类型层的平坦名（幻名、内建、合成名
/// 如 `Tuple` / 形参名 / `$Group` 面）——这些不是标识符但确是写名/合成名域，
/// 拒绝它们只会把合法解析打断（实测：加全字符校验后语料在本断言处炸出）。
/// 身份投影的真正闸是构造点审计 + 域类型不提供从投影构造的入口。
fn is_written_type_name(written: &str) -> bool {
    !written.is_empty() && !written.contains('#')
}

/// 导入面：类型名 → 来源，加整体导入的命名空间前缀。
#[derive(Debug, Clone, Default)]
pub struct ImportFace {
    /// 本地名 → 来源
    types: HashMap<String, TypeOrigin>,
    /// 名字层歧义集（同名被多个模块带进作用域）：不给来源，落不进身份
    conflicted: HashSet<String>,
    /// 命名空间前缀 → 模块键（`use lib` / `use lib as l`）
    namespaces: HashMap<String, String>,
    /// 已导入命名空间模块导出的类型名集合（模块键 → `ExportKind::Type` 导出名）。
    /// `type_path("prefix.rest")` 仅在 `rest` 确为该模块的类型导出时返回类型身份，
    /// 防止普通模块函数调用（如 `string.parse_int("42")`）被 D-6 误记为类型身份。
    namespace_types: HashMap<String, HashSet<String>>,
    /// 已导入命名空间模块中**可见但无身份**的类型族/幻名导出名集合
    /// （`ExportKind::Type` 且 `mono_type=None`）。校验可见性用；不参与
    /// `type_identity` / `type_path` 的身份解析。
    namespace_type_families: HashMap<String, HashSet<String>>,
    /// 已导入命名空间模块的普通值导出名（函数/常量）。类型位中带括号的小写
    /// 点式调用若命中这里，仍属于依赖常量表达式，不按错拼类型名处理。
    namespace_values: HashMap<String, HashSet<String>>,
    /// 本单元可调用的借出函数 → 导出/导入面已核验的返回借用摘要。
    /// 键为调用点写名：显式项用本地名（含 `as` 别名），命名空间用
    /// `前缀.导出名`。多个声明争同一写名时降为 Unproven，绝不静默择一。
    borrow_summaries: HashMap<String, FunctionBorrowSummary>,
}

/// 导出声明直接返回 `&T` 但未携带可判定摘要时，仍需登记为借出调用并保守拒绝。
fn export_returns_shared_ref(export: &Export) -> bool {
    matches!(
        export.mono_type.as_ref(),
        Some(MonoType::Fn { return_type, .. })
            if matches!(return_type.as_ref(), MonoType::Ref { .. })
    )
}

fn register_imported_borrow_summary(
    summaries: &mut HashMap<String, FunctionBorrowSummary>,
    written_name: String,
    export: &Export,
) {
    let summary = if let Some(summary) = &export.borrow_summary {
        summary.clone()
    } else if export_returns_shared_ref(export) {
        FunctionBorrowSummary::Unproven {
            reason: format!(
                "imported callee `{written_name}` declares a shared borrow return but exports no return provenance summary"
            ),
            span: export.definition_span.unwrap_or_else(Span::dummy),
        }
    } else {
        return;
    };
    if summaries.contains_key(&written_name) {
        // 同一写名被多个导入声明提供：不猜哪个是目标，连同名异模块候选保守拒绝。
        summaries.insert(
            written_name.clone(),
            FunctionBorrowSummary::Unproven {
                reason: format!(
                    "multiple imported callee declarations bind `{written_name}` ambiguously"
                ),
                span: export.definition_span.unwrap_or_else(Span::dummy),
            },
        );
    } else {
        summaries.insert(written_name, summary);
    }
}

/// 将某已导入模块的方法摘要按定义模块规范身份投影登记。显式导入只消费
/// 该 Type 的方法；命名空间别名导入登记整模块方法。同一规范身份重复可见
/// 幂等；若同键摘要冲突，降为 Unproven，绝不 last-wins。
fn register_module_method_borrow_summaries(
    summaries: &mut HashMap<String, FunctionBorrowSummary>,
    registry: &ModuleRegistry,
    module_path: &str,
    only_owner: Option<&str>,
) {
    let Some(module) = registry.get(module_path) else {
        return;
    };
    for (key, summary) in &module.method_borrow_summaries {
        if only_owner.is_some_and(|owner| key.owner.as_deref() != Some(owner)) {
            continue;
        }
        let projected = key.project();
        match summaries.entry(projected.clone()) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(summary.clone());
            }
            std::collections::hash_map::Entry::Occupied(mut entry) if entry.get() != summary => {
                entry.insert(FunctionBorrowSummary::Unproven {
                    reason: format!(
                        "multiple live method summaries conflict for canonical identity `{projected}`"
                    ),
                    span: Span::dummy(),
                });
            }
            std::collections::hash_map::Entry::Occupied(_) => {}
        }
    }
}

impl ImportFace {
    /// 建表：本单元声明 + 花括号导入 + 命名空间前缀 + std 类型基线。
    ///
    /// `own_module` 是本单元类型的模块键——多文件形态 = 单元键，单文件形态 = 空串
    /// （与 lower 的 `module_key` 开关同源：单文件的 IR 函数名就是扁平名）。
    pub fn build(
        ast: &Module,
        registry: &ModuleRegistry,
        own_module: &str,
    ) -> Self {
        let mut face = Self::default();
        // ① 本单元声明的类型（AST 的 TypeDefinition 是断言的唯一来源）
        for stmt in &ast.items {
            if let StmtKind::TypeDefinition { name, .. } = &stmt.kind {
                face.types.insert(
                    name.clone(),
                    TypeOrigin {
                        module: own_module.to_string(),
                        target: name.clone(),
                        declared: true,
                    },
                );
            }
        }
        // ② 花括号导入项：只收**类型导出**（函数/常量不是类型名空间）
        let names = DeadCodeAnalyzer::collect_module_names(ast);
        for (local, target, use_path) in &names.imported {
            if face.types.contains_key(local) {
                continue; // 自有优先：同名裸名的双导入由 E5006 拒绝
            }
            let Some(exports) = registry.get_exports(use_path) else {
                continue;
            };
            if !exports
                .get(target)
                .is_some_and(|export| export.kind == ExportKind::Type)
            {
                continue;
            }
            let origin = TypeOrigin {
                module: use_path.clone(),
                target: target.clone(),
                // 幻名（类型族导出）没有 `mono_type`——类型身份：从未声明的名字
                // 不构成类型身份（显式导入也不改变这一点）。
                declared: exports
                    .get(target)
                    .and_then(|export| export.mono_type.as_ref())
                    .is_some(),
            };
            let register =
                |name: &str, face: &mut Self, origin: &TypeOrigin| match face.types.get(name) {
                    Some(existing) if existing != origin => {
                        // 同名被两个模块带进作用域：整名歧义（不猜、不 last-wins）
                        face.conflicted.insert(name.to_string());
                        face.types.remove(name);
                    }
                    Some(_) => {}
                    None => {
                        face.types.insert(name.to_string(), origin.clone());
                    }
                };
            register(local, &mut face, &origin);
        }
        // ②b 显式函数导入（含 `as` 别名）：只登记导出方已携带或明确声明
        // 为借用返回的契约，不从调用名或签名形态猜参数来源。
        for (local, target, use_path) in &names.imported {
            if let Some(export) = registry
                .get_exports(use_path)
                .and_then(|items| items.get(target))
            {
                register_imported_borrow_summary(&mut face.borrow_summaries, local.clone(), export);
                if export.kind == ExportKind::Type {
                    register_module_method_borrow_summaries(
                        &mut face.borrow_summaries,
                        registry,
                        use_path,
                        Some(target),
                    );
                }
            }
        }
        // ③ 整体导入：只有命名空间前缀（`lib.Temp` 的 `lib`），同时登记该模块的类型导出名集合
        for (local, module_path) in &names.namespaces {
            face.namespaces.insert(local.clone(), module_path.clone());
            if let Some(exports) = registry.get_exports(module_path) {
                // 只有经 TypeDefinition 声明的 Type（mono_type Some）才构成限定
                // 类型身份；mono_type=None 的幻名/类型族（如 std.result.Error /
                // std.assert.Assert）不借模块前缀获得身份，但作为合法可见类型
                // 登记在独立的可见性集合中供校验接受。
                let mut type_names: HashSet<String> = HashSet::new();
                let mut type_family_names: HashSet<String> = HashSet::new();
                for (name, export) in exports.iter() {
                    if export.kind == ExportKind::Type {
                        if export.mono_type.is_some() {
                            type_names.insert(name.clone());
                        } else {
                            type_family_names.insert(name.clone());
                        }
                    }
                }
                // 原生不透明泛型族的类型头也属于该模块导出的类型面；声明元数
                // 与类型头共同成立，不能仅凭任意 `前缀.任意大写名` 猜测身份。
                if let Some(native_module) = registry.get(module_path) {
                    type_names.extend(native_module.native_type_arities.keys().cloned());
                }
                face.namespace_types.insert(module_path.clone(), type_names);
                face.namespace_type_families
                    .insert(module_path.clone(), type_family_names);
                let value_names: HashSet<String> = exports
                    .iter()
                    .filter(|(name, export)| {
                        !name.contains('.')
                            && matches!(export.kind, ExportKind::Function | ExportKind::Constant)
                    })
                    .map(|(name, _)| name.clone())
                    .collect();
                face.namespace_values
                    .insert(module_path.clone(), value_names);
                // 命名空间别名与模块契约分离：调用写名是 `前缀.导出名`。
                for (name, export) in exports.iter() {
                    register_imported_borrow_summary(
                        &mut face.borrow_summaries,
                        format!("{local}.{name}"),
                        export,
                    );
                }
                register_module_method_borrow_summaries(
                    &mut face.borrow_summaries,
                    registry,
                    module_path,
                    None,
                );
            }
        }
        // ④ std 类型基线：std 的类型名在每个单元都可见（与 `TypeChecker::new`
        //    注入全部 std 方法绑定同源）。排序后再插入 ⇒ 同输入同结果，
        //    且不复活已判歧义的名字。
        for (type_name, module_key) in registry.std_type_origins() {
            if face.types.contains_key(&type_name) || face.conflicted.contains(&type_name) {
                continue;
            }
            face.types.insert(
                type_name.clone(),
                TypeOrigin {
                    module: module_key,
                    target: type_name,
                    declared: true,
                },
            );
        }
        face
    }

    /// 调用点写名 → 该调用可用的返回借用摘要（仅借出函数有条目）。
    pub fn imported_borrow_summary(
        &self,
        written_name: &str,
    ) -> Option<&FunctionBorrowSummary> {
        self.borrow_summaries.get(written_name)
    }

    /// 本地名 → 来源（歧义/未知名 → None）
    pub fn type_origin(
        &self,
        local: &str,
    ) -> Option<&TypeOrigin> {
        self.types.get(local)
    }

    /// 名字是否因**多个模块同名导入**而失去来源
    pub fn is_conflicted(
        &self,
        local: &str,
    ) -> bool {
        self.conflicted.contains(local)
    }

    /// 方法身份的**唯一解析实现**（D-1/D-2/D-5/D-7）：写出形态 → 方法路径。
    ///
    /// 每一档都是单一事实源，不做优先级推理：
    /// 1. 命名空间限定写法（`lib.Temp` / `l.Temp`）：前缀经命名空间表解析为
    ///    模块键（`use lib as l` 的别名在此还原），后一段是类型裸名；
    /// 2. 本表给出的类型（本单元声明 / 花括号导入 / std 基线）：提供模块 + 定义侧裸名；
    /// 3. 其余（内建类型、类型参数、未知名）：无模块归属（D-1 的 `""`，投影即
    ///    `Type.method`，与既有表键逐字相同）；
    /// 4. 名字层歧义（多个模块带进同一裸名）或前缀解析不到：**无身份**——调用点因此
    ///    不产决议，保持今天的行为（D-7 不扩大拒绝面）。
    ///
    /// 全仓只有这一处把「写出来的类型名」变成身份：`TypeEnvironment` 与表达式
    /// 推断器都委托到这里，不存在第二份判定。
    pub fn method_key(
        &self,
        written_type: WrittenTypeName<'_>,
        method: &str,
    ) -> Option<DefPath> {
        let written_type = written_type.as_str();
        if written_type.is_empty() || method.is_empty() {
            return None;
        }
        if let Some((prefix, rest)) = written_type.split_once('.') {
            // 类型名是标识符：限定写法只剩「前缀 + 一段」
            if rest.is_empty() || rest.contains('.') {
                return None;
            }
            let module = self.namespace_module(prefix)?;
            return Self::method_key_at(module, rest, method);
        }
        if let Some(origin) = self.type_origin(written_type) {
            return Self::method_key_at(&origin.module, &origin.target, method);
        }
        if self.is_conflicted(written_type) {
            return None;
        }
        Self::method_key_at("", written_type, method)
    }

    /// 由 (模块键, 定义名) 直取方法路径（L3-1b S1）：身份化后的唯一入口。
    ///
    /// 模块为空（flat/单文件/幻名）时与裸名路径逐字等价，由调用方决定是否回落；
    /// 解析实现复用 `Self::method_key_at`，不另写一套。
    pub fn method_key_for_nominal(
        &self,
        nominal: &Nominal,
        method: &str,
    ) -> Option<DefPath> {
        Self::method_key_at(nominal.module(), nominal.bare(), method)
    }

    /// 方法路径的唯一构造点：空定义名/方法名 → None；module 原样透传。
    fn method_key_at(
        module: &str,
        definition: &str,
        method: &str,
    ) -> Option<DefPath> {
        if definition.is_empty() || method.is_empty() {
            return None;
        }
        Some(DefPath::method(module, definition, method))
    }

    /// 类型名 → **类型路径**（`{module}.{Type}`）：绑定登记时记类型身份用（D-6）。
    ///
    /// 歧义名 / 未知名 → None（宁可不记身份，也不用猜的来源）。
    pub fn type_path(
        &self,
        written: WrittenTypeName<'_>,
    ) -> Option<DefPath> {
        let written = written.as_str();
        if let Some((prefix, rest)) = written.split_once('.') {
            if rest.is_empty() || rest.contains('.') {
                return None;
            }
            let module = self.namespace_module(prefix)?;
            if !self
                .namespace_types
                .get(module)
                .is_some_and(|types| types.contains(rest))
            {
                return None;
            }
            return Some(DefPath::item(module, rest));
        }
        let origin = self.type_origin(written)?;
        Some(DefPath::item(&origin.module, &origin.target))
    }

    /// 写出类型名 → **类型身份**（L3-1b）：类型表示层身份的唯一解析实现。
    ///
    /// 只解析**经 TypeDefinition 声明**的类型：本单元声明 / 花括号导入
    /// 的已声明类型 / std 的已声明类型（Result、Option、Iter、Json、Spanned、
    /// StrSpanned）。幻名（File / Error）、类型族（IsTrue / Assert）、内建名、
    /// 类型参数一律返回 None——调用方保持平路径，它们不是类型身份。
    pub fn type_identity(
        &self,
        written: WrittenTypeName<'_>,
    ) -> Option<Nominal> {
        let written = written.as_str();
        // 限定写名先经命名空间表还原模块别名（own / ownership → std.ownership），
        // 且只在目标模块的类型面确实声明了该类型头时成立；原始别名文本不充当身份。
        if let Some((prefix, bare)) = written.rsplit_once('.') {
            if prefix.is_empty() || bare.is_empty() || bare.contains('.') {
                return None;
            }
            let module = self.namespace_module(prefix).unwrap_or(prefix);
            if !self
                .namespace_types
                .get(module)
                .is_some_and(|types| types.contains(bare))
            {
                return None;
            }
            return Nominal::item(module, bare);
        }
        let origin = self.type_origin(written)?;
        if !origin.declared {
            return None;
        }
        Nominal::from_def_path(&DefPath::item(&origin.module, &origin.target))
    }

    /// **唯一有上下文的 AST 类型 → MonoType 入口**（L3-1b1a）。
    ///
    /// 有上下文的调用点必须走这里；env-free 的点保持 `MonoType::from`，
    /// 不得再写第二套转换。身份解析复用 [`Self::type_identity`]；记录/结构体
    /// 字段与所有嵌套类型经同一 `MonoType::from_ast_with` 递归转换，
    /// 不另起第二遍类型树遍历。
    pub fn mono_from_annotation(
        &self,
        ty: &crate::ast::Type,
    ) -> crate::frontend::core::types::MonoType {
        crate::frontend::core::types::MonoType::from_ast_with(
            ty.clone(),
            &|written| self.type_identity(WrittenTypeName::from_ast(written)),
            &|expr| self.mono_from_qualified_type_expr(expr),
        )
    }

    /// 仅当类型位里的依赖表达式指向一个可解析的声明/原生类型时，将其转成
    /// 规范名义类型的 MonoType。
    ///
    /// - 纯限定路径（`std.json.Json` / `j.Json`）落 `TypeRef(声明身份)`；
    /// - 限定类型构造调用（`own.LocalShared(List(Int))`）的嵌套实参经
    ///   `MonoType::from_type_expr_with` 与 `from_ast_with` 共用同一名字/容器归一，
    ///   不在本文件另拼 MonoType 或重造 AST `Type`。
    ///
    /// 普通值函数调用/未知限定名返回 None，继续走原依赖表达式通道。
    fn mono_from_qualified_type_expr(
        &self,
        expr: &crate::ast::Expr,
    ) -> Option<crate::frontend::core::types::MonoType> {
        use crate::ast::Expr as E;
        use crate::frontend::core::types::MonoType;
        match expr {
            E::FieldAccess { .. } => {
                let written = Self::qualified_expr_path(expr)?;
                let identity = self.type_identity(WrittenTypeName::from_ast(&written))?;
                Some(MonoType::TypeRef(identity))
            }
            E::Call {
                func, named_args, ..
            } => {
                if !named_args.is_empty() {
                    return None;
                }
                let written = Self::qualified_expr_path(func)?;
                // 只有已声明/原生类型头（`type_identity` 可解析）才进入类型通道；
                // 普通值调用保留常量表达式通道，避免把值函数当地名类型。
                self.type_identity(WrittenTypeName::from_ast(&written))?;
                MonoType::from_type_expr_with(expr, &|name| {
                    self.type_identity(WrittenTypeName::from_ast(name))
                })
            }
            _ => None,
        }
    }

    fn qualified_expr_path(expr: &crate::ast::Expr) -> Option<String> {
        crate::frontend::core::types::MonoType::written_type_path(expr)
    }

    /// 写出限定路径是否指向一个已导入模块的普通值导出（函数/常量）。
    /// 仅用于区分类型位里合法的小写依赖调用与错拼的类型名。
    pub fn is_qualified_value_reference(
        &self,
        written: &str,
    ) -> bool {
        let Some((prefix, bare)) = written.rsplit_once('.') else {
            return false;
        };
        let module = self.namespace_module(prefix).unwrap_or(prefix);
        self.namespace_values
            .get(module)
            .is_some_and(|values| values.contains(bare))
    }

    /// 写出路径的前缀是否指向一个已导入/可见的命名空间模块。
    pub fn is_known_namespace_path(
        &self,
        written: &str,
    ) -> bool {
        let Some((prefix, bare)) = written.rsplit_once('.') else {
            return false;
        };
        if bare.is_empty() {
            return false;
        }
        let module = self.namespace_module(prefix).unwrap_or(prefix);
        self.namespace_types.contains_key(module) || self.namespace_values.contains_key(module)
    }

    /// 写出限定路径是否指向已导入模块中**合法可见**的类型或类型族
    /// （含 `mono_type=None` 的幻名/类型族）。可见性不等于身份：
    /// 身份仍只由 [`Self::type_identity`] 的收紧集合给出。
    pub fn is_visible_qualified_type(
        &self,
        written: &str,
    ) -> bool {
        let Some((prefix, bare)) = written.rsplit_once('.') else {
            return false;
        };
        if prefix.is_empty() || bare.is_empty() || bare.contains('.') {
            return false;
        }
        let module = self.namespace_module(prefix).unwrap_or(prefix);
        self.namespace_types
            .get(module)
            .is_some_and(|types| types.contains(bare))
            || self
                .namespace_type_families
                .get(module)
                .is_some_and(|types| types.contains(bare))
    }

    /// 命名空间前缀（`use lib` 的 `lib` / `use lib as l` 的 `l`）→ 模块键
    pub fn namespace_module(
        &self,
        prefix: &str,
    ) -> Option<&str> {
        self.namespaces.get(prefix).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::core::types::identity::Nominal;

    #[test]
    fn test_method_key_for_nominal_uses_module_and_definition_name() {
        // Arrange：有模块归属的身份（a.T）
        let face = ImportFace::default();
        let identity = Nominal::item("a", "T").expect("identity must be valid");
        // Act
        let key = face.method_key_for_nominal(&identity, "add");
        // Assert：直接得到 a.T.add，不经过本地名/导入表
        assert_eq!(
            key,
            Some(DefPath::method("a", "T", "add")),
            "qualified nominal must map to module-qualified method key"
        );
    }

    #[test]
    fn test_method_key_for_nominal_flat_matches_string_path() {
        // Arrange：无模块归属（flat/幻名同形）
        let face = ImportFace::default();
        let identity = Nominal::flat("T").expect("flat identity must be valid");
        // Act
        let nominal_key = face.method_key_for_nominal(&identity, "add");
        let string_key = face.method_key(WrittenTypeName::from_ast("T"), "add");
        // Assert：flat 的 Nominal 路径与既有裸名路径逐字相同
        assert_eq!(
            nominal_key, string_key,
            "flat nominal must fall back to the bare-name method path"
        );
        assert_eq!(
            nominal_key,
            Some(DefPath::method("", "T", "add")),
            "flat nominal key must carry an empty module"
        );
    }

    #[test]
    fn test_method_key_for_nominal_alias_uses_definition_identity() {
        // Arrange：别名导入 TempB → b.Temp；身份是定义侧 (b, Temp)
        let mut face = ImportFace::default();
        face.types.insert(
            "TempB".to_string(),
            TypeOrigin {
                module: "b".to_string(),
                target: "Temp".to_string(),
                declared: true,
            },
        );
        let identity = Nominal::item("b", "Temp").expect("identity must be valid");
        // Act
        let nominal_key = face.method_key_for_nominal(&identity, "add");
        let alias_key = face.method_key(WrittenTypeName::from_ast("TempB"), "add");
        // Assert：Nominal 入口与别名导入解析同一身份；定义名裸查不是同一事实
        assert_eq!(
            nominal_key, alias_key,
            "nominal path and alias import must resolve to the same definition identity"
        );
        assert_eq!(
            nominal_key,
            Some(DefPath::method("b", "Temp", "add")),
            "alias method key must use provider module plus definition name"
        );
        assert_ne!(
            nominal_key,
            face.method_key(WrittenTypeName::from_ast("Temp"), "add"),
            "bare definition name in the consumer is flat, not the imported identity"
        );
    }

    /// 写名域的守卫：混编消歧形态（`DefPath::project` 的重载后缀 `#N`）不是
    /// 写出名——debug 构建必须炸出调用点（类型身份 §2.5：身份投影不得进写名解析）。
    #[test]
    #[should_panic(expected = "写名域拒绝投影指纹")]
    fn test_written_type_name_rejects_disambiguated_projection() {
        let _ = WrittenTypeName::from_ast("Temp#1");
    }
}
