//! `orchestrator.rs` 的单元测试（自源文件中 `mod export_type_params_tests` 迁出）

//! RFC-039 §3.4.8 ①（D2 裁甲，2026-10-10）：用户模块导出携带声明期类型参数快照。
//!
//! 快照按声明序给出被调函数的真实类型参数名——跨模块限定调用的单态化只有
//! 拿到名字才能绑定签名里的 `TypeRef("A")`；类型/常量导出不携带。

use super::extract_module_info;
use crate::frontend::module::Export;

/// 取导出面里名为 `name` 的导出；缺失即断言失败（附可用导出清单）。
fn export_named(
    info: &crate::frontend::module::ModuleInfo,
    name: &str,
) -> Export {
    info.exports
        .get(name)
        .cloned()
        .unwrap_or_else(|| panic!("导出面缺少 {name}，实际: {:?}", info.exports.keys()))
}

/// 函数导出带声明名快照，类型/常量导出一律 None——按 `ExportKind` 区分。
#[test]
fn test_user_module_function_exports_carry_declared_type_params_snapshot() {
    // Arrange：一个模块同时给出泛型函数、非泛型函数、类型与常量
    let source = "read: (T: Type) -> (x: &T) -> T = (x) => x\n\
                  \nplain: (n: Int) -> Int = (n) => n\n\
                  \nBox: Type = { inner: Int }\n\
                  \nvalue: Int = 7\n";
    let tokens = crate::frontend::core::tokenize(source).expect("模块源码必须可词法分析");
    let parsed = crate::frontend::core::parser::parse_with_probe(
        &tokens,
        &crate::frontend::core::sema::SemanticProbe,
    );
    assert!(
        !parsed.has_errors,
        "模块源码必须可解析：{:?}",
        parsed.errors
    );

    // Act
    let info = extract_module_info(
        "lib",
        &parsed.module,
        &crate::frontend::core::sema::probe::TypeLevelNamespace::scan_one(&parsed.module),
    );

    // Assert：按 kind 区分——仅函数类导出携带，其余一律 None
    assert_eq!(
        export_named(&info, "read").type_params,
        Some(vec!["T".to_string()]),
        "泛型函数导出的 type_params 必须是声明序声明名 [T]（权威来源）"
    );
    assert_eq!(
        export_named(&info, "plain").type_params,
        None,
        "非泛型函数导出的 type_params 必须保持 None"
    );
    assert_eq!(
        export_named(&info, "Box").type_params,
        None,
        "类型导出的 type_params 必须保持 None（声明期类型参数只属于函数）"
    );
    assert_eq!(
        export_named(&info, "value").type_params,
        None,
        "常量导出的 type_params 必须保持 None（声明期类型参数只属于函数）"
    );
}

/// #511：接口约束 `(T: Add)`（type-system.md:151）与值依赖 const `(N: Int)`
/// （type-system.md:47）的形参名必须随导出携带——修前登记口只认
/// `(T: Type)`（MetaType），这两个形态的 `Export::type_params` 为 None。
#[test]
fn test_user_module_function_exports_carry_interface_and_const_param_names() {
    // Arrange：同一模块给出接口约束泛型、const 泛型（语料
    // fn_const_generic.yx 同构）、混合签名（约束段 + const 段，
    // t3-low② 名字表按声明序合排的导出面锚）与普通值参数函数作不变式对照
    let source = "add_of: (T: Add) -> (x: T) -> T = (x) => x\n\
                  \nf: (N: Int) -> (n: N) -> Int = (n) => n\n\
                  \nmixed: (T: Type) -> (N: Int) -> (x: T) -> (n: N) -> T = (x, n) => x\n\
                  \nplain: (n: Int) -> Int = (n) => n\n";
    let tokens = crate::frontend::core::tokenize(source).expect("模块源码必须可词法分析");
    let parsed = crate::frontend::core::parser::parse_with_probe(
        &tokens,
        &crate::frontend::core::sema::SemanticProbe,
    );
    assert!(
        !parsed.has_errors,
        "模块源码必须可解析：{:?}",
        parsed.errors
    );

    // Act
    let info = extract_module_info(
        "lib",
        &parsed.module,
        &crate::frontend::core::sema::probe::TypeLevelNamespace::scan_one(&parsed.module),
    );

    // Assert
    assert_eq!(
        export_named(&info, "add_of").type_params,
        Some(vec!["T".to_string()]),
        "接口约束 (T: Add) 的形参名必须随导出携带"
    );
    assert_eq!(
        export_named(&info, "f").type_params,
        Some(vec!["N".to_string()]),
        "值依赖 const (N: Int) 的形参名必须随导出携带（用途精筛命中）"
    );
    assert_eq!(
        export_named(&info, "mixed").type_params,
        Some(vec!["T".to_string(), "N".to_string()]),
        "混合签名（约束段 T + const 段 N）的名字表必须按声明序合排携带"
    );
    assert_eq!(
        export_named(&info, "plain").type_params,
        None,
        "普通值参数函数（无泛型参数）必须保持 None（登记口扩容不得污染）"
    );
}

/// #522 / 3.20.9 批次 t2-M2 阴性发现的补锚：`extract_module_info` 的
/// namespace 实参必须**跨单元消费**——lib 声明的谓词名经项目并集进入
/// namespace 后，main 侧 `sum: (N: Int) -> (x: IsPositive(N)) -> Int`
/// 的 `N` 不得进导出面 `type_params`。CLI 面观察不到此差异（诊断形态
/// 被 #523 缺口遮蔽），这里直测 ModuleInfo——namespace 实参被弃用
/// （如换成空集）时本锚红。
#[test]
fn test_extract_module_info_consumes_namespace_across_units() {
    // Arrange：lib 声明谓词；main `use` 后声明 const 形参签名——
    // 谓词应用实参位 `N` 是编译期表达式（值），不是类型引用
    let parse = |src: &str| {
        let tokens = crate::frontend::core::tokenize(src).expect("模块源码必须可词法分析");
        let parsed = crate::frontend::core::parser::parse(&tokens);
        assert!(
            !parsed.has_errors,
            "模块源码必须可解析：{:?}",
            parsed.errors
        );
        parsed.module
    };
    let lib = parse("IsPositive: (x: Int) -> Type = { x > 0 }\n");
    let main = parse(
        "use lib.{IsPositive}\n\
         sum: (N: Int) -> (x: IsPositive(N)) -> Int = (x) => x\n",
    );

    // Act：namespace = 全项目声明并集（driver registry 臂的形态），
    // 覆盖 lib 的谓词声明
    let namespace = crate::frontend::core::sema::probe::TypeLevelNamespace::scan([&lib, &main]);
    let info = extract_module_info("main", &main, &namespace);

    // Assert：IsPositive ∈ namespace ⇒ 谓词实参位排除 ⇒ N 不进导出面
    assert_eq!(
        export_named(&info, "sum").type_params,
        None,
        "跨单元谓词声明的实参位 N 不得进导出面 type_params（namespace 跨单元消费锚；\
         实参被弃用为空集时此断言翻红）"
    );
}
