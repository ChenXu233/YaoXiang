//! std 声明类型的模块身份（类型身份 / 02-frontend §类型身份）
//! RFC-009 §3.2/§3.3、RFC-011 §2.4：共享句柄按定义模块区分，Weak 升级保留持有者。
//!
//! 判据（类型身份：「凡有模块且经 TypeDefinition 声明的类型一律携带模块」）：
//! - 已声明的 std 类型（`Result` / `Option` / `Iter` / `Json` / `Spanned` /
//!   `StrSpanned`）在注册面与 `TypeCheckResult.type_identity_index` 里都以
//!   **模块化 `Nominal`** 出现——模块键 = 提供它的 std 单元键（`std.result` /
//!   `std.option` / `std.list` / `std.json`，来自 `src/std/yx_sources.rs` 的
//!   `unit_key` + `qualify_methods`）；
//! - 用户自定义同名类型与 std 同名类型**身份不相等**（`Nominal` 的 `Eq` 走
//!   module + 裸名）——§2.5「身份不得从名字串反解」，同名不同类型不得混同；
//! - 幻名 `File` / `Error`（native 签名串里出现、从未经 TypeDefinition 声明）
//!   **不构成类型身份**，保持平路径（`Nominal` 的 module 为空），因此不在身份表里。
//!
//! 判据门（coding-rules 第七部分）：
//! - **条款**：类型身份；02-frontend §类型身份「身份不得
//!   从名字串反解」。
//! - **证明**：① 性质——「声明的类型身份 = 提供模块 + 定义名」；② 为什么必须成立：
//!   身份是 `Nominal` 的 `Eq`/`Hash` 唯一依据，模块键一旦丢失（退回裸名），同名
//!   不同类型在同一编译集里就相等（类型身份明确禁止的静默混同）；③ 为什么这是最便宜
//!   的观察点：`type_identity_index` 是身份从 sema 到 lower 的**唯一运输面**，
//!   在这里断言一次即覆盖「声明期注入 → 注册表登记 → 导入面登记 → 索引派生」
//!   整条链；换一个正确的替代实现（换运输机制、换表形状，只要迁移后的类型仍按
//!   「模块 + 定义名」区分）它不会红——它钉的是性质，不是实现形状。
//!
//! 红态（`scripts/dev/scratch.py trial`，变异补丁机械还原；命令与原文见提交信息）：
//! 把定义侧身份注入改成 `let own_module = String::new();`（等于关掉类型身份注入）
//! ⇒ 第 1/2/3 条红、第 4 条仍绿——第 4 条钉的是导入面的「已声明 ⇒ 身份」判据
//! （`TypeOrigin::declared`），不由该开关决定：两条判据各管一段，互不代偿。
//! 判据的敏感面：`src/std/yx_sources.rs` 的 `unit_key` + `qualify_methods` 是模块
//! 键的来源（第 1、2 条的断言对象），`Nominal` 的 `Eq` 的 module 维度是第 3 条
//! 的断言对象。
//!
//! 文件 ↔ 被测源：`src/std/yx_sources.rs`（`embedded_std_module_info` 的单元键与
//! 限定开关）、`src/frontend/core/sema/checker.rs`（`add_type_definition` 的定义侧
//! 身份注入）、`src/frontend/core/sema/environment.rs`（`add_type` 是身份表唯一
//! 写者）、`src/frontend/module/registry.rs`（`std_type_origins` 注册基线）、
//! `src/frontend/core/sema/import_face.rs`（已声明 ⇒ 身份；幻名 ⇒ 平路径）。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::import_face::{ImportFace, WrittenTypeName};
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::core::sema::types::TypeCheckResult;
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::MonoType;
use crate::frontend::module::qualify_export_type;
use crate::frontend::module::registry::ModuleRegistry;
use crate::frontend::module::ModuleInfo;
use crate::util::diagnostic::Severity;

