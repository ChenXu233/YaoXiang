//! `registry.rs` 的单元测试（自源文件中 `mod tests` 迁出）

use super::*;
use crate::frontend::core::types::mono::MonoType;

/// 表面锁：std.result 合并表面 = yx（Result 类型 + Try 四方法）∪
/// native（is_ok/unwrap 等工具族）；ok/err 构造器已退役（变体构造
/// 语法 `Result(T, E).ok(v)` 是唯一构造通道）。
#[test]
fn std_result_merged_surface() {
    let registry = ModuleRegistry::with_std();
    let m = registry
        .get("std.result")
        .expect("std.result should be registered");
    assert!(m.exports.contains_key("Result"), "yx type export missing");
    for method in crate::frontend::core::sema::operator_interfaces::TRY_METHODS {
        // 键是方法身份（D-1）：std.result 的 Result 方法归该模块键
        let key = DefPath::method("std.result", "Result", method);
        assert!(
            m.method_bindings.contains_key(&key),
            "missing yx Try method {}",
            key.project()
        );
    }
    for f in [
        "is_ok",
        "is_err",
        "unwrap",
        "unwrap_or",
        "unwrap_err",
        "code",
        "message",
    ] {
        assert!(m.exports.contains_key(f), "missing native export {f}");
    }
    assert!(!m.exports.contains_key("ok"), "native ok must stay retired");
    assert!(
        !m.exports.contains_key("err"),
        "native err must stay retired"
    );
}

fn export(
    name: &str,
    full_path: &str,
    kind: ExportKind,
) -> Export {
    Export {
        name: name.to_string(),
        full_path: full_path.to_string(),
        kind,
        signature: String::new(),
        mono_type: Some(MonoType::Int(64)),
        type_params: None,
        param_names: None,
        type_param_bounds: None,
        borrow_summary: None,
        type_payload: None,
        definition_span: None,
        predicate_def: None,
        proof_fn_params: None,
        const_binders: Vec::new(), // 测试桩导出无登记面（#539 载荷面）
        call_site_params: Vec::new(),
    }
}

/// **同名类型分属两个单元**时，候选按方法身份各归各家。
///
/// 判据（取代字符串键空间的 `merge_method_overloads(scoped)` 钉板）：
/// ① 注入面 = 注册表全部模块**除本单元**——本单元自己的候选由本单元登记，
///    重复注入会翻倍；② `a.Temp.to` 与 `b.Temp.to` 是**两条身份**，既不合并
///    也不互相覆盖（旧的字符串键空间里它们撞同一个键，只能靠作用域裁剪补）；
/// ③ 候选与形参名同组同序（配对不得错位）。
///
/// 过**证明**门：换一个正确的替代实现（例如改成按键排序后合并）本测试仍绿——
/// 它守的是「身份区分同名类型」这条与实现选择无关的性质。
#[test]
fn injectable_method_overloads_keeps_same_name_types_distinct() {
    // Arrange：a / b 两个模块各自登记**同名类型** Temp 的 to 方法（签名可区分）
    let mut registry = ModuleRegistry::new();
    let mut a = ModuleInfo::new("a".to_string(), ModuleSource::User);
    let a_key = DefPath::method("a", "Temp", "to");
    a.method_overloads.insert(
        a_key.clone(),
        MethodOverloadCandidates {
            candidates: vec![MonoType::Int(64)],
            param_names: vec![vec!["self".to_string()]],
            targets: vec![None],
        },
    );
    let mut b = ModuleInfo::new("b".to_string(), ModuleSource::User);
    let b_key = DefPath::method("b", "Temp", "to");
    b.method_overloads.insert(
        b_key.clone(),
        MethodOverloadCandidates {
            candidates: vec![MonoType::Bool],
            param_names: vec![vec!["self".to_string()]],
            targets: vec![None],
        },
    );
    registry.register(a);
    registry.register(b);

    // Act：两个单元各自的注入面
    let from_a = registry.injectable_method_overloads("a");
    let from_b = registry.injectable_method_overloads("b");

    // Assert：注入面 = 全部模块除本单元（含顺序无关，因为键是身份）
    assert_eq!(
        from_a.len(),
        1,
        "a 的注入面只应含 b 的一组候选，实际: {from_a:?}"
    );
    assert_eq!(from_a[0].0, b_key, "a 的注入面不得含自己的候选");
    assert_eq!(
        from_a[0].1.candidates,
        vec![MonoType::Bool],
        "b 的候选必须原样带出"
    );
    assert_eq!(from_b[0].0, a_key, "b 的注入面不得含自己的候选");
    assert_eq!(
        from_b[0].1.candidates,
        vec![MonoType::Int(64)],
        "a 的候选必须原样带出"
    );
    // Assert：两条身份互不覆盖——同名类型在两个单元里各有自己的路径
    assert_ne!(
        a_key.project(),
        b_key.project(),
        "同名类型分属两单元必须投影不同（a.Temp.to / b.Temp.to）"
    );
    // Assert：配对同组同序（候选 ↔ 形参名）
    assert_eq!(
        from_a[0].1.candidates.len(),
        from_a[0].1.param_names.len(),
        "候选与形参名必须逐个对齐"
    );
}
/// `all_method_bindings` 的**同名类型不互相覆盖**。
///
/// 旧判据（病史门）钉的是字符串键空间里的覆盖顺序缺陷：两个模块定义同名
/// `Temp.tag` 时按 HashMap 迭代序后者覆盖前者，同一输入跨进程给出不同单绑定。
/// 键改成方法身份后该缺陷**不可表达**：`a.Temp.tag` 与 `b.Temp.tag` 是两条
/// 路径，各自留下自己的单绑定——排序依赖随之消失（无覆盖即无顺序）。
///
/// 过**证明**门：换一个正确的替代实现（例如仍按模块键升序合并）本测试仍绿；
/// 它守的是「同名类型各有身份、合并不得丢一条」这条与实现选择无关的性质。
#[test]
fn test_all_method_bindings_keeps_same_name_types_of_two_modules() {
    // Arrange：a / b 两个模块各自定义同名类型 Temp 的 tag，单绑定类型可区分
    let mut registry = ModuleRegistry::new();
    let a_key = DefPath::method("a", "Temp", "tag");
    let b_key = DefPath::method("b", "Temp", "tag");
    let mut a = ModuleInfo::new("a".to_string(), ModuleSource::User);
    a.method_bindings.insert(a_key.clone(), MonoType::Bool);
    let mut b = ModuleInfo::new("b".to_string(), ModuleSource::User);
    b.method_bindings.insert(b_key.clone(), MonoType::Int(64));
    registry.register(a);
    registry.register(b);

    // Act
    let merged = registry.all_method_bindings();

    // Assert：两条身份各自留下自己的单绑定（同名类型不互相覆盖）
    assert_eq!(
        merged.get(&a_key).cloned(),
        Some(MonoType::Bool),
        "a.Temp.tag 的单绑定必须留在合并结果里，实际: {merged:?}"
    );
    assert_eq!(
        merged.get(&b_key).cloned(),
        Some(MonoType::Int(64)),
        "b.Temp.tag 的单绑定必须留在合并结果里，实际: {merged:?}"
    );
}

