//! 高阶类型参数（构造器变量）调用路径测试 — WBS 3.5 / RFC-010 元类型层级
//!
//! RFC-010 §元类型层级：`Type0` 是日常类型、`Type1` 是类型构造器（`List`、`Box`）、
//! `Type2+` 是高阶构造器。`(T: Type) -> Type` 声明的参数是**构造器变量**，在类型体
//! 的应用头部出现（`F(A)`），调用侧从实参类型的头部解出真实构造器。
//!
//! 覆盖：
//! - 3.5.1 推断传类型实参：`Holder(Box(1))` / `Holder([1, 2])` 从实参类型头部解出
//! - 3.5.2 显式类型实参：`Holder(Box, Int)(Box(1))` 与 `probe(Box, Int)(7)`
//!
//! 本节此前只有文档注释、**零个用例**（等于没有覆盖）：`(T: Type) -> Type` 的头部重绑
//! 是哪一行实现的、去掉会不会红，都无从核。现在按「结构层判据」补齐——头部重绑的
//! 唯一实现在 `types::substitute::ctor_head_map` + `substitute_ctor_heads`，
//! 由 `apply_params` 的第 4 步调用；用例直接钉住这三位一体。

use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::mono::{
    instantiate_struct, ParamSlot, Shape, StructBody, StructFieldInfo,
};
use crate::frontend::core::types::{MonoType, StructType};
use std::collections::HashMap;

/// 构造器变量的实参：`Vec`（平路径的构造器名，不是实例化后的 `Vec(Int)`）。
fn ctor_arg(name: &str) -> MonoType {
    MonoType::TypeRef(Nominal::flat(name).expect("构造器名必须是合法裸名"))
}

/// 字段模板：`inner: F(Int)` —— 构造器变量出现在**应用头部**。
fn holder_template() -> StructType {
    let body = StructBody::new(
        vec![ParamSlot::Type("F".to_string())],
        vec![StructFieldInfo {
            name: "inner".to_string(),
            // `F(Int)`：头部是变量 F，实参是内置类型 Int
            ty: MonoType::Generic {
                name: Nominal::flat("F").expect("构造器变量名必须是合法裸名"),
                args: vec![MonoType::Int(64)],
            },
            quantity: None,
            is_mut: false,
            has_default: false,
        }],
        HashMap::new(),
        vec![],
    );
    StructType::new(
        Nominal::flat("Holder").expect("合法裸名"),
        Vec::new(),
        std::sync::Arc::new(body),
        Shape::Nominal,
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// 头部重绑：形参 `F` 绑定到实参的**构造器名**，不是同位类型替换
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_instantiate_struct_rebinds_ctor_variable_head() {
    // Arrange — `Holder: (F: Type) -> Type = { inner: F(Int) }`
    let tmpl = holder_template();

    // Act — `Holder(Vec)`
    let inst = instantiate_struct(&tmpl, &[ctor_arg("Vec")]);

    // Assert — 头部 F 换成构造器名 Vec，实参 Int 保留
    match &inst.fields()[0].ty {
        MonoType::Generic { name, args } => {
            assert_eq!(
                name.bare(),
                "Vec",
                "构造器变量所在的**应用头部**必须被重绑为实参构造器名：这是第 4 步的唯一职责"
            );
            assert_eq!(args, &vec![MonoType::Int(64)], "头部重绑不得改动实参");
        }
        other => panic!("`F(Int)` 实例化后仍应是构造器应用，实际是 {other:?}"),
    }
}

#[test]
fn test_instantiate_struct_keeps_head_when_arg_is_not_ctor() {
    // Arrange — 实参是**具体类型**（`Int(64)`），不是构造器名
    let tmpl = holder_template();

    // Act
    let inst = instantiate_struct(&tmpl, &[MonoType::Int(64)]);

    // Assert — 头部不被压成 `Int`：`ctor_head_name` 只认平路径的构造器名
    match &inst.fields()[0].ty {
        MonoType::Generic { name, .. } => assert_eq!(
            name.bare(),
            "F",
            "实参不是构造器名时头部必须原样保留——凭空重绑会把 F(Int) 误判成具体类型"
        ),
        other => panic!("头部应保留为 F，实际是 {other:?}"),
    }
}

#[test]
fn test_ctor_head_map_binds_only_bare_ctor_names() {
    // Arrange — 平路径构造器名 / 模块限定名 / 具体实例三种实参
    let names = vec!["F".to_string(), "G".to_string(), "H".to_string()];
    let args = vec![
        ctor_arg("Vec"),
        MonoType::TypeRef(Nominal::item("std", "Box").expect("模块限定名必须是合法身份")),
        MonoType::Int(64),
    ];

    // Act
    let map = crate::frontend::core::types::substitute::ctor_head_map(&names, &args);

    // Assert — 只有平路径构造器名入表；模块限定名与具体类型不入表（D64：带模块的
    // TypeRef 是具体名义类型，按名改头部会把身份压成裸名）
    assert_eq!(
        map.len(),
        1,
        "只有平路径构造器名参与头部重绑，实际表：{map:?}"
    );
    assert_eq!(
        map.get("F").map(String::as_str),
        Some("Vec"),
        "F 应绑定到 Vec"
    );
    assert!(
        !map.contains_key("G"),
        "模块限定的 TypeRef 不得参与头部重绑"
    );
    assert!(!map.contains_key("H"), "具体类型实参不得参与头部重绑");
}

#[test]
fn test_apply_params_const_slot_binds_like_type_slot() {
    // Arrange — const 槽与 type 槽同列同序：`Wrap: (N: Int) -> Type = { v: N }`
    // 只是表示层事实（N 出现在字段类型里属于构造性写法，用于钉住「两段同法绑定」）
    let body = StructBody::new(
        vec![ParamSlot::Const("N".to_string())],
        vec![StructFieldInfo {
            name: "v".to_string(),
            ty: MonoType::TypeRef(Nominal::flat("N").expect("合法裸名")),
            quantity: None,
            is_mut: false,
            has_default: false,
        }],
        HashMap::new(),
        vec![],
    );

    // Act
    let fields = crate::frontend::core::types::mono::apply_params(&body, &[MonoType::Int(32)]);

    // Assert — const 槽同样进绑定表（不另设分支），按名替换生效
    assert_eq!(
        fields[0].ty,
        MonoType::Int(32),
        "const 槽与 type 槽同法绑定：分两套口径会让段界漂移"
    );
}
