//! #609 判据：Float 返回位函数与闭包体同模块时值表类型与指令结果一致。
//!
//! 规范来源：
//! - 04-ssa.md §值标识方式 / 07-equivalence-oracle 第二层：ValueInfo.ty 是 IR 值的
//!   **唯一**类型事实，后端按它核对指令结果；
//! - RFC-010a 规则①：函数体的值 = 尾表达式（闭包体同）。
//!
//! # 门依据（coding-rules 第七部分）
//!
//! **病史门**：issue #609——同一模块里 fdiv: (x: Float) -> Float 与闭包体
//! (x: Int) => x + 1 并存时，lower 的 Var 类型查询落到 sema 的**按名键控**
//! 局部类型表，x 在两处互相覆盖：值表给出与指令结果不符的类型（AOT 按 ValueId
//! 带位置拒绝；VM 不看值类型因此仍是绿的）。
//!
//! **证明门**：性质 =「值表类型与指令结果一致」。后端把 ValueInfo.ty 当类型证据
//! 消费，任何正确实现都必须成立，与实现选择无关；最便宜的观察点 = 直驱 lower
//! （lex → parse → typecheck → ir_gen）后的值表与指令本体。

use crate::frontend::core::sema::MonoType;
use crate::middle::ir::ir::{FunctionBody, FunctionIR, Instruction, ModuleIR, Operand, ValueInfo};

use super::support::compile_ir;

/// 显式未知（IR 的「信息不足」形态，不携带具体类型）。
fn is_explicit_unknown(ty: &MonoType) -> bool {
    matches!(ty, MonoType::TypeRef(name) if name == "?")
}

/// 按名取函数；缺失时点名现有函数表（夹具出问题可直接定位）。
fn function<'a>(
    ir: &'a ModuleIR,
    name: &str,
) -> &'a FunctionIR {
    ir.functions
        .iter()
        .find(|function| function.name == name)
        .unwrap_or_else(|| {
            panic!(
                "必须生成函数 {name}，实际函数表：{:?}",
                ir.functions
                    .iter()
                    .map(|function| function.name.as_str())
                    .collect::<Vec<_>>()
            )
        })
}

/// 函数体值表。
fn values_of(function: &FunctionIR) -> &[ValueInfo] {
    let FunctionBody::Code { values, .. } = &function.body else {
        panic!("夹具函数 {} 必须是 Code 体", function.name);
    };
    values
}

/// 操作数的类型证据：常量 / 帧前段形参槽 / 已定型值；其余返回 None
/// （「不知道」不是错，不参与比对）。
fn operand_type(
    operand: &Operand,
    function: &FunctionIR,
    values: &[ValueInfo],
    locals: &std::collections::HashMap<usize, MonoType>,
) -> Option<MonoType> {
    match operand {
        Operand::Const(constant) => constant.mono_type(),
        Operand::Value(id) => values
            .get(id.0 as usize)
            .filter(|info| !is_explicit_unknown(&info.ty))
            .map(|info| info.ty.clone()),
        Operand::Local(slot) => locals.get(slot).cloned(),
        Operand::Arg(index) => function.params.get(*index).cloned(),
        Operand::Global(_) => None,
    }
}

