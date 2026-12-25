//! 类型位点式调用后的常量表达式续接（SPEC syntax §1.6.4，RFC-027 类型级常量表达式）。
//!
//! 病史门：`Array(Int, foo.bar(1) + 2)` 曾因点式调用只续接 BP_CALL 后缀，
//! 把 `+ 2` 留给外层报 E0010 expected RParen found Plus；点式调用完成后
//! 须按 `allow_const_expr && type_position_expr_continues` 从 Call 结果继续
//! Pratt，且 `x: std.ownership.LocalShared(Int) = value` 不得吞掉 `=`。

use crate::ast::{BinOp, Expr, StmtKind, Type};
use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::{parse, parse_expression};

/// 取出 `Array(Int, <expr>)` 的长度实参表达式。
fn array_len_expr(annotation: &Type) -> &Expr {
    let Type::Generic { name, args, .. } = annotation else {
        panic!("Expected Type::Generic, got: {annotation:?}");
    };
    assert_eq!(name, "Array", "顶层注解应为 Array 泛型，实际: {name}");
    assert_eq!(args.len(), 2, "Array 应有两个实参，实际: {args:?}");
    let Type::ConstExpr(expr) = &args[1] else {
        panic!("长度实参应是 Type::ConstExpr，实际: {:?}", args[1]);
    };
    expr
}

#[test]
fn test_type_position_qualified_call_continues_plus_expression() {
    // Arrange
    let source = "f: Array(Int, foo.bar(1) + 2) = []";
    let tokens = tokenize(source).expect("tokenize failed");

    // Act
    let result = parse(&tokens);

    // Assert
    assert!(
        !result.has_errors,
        "点式调用后的 +2 必须作为类型实参续接，不应报 E0010: {:?}",
        result.errors
    );
    let Some(StmtKind::Assign {
        type_annotation: Some(annotation),
        value: Some(_),
        ..
    }) = result.module.items.first().map(|stmt| &stmt.kind)
    else {
        panic!(
            "应是带类型注解与初始化器的绑定，实际: {:?}",
            result.module.items
        );
    };
    let expr = array_len_expr(annotation);
    assert!(
        matches!(
            expr,
            Expr::BinOp { op: BinOp::Add, left, right, .. }
                if matches!(left.as_ref(), Expr::Call { .. })
                    && matches!(right.as_ref(), Expr::Lit(..))
        ),
        "foo.bar(1) + 2 应解析为「Call + 字面量」的加法，实际: {expr:?}"
    );
}

#[test]
fn test_type_position_qualified_call_continuation_respects_precedence() {
    // Arrange
    let source = "f: Array(Int, foo.bar(1) + 2 * 3) = []";
    let tokens = tokenize(source).expect("tokenize failed");

    // Act
    let result = parse(&tokens);

    // Assert
    assert!(
        !result.has_errors,
        "类型位常量表达式应可解析: {:?}",
        result.errors
    );
    let Some(StmtKind::Assign {
        type_annotation: Some(annotation),
        ..
    }) = result.module.items.first().map(|stmt| &stmt.kind)
    else {
        panic!("应是带类型注解的绑定，实际: {:?}", result.module.items);
    };
    let expr = array_len_expr(annotation);
    assert!(
        matches!(
            expr,
            Expr::BinOp { op: BinOp::Add, right, .. }
                if matches!(right.as_ref(), Expr::BinOp { op: BinOp::Mul, .. })
        ),
        "续接必须走同一 Pratt 优先级：+2*3 应为加法右侧嵌乘法，实际: {expr:?}"
    );
}

#[test]
fn test_type_position_qualified_call_keeps_binding_initializer() {
    // Arrange
    let source = "x: std.ownership.LocalShared(Int) = value";
    let tokens = tokenize(source).expect("tokenize failed");

    // Act
    let result = parse(&tokens);

    // Assert
    assert!(
        !result.has_errors,
        "带初始化器的限定类型注解应可解析: {:?}",
        result.errors
    );
    let Some(StmtKind::Assign {
        type_annotation: Some(annotation),
        value: Some(value),
        ..
    }) = result.module.items.first().map(|stmt| &stmt.kind)
    else {
        panic!(
            "应是带类型注解与初始化器的绑定，实际: {:?}",
            result.module.items
        );
    };
    assert!(
        matches!(annotation, Type::ConstExpr(expr) if matches!(expr.as_ref(), Expr::Call { .. })),
        "注解应保留限定调用类型，实际: {annotation:?}"
    );
    assert!(
        matches!(value.as_ref(), Expr::Var(name, _) if name == "value"),
        "标注后的 = value 不得被类型位续接吞掉，实际初始化器: {value:?}"
    );
}

