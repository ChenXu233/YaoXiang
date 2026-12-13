//! 发射层类型映射的回归测试（批次 4.3）。
//!
//! 性质：`ScalarType` 的八个变体里，只有 `Void` 没有 LLVM 值形态，其余七个
//! （`Int`/`Bool`/`Float`/`String`/`Vec`/`Dict`/`Closure`）都有值形态（S4.1 起
//! `Vec` 句柄是 `ptr`，S4.2 起 `Dict` 句柄同为 `ptr`）。
//! 分析层只放行这八种标量，非 Void 的槽位在入口块拿到 alloca、全局槽位由
//! `declare_globals` 物化指针——两处「缺指针」因此只可能是 Void。该性质是
//! 「不静默物化 Void」这条判据的证明前提，任何新增标量变体只要没有值形态就会让
//! 本测试（枚举式 `match`）编译失败。

use crate::backends::llvm::analysis::{ContainerScalar, ScalarType};
use crate::backends::llvm::codegen::llvm_type;
use crate::frontend::core::sema::MonoType;

#[test]
fn test_only_void_scalar_has_no_llvm_form() {
    // Arrange：八种标量逐个显式列出，新增变体时本 match 会要求同步。
    let context = inkwell::context::Context::create();
    let variants = [
        (ScalarType::Void, "Void"),
        (ScalarType::Int, "Int"),
        (ScalarType::Bool, "Bool"),
        (ScalarType::Float, "Float"),
        (ScalarType::String, "String"),
        (ScalarType::Vec(ContainerScalar::Int), "Vec(Int)"),
        (
            ScalarType::Dict {
                key: ContainerScalar::String,
                value: ContainerScalar::Int,
            },
            "Dict(String, Int)",
        ),
        (ScalarType::Closure, "Closure"),
        (
            ScalarType::from_mono(&MonoType::make_tuple(vec![
                MonoType::Int(64),
                MonoType::make_string(),
            ]))
            .expect("Tuple(Int, String) is in the support set"),
            "Tuple(Int, String)",
        ),
    ];

    // Act & Assert
    for (ty, name) in variants {
        let form = match ty {
            ScalarType::Void => llvm_type(&context, ty),
            ScalarType::Int
            | ScalarType::Bool
            | ScalarType::Float
            | ScalarType::String
            | ScalarType::Vec(_)
            | ScalarType::Dict { .. }
            | ScalarType::Tuple(_)
            | ScalarType::Struct(_)
            | ScalarType::Closure => llvm_type(&context, ty),
        };
        if ty == ScalarType::Void {
            assert!(
                form.is_none(),
                "{name} must have no LLVM value form, got {form:?}"
            );
        } else {
            assert!(
                form.is_some(),
                "{name} must have an LLVM value form so its slots can be materialized"
            );
        }
        if ty == ScalarType::Float {
            // Float 必须落成 LLVM 的浮点类型（f64），不能是整数形态。
            assert!(
                matches!(form, Some(inkwell::types::BasicTypeEnum::FloatType(_))),
                "Float must map to an LLVM float type, got {form:?}"
            );
        }
    }
}

/// 条款门（RFC-018 §1）：受检整数算术热路径使用 LLVM 溢出内建指令与内联除模守卫，
/// 仅在溢出/除零冷路径调 trap，不再发射 `__yx_rt_{add,sub,mul,div,mod,neg}_i64`。
#[test]
fn test_checked_integer_arithmetic_emits_llvm_overflow_intrinsics_without_c_arith_calls() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, ModuleIR, Operand, ValueId,
        ValueInfo,
    };
    use crate::util::span::Span;

    // Arrange：构造含 + / - / * / neg / / / % 的单函数模块 IR
    let s = Span::dummy();
    let func = FunctionIR {
        name: "arith".to_string(),
        def: None,
        params: vec![MonoType::Int(64), MonoType::Int(64)],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Add {
                        dst: Operand::Value(ValueId(0)),
                        lhs: Operand::Arg(0),
                        rhs: Operand::Arg(1),
                        span: s,
                    },
                    Instruction::Sub {
                        dst: Operand::Value(ValueId(1)),
                        lhs: Operand::Value(ValueId(0)),
                        rhs: Operand::Arg(1),
                        span: s,
                    },
                    Instruction::Mul {
                        dst: Operand::Value(ValueId(2)),
                        lhs: Operand::Value(ValueId(1)),
                        rhs: Operand::Arg(0),
                        span: s,
                    },
                    Instruction::Neg {
                        dst: Operand::Value(ValueId(3)),
                        src: Operand::Value(ValueId(2)),
                        span: s,
                    },
                    Instruction::Div {
                        dst: Operand::Value(ValueId(4)),
                        lhs: Operand::Value(ValueId(3)),
                        rhs: Operand::Arg(1),
                        span: s,
                    },
                    Instruction::Mod {
                        dst: Operand::Value(ValueId(5)),
                        lhs: Operand::Value(ValueId(4)),
                        rhs: Operand::Arg(1),
                        span: s,
                    },
                    Instruction::Ret {
                        value: Some(Operand::Value(ValueId(5))),
                        span: s,
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: (0..6)
                .map(|_| ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                })
                .collect(),
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(func);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("arith".to_string())),
        args: vec![
            Operand::Const(ConstValue::Int(10)),
            Operand::Const(ConstValue::Int(3)),
        ],
        span: s,
        def: None,
    });

    // Act
    let ir_text = emit_ir_text_for_test(&module, "arith.yx").expect("emit LLVM IR");

    // Assert
    for required in [
        "llvm.sadd.with.overflow.i64",
        "llvm.ssub.with.overflow.i64",
        "llvm.smul.with.overflow.i64",
        "__yx_rt_overflow_trap",
        "__yx_rt_div_zero_trap",
        " sdiv i64 ",
        " srem i64 ",
    ] {
        assert!(
            ir_text.contains(required),
            "emitted LLVM IR must contain {required:?}:\n{ir_text}"
        );
    }
    for forbidden in [
        "__yx_rt_add_i64",
        "__yx_rt_sub_i64",
        "__yx_rt_mul_i64",
        "__yx_rt_div_i64",
        "__yx_rt_mod_i64",
        "__yx_rt_neg_i64",
    ] {
        assert!(
            !ir_text.contains(forbidden),
            "emitted LLVM IR must not reference legacy C arithmetic helper {forbidden:?}:\n{ir_text}"
        );
    }
}