/// 值表与指令结果的逐条比对（#609 判据本体）。
///
/// 帧前段（形参槽）按 AOT 的口径视为入口块的隐式定义——本文件的夹具都是
/// 无 env 捕获的普通函数 / 闭包，形参槽 = 0..params.len()。只比对**能推出结果
/// 类型**的写入（Load / Move / 算术 / 取负 / 比较）；值表为显式未知时跳过
/// （信息不足 ≠ 不符）。
fn value_type_mismatches(function: &FunctionIR) -> Vec<String> {
    let FunctionBody::Code { blocks, values, .. } = &function.body else {
        return Vec::new();
    };
    let mut locals: std::collections::HashMap<usize, MonoType> = function
        .params
        .iter()
        .enumerate()
        .map(|(index, ty)| (index, ty.clone()))
        .collect();
    let mut mismatches = Vec::new();
    for block in blocks {
        for instruction in &block.instructions {
            let expected: Option<(&Operand, MonoType)> = match instruction {
                Instruction::Load { dst, src, .. } | Instruction::Move { dst, src, .. } => {
                    operand_type(src, function, values, &locals).map(|ty| (dst, ty))
                }
                Instruction::Add { dst, lhs, .. }
                | Instruction::Sub { dst, lhs, .. }
                | Instruction::Mul { dst, lhs, .. }
                | Instruction::Div { dst, lhs, .. }
                | Instruction::Mod { dst, lhs, .. } => {
                    operand_type(lhs, function, values, &locals).map(|ty| (dst, ty))
                }
                Instruction::Neg { dst, src, .. } => {
                    operand_type(src, function, values, &locals).map(|ty| (dst, ty))
                }
                Instruction::Not { dst, .. }
                | Instruction::Eq { dst, .. }
                | Instruction::Ne { dst, .. }
                | Instruction::Lt { dst, .. }
                | Instruction::Le { dst, .. }
                | Instruction::Gt { dst, .. }
                | Instruction::Ge { dst, .. } => Some((dst, MonoType::Bool)),
                _ => None,
            };
            let Some((dst, result_ty)) = expected else {
                continue;
            };
            match dst {
                Operand::Local(slot) => {
                    locals.insert(*slot, result_ty);
                }
                Operand::Value(id) => {
                    let info = values
                        .get(id.0 as usize)
                        .unwrap_or_else(|| panic!("值表缺少 ValueId({})", id.0));
                    if !is_explicit_unknown(&info.ty) && info.ty != result_ty {
                        mismatches.push(format!(
                            "fn {}: ValueId({}) 值表 {:?} ≠ 指令结果 {:?}",
                            function.name, id.0, info.ty, result_ty
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    mismatches
}

/// 断言整个模块每条可推导写入都与值表一致。
fn assert_value_table_matches_instruction_results(ir: &ModuleIR) {
    let mismatches: Vec<String> = ir
        .functions
        .iter()
        .flat_map(|function| value_type_mismatches(function))
        .collect();
    assert!(
        mismatches.is_empty(),
        "值表类型必须与指令结果一致（#609）：\n{}",
        mismatches.join("\n")
    );
}

/// 在函数体里找第一条满足断言的指令（夹具导向用，失败时点名函数名）。
fn find_instruction<'a>(
    function: &'a FunctionIR,
    predicate: impl Fn(&Instruction) -> bool,
    what: &str,
) -> &'a Instruction {
    function
        .all_instructions()
        .find(|instruction| predicate(instruction))
        .unwrap_or_else(|| panic!("函数 {} 必须包含 {what}", function.name))
}

/// Float 返回位函数的形参读取必须仍是 Float——同名闭包形参（Int）不得把它覆盖成 Int。
#[test]
fn test_float_param_type_stays_float_when_closure_shares_param_name() {
    // Arrange：同一模块 = Float 返回位函数 + 同名形参（Int）的闭包体（#609 最小形态）。
    let source = r#"
fdiv: (x: Float) -> Float = { x / 2.0 }

main: () -> Void = {
    f = (x: Int) => x + 1
    f(41)
    fdiv(2.0)
}

main()
"#;
    let ir = compile_ir(source);

    // Act：整个模块的值表 vs 指令结果；并取 fdiv 的除法的两个类型证据。
    let fdiv = function(&ir, "fdiv");
    let values = values_of(fdiv);
    let div = find_instruction(
        fdiv,
        |instruction| matches!(instruction, Instruction::Div { .. }),
        "Div 指令",
    );
    let Instruction::Div { dst, lhs, .. } = div else {
        unreachable!("predicate 已限定 Div")
    };

    // Assert：除法 dst 与读入的被除数值都必须带 Float——闭包的同名 Int 不得串进来。
    assert_value_table_matches_instruction_results(&ir);
    let div_dst_type = match dst {
        Operand::Value(id) => values[id.0 as usize].ty.clone(),
        other => panic!("Div 的 dst 必须是值表项，实际 {other:?}"),
    };
    assert_eq!(
        div_dst_type,
        MonoType::Float(64),
        "Float 返回位函数的除法结果必须是 Float(64)"
    );
    let dividend_type = match lhs {
        Operand::Value(id) => values[id.0 as usize].ty.clone(),
        other => panic!("Div 的 lhs 必须是值表项，实际 {other:?}"),
    };
    assert_eq!(
        dividend_type,
        MonoType::Float(64),
        "形参 x（Float）的读取值必须是 Float(64)，不得被同名 Int 形参覆盖"
    );
}

/// 闭包形参（Int）必须仍是 Int——Float 返回位函数的同名形参（Float）不得把它覆盖成 Float。
#[test]
fn test_closure_param_type_stays_int_when_float_function_shares_param_name() {
    // Arrange：闭包经 MakeClosure 生成（无注解形参，类型来自 sema 的 lambda 结果类型），
    // 与 Float 返回位函数同模块（#609 的第二形态）。
    let source = r#"
fdiv: (x: Float) -> Float = { x / 2.0 }

make: () -> ((Int) -> Int) = () => (x) => x + 1

main: () -> Void = {
    h = make()
    h(41)
    fdiv(2.0)
}

main()
"#;
    let ir = compile_ir(source);

    // Act：取 make 的 MakeClosure 目标（闭包体），再找它的形参读取。
    let make = function(&ir, "make");
    let closure_name = make
        .all_instructions()
        .find_map(|instruction| match instruction {
            Instruction::MakeClosure { func, .. } => Some(func.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("make 必须生成 MakeClosure，实际 IR={make:?}"));
    let closure = function(&ir, &closure_name);
    let values = values_of(closure);
    let param_read = find_instruction(
        closure,
        |instruction| {
            matches!(
                instruction,
                Instruction::Load {
                    src: Operand::Local(_),
                    ..
                }
            )
        },
        "形参读取",
    );

    // Assert：闭包形参读取的值必须是 Int(64)，且整模块值表与指令结果一致。
    assert_value_table_matches_instruction_results(&ir);
    let Instruction::Load { dst, .. } = param_read else {
        unreachable!("predicate 已限定 Load")
    };
    let read_type = match dst {
        Operand::Value(id) => values[id.0 as usize].ty.clone(),
        other => panic!("形参读取的 dst 必须是值表项，实际 {other:?}"),
    };
    assert_eq!(
        read_type,
        MonoType::Int(64),
        "闭包形参 x（Int）的读取值必须是 Int(64)，不得被同名 Float 形参覆盖"
    );
}
