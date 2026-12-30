//! `resolver.rs` 的单元测试（自源文件中 `mod tests` 迁出）

use super::*;
use crate::frontend::core::types::identity::DefKind;

fn ctx() -> (
    std::cell::RefCell<SymbolTable>,
    ModuleRegistry,
    HashMap<String, String>,
) {
    let mut symbols = SymbolTable::new();
    // 本文件 lib 的顶层绑定与方法
    symbols.intern(DefPath::item("lib", "helper"), DefKind::Function);
    symbols.intern_method(DefPath::method("lib", "Point", "get_x"));
    // std 导出
    symbols.intern(DefPath::item("std.io", "println"), DefKind::Function);
    symbols.intern(DefPath::item("std.math.geometry", "foo"), DefKind::Function);
    // 另一用户模块的导出（供跨文件命名空间解析）
    symbols.intern(DefPath::item("other", "helper"), DefKind::Function);

    let registry = ModuleRegistry::with_std();

    let mut user_namespaces = HashMap::new();
    user_namespaces.insert("lib".to_string(), "lib".to_string());
    user_namespaces.insert("geometry".to_string(), "std.math.geometry".to_string());
    user_namespaces.insert("other".to_string(), "other".to_string());

    (std::cell::RefCell::new(symbols), registry, user_namespaces)
}

#[test]
fn namespace_detection() {
    let (symbols, registry, un) = ctx();
    let r = Resolver::new(symbols.borrow(), &registry, "lib", &un);
    assert!(r.is_namespace("std"));
    assert!(r.is_namespace("io")); // std 子模块
    assert!(r.is_namespace("lib")); // 用户模块别名
    assert!(r.is_namespace("geometry"));
    assert!(!r.is_namespace("helper")); // 普通函数名
    assert!(!r.is_namespace("Point"));
}

#[test]
fn resolve_std_paths() {
    let (symbols, registry, un) = ctx();
    let r = Resolver::new(symbols.borrow(), &registry, "lib", &un);
    assert_eq!(
        r.resolve_namespace("std", &["io", "println"]),
        "std.io.println"
    );
    assert_eq!(r.resolve_namespace("io", &["println"]), "std.io.println");
    assert_eq!(
        r.resolve_namespace("geometry", &["foo"]),
        "std.math.geometry.foo"
    );
}

#[test]
fn resolve_namespace_to_def() {
    let (symbols, registry, un) = ctx();
    let r = Resolver::new(symbols.borrow(), &registry, "lib", &un);
    let d = r
        .resolve_namespace_def("io", &["println"])
        .expect("interned");
    assert_eq!(symbols.borrow().name(d), "std.io.println");
    // 跨文件用户模块命名空间
    let d2 = r
        .resolve_namespace_def("other", &["helper"])
        .expect("interned");
    assert_eq!(symbols.borrow().name(d2), "other.helper");
    // 未登记 → None（解析失败可在编译期报错，而非运行时 function not found）
    assert!(r.resolve_namespace_def("io", &["nope"]).is_none());
}

#[test]
fn resolve_local_and_method() {
    let (symbols, registry, un) = ctx();
    let r = Resolver::new(symbols.borrow(), &registry, "lib", &un);
    let helper = r.resolve_local("helper").expect("local fn");
    assert_eq!(symbols.borrow().name(helper), "lib.helper");
    let get_x = r.resolve_method("Point", "get_x").expect("method");
    assert_eq!(symbols.borrow().name(get_x), "lib.Point.get_x");
    assert_eq!(symbols.borrow().kind(get_x), DefKind::Method);
    // 不存在的方法
    assert!(r.resolve_method("Point", "get_y").is_none());
    assert!(r.resolve_local("missing").is_none());
}

#[test]
fn bare_prefix_falls_back_to_direct_qualify() {
    let (symbols, registry, un) = ctx();
    let r = Resolver::new(symbols.borrow(), &registry, "lib", &un);
    // 非命名空间头视为模块/类型前缀直接限定（与 extract_namespace_path else 分支一致）
    assert_eq!(r.resolve_namespace("Point", &["get_x"]), "Point.get_x");
}
