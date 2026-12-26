//! 嵌入二进制的纯 YaoXiang 标准库源文件（RFC-036 §4）
//!
//! `use std.test` 等命中本表的模块以虚拟路径作种子模块注入 orchestrator，
//! 与用户模块走同一前端管道（parse → typecheck → IR）。标准库版本与二进制
//! 严格绑定，单文件模式可用，无需用户配置标准库路径。
//!
//! ponytail: `include_str!` 即嵌入——RFC 提到的 build.rs 清单生成，等 .yx std
//! 多到需要自动化时再上。

/// (文件路径, 源码文本)。路径形如 `std/test.yx`（use 路径点转斜杠 + .yx）。
/// native 模块（std.assert 等）不在此表；同名不得同时存在两种实现。
/// 顺序 = **依赖序**：注册期内每个嵌入模块的导入面只看得见先注册者
///（`embedded_std_module_info` 的基线参数），故被引用的模块必须排在前面。
/// std.test 的签名引用 `Result`（std.result）⇒ result 在 test 之前。
pub const STD_YX_FILES: &[(&str, &str)] = &[
    ("std/list.yx", include_str!("list.yx")),
    ("std/result.yx", include_str!("result.yx")),
    ("std/option.yx", include_str!("option.yx")),
    ("std/test.yx", include_str!("test.yx")),
    ("std/json.yx", include_str!("json.yx")),
];

/// use 路径（`std.test`）查嵌入源；未命中（native 模块或用户模块）返回 None。
pub fn embedded_std_source(use_path: &str) -> Option<&'static str> {
    let file = format!("{}.yx", use_path.replace('.', "/"));
    STD_YX_FILES
        .iter()
        .find(|(path, _)| *path == file)
        .map(|(_, src)| *src)
}

/// 虚拟路径（`<std/test>`，orchestrator 发现阶段构造的形态）查嵌入源文本。
/// 运行时错误渲染回填 SourceMap 用（#327）：虚拟路径读盘必失败，源文本只能来自嵌入表。
pub fn embedded_source_by_virtual_path(virtual_path: &str) -> Option<&'static str> {
    let inner = virtual_path.strip_prefix('<')?.strip_suffix('>')?;
    embedded_std_source(inner)
}

