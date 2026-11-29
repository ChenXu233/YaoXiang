//! #601 判据：同名 `Fn` 形参的 local 类型按**绑定身份**解析，不再跨函数串味。
//!
//! 判据形态：走真实生成序列（lex → parse → typecheck → lower）后直驱读两件事实：
//! ① sema 导出的名字投影（`local_var_types` / `bindings`）里，同名的两个 `Fn`
//! 形参不再互相顶替——名字投影对「跨函数同名、函数值类型不同」的名字不给答案；
//! ② IR 里两个函数的 `CallDyn` 各自读到自己形参的签名（AOT 的 `CallDyn` 逐项
//! 核对被调值类型与实参，签名称错会报 `CallDyn expects [String], got [Int]`）。
//!
//! # 门依据（coding-rules 第七部分）
//!
//! **条款门**：RFC-039 D20——调用点结果类型由 sema 按 `PlanId` 落表，IR 的值表必须
//! 与指令结果一致；D64——身份不得从名字串反解（同名不同绑定各按自己的身份取事实）。
//!
//! **病史门**：issue #601——两个函数都用 `h: Fn` 形参但签名不同（`(Int) -> Int` 与
//! `(String) -> String`），sema 的 local 类型表按名字键控（后写赢），lower 给两个
//! 函数的 `CallDyn` 拿到同一个签名，AOT 报 `CallDyn expects [String], got [Int]`。
//!
//! 边界：名字投影只对「全是函数值类型的身份冲突」收紧；其它同名冲突保持旧口径
//! （最后写入者），既有合法程序的类型事实不变。形参的类型事实另有来源——
//! 函数 / lambda / curry 层的声明形参槽——不依赖名字投影。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::TypeLevelNamespace;
use crate::frontend::core::sema::types::TypeCheckResult;
use crate::frontend::core::sema::MonoType;
use crate::frontend::module::registry::ModuleRegistry;
use crate::middle::ir::ir::{FunctionIR, Instruction, ModuleIR, Operand};
use crate::middle::lower::AstToIrGenerator;

/// 同名 `h`、签名不同的两个函数（issue #601 的最小复现）+ 两个调用点。
const TWO_SAME_NAMED_FN_PARAMS: &str = r#"use std.assert
apply_int: (h: (Int) -> Int, x: Int) -> Int = h(x)
apply_str: (h: (String) -> String, s: String) -> String = h(s)
main: () -> Void = {
    assert.assert(apply_int((v) => v + 1, 40) == 41, "int h")
    assert.assert(apply_str((v) => v, "ok") == "ok", "string h")
}
main()
"#;

/// 源码 → （sema 结果, 未单态的 IR）。夹具必须无错误，否则直接失败。
fn check_and_lower(source: &str) -> (TypeCheckResult, ModuleIR) {
    // Arrange：真实生成序列的前三段，与语料 / 快照同源。
    let tokens = tokenize(source).expect("夹具必须可 tokenize");
    let parsed = parse(&tokens);
    assert!(!parsed.has_errors, "夹具必须可解析：{:?}", parsed.errors);
    let mut checker = TypeChecker::new("fn-param-identity");
    let type_result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );
    let errors: Vec<_> = type_result
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, crate::util::diagnostic::Severity::Error))
        .map(|d| (d.code.clone(), d.message.clone()))
        .collect();
    assert!(errors.is_empty(), "夹具必须无类型错误：{errors:?}");

    // Act：lowering 拿到的就是导出的 TypeCheckResult（生产同一条边界）。
    let mut generator = AstToIrGenerator::new_with_type_result(
        &type_result,
        ModuleRegistry::with_std(),
        None,
        TypeLevelNamespace::scan_one(&parsed.module),
    );
    let ir = generator
        .generate_module_ir(&parsed.module)
        .expect("夹具必须生成 IR");
    (type_result, ir)
}

/// 模块里名为 `name` 的函数。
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

/// 函数体内每条 `CallDyn` 的（被调值类型, 结果类型）。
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

fn fn_type(
    params: Vec<MonoType>,
    return_type: MonoType,
) -> MonoType {
    MonoType::Fn {
        params,
        return_type: Box::new(return_type),
    }
}

fn string_type() -> MonoType {
    MonoType::Generic {
        name: crate::frontend::core::types::identity::Nominal::flat("String")
            .expect("String 是裸类型名"),
        args: Vec::new(),
    }
}

