//! #599 判据：局部 lambda 绑定的函数值化——提升函数返回位 + 调用点 CallDyn。
//!
//! 判据形态：走与快照同一套真实生成序列（lex → parse → typecheck → lower）后直驱读 IR，
//! 逐条核对提升后的 lambda 函数签名、`MakeClosure` 的目标、`CallDyn` 的被调值与结果类型。
//!
//! # 门依据（coding-rules 第七部分）
//!
//! **条款门**：RFC-010a 规则①——函数体的值 = 尾表达式，未注解 lambda 的返回位由体尾值
//! 给出；RFC-039 D20——调用点结果类型是 sema 按 `PlanId` 落表的事实，值与指令结果必须一致。
//! **病史门**：AOT 批次 5.1 实测红态——`f = (x: Int) => x + 1; f(2)` 被 lower 提升成
//! `return_type=Void` 的具名函数、调用是按名 `Call`，而 dst 值表是 Int，AOT 报
//! 「ValueId type Int disagrees with instruction result Void」（issue #599）。
//!
//! 边界：带 `Fn` 注解的局部 lambda 绑定由注解给出返回位，保持静态 `Call` 契约，
//! 不在本条判据内（`f: (x: Int) -> Int = (x) => x + 1`）。

use crate::frontend::core::sema::MonoType;
use crate::middle::ir::ir::{ConstValue, FunctionIR, Instruction, ModuleIR, Operand};

use super::support::compile_ir;

/// 模块里名为 `name` 的函数（提升后的局部 lambda 也是模块函数）。
fn function<'a>(
    ir: &'a ModuleIR,
    name: &str,
) -> &'a FunctionIR {
    ir.functions
        .iter()
        .find(|function| function.name == name)
        .unwrap_or_else(|| {
            panic!(
                "模块必须生成函数 {name}；实际函数表 = {:?}",
                ir.functions
                    .iter()
                    .map(|function| function.name.as_str())
                    .collect::<Vec<_>>()
            )
        })
}

/// 函数体里第一项 `MakeClosure` 的目标名（局部 lambda 绑定的物化点）。
fn closure_target(function: &FunctionIR) -> String {
    function
        .all_instructions()
        .find_map(|instruction| match instruction {
            Instruction::MakeClosure { func, .. } => Some(func.clone()),
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!(
                "{} 必须物化函数值（MakeClosure）：{function:?}",
                function.name
            )
        })
}

/// 函数体里每条 `CallDyn` 的（被调值类型, 结果类型）。
fn call_dyn_types(function: &FunctionIR) -> Vec<(MonoType, MonoType)> {
    let values = function.values();
    function
        .all_instructions()
        .filter_map(|instruction| match instruction {
            Instruction::CallDyn {
                dst: Some(Operand::Value(dst)),
                func: Operand::Value(func),
                ..
            } => Some((
                values[func.0 as usize].ty.clone(),
                values[dst.0 as usize].ty.clone(),
            )),
            _ => None,
        })
        .collect()
}

/// 函数体里每条 `CallDyn` 的被调值类型（结果类型另有 [`call_dyn_types`]）。
fn call_dyn_callee_types(function: &FunctionIR) -> Vec<MonoType> {
    call_dyn_types(function)
        .into_iter()
        .map(|(callee, _)| callee)
        .collect()
}

/// 函数体内是否有按名调用 `name` 的静态 `Call`。
fn has_static_call(
    function: &FunctionIR,
    name: &str,
) -> bool {
    function.all_instructions().any(|instruction| {
        matches!(
            instruction,
            Instruction::Call {
                func: Operand::Const(ConstValue::String(callee)),
                ..
            } if callee == name
        )
    })
}

fn fn_type(
    params: Vec<MonoType>,
    return_type: MonoType,
) -> MonoType {
    MonoType::Fn {
        params,
        return_type: Box::new(return_type),
    }
}

