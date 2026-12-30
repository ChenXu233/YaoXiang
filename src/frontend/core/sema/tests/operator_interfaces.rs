//! `operator_interfaces.rs` 的单元测试（自源文件中 `mod tests` 迁出）

use super::*;

fn registry_with_natives() -> TypeEnvironment {
    let mut env = TypeEnvironment::new();
    register_interface_defs(&mut env);
    register_native_entries(&mut env);
    env
}

#[test]
fn native_arithmetic_matrix_queryable() {
    let env = registry_with_natives();
    let r = &env.interface_impl_registry;

    // 同型
    let (e, o) = query_prefix(r, "Add", &[MonoType::Int(64), MonoType::Int(64)]).unwrap();
    assert!(e.native);
    assert_eq!(o, vec![MonoType::Int(64)]);

    // 混合：结果恒 Float（O 显式）
    let (_, o) = query_prefix(r, "Add", &[MonoType::Int(64), MonoType::Float(64)]).unwrap();
    assert_eq!(o, vec![MonoType::Float(64)]);
    let (_, o) = query_prefix(r, "Multiply", &[MonoType::Float(64), MonoType::Int(64)]).unwrap();
    assert_eq!(o, vec![MonoType::Float(64)]);

    // 字符串拼接
    let (_, o) = query_prefix(
        r,
        "Add",
        &[MonoType::make_string(), MonoType::make_string()],
    )
    .unwrap();
    assert_eq!(o, vec![MonoType::make_string()]);

    // 未登记组合
    assert!(query_prefix(r, "Add", &[MonoType::make_string(), MonoType::Int(64)]).is_none());
    assert!(query_prefix(
        r,
        "Subtract",
        &[MonoType::make_string(), MonoType::make_string()]
    )
    .is_none());
}

#[test]
fn nominal_entries_match_across_representations() {
    // 登记侧 TypeRef("Point") 与查询侧 Struct(Point) 名义相同应命中
    let point_struct = MonoType::Struct(empty_struct("Point", Vec::new()));
    assert!(args_compatible(
        &MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("Point")))
                .expect("type name must be bare and non-empty")
        ),
        &point_struct
    ));
    // Generic 递归：List(Int) vs List(Int)
    let li = |t: MonoType| MonoType::Generic {
        name: Nominal::flat(AsRef::<str>::as_ref(&("List")))
            .expect("type name must be bare and non-empty"),
        args: vec![t],
    };
    assert!(args_compatible(
        &li(MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("Point")))
                .expect("type name must be bare and non-empty")
        )),
        &li(point_struct),
    ));
    // 名字不同不命中
    assert!(!args_compatible(
        &MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("Point")))
                .expect("type name must be bare and non-empty")
        ),
        &MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("Vec")))
                .expect("type name must be bare and non-empty")
        ),
    ));
}

#[test]
fn interface_defs_registered_for_routing() {
    let env = registry_with_natives();
    for name in [
        "Add", "Subtract", "Multiply", "Divide", "Modulo", "Equal", "Index",
    ] {
        assert!(env.has_generic_def(name), "{name} 应注册为接口构造器");
    }
}