/// std 单元键 → 该单元经 `TypeDefinition` 声明的类型裸名（按声明序）。
///
/// 唯一一份表：注册面判据、身份表判据与同名判据都从它派生，不各写一份清单。
/// 单元键与 `src/std/yx_sources.rs` 的 `STD_YX_FILES` 同形（use 路径即模块键）。
const STD_DECLARED_UNITS: &[(&str, &[&str])] = &[
    ("std.list", &["Iter"]),
    ("std.result", &["Result"]),
    ("std.option", &["Option"]),
    ("std.json", &["Json", "Spanned", "StrSpanned"]),
];

/// 解析源码 → 模块（夹具自身错误必须显式）。
fn parse_module(source: &str) -> crate::ast::Module {
    let tokens = tokenize(source).unwrap_or_else(|e| panic!("词法失败: {e:?}\n源码:\n{source}"));
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "夹具源码必须可解析：{:?}\n源码:\n{source}",
        parsed.errors
    );
    parsed.module
}

/// 模块信息里某个类型导出的**名义头**（声明的类型身份所在）。
fn export_nominal(
    info: &ModuleInfo,
    unit: &str,
    name: &str,
) -> Nominal {
    let export = info
        .exports
        .get(name)
        .unwrap_or_else(|| panic!("{unit} 必须导出类型 {name}"));
    let ty = export
        .mono_type
        .as_ref()
        .unwrap_or_else(|| panic!("{unit}.{name} 是已声明类型，导出载荷必须带类型表示"));
    match ty {
        MonoType::Struct(s) => s.identity.clone(),
        MonoType::Enum(e) => e.name.clone(),
        other => panic!("{unit}.{name} 的导出载荷必须是名义头（Struct/Enum），实际：{other:?}"),
    }
}

/// 跑一个用户单元的类型检查（单文件口径：本单元声明按平路径落表）。
///
/// 这条路径不经 `qualify_methods` 开关——被测的是 **std 声明类型**的身份，它由
/// `src/std/yx_sources.rs` 在注册期决定并经导出载荷运到本单元，与本单元开关无关。
fn check_probe_unit(source: &str) -> TypeCheckResult {
    let module = parse_module(source);
    let mut checker = TypeChecker::new("identity-probe");
    checker.check_module(&module, &TypeLevelNamespace::scan_one(&module))
}

/// 身份表的可读快照（断言消息用：`Nominal` 的 `Debug` 只打印裸名，模块键要显式取）。
fn index_keys(result: &TypeCheckResult) -> Vec<String> {
    let mut keys: Vec<String> = result
        .type_identity_index
        .keys()
        .map(|identity| identity.project())
        .collect();
    keys.sort();
    keys
}

/// 身份表里来自 std 单元的条目（身份投影, 本地键），按身份投影排序。
fn std_identity_entries(result: &TypeCheckResult) -> (Vec<(String, String)>, Vec<&str>) {
    let std_units: Vec<&str> = STD_DECLARED_UNITS.iter().map(|(unit, _)| *unit).collect();
    let mut entries: Vec<(String, String)> = result
        .type_identity_index
        .iter()
        .filter(|(identity, _)| std_units.contains(&identity.module()))
        .map(|(identity, local_key)| (identity.project(), local_key.clone()))
        .collect();
    entries.sort();
    (entries, std_units)
}

/// 错误级诊断码（诊断非空时测试失败要能一眼看出是哪条）。
fn error_codes(result: &TypeCheckResult) -> Vec<String> {
    result
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, Severity::Error))
        .map(|d| d.code.clone())
        .collect()
}

/// 夹具：把六个已声明 std 类型全部按花括号导入（导入面登记它们经导出载荷的身份）。
const IMPORT_STD_DECLARED: &str = "use std.list.{Iter}\nuse std.result.{Result}\nuse std.option.{Option}\nuse std.json.{Json, Spanned, StrSpanned}\n\nmain: () -> Void = {}\n";