#[test]
fn test_local_lambda_binding_call_is_call_dyn_with_fn_value() {
    // Arrange：未注解的局部 lambda 绑定 + 直接调用（issue #599 的最小形态）。
    let source = r#"
use std.assert

main: () -> Void = {
    f = (x: Int) => x + 1
    assert.assert(f(2) == 3, "f(2) == 3")
}
main()
"#;
    let ir = compile_ir(source);

    // Act
    let main = function(&ir, "main");
    let lifted = function(&ir, &closure_target(main));
    let call_dyn = call_dyn_types(main);

    // Assert
    assert_eq!(
        lifted.params,
        vec![MonoType::Int(64)],
        "提升后的 lambda 形参位必须取声明形参（{}）",
        lifted.name
    );
    assert_eq!(
        lifted.return_type,
        MonoType::Int(64),
        "提升后的 lambda 返回位必须取体尾值类型（RFC-010a 规则①），实际 = {:?}",
        lifted.return_type
    );
    assert!(
        main.locals()
            .iter()
            .any(|slot| slot.name.as_deref() == Some("f")),
        "局部 lambda 绑定必须物化为具名局部槽（函数值的落点）：{:?}",
        main.locals()
            .iter()
            .map(|slot| slot.name.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        call_dyn,
        vec![(
            fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
            MonoType::Int(64)
        )],
        "调用必须是 CallDyn，被调值带具体 Fn（AOT 逐项核对形参与返回位），结果类型与 sema 调用点事实一致"
    );
    assert!(
        !has_static_call(main, "f"),
        "局部 lambda 绑定的调用不得退化为按名 Call：{main:?}"
    );
}

#[test]
fn test_local_lambda_binding_value_passes_as_fn_argument() {
    // Arrange：局部 lambda 绑定作实参传给高阶函数（形参位是 Fn）。
    let source = r#"
use std.assert

apply: (h: (x: Int) -> Int, x: Int) -> Int = h(x)

main: () -> Void = {
    f = (x: Int) => x + 2
    assert.assert(apply(f, 4) == 6, "local lambda value as argument")
}
main()
"#;
    let ir = compile_ir(source);

    // Act
    let main = function(&ir, "main");
    let lifted = function(&ir, &closure_target(main));
    let argument_types: Vec<MonoType> = main
        .all_instructions()
        .find_map(|instruction| match instruction {
            Instruction::Call {
                func: Operand::Const(ConstValue::String(callee)),
                args,
                ..
            } if callee == "apply" => Some(
                args.iter()
                    .map(|arg| match arg {
                        Operand::Value(id) => main.values()[id.0 as usize].ty.clone(),
                        other => panic!("apply 的实参必须是 SSA 值，实际 = {other:?}"),
                    })
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .unwrap_or_else(|| panic!("必须生成对高阶函数 apply 的调用：{main:?}"));

    // Assert
    assert_eq!(
        lifted.return_type,
        MonoType::Int(64),
        "提升后的 lambda 返回位必须正确（{}）",
        lifted.name
    );
    assert_eq!(
        argument_types,
        vec![
            fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
            MonoType::Int(64)
        ],
        "作实参的局部 lambda 值必须带具体 Fn 类型（否则 AOT 无法核对 CallDyn 契约）"
    );
}

#[test]
fn test_local_lambda_binding_nested_call_keeps_call_dyn_and_fn_types() {
    // Arrange：两个局部 lambda 绑定 + 嵌套调用 f(g(3))。
    let source = r#"
use std.assert

main: () -> Void = {
    f = (x: Int) => x + 1
    g = (x: Int) => x * 2
    assert.assert(f(g(3)) == 7, "nested local lambda calls")
}
main()
"#;
    let ir = compile_ir(source);

    // Act
    let main = function(&ir, "main");
    let call_dyn = call_dyn_types(main);

    // Assert
    assert_eq!(
        call_dyn.len(),
        2,
        "嵌套调用必须逐层走 CallDyn（外 f 内 g），实际 = {call_dyn:?}"
    );
    for (callee_type, result_type) in &call_dyn {
        assert_eq!(
            callee_type,
            &fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
            "每层 CallDyn 的被调值都必须是具体 Fn 类型，实际 = {callee_type:?}"
        );
        assert_eq!(
            result_type,
            &MonoType::Int(64),
            "每层 CallDyn 的结果类型必须与调用点 sema 事实一致，实际 = {result_type:?}"
        );
    }
    assert!(
        !has_static_call(main, "f") && !has_static_call(main, "g"),
        "局部 lambda 绑定的嵌套调用不得退化为按名 Call：{main:?}"
    );
}

#[test]
fn test_local_lambda_binding_inside_lambda_body_is_materialized() {
    // Arrange：外层局部 lambda 的体内再绑定一个局部 lambda（作用域嵌套形态）。
    let source = r#"
use std.assert

main: () -> Void = {
    f = () => {
        inner = (x: Int) => x + 1
        inner(2)
    }
    assert.assert(f() == 3, "lambda in lambda body")
}
main()
"#;
    let ir = compile_ir(source);

    // Act：外层（main 的 f）与内层（f 的 inner）各一次物化与 CallDyn。
    let main = function(&ir, "main");
    let outer = function(&ir, &closure_target(main));
    let inner = function(&ir, &closure_target(outer));

    // Assert：嵌套作用域里的绑定同样是函数值绑定（物化到本帧局部槽 + CallDyn）。
    assert!(
        main.locals()
            .iter()
            .any(|slot| slot.name.as_deref() == Some("f")),
        "外层 lambda 绑定必须在 main 的帧里物化为具名槽：{:?}",
        main.locals()
            .iter()
            .map(|slot| slot.name.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        inner.params,
        vec![MonoType::Int(64)],
        "内层 lambda 的形参位必须取声明形参，实际 = {:?}",
        inner.params
    );
    assert_eq!(
        inner.return_type,
        MonoType::Int(64),
        "内层 lambda 的返回位必须取体尾值类型，实际 = {:?}",
        inner.return_type
    );
    assert_eq!(
        call_dyn_callee_types(outer),
        vec![fn_type(vec![MonoType::Int(64)], MonoType::Int(64))],
        "内层 lambda 的调用必须走 CallDyn，被调值是 Fn{{[Int], Int}}"
    );
    assert!(
        !has_static_call(outer, "inner"),
        "内层 lambda 绑定的调用不得退化为按名 Call：{outer:?}"
    );
    // 外层 f 的返回位与调用链结果类型停在显式未知：嵌套 lambda 体内的调用结果
    // 类型不在 sema 落表面（#600 的闭包体类型缺口），本条只钉 #599 的物化面。
}