#[test]
fn test_same_named_fn_params_do_not_share_name_projection() {
    // Arrange：两个函数都用 h，但签名一个是 Int、一个是 String。
    let (type_result, _ir) = check_and_lower(TWO_SAME_NAMED_FN_PARAMS);

    // Assert：名字投影不再给出 h 的类型（两个身份都是函数值类型，无法共存）；
    // 唯一名的形参不受影响（不误伤）。
    assert!(
        !type_result.local_var_types.contains_key("h"),
        "同名不同签名的 Fn 形参不得进名字投影；实际 local_var_types[h] = {:?}",
        type_result.local_var_types.get("h")
    );
    assert!(
        !type_result.bindings.contains_key("h"),
        "同名不同签名的 Fn 形参不得进 bindings；实际 bindings[h] = {:?}",
        type_result.bindings.get("h").map(|poly| &poly.body)
    );
    assert_eq!(
        type_result.local_var_types.get("x"),
        Some(&MonoType::Int(64)),
        "唯一名的形参 x 必须保留类型（投影只对冲突名收紧）"
    );
    assert_eq!(
        type_result.local_var_types.get("s"),
        Some(&string_type()),
        "唯一名的形参 s 必须保留类型（投影只对冲突名收紧）"
    );
}

#[test]
fn test_same_named_fn_params_keep_own_call_dyn_types() {
    // Arrange：同一夹具，读两个函数的 CallDyn 被调值 / 结果类型。
    let (_type_result, ir) = check_and_lower(TWO_SAME_NAMED_FN_PARAMS);

    // Assert：apply_int 的 CallDyn 是 h: (Int) -> Int、结果 Int；
    // apply_str 的 CallDyn 是 h: (String) -> String、结果 String。
    assert_eq!(
        call_dyn_types(function(&ir, "apply_int")),
        vec![(
            fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
            MonoType::Int(64)
        )],
        "apply_int 的 CallDyn 必须按自己的 h: (Int) -> Int 核对"
    );
    assert_eq!(
        call_dyn_types(function(&ir, "apply_str")),
        vec![(fn_type(vec![string_type()], string_type()), string_type())],
        "apply_str 的 CallDyn 必须按自己的 h: (String) -> String 核对"
    );
}

#[test]
fn test_unique_fn_param_name_keeps_local_type() {
    // Arrange：只有一个函数用 h（无同名冲突）。
    let source = r#"use std.assert
apply_int: (h: (Int) -> Int, x: Int) -> Int = h(x)
main: () -> Void = {
    assert.assert(apply_int((v) => v + 1, 40) == 41, "int h")
}
main()
"#;

    // Act
    let (type_result, ir) = check_and_lower(source);

    // Assert：名字唯一时投影照旧给出类型（#601 的收紧只针对冲突名）。
    assert_eq!(
        type_result.local_var_types.get("h"),
        Some(&fn_type(vec![MonoType::Int(64)], MonoType::Int(64))),
        "无冲突的 Fn 形参必须保留名字投影类型（旧口径）"
    );
    assert_eq!(
        call_dyn_types(function(&ir, "apply_int")),
        vec![(
            fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
            MonoType::Int(64)
        )],
        "无冲突时 CallDyn 类型不变"
    );
}

/// 源码在指定执行模式下跑通（与语料同一执行栈：编译 → 字节码 → 解释器）。
fn run_source_with_mode(
    source: &str,
    mode: crate::backends::runtime::RuntimeMode,
) -> Result<(), String> {
    let mut compiler = crate::frontend::Compiler::new();
    let module = compiler
        .compile_with_source("fn-param-identity", source)
        .map_err(|error| format!("编译失败：{error:?}"))?;
    let mut context = crate::middle::passes::codegen::CodegenContext::new(module);
    let bytecode = context
        .generate()
        .map_err(|error| format!("代码生成失败：{error:?}"))?;
    let module = crate::middle::bytecode::BytecodeModule::from(bytecode);
    let mut interpreter = crate::backends::interpreter::Interpreter::new();
    interpreter.set_runtime_config(crate::backends::runtime::RuntimeConfig { mode, workers: 1 });
    crate::backends::Executor::execute_module(&mut interpreter, &module)
        .map_err(|error| format!("{mode:?} 执行失败：{error:?}"))
}

#[test]
fn test_same_named_fn_params_run_same_on_both_runtime_modes() {
    // Arrange：issue #601 的夹具（两个 h 各自被调用并断言结果）。
    let source = TWO_SAME_NAMED_FN_PARAMS;

    // Act
    let outcomes: Vec<_> = [
        crate::backends::runtime::RuntimeMode::Embedded,
        crate::backends::runtime::RuntimeMode::Standard,
    ]
    .into_iter()
    .map(|mode| (mode, run_source_with_mode(source, mode)))
    .collect();

    // Assert：类型身份修正不改变运行行为——两个执行模式都跑通断言。
    for (mode, outcome) in outcomes {
        assert!(
            outcome.is_ok(),
            "{mode:?} 下同名 Fn 形参的调用必须成功（各自的 CallDyn 类型）：{outcome:?}"
        );
    }
}