/// 注册面：`with_std()` 建出的注册基线把 std 声明类型登记在**提供模块键**下。
///
/// 判别力：`embedded_std_module_info` 的 `unit_key` / `qualify_methods` 任一行被
/// 回退 ⇒ 导出载荷的名义头 module 变空或不再等于单元键，本条红。
#[test]
fn test_std_declared_types_registered_with_module_identity() {
    // Arrange：生产注册路径（`with_std` 逐个跑 `embedded_std_module_info`）
    let registry = ModuleRegistry::with_std();
    let origins = registry.std_type_origins();

    // Act：逐个 std 单元取「声明名 → 导出名义头」与注册基线条目
    let mut declared: Vec<(String, String)> = Vec::new();
    for (unit, names) in STD_DECLARED_UNITS {
        let info = registry
            .get(unit)
            .unwrap_or_else(|| panic!("{unit} 必须是已注册的 std 单元"));
        for name in *names {
            let nominal = export_nominal(info, unit, name);
            declared.push((nominal.project(), name.to_string()));
        }
    }
    declared.sort();

    // Assert：注册基线与导出载荷同源，且模块键非空、等于提供单元键
    let mut expected: Vec<(String, String)> = Vec::new();
    for (unit, names) in STD_DECLARED_UNITS {
        for name in *names {
            expected.push((format!("{unit}.{name}"), name.to_string()));
            let origin = origins
                .iter()
                .find(|(origin_name, origin_unit)| origin_name == name && origin_unit == unit)
                .unwrap_or_else(|| {
                    panic!("std 声明类型 {name} 必须登记在 {unit} 名下（类型身份模块身份），实际注册基线：{origins:?}")
                });
            assert_eq!(
                origin.1, *unit,
                "std 声明类型 {name} 的提供模块键必须非空且等于单元键，实际：{origin:?}"
            );
        }
    }
    expected.sort();
    assert_eq!(
        declared, expected,
        "std 声明类型的导出名义头必须逐一等于「单元键.声明名」（实际：{declared:?}）"
    );
}

/// 运输面：用户单元导入 std 声明类型后，它们以模块化 `Nominal` 进身份表。
///
/// 判别力：定义侧身份注入（`checker.rs` 的 `own_module`）或注册期限定开关
/// （`src/std/yx_sources.rs`）回退 ⇒ 导入载荷的名义头变平路径 ⇒ `add_type` 不再
/// 写身份表，本条红。身份表是身份从 sema 到 lower 的唯一运输面（`lower` 按它
/// 把「本地键表」投影成身份可查视图）。
#[test]
fn test_std_declared_types_enter_identity_index_with_module_key() {
    // Arrange：六个 std 声明类型全部按花括号导入
    let result = check_probe_unit(IMPORT_STD_DECLARED);

    // Act：取身份表里来自 std 单元的条目
    let (actual, _) = std_identity_entries(&result);

    // Assert：无错误诊断（导入不得失败，否则身份断言空转）+ 全量对账
    let codes = error_codes(&result);
    assert!(
        codes.is_empty(),
        "导入 std 声明类型不得产生错误诊断，实际：{codes:?}"
    );
    let mut expected: Vec<(String, String)> = Vec::new();
    for (unit, names) in STD_DECLARED_UNITS {
        for name in *names {
            expected.push((format!("{unit}.{name}"), name.to_string()));
        }
    }
    expected.sort();
    assert_eq!(
        actual, expected,
        "身份表里来自 std 单元的条目必须恰好是「单元键.声明名 → 本地键」（多/少/错映射都红；全表键值：{:?}）",
        index_keys(&result)
    );
}

