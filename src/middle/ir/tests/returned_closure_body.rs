//! #600 判据：返回闭包时**闭包体最后表达式**有确定类型，`make()(2)` 的 `Fn` 返回与
//! `CallDyn` 链可核对。
//!
//! 判据形态：走与快照同一套真实生成序列（lex → parse → typecheck → lower）后直驱读 IR，
//! 逐条核对闭包体尾 `Ret` 的值类型、`MakeClosure` dst 的函数值类型、`CallDyn` 两端类型。
//!
//! # 门依据（coding-rules 第七部分）
//!
//! **条款门**：RFC-010a 规则①——函数体的值 = 尾表达式，闭包体最后表达式就是该函数的
//! 值，其类型必须落表；RFC-039 D20——调用点结果类型是 sema 按 `PlanId` 落表的事实，
//! 值与指令结果必须一致。
//!
//! **病史门**：AOT 批次 5.1 实测红态——`make: () -> ((Int) -> Int) = () => (x) => x + 1`
//! 的 `closure_0` 函数体值类型是显式未知（`TypeRef("?")`），AOT 按不支持类型带位置拒绝；
//! curry 包装层（`() -> (Int) -> Int`）的 `MakeClosure` dst 同样未知（issue #600）。
//!
//! 边界：闭包体里**调用的结果类型**仍归 sema 的调用点事实（#593 面）；本文件只钉
//! 「体尾表达式 / 形参 / upvalue 的类型由 lowering 的声明事实补齐」这一面。捕获外部值的
//! 闭包在 AOT 侧仍属阶段 2 的拒绝面（环境指针），本文件只核对 IR 类型事实。

use crate::frontend::core::sema::MonoType;
use crate::middle::ir::ir::{ConstValue, FunctionIR, Instruction, ModuleIR, Operand};

use super::support::compile_ir;

/// 模块里名为 `name` 的函数（闭包体与 curry 层也是模块函数）。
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