/// 编译嵌入 std 模块的签名，构造 ModuleInfo（供 Registry 注册）。
///
/// `extract_module_info`（orchestrator）的嵌入版：解析源码 → 签名收集 → 按 AST 顶层
/// 定义导出。**只导出模块自身定义的绑定**——TypeChecker::new 会预载 native 签名到 env.vars，
/// 直接遍历 vars 会把全部 std native 误标成 `std.test.*` 导出。
pub fn embedded_std_module_info(
    use_path: &str,
    // 已注册的 std 模块基线（native + 先前注册的嵌入 std）。
    // 注册表构建期内 TypeChecker::new 的 with_std() 处于重入保护下、看不到
    // 正在构建的嵌入模块——不注入这份基线时，签名里对其他 std 声明类型
    // （std.json 里的 `Result(...)`）的引用会解析成平路径，与导入方的身份
    // 不一致。
    baseline: &crate::frontend::module::registry::ModuleRegistry,
) -> Option<crate::frontend::module::ModuleInfo> {
    use crate::frontend::core::parser;
    use crate::frontend::core::sema::checker::TypeChecker;
    use crate::frontend::core::sema::SemanticProbe;
    use crate::frontend::core::tokenize;
    use crate::frontend::core::types::identity::DefPath;
    use crate::frontend::core::types::mono::MonoType;
    use crate::frontend::module::{Export, ExportKind, ModuleInfo, ModuleSource};

    let source = embedded_std_source(use_path)?;
    let tokens = tokenize(source).ok()?;
    let parsed = parser::parse_with_probe(&tokens, &SemanticProbe);
    if parsed.has_errors {
        return None;
    }
    let mut checker = TypeChecker::new(use_path);
    // 导入面对准已注册基线（见函数参数文档）：嵌入模块之间不存在前向引用，
    // 注册顺序（list → test → result → option → json）保证被引用者先注册。
    checker.env().module_registry = baseline.clone();
    // 单元键与限定开关：std 模块的方法身份**必须**带模块键
    // （IR 函数表里的 std 方法名一直是 `std.result.Result.is_ok` 这类限定名）。
    checker.env().unit_key = use_path.to_string();
    checker.env().qualify_methods = true;
    // 谓词名可见面（#522）：嵌入 std 只见自身单元，scan 自身
    // 模块传入（std.yx 源里现无谓词声明，内置谓词名仍由 scan 收进）
    let namespace =
        crate::frontend::core::sema::probe::TypeLevelNamespace::scan_one(&parsed.module);
    // H1：与用户模块面同构——pass1 前补种本单元谓词表
    let predicate_defs =
        crate::frontend::core::sema::predicate_resolver::collect_predicate_defs(&parsed.module);
    checker.collect_signatures(&parsed.module, &namespace, &predicate_defs);
    let vars = checker.env().vars.clone();
    let types = checker.env().types.clone();
    // 声明期类型参数名（按声明序）：跨模块调用的单态化需要它们绑定签名里的
    // `TypeRef("A")`。随导出一并携带，调用方不必从签名形态反推
    // （反推区分不了类型参数与普通类型名，会误伤 `Dict(K,V)` / `File` 等）。
    let fn_type_params = checker.generic_fn_type_params_snapshot();
    let fn_type_bounds = checker.generic_fn_type_bounds_snapshot();
    let borrow_summaries = crate::frontend::core::sema::layers::ownership::summarize_module_borrows(
        &parsed.module,
        |name| {
            vars.get(name).is_some_and(|poly| {
                matches!(
                    &poly.body,
                    MonoType::Fn { return_type, .. }
                        if matches!(return_type.as_ref(), MonoType::Ref { .. })
                )
            })
        },
    );

    let mut info = ModuleInfo::new(use_path.to_string(), ModuleSource::Std);
    info.method_bindings = checker.env().method_bindings.clone();

    for stmt in &parsed.module.items {
        match &stmt.kind {
            crate::ast::StmtKind::TypeDefinition {
                name, definition, ..
            } => {
                if let Some(ty) = types.get(name).map(|p| p.body.clone()) {
                    // 跨模块类型传播：泛型模板 + 和类型变体 + 接口实现随导出携带
                    let type_payload = checker.type_def_export_payload(name, definition);
                    // 多参数谓词形参清单（#527）：与 `extract_module_info` 的
                    // TypeDefinition 臂同一提取器（判据单源），直读本单元 vars
                    // 的已登记形态。嵌入 std 面当前无谓词声明——正常情况下为
                    // None，登记面与用户单元保持同构。
                    let proof_fn_params = vars.get(name).and_then(|p| {
                        crate::frontend::core::sema::predicate_resolver::PredicateDef::proof_fn_params(&p.body)
                    });
                    info.add_export(Export {
                        name: name.clone(),
                        full_path: DefPath::item(use_path, name).project(),
                        kind: ExportKind::Type,
                        signature: String::new(),
                        mono_type: Some(ty),
                        type_params: None,
                        type_param_bounds: None,
                        param_names: None,
                        type_payload,
                        // embedded yx std 模块的定义文件是虚拟路径（`<std/…>`），
                        // 跨文件 resolves_to 对 std 一律回退 use 行（4.6.1 口径）
                        definition_span: None,
                        predicate_def: None, // 嵌入 std 面当前无谓词声明（#524 载荷面）
                        proof_fn_params,
                        // 类型导出无函数 q=0 事实可言（#539 载荷面只服务函数导出）
                        const_binders: Vec::new(),
                        call_site_params: Vec::new(),
                        borrow_summary: None,
                    });
                }
            }
            crate::ast::StmtKind::Assign { target, value, .. } => {
                if let crate::ast::Expr::Var(name, _) = target.as_ref() {
                    if let Some(ty) = vars.get(name).map(|p| p.body.clone()) {
                        // 声明期形参名：命名参数调用（`list.push(item = 9, list = v)`）
                        // 需按名字重排实参。名字只存在于 AST 的 Lambda 形参里
                        // （`MonoType::Fn` 只存类型），所以这里从 AST 取。
                        let param_names = value
                            .as_deref()
                            .map(|v| v.callable_parts().0)
                            .filter(|ps| !ps.is_empty())
                            .map(|ps| ps.iter().map(|p| p.name.clone()).collect());
                        // q=0 事实随导出携带（#539）：与 `extract_module_info`
                        // 同一条「定义方已登记形态直读」判据（binder 清单读 vars
                        // 的 `PolyType`、调用点形参名读签名收集期槽位表）——嵌入
                        // 面与用户单元的导出载荷保持同构。
                        let const_binders = vars
                            .get(name)
                            .map(|p| p.const_binders.clone())
                            .unwrap_or_default();
                        let call_site_params = checker
                            .call_site_slot(name)
                            .map(|s| s.names)
                            .unwrap_or_default();
                        info.add_export(Export {
                            name: name.clone(),
                            full_path: DefPath::item(use_path, name).project(),
                            kind: if matches!(ty, MonoType::Fn { .. }) {
                                ExportKind::Function
                            } else {
                                ExportKind::Constant
                            },
                            signature: String::new(),
                            mono_type: Some(ty),
                            type_params: fn_type_params.get(name).cloned(),
                            type_param_bounds: fn_type_params.get(name).map(|params| {
                                fn_type_bounds
                                    .get(name)
                                    .cloned()
                                    .unwrap_or_else(|| vec![Vec::new(); params.len()])
                            }),
                            param_names,
                            type_payload: None,
                            definition_span: None, // 同上：std 无真实定义文件
                            predicate_def: None,   // 嵌入 std 面当前无谓词声明（#524 载荷面）
                            proof_fn_params: None, // Assign 形态的 Fn 已随 mono_type 走（#527）
                            const_binders,
                            call_site_params,
                            borrow_summary: borrow_summaries.get(name).cloned(),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    Some(info)
}