/// 用户自定义同名类型与 std 同名类型**身份不相等**（`Nominal` 的 `Eq` 走 module + 裸名）。
///
/// 判别力：`Nominal::eq` 退回只比裸名（类型身份之前的字符串键空间形态）⇒ `assert_ne!` 红；
/// 任一侧的定义侧身份注入回退（变平路径）⇒ 两侧相等，同样红。两条路径都用生产登记
/// 入口取身份：用户侧 `orchestrator::extract_module_info`（Registry 面），std 侧
/// `ModuleRegistry::with_std()`（嵌入注册面）。
#[test]
fn test_user_same_named_type_identity_differs_from_std_declared() {
    // Arrange：用户单元声明一个与 std.json 同名的 `Json`（记录式和类型形态）
    let user_ast = parse_module("Json: Type = {\n    mine: (Int) -> Json,\n}\n");
    let user_info = crate::frontend::module::orchestrator::extract_module_info(
        "user",
        &user_ast,
        &TypeLevelNamespace::scan_one(&user_ast),
    );
    let registry = ModuleRegistry::with_std();

    // Act：两侧身份都从各自的注册产物取（不手写 Nominal）
    let user_json = export_nominal(&user_info, "user", "Json");
    let std_info = registry
        .get("std.json")
        .expect("std.json 必须是已注册的 std 单元");
    let std_json = export_nominal(std_info, "std.json", "Json");

    // Assert：同名、不同模块、身份不等
    assert_eq!(
        user_json.bare(),
        std_json.bare(),
        "夹具前提：两侧裸名必须相同（否则比较的是两个不同名字）user={} std={}",
        user_json.project(),
        std_json.project()
    );
    assert_ne!(
        user_json.module(),
        std_json.module(),
        "同名类型的模块键必须不同（用户单元 vs std.json）user={} std={}",
        user_json.project(),
        std_json.project()
    );
    assert_ne!(
        user_json,
        std_json,
        "用户 Json 与 std Json 的身份不得相等（Eq 走 module + 裸名）：user={} std={}",
        user_json.project(),
        std_json.project()
    );
    assert_eq!(
        user_json,
        Nominal::item("user", "Json").expect("user.Json 是合法身份"),
        "用户侧身份必须等于「单元键 + 声明名」，实际：{}",
        user_json.project()
    );
}

/// 幻名 `File` / `Error` 不构成身份（类型身份：未声明 ⇒ 平路径，不进身份表）。
///
/// `File` 只出现在 native 签名串里（`"(path: &String, mode: &String) -> File"`），
/// `Error` 是 `std.result` 的类型族导出（`ExportKind::Type` + `mono_type: None`）：
/// 两者都没有 `TypeDefinition`，按类型身份不构成身份，注解里的它们保持平路径。
///
/// 判别力：若把「std 导出的 Type 名」一律升格为身份（忽略「是否声明」这一判据），
/// `Error` 会带着 `std.result` 模块键进身份表 ⇒ 本条红；正对照 `Json` 同时必须有
/// 身份，防止判据退化成「什么都不是身份」。
#[test]
fn test_phantom_names_file_error_carry_no_type_identity() {
    // Arrange：显式导入 `Error`（幻名的最强形态——由导入面亲自登记）
    let source = "use std.result.{Error}\nuse std.json.{Json}\n\nf: (e: &Error) -> Void = (e) => {}\nmain: () -> Void = {}\n";
    let module = parse_module(source);
    let registry = ModuleRegistry::with_std();

    // Act：跑真实类型检查，并按同一注册表建导入面
    let result = check_probe_unit(source);
    let face = ImportFace::build(&module, &registry, "");

    // Assert ①：身份表里没有任何 File / Error 条目（平路径 ⇒ 不入索引）
    let phantom_keys: Vec<String> = result
        .type_identity_index
        .keys()
        .filter(|identity| identity.bare() == "File" || identity.bare() == "Error")
        .map(Nominal::project)
        .collect();
    assert!(
        phantom_keys.is_empty(),
        "幻名 File / Error 不得进身份表（类型身份：未声明的名字不构成类型身份），实际键值：{phantom_keys:?}"
    );

    // Assert ②：注册基线同样不含它们（不是身份 ⇒ 不是 std 类型基线）
    let origins = registry.std_type_origins();
    let phantom_origins: Vec<&(String, String)> = origins
        .iter()
        .filter(|(name, _)| name == "File" || name == "Error")
        .collect();
    assert!(
        phantom_origins.is_empty(),
        "幻名不得进 std 类型基线，实际：{phantom_origins:?}"
    );

    // Assert ③：同一解析器下幻名无身份、已声明类型有身份（正对照，防判据空转）
    assert_eq!(
        face.type_identity(WrittenTypeName::from_ast("Error")),
        None,
        "幻名 Error 显式导入也不构成身份（类型身份；import_face 的 declared 判据）"
    );
    assert_eq!(
        face.type_identity(WrittenTypeName::from_ast("File")),
        None,
        "幻名 File 不构成身份（无 TypeDefinition、无类型导出）"
    );
    assert_eq!(
        face.type_identity(WrittenTypeName::from_ast("Json")),
        Nominal::item("std.json", "Json"),
        "正对照：同一解析器必须给已声明类型 Json 一个有模块键的身份，否则本条判据空转"
    );
}