/// 函数体里每条 `MakeClosure` 的（目标函数名, dst 值类型）。
fn make_closure_types(function: &FunctionIR) -> Vec<(String, MonoType)> {
    let values = function.values();
    function
        .all_instructions()
        .filter_map(|instruction| match instruction {
            Instruction::MakeClosure {
                dst: Operand::Value(dst),
                func,
                ..
            } => Some((func.clone(), values[dst.0 as usize].ty.clone())),
            _ => None,
        })
        .collect()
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

/// 函数体里 `Ret { value: Some(Value) }` 的取值类型（闭包体的最后表达式）。
fn ret_value_types(function: &FunctionIR) -> Vec<MonoType> {
    let values = function.values();
    function
        .all_instructions()
        .filter_map(|instruction| match instruction {
            Instruction::Ret {
                value: Some(Operand::Value(id)),
                ..
            } => Some(values[id.0 as usize].ty.clone()),
            _ => None,
        })
        .collect()
}

/// 函数体里是否有按名调用 `name` 的静态 `Call`。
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
fn test_returned_closure_body_tail_expression_typed() {
    // Arrange：括号返回位声明的返回闭包，闭包体最后表达式是 `x + 1`（issue #600 的最小形态）。
    let source = r#"
use std.assert

make: () -> ((Int) -> Int) = () => (x) => x + 1

main: () -> Void = {
    assert.assert(make()(2) == 3, "make()(2) == 3")
}
main()
"#;

    // Act
    let ir = compile_ir(source);

    // Assert：闭包函数签名与体尾值都必须是 Int——AOT 读的就是这张值表。
    let make = function(&ir, "make");
    let closure = function(&ir, "closure_0");
    assert_eq!(
        make.return_type,
        fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
        "make 的返回位必须是返回闭包的 Fn 类型"
    );
    assert_eq!(
        closure.params,
        vec![MonoType::Int(64)],
        "closure_0 的形参类型来自声明（Int）"
    );
    assert_eq!(
        closure.return_type,
        MonoType::Int(64),
        "closure_0 的返回位由声明给出（Int）"
    );
    assert_eq!(
        ret_value_types(closure),
        vec![MonoType::Int(64)],
        "closure_0 体尾表达式的类型必须落表（不能是显式未知）"
    );
    assert_eq!(
        make_closure_types(make),
        vec![(
            "closure_0".to_string(),
            fn_type(vec![MonoType::Int(64)], MonoType::Int(64))
        )],
        "make 的 MakeClosure dst 必须是返回闭包的函数值类型"
    );

    // Assert：调用点 make()(2)——第一次是按名 Call（make 是声明函数），第二次是 CallDyn。
    let main = function(&ir, "main");
    assert!(
        has_static_call(main, "make"),
        "make 是模块函数，调用点必须是静态 Call（不走函数值物化）"
    );
    assert_eq!(
        call_dyn_types(main),
        vec![(
            fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
            MonoType::Int(64)
        )],
        "make()(2) 的 CallDyn 必须是被调值 Fn{{Int,Int}}、结果 Int"
    );
}

#[test]
fn test_bare_chain_returned_closure_value_typed() {
    // Arrange：curry 链（`() -> (Int) -> Int`）的返回闭包——最外层的零参值层在此
    // 收束为「返回函数值」（与括号返回同义），包装层不再多造一层零参函数。
    let source = r#"
use std.assert

make: () -> (Int) -> Int = { (x) => x + 1 }

main: () -> Void = {
    assert.assert(make()(2) == 3, "make()(2) == 3")
}
main()
"#;

    // Act
    let ir = compile_ir(source);

    // Assert：make 的体直接物化返回闭包，dst 类型 = Fn(Int) -> Int。
    let make = function(&ir, "make");
    assert_eq!(
        make.params,
        Vec::<MonoType>::new(),
        "零参值层的 make 没有运行期形参"
    );
    assert_eq!(
        make.return_type,
        fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
        "make 的返回位是返回闭包的 Fn 类型"
    );
    assert_eq!(
        make_closure_types(make),
        vec![(
            "closure_0".to_string(),
            fn_type(vec![MonoType::Int(64)], MonoType::Int(64))
        )],
        "make 的 MakeClosure dst 必须是返回闭包的函数值类型"
    );
    assert!(
        ir.functions
            .iter()
            .all(|function| function.name != "__make_l0"),
        "零参值层收束后不再生成多余包装层；实际函数表 = {:?}",
        ir.functions
            .iter()
            .map(|function| function.name.as_str())
            .collect::<Vec<_>>()
    );

    // Assert：闭包体（closure_0）与调用链同样定型。
    let closure = function(&ir, "closure_0");
    assert_eq!(
        ret_value_types(closure),
        vec![MonoType::Int(64)],
        "closure_0 体尾表达式的类型必须落表"
    );
    let main = function(&ir, "main");
    assert_eq!(
        call_dyn_types(main),
        vec![(
            fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
            MonoType::Int(64)
        )],
        "make()(2) 的 CallDyn 两端类型必须可核对"
    );
}

#[test]
fn test_curried_returned_closure_wrapper_typed() {
    // Arrange：真正的柯里函数（外层有形参）——包装层 `MakeClosure` 的 dst 类型必须
    // 与内层签名逐项一致（#600 的另一条面）。
    let source = r#"
use std.assert

add2: (a: Int) -> (b: Int) -> Int = { a + b }

main: () -> Void = {
    assert.assert(add2(1)(2) == 3, "add2(1)(2) == 3")
}
main()
"#;

    // Act
    let ir = compile_ir(source);

    // Assert：add2 返回的闭包值 = 内层签名（Int -> Int）。
    let add2 = function(&ir, "add2");
    let inner = function(&ir, "__add2_l0");
    assert_eq!(
        add2.return_type,
        fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
        "curry 包装层的返回位必须是 Fn(Int) -> Int"
    );
    assert_eq!(
        inner.params,
        vec![MonoType::Int(64)],
        "__add2_l0 的形参类型由声明给出（Int）"
    );
    assert_eq!(
        make_closure_types(add2),
        vec![(
            "__add2_l0".to_string(),
            fn_type(vec![MonoType::Int(64)], MonoType::Int(64))
        )],
        "包装层 MakeClosure dst 必须与内层签名逐项一致"
    );

    // Assert：调用点 add2(1) 得 Fn、再 (2) 得 Int。
    let main = function(&ir, "main");
    assert_eq!(
        call_dyn_types(main),
        vec![(
            fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
            MonoType::Int(64)
        )],
        "add2(1)(2) 的 CallDyn 两端类型必须可核对"
    );
}

#[test]
fn test_nested_returned_closure_body_typed() {
    // Arrange：返回的闭包再返回闭包（两层返回 `make()(2)(3)`）——内层体的 upvalue
    // 与形参都由外层闭包的声明类型定型。
    let source = r#"
use std.assert

make: () -> ((Int) -> ((Int) -> Int)) = () => (x) => (y) => x + y

main: () -> Void = {
    assert.assert(make()(2)(3) == 5, "make()(2)(3) == 5")
}
main()
"#;

    // Act
    let ir = compile_ir(source);

    // Assert：两层闭包体尾都是 Int；中间层返回 Fn(Int) -> Int。
    let outer = function(&ir, "closure_0");
    let inner = function(&ir, "closure_1");
    assert_eq!(
        outer.return_type,
        fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
        "中间层闭包必须返回 Fn(Int) -> Int"
    );
    assert_eq!(
        ret_value_types(outer),
        vec![fn_type(vec![MonoType::Int(64)], MonoType::Int(64))],
        "中间层闭包的体尾值类型 = 内层闭包的 Fn"
    );
    assert_eq!(
        inner.params,
        vec![MonoType::Int(64)],
        "内层闭包的形参类型来自声明（Int）"
    );
    assert_eq!(
        ret_value_types(inner),
        vec![MonoType::Int(64)],
        "内层闭包体尾（x + y）的类型必须落表"
    );

    // Assert：main 的两层间接调用——make()(2) 得 Fn，再 (3) 得 Int。
    let main = function(&ir, "main");
    assert_eq!(
        call_dyn_types(main),
        vec![
            (
                fn_type(
                    vec![MonoType::Int(64)],
                    fn_type(vec![MonoType::Int(64)], MonoType::Int(64))
                ),
                fn_type(vec![MonoType::Int(64)], MonoType::Int(64))
            ),
            (
                fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
                MonoType::Int(64)
            ),
        ],
        "make()(2)(3) 的两层 CallDyn 必须逐层给出 Fn / Int"
    );
}

#[test]
fn test_returned_closure_captured_param_typed() {
    // Arrange：返回的闭包捕获**函数形参**（`(x) => x + n`）——upvalue 的类型来自
    // 外层函数形参槽的声明类型，而不是 sema 的名字表。
    let source = r#"
use std.assert

make_adder: (n: Int) -> ((Int) -> Int) = (x) => x + n

main: () -> Void = {
    add5 = make_adder(5)
    assert.assert(add5(3) == 8, "add5(3) == 8")
}
main()
"#;

    // Act
    let ir = compile_ir(source);

    // Assert：捕获值类型已定型，闭包体尾因此是 Int。
    let closure = function(&ir, "closure_0");
    assert_eq!(
        closure.params,
        vec![MonoType::Int(64)],
        "closure_0 的形参类型来自声明（Int）"
    );
    assert_eq!(
        ret_value_types(closure),
        vec![MonoType::Int(64)],
        "捕获函数形参的闭包体尾（x + n）类型必须落表"
    );

    // Assert：调用点经由局部变量 add5 间接调用，被调值与结果都可核对。
    let main = function(&ir, "main");
    assert_eq!(
        call_dyn_types(main),
        vec![(
            fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
            MonoType::Int(64)
        )],
        "add5(3) 的 CallDyn 两端类型必须可核对"
    );
}