#[test]
fn register_interns_exports_and_methods() {
    let mut registry = ModuleRegistry::new();
    let mut lib = ModuleInfo::new("lib".to_string(), ModuleSource::User);
    lib.add_export(export("helper", "lib.helper", ExportKind::Function));
    lib.add_export(export("Point", "lib.Point", ExportKind::Type));
    lib.add_export(export("PI", "lib.PI", ExportKind::Constant));
    // 方法绑定：Point.get_x / Point.get_y
    lib.method_bindings
        .insert(DefPath::method("lib", "Point", "get_x"), MonoType::Int(64));
    lib.method_bindings
        .insert(DefPath::method("lib", "Point", "get_y"), MonoType::Int(64));
    registry.register(lib);

    let symbols = registry.symbols();
    // 导出按类别登记
    let helper = symbols
        .def_by_projection("lib.helper")
        .expect("function interned");
    let point = symbols
        .def_by_projection("lib.Point")
        .expect("type interned");
    let pi = symbols
        .def_by_projection("lib.PI")
        .expect("constant interned");
    assert_eq!(symbols.kind(helper), DefKind::Function);
    assert_eq!(symbols.kind(point), DefKind::Type);
    assert_eq!(symbols.kind(pi), DefKind::Constant);

    // 方法登记并链接到类型，构建静态 vtable
    let get_x = symbols
        .def_by_projection("lib.Point.get_x")
        .expect("method interned");
    assert_eq!(symbols.kind(get_x), DefKind::Method);
    assert_eq!(symbols.parent(get_x), Some(point));
    let vt = symbols.vtable(point);
    assert_eq!(vt.len(), 2);
    assert!(vt.iter().any(|(n, d)| n == "get_x" && *d == get_x));
}

#[test]
fn register_is_idempotent_for_symbols() {
    let mut registry = ModuleRegistry::new();
    let mut lib = ModuleInfo::new("lib".to_string(), ModuleSource::User);
    lib.add_export(export("helper", "lib.helper", ExportKind::Function));
    registry.register(lib.clone());
    registry.register(lib);
    // 重复注册不产生重复 DefId
    assert_eq!(
        registry
            .symbols()
            .def_by_projection("lib.helper")
            .map(|d| d.0),
        Some(0)
    );
    assert_eq!(registry.symbols().len(), 1);
}

#[test]
fn with_std_interns_std_exports() {
    let registry = ModuleRegistry::with_std();
    // std.io.println 应被 intern 为函数
    let println = registry.symbols().def_by_projection("std.io.println");
    assert!(println.is_some(), "std.io.println interned");
    assert_eq!(registry.symbols().kind(println.unwrap()), DefKind::Function);
}