#[test]
fn test_result_native_signatures_keep_phantom_error_flat() {
    // Arrange
    let registry = ModuleRegistry::with_std();
    let code = registry
        .get("std.result")
        .and_then(|module| module.exports.get("code"))
        .expect("std.result.code must be registered");
    let mut checker = TypeChecker::new("phantom_error_signature");
    let original = checker
        .env()
        .get_native_signature("std.result.code")
        .expect("native code signature must be registered")
        .clone();

    // Act
    let qualified = qualify_export_type(&registry, code, original.clone());
    let source = "use std.result\nf: (e: &Error) -> Void = (e) => { result.code(e); result.message(e) }\nmain: () -> Void = {}\n";
    let result = check_probe_unit(source);

    // Assert
    assert_eq!(
        qualified, original,
        "phantom Error in native signatures must remain flat"
    );
    assert!(
        result.diagnostics.is_empty(),
        "result.code/message must accept the flat &Error annotation: {:?}",
        result.diagnostics
    );
}

/// 病史 + 证明门：命名空间函数调用（如 `string.parse_int("42")`）不是类型构造器，
/// `ImportFace::type_path` 只接受该模块真正导出的 `ExportKind::Type` 项。
///
/// 若不校验导出类别，`use std.string` 后 `ok_r = string.parse_int("42")` 会把
/// `std.string.parse_int` 误记为 `ok_r` 的 D-6 类型身份，导致 `ok_r.unwrap_or(...)`
/// 去查 `std.string.parse_int.unwrap_or` 并误报 E1042。
#[test]
fn test_type_path_rejects_namespace_function_exports_and_accepts_types() {
    // Arrange
    let source = "use std.string\nuse std.result\nmain: () -> Void = {}\n";
    let module = parse_module(source);
    let registry = ModuleRegistry::with_std();

    // Act
    let face = ImportFace::build(&module, &registry, "");
    let fn_path = face.type_path(WrittenTypeName::from_ast("string.parse_int"));
    let type_path = face.type_path(WrittenTypeName::from_ast("result.Result"));

    // Assert
    assert_eq!(
        fn_path, None,
        "命名空间函数导出 string.parse_int 不得解析为 D-6 类型身份"
    );
    assert_eq!(
        type_path,
        Some(crate::frontend::core::types::identity::DefPath::item(
            "std.result",
            "Result",
        )),
        "正对照：命名空间类型导出 result.Result 必须解析为 std.result.Result"
    );
}

