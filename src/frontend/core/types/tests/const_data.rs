//! 编译期常量数据测试 — 基于 RFC-011 §4；编译期 FFI 描述值（kind() 返回 None）基于 RFC-026 §1.1/1.2

use crate::frontend::core::types::{BinOp, ConstKind, ConstValue, ConstVarDef, UnOp};

#[test]
fn test_const_value_int_creation() {
    let v = ConstValue::Int(42);
    assert!(v.is_numeric());
    assert_eq!(v.kind(), Some(ConstKind::Int(None)));
    assert_eq!(format!("{}", v), "42");
}

#[test]
fn test_const_value_equality() {
    assert_ne!(ConstValue::Int(5), ConstValue::Float(5.0));
    assert_ne!(ConstValue::Int(5), ConstValue::Bool(true));
    let a = ConstValue::Float(f32::NAN);
    let b = ConstValue::Float(f32::NAN);
    assert_eq!(a, b);
}

#[test]
fn test_const_value_from_literal_name() {
    assert_eq!(
        ConstValue::from_literal_name("42"),
        Some(ConstValue::Int(42))
    );
    assert!(ConstValue::from_literal_name("3.14").is_some());
    assert_eq!(
        ConstValue::from_literal_name("true"),
        Some(ConstValue::Bool(true))
    );
    assert_eq!(
        ConstValue::from_literal_name("false"),
        Some(ConstValue::Bool(false))
    );
    assert_eq!(ConstValue::from_literal_name("hello"), None);
    assert_eq!(ConstValue::from_literal_name(""), None);
}

#[test]
fn test_const_value_is_valid_literal_name() {
    assert!(ConstValue::is_valid_literal_name("42"));
    assert!(ConstValue::is_valid_literal_name("3.14"));
    assert!(ConstValue::is_valid_literal_name("true"));
    assert!(!ConstValue::is_valid_literal_name("hello"));
}

#[test]
fn test_const_kind_matches() {
    assert!(ConstKind::Int(None).matches(&ConstValue::Int(5)));
    assert!(ConstKind::Bool.matches(&ConstValue::Bool(true)));
    assert!(!ConstKind::Int(None).matches(&ConstValue::Bool(true)));
}

#[test]
fn test_const_kind_type_name() {
    assert_eq!(ConstKind::Int(None).type_name(), "Int");
    assert_eq!(ConstKind::Bool.type_name(), "Bool");
    assert_eq!(ConstKind::Float(None).type_name(), "Float");
}

#[test]
fn test_const_var_def_new() {
    let def = ConstVarDef::new("N".to_string(), ConstKind::Int(None), 0);
    assert_eq!(def.name, "N");
    assert_eq!(def.kind, ConstKind::Int(None));
    assert_eq!(def.index, 0);
    assert_eq!(format!("{}", def), "N");
}

#[test]
fn test_bin_op_is_arithmetic() {
    assert!(BinOp::Add.is_arithmetic());
    assert!(BinOp::Sub.is_arithmetic());
    assert!(BinOp::Mul.is_arithmetic());
    assert!(BinOp::Div.is_arithmetic());
    assert!(BinOp::Mod.is_arithmetic());
    assert!(!BinOp::Eq.is_arithmetic());
}

#[test]
fn test_bin_op_is_comparison() {
    assert!(BinOp::Eq.is_comparison());
    assert!(BinOp::Ne.is_comparison());
    assert!(BinOp::Lt.is_comparison());
    assert!(!BinOp::Add.is_comparison());
}

#[test]
fn test_bin_op_is_logical() {
    assert!(BinOp::And.is_logical());
    assert!(BinOp::Or.is_logical());
    assert!(!BinOp::Add.is_logical());
}

#[test]
fn test_bin_op_is_bitwise() {
    assert!(BinOp::BitAnd.is_bitwise());
    assert!(BinOp::BitOr.is_bitwise());
    assert!(BinOp::BitXor.is_bitwise());
    assert!(BinOp::Shl.is_bitwise());
    assert!(BinOp::Shr.is_bitwise());
    assert!(!BinOp::Add.is_bitwise());
}

#[test]
fn test_const_expr_neg_int_literal_displays_by_value() {
    // Arrange：`-5` 的常量表达式形态 = UnOp::Neg 应用于 Int 字面量
    // （精化约束代入负字面量实参时的实际 AST 形态，issue #469 处 2b）
    let expr = crate::frontend::core::types::ConstExpr::UnOp {
        op: UnOp::Neg,
        expr: Box::new(crate::frontend::core::types::ConstExpr::Lit(
            ConstValue::Int(5),
        )),
    };

    // Act
    let rendered = format!("{expr}");

    // Assert：负号数值字面量按值打印，不按 AST 形态直印成 -(5)
    assert_eq!(
        rendered, "-5",
        "UnOp::Neg 应用于 Int 字面量必须按值打印（issue #469 处 2b 判据：-3 > 0 形态）"
    );
}

/// 编译期 FFI 描述值（LibraryRef / ExternRef，RFC-026 §1.1/1.2）不是 Const
/// 泛型值、没有值类型——kind() 返回 None，不是 panic。
///
/// 病史门：此函数曾对这两个变体 `todo!()`。
#[test]
fn test_kind_compile_time_ffi_variants_return_none() {
    // Arrange
    let library_ref = ConstValue::LibraryRef {
        mechanism: "Native".to_string(),
        lib: "sqlite3".to_string(),
    };
    let extern_ref = ConstValue::ExternRef {
        mechanism: "Native".to_string(),
        lib: "sqlite3".to_string(),
        symbol: "sqlite3_open".to_string(),
    };

    // Act & Assert
    assert_eq!(
        library_ref.kind(),
        None,
        "LibraryRef 是编译期描述值，必须没有值类型（None）"
    );
    assert_eq!(
        extern_ref.kind(),
        None,
        "ExternRef 是编译期描述值，必须没有值类型（None）"
    );
}