#[test]
fn test_cast_target_qualified_call_does_not_continue_constant_expression() {
    // Arrange
    let tokens = tokenize("x as std.ownership.LocalShared(Int) + 2").expect("tokenize failed");

    // Act
    let expr = parse_expression(&tokens).expect("cast expression should parse");

    // Assert
    assert!(
        matches!(
            &expr,
            Expr::BinOp { op: BinOp::Add, left, .. }
                if matches!(left.as_ref(), Expr::Cast { .. })
        ),
        "`as` 目标类型（allow_const_expr=false）不得吞掉值级 `+2`，实际: {expr:?}"
    );
}

#[test]
fn test_type_position_structured_argument_qualified_call_continues_plus_expression() {
    // Arrange: a structured type argument in a type-position dependent call followed by +2.
    let tokens = tokenize("f: Array(Int, foo.bar(List(Int)) + 2) = []").expect("tokenize failed");

    // Act
    let result = parse(&tokens);

    // Assert
    assert!(
        !result.has_errors,
        "结构化实参后的 +2 必须续接而不是报 E0010: {:?}",
        result.errors
    );
    let Some(StmtKind::Assign {
        type_annotation: Some(Type::Generic { name, args, .. }),
        value: Some(_),
        ..
    }) = result.module.items.first().map(|stmt| &stmt.kind)
    else {
        panic!(
            "应是带 Array 注解与初始化器的绑定，实际: {:?}",
            result.module.items
        );
    };
    assert_eq!(name, "Array", "顶层注解应为 Array 泛型，实际: {name}");
    let Type::ConstExpr(expr) = &args[1] else {
        panic!("结构化实参后的 +2 应为 ConstExpr，实际: {:?}", args[1]);
    };
    assert!(
        matches!(
            expr.as_ref(),
            Expr::BinOp { op: BinOp::Add, left, right, .. }
                if matches!(left.as_ref(), Expr::Call { .. })
                    && matches!(right.as_ref(), Expr::Lit(..))
        ),
        "foo.bar(List(Int)) + 2 应解析为 Call + 字面量，实际: {expr:?}"
    );
}

#[test]
fn test_type_position_structured_argument_qualified_call_consumes_field_suffix() {
    // Arrange: structured qualified type call followed by a field suffix and a binding initializer.
    let tokens =
        tokenize("x: std.ownership.LocalShared(List(Int)).foo = value").expect("tokenize failed");

    // Act
    let result = parse(&tokens);

    // Assert
    assert!(
        !result.has_errors,
        "结构化实参后的 .foo 后缀必须被消费而不是报 E0010: {:?}",
        result.errors
    );
    let Some(StmtKind::Assign {
        type_annotation: Some(Type::ConstExpr(expr)),
        value: Some(value),
        ..
    }) = result.module.items.first().map(|stmt| &stmt.kind)
    else {
        panic!(
            "应是带字段后缀注解与初始化器的绑定，实际: {:?}",
            result.module.items
        );
    };
    assert!(
        matches!(expr.as_ref(), Expr::FieldAccess { field, .. } if field == "foo"),
        "结构化限定调用后的 .foo 应形成 FieldAccess，实际: {expr:?}"
    );
    assert!(
        matches!(value.as_ref(), Expr::Var(name, _) if name == "value"),
        "标注后的 = value 不得被后缀/续接吞掉，实际初始化器: {value:?}"
    );
}

#[test]
fn test_cast_target_structured_argument_does_not_continue_constant_expression() {
    // Arrange: structured qualified type call as a cast target followed by a value-level +2.
    let tokens =
        tokenize("x as std.ownership.LocalShared(List(Int)) + 2").expect("tokenize failed");

    // Act
    let expr = parse_expression(&tokens).expect("cast expression should parse");

    // Assert
    assert!(
        matches!(
            &expr,
            Expr::BinOp { op: BinOp::Add, left, .. }
                if matches!(
                    left.as_ref(),
                    Expr::Cast { target_type: Type::Generic { name, .. }, .. }
                        if name == "std.ownership.LocalShared"
                )
        ),
        "结构化 `as` 目标不得吞掉值级 +2，实际: {expr:?}"
    );
}