#[test]
fn test_ownership_constructors_resolve_public_generic_types() {
    // Arrange
    let source = "use std.ownership\nmake: () -> LocalShared(Int) = { return ownership.LocalShared.new(1) }\nmain: () -> Void = { a = make(); b = ownership.AtomicShared.new(2); return }\nmain()\n";

    // Act
    let checked = check_probe_unit(source);

    // Assert
    assert!(
        checked.diagnostics.is_empty(),
        "both native constructors must resolve: {:?}",
        checked.diagnostics
    );
    for ty in ["LocalShared", "AtomicShared", "Weak"] {
        let id = Nominal::item("std.ownership", ty).expect("public type identity");
        assert_eq!(
            checked.type_identity_index.get(&id).map(String::as_str),
            Some(ty),
            "{ty} must belong to its defining module"
        );
    }
}

#[test]
fn test_ownership_weak_upgrade_preserves_owner_type() {
    // Arrange
    let source = "use std.ownership\nmain: () -> Void = { x = ownership.LocalShared.new(1); w = ownership.LocalShared.downgrade(&x); back: Option(LocalShared(Int)) = ownership.Weak.upgrade(&w); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "upgrade must return Option of its strong owner: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_ownership_upgrade_rejects_strong_handle() {
    // Arrange
    let source = "use std.ownership\nmain: () -> Void = { x = ownership.LocalShared.new(1); bad = ownership.Weak.upgrade(&x); return }\nmain()\n";

    // Act
    let errors = error_codes(&check_probe_unit(source));

    // Assert
    assert!(
        errors.iter().any(|e| e == "E1002"),
        "a resolved Weak.upgrade must reject a strong argument: {errors:?}"
    );
}

#[test]
fn test_ownership_native_static_methods_follow_imported_identity() {
    // Arrange: each spelling must resolve the same exported type, including a module alias.
    let sources = [
        "use std.ownership.{LocalShared, AtomicShared, Weak}\nmain: () -> Void = { x = LocalShared.new(1); y = AtomicShared.new(2); z = AtomicShared.downgrade(&y); w = Weak.upgrade(&z); return }\nmain()\n",
        "use std.ownership as own\nmain: () -> Void = { l = own.LocalShared.new(4); return }\nmain()\n",
        "use std.{ownership}\nmain: () -> Void = { x = ownership.LocalShared.new(1); w = ownership.Weak.upgrade; return }\nmain()\n",
        "use std.ownership\nmain: () -> Void = { x = ownership.AtomicShared.new(1); w = ownership.AtomicShared.downgrade(&x); back: Option(AtomicShared(Int)) = ownership.Weak.upgrade(&w); return }\nmain()\n",
        "use std.ownership\nmain: () -> Void = { x = ownership.LocalShared.new(1); y = ownership.LocalShared.new(true); return }\nmain()\n",
    ];
    for source in sources {
        // Act
        let checked = check_probe_unit(source);
        // Assert
        assert!(
            checked.diagnostics.is_empty(),
            "{source} must resolve the original methods: {:?}",
            checked.diagnostics
        );
    }
}

#[test]
fn test_ownership_lifecycle_contracts_reference_registered_native_functions() {
    // Arrange
    let registry = ModuleRegistry::with_std();
    let module = registry
        .get("std.ownership")
        .expect("native ownership module");
    for owner in ["LocalShared", "AtomicShared", "Weak"] {
        let export = module.get_export(owner).expect("public handle declaration");
        let id = Nominal::item("std.ownership", owner).expect("public identity");
        let meta = export
            .type_payload
            .as_ref()
            .expect("handle must supply a public type payload");
        let def = meta
            .type_def
            .as_ref()
            .expect("public generic type definition");
        assert!(
            matches!(&def.poly.body, MonoType::Generic { name, args } if name == &id && args.len() == 1),
            "{owner} must carry its qualified generic head"
        );
        for (interface, method) in [("Dup", "dup"), ("Drop", "drop")] {
            // Act
            let implementation = registry
                .trait_implementation_for(interface, &def.poly.body)
                .expect("implementation must resolve by nominal identity");
            let entry = implementation
                .methods
                .get(method)
                .expect("missing lifecycle method");
            let expected = format!("std.ownership.{owner}.{method}");
            // Assert: distinguish the actual FFI target from an unrelated same-named method.
            assert_eq!(
                implementation.for_type_name,
                id.project(),
                "{interface} requires its exact owner"
            );
            assert_eq!(
                entry.target.as_deref(),
                Some(expected.as_str()),
                "{interface} must bind to {expected}"
            );
            assert!(
                registry.is_native_fn_export(&expected),
                "{expected} must resolve to the registered native function"
            );
            let MonoType::Fn {
                params,
                return_type,
            } = &entry.signature
            else {
                panic!("{expected} must carry a function signature")
            };
            let [param] = params.as_slice() else {
                panic!("{expected} takes exactly one argument")
            };
            let self_type = if method == "dup" {
                let MonoType::Ref {
                    mutable: false,
                    inner,
                } = param
                else {
                    panic!("Dup must borrow its input")
                };
                assert_eq!(
                    inner, return_type,
                    "Dup must return the same owner and parameter"
                );
                inner.as_ref()
            } else {
                assert_eq!(**return_type, MonoType::Void, "Drop must return Void");
                param
            };
            assert!(
                matches!(self_type, MonoType::Generic { name, args } if name == &id && args.len() == 1),
                "{expected} must have the declared self type: {self_type:?}"
            );
            let unrelated = MonoType::Generic {
                name: Nominal::item("other", owner).expect("distinct nominal"),
                args: vec![MonoType::Int(64)],
            };
            assert!(
                registry
                    .trait_implementation_for(interface, &unrelated)
                    .is_none(),
                "an unrelated {owner} must not inherit the native implementation"
            );
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_ownership_weak_does_not_rebind_legacy_weak() {
    // Arrange
    let mut checker = TypeChecker::new("shared_legacy_weak");
    // Act
    let sig = checker
        .env()
        .get_native_signature("std.weak.upgrade")
        .expect("legacy Weak.upgrade");
    // Assert
    assert!(
        matches!(sig, MonoType::Fn { params, .. } if matches!(params.as_slice(), [MonoType::Generic { name, .. }] if name.module().is_empty() && name.bare() == "Weak")),
        "an unrelated native signature must preserve its original flat Weak head: {sig:?}"
    );
}

#[test]
fn test_ownership_binding_reuse_produces_implicit_lifecycle_calls() {
    // Arrange
    let source = "use std.ownership\nmain: () -> Void = { x = ownership.LocalShared.new(1); y = x; a = ownership.LocalShared.get(&x); b = ownership.LocalShared.get(&y); return }\nmain()\n";
    // Act
    let result = check_probe_unit(source);
    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "reused handle must be accepted: {:?}",
        result.diagnostics
    );
    let owner = Nominal::item("std.ownership", "LocalShared").expect("owner identity");
    assert!(
        result
            .release_plan
            .dups
            .values()
            .any(|t| matches!(t, MonoType::Generic { name, .. } if name == &owner)),
        "a reused handle must produce a typed Dup: {:?}",
        result.release_plan
    );
    assert!(
        result
            .release_plan
            .typed_drops
            .values()
            .flatten()
            .any(|d| d.var == "y"),
        "the copied binding must receive a typed Drop: {:?}",
        result.release_plan
    );
}

#[test]
fn test_ownership_upgrade_rejects_wrong_owner_annotation() {
    // Arrange
    let source = "use std.ownership\nmain: () -> Void = { x = ownership.AtomicShared.new(1); w = ownership.AtomicShared.downgrade(&x); back: Option(LocalShared(Int)) = ownership.Weak.upgrade(&w); return }\nmain()\n";
    // Act
    let errors = error_codes(&check_probe_unit(source));
    // Assert
    assert!(
        errors.iter().any(|e| e == "E1002"),
        "an atomic weak handle must not return a local owner: {errors:?}"
    );
}
