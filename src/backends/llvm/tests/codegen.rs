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
            | ScalarType::Enum(_)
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

/// 扁平值布局回归：Tuple 与无 StoreField 的只读 Struct 直接发射 SSA insertvalue/extractvalue，
/// 不再调用堆分配函数 `__yx_rt_tuple_alloc` 或 `__yx_rt_struct_alloc`。
#[test]
fn test_flat_tuple_and_readonly_struct_emit_ssa_aggregate_without_heap_alloc() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::frontend::core::types::identity::Nominal;
    use crate::frontend::core::types::mono::{Shape, StructBody, StructFieldInfo, StructType};
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, ModuleIR, Operand,
        TypeDeclBody, TypeDeclField, ValueId, ValueInfo,
    };
    use crate::util::span::Span;
    use std::collections::HashMap;
    use std::sync::Arc;

    // Arrange：构造一个同时创建并读取 Tuple(Int, Int) 与只读 Struct Point{x, y} 的模块 IR
    let s = Span::dummy();
    let tuple_ty = MonoType::make_tuple(vec![MonoType::Int(64), MonoType::Int(64)]);
    let point_body = StructBody::new(
        Vec::new(),
        vec![
            StructFieldInfo {
                name: "x".to_string(),
                ty: MonoType::Int(64),
                quantity: None,
                is_mut: false,
                has_default: false,
            },
            StructFieldInfo {
                name: "y".to_string(),
                ty: MonoType::Int(64),
                quantity: None,
                is_mut: false,
                has_default: false,
            },
        ],
        HashMap::new(),
        Vec::new(),
    );
    let point_identity = Nominal::flat("Point").expect("flat struct name");
    let point_ty = MonoType::Struct(StructType::new(
        point_identity.clone(),
        Vec::new(),
        Arc::new(point_body),
        Shape::Nominal,
    ));
    let type_decl = FunctionIR {
        name: "Point".to_string(),
        def: None,
        params: vec![],
        return_type: point_ty.clone(),
        generic_params: None,
        body: FunctionBody::TypeDecl {
            body: TypeDeclBody {
                fields: vec![
                    TypeDeclField {
                        name: "x".to_string(),
                        ty: MonoType::Int(64),
                        quantity: None,
                        is_mut: false,
                        has_default: false,
                        is_method: false,
                    },
                    TypeDeclField {
                        name: "y".to_string(),
                        ty: MonoType::Int(64),
                        quantity: None,
                        is_mut: false,
                        has_default: false,
                        is_method: false,
                    },
                ],
                self_type: point_ty.clone(),
                identity: point_identity,
            },
        },
    };
    let func = FunctionIR {
        name: "flat_agg".to_string(),
        def: None,
        params: vec![MonoType::Int(64), MonoType::Int(64)],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::NewTuple {
                        dst: Operand::Value(ValueId(0)),
                        items: vec![Operand::Arg(0), Operand::Arg(1)],
                        span: s,
                    },
                    Instruction::LoadIndex {
                        dst: Operand::Value(ValueId(1)),
                        src: Operand::Value(ValueId(0)),
                        index: Operand::Const(ConstValue::Int(0)),
                        span: s,
                    },
                    Instruction::CreateStruct {
                        dst: Operand::Value(ValueId(2)),
                        type_name: "Point".to_string(),
                        fields: vec![Operand::Value(ValueId(1)), Operand::Arg(1)],
                        span: s,
                    },
                    Instruction::LoadField {
                        dst: Operand::Value(ValueId(3)),
                        src: Operand::Value(ValueId(2)),
                        field: 1,
                        span: s,
                    },
                    Instruction::Ret {
                        value: Some(Operand::Value(ValueId(3))),
                        span: s,
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: vec![
                ValueInfo {
                    ty: tuple_ty,
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: point_ty.clone(),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(type_decl);
    module.functions.push(func);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("flat_agg".to_string())),
        args: vec![
            Operand::Const(ConstValue::Int(1)),
            Operand::Const(ConstValue::Int(2)),
        ],
        span: s,
        def: None,
    });

    // Act
    let ir_text = emit_ir_text_for_test(&module, "flat_agg.yx").expect("emit flat aggregate IR");

    // Assert
    for required in ["insertvalue { i64, i64 }", "extractvalue { i64, i64 }"] {
        assert!(
            ir_text.contains(required),
            "flat Tuple/Struct must emit SSA aggregate op {required:?}:\n{ir_text}"
        );
    }
    for forbidden in ["__yx_rt_tuple_alloc", "call ptr @__yx_rt_struct_alloc"] {
        assert!(
            !ir_text.contains(forbidden),
            "flat Tuple and read-only Struct must not call heap alloc {forbidden:?}:\n{ir_text}"
        );
    }
}

/// 扁平和类型布局回归（Phase 2 A5）：Option(Int) 映射为 `{ i32, [1 x i64] }` 栈值，
/// 零堆分配、零 RC 调用。
#[test]
fn test_flat_enum_option_int_emits_tagged_stack_struct_without_heap_alloc() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::frontend::core::types::identity::Nominal;
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, ModuleIR, Operand, ValueId,
        ValueInfo,
    };
    use crate::util::span::Span;

    // Arrange：构造 Option(Int).some(arg0) 并读取其 VariantTag 与 VariantPayload
    let s = Span::dummy();
    let opt_int = MonoType::Generic {
        name: Nominal::flat("Option").expect("Option name"),
        args: vec![MonoType::Int(64)],
    };
    let func = FunctionIR {
        name: "opt_roundtrip".to_string(),
        def: None,
        params: vec![MonoType::Int(64)],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::CreateVariant {
                        dst: Operand::Value(ValueId(0)),
                        group: "Option".to_string(),
                        variant: 0,
                        payload: Operand::Arg(0),
                        span: s,
                    },
                    Instruction::VariantTag {
                        dst: Operand::Value(ValueId(1)),
                        obj: Operand::Value(ValueId(0)),
                        group: "Option".to_string(),
                        span: s,
                    },
                    Instruction::VariantPayload {
                        dst: Operand::Value(ValueId(2)),
                        obj: Operand::Value(ValueId(0)),
                        group: "Option".to_string(),
                        span: s,
                    },
                    Instruction::Add {
                        dst: Operand::Value(ValueId(3)),
                        lhs: Operand::Value(ValueId(1)),
                        rhs: Operand::Value(ValueId(2)),
                        span: s,
                    },
                    Instruction::Ret {
                        value: Some(Operand::Value(ValueId(3))),
                        span: s,
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: vec![
                ValueInfo {
                    ty: opt_int,
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(func);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("opt_roundtrip".to_string())),
        args: vec![Operand::Const(ConstValue::Int(42))],
        span: s,
        def: None,
    });

    // Act
    let ir_text = emit_ir_text_for_test(&module, "opt.yx").expect("emit flat Enum IR");

    // Assert
    assert!(
        ir_text.contains("{ i32, [1 x i64] }"),
        "Option(Int) must emit flat tagged stack layout {{ i32, [1 x i64] }}:\n{ir_text}"
    );
    for forbidden in [
        "call void @__yx_rt_retain",
        "call void @__yx_rt_release",
        "call ptr @__yx_rt_struct_alloc",
    ] {
        assert!(
            !ir_text.contains(forbidden),
            "scalar Option(Int) must not emit heap/RC call {forbidden:?}:\n{ir_text}"
        );
    }
}

/// Perceus 末次使用消除与内联 RC 快路径回归（Phase 2 B1a/B1b/B2）：
/// - `("a" + "b") + "c"` 命中 FBIP 复用发射 `__yx_rt_str_concat_reuse`；
/// - `Move %0 <- v` 后接 `Drop v` 消除成对 retain/release；
/// - 释放路径发射 `alwaysinline` 的 `@__yx_rc_release_fast` 与冷析构 `__yx_rt_release_destroy`。
#[test]
fn test_perceus_last_use_and_fbip_emit_inline_rc_fast_path_and_reuse() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, LocalSlot, ModuleIR,
        Operand, ValueId, ValueInfo,
    };
    use crate::util::span::Span;

    // Arrange：构造 `v0 = "a" + "b"; v1 = v0 + "c"; Drop v0; Move %0 <- v1; Drop v1; Drop %0; Ret`
    let s = Span::dummy();
    let str_ty = MonoType::make_string();
    let func = FunctionIR {
        name: "perceus_chain".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Add {
                        dst: Operand::Value(ValueId(0)),
                        lhs: Operand::Const(ConstValue::String("a".to_string())),
                        rhs: Operand::Const(ConstValue::String("b".to_string())),
                        span: s,
                    },
                    Instruction::Add {
                        dst: Operand::Value(ValueId(1)),
                        lhs: Operand::Value(ValueId(0)),
                        rhs: Operand::Const(ConstValue::String("c".to_string())),
                        span: s,
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(0)),
                        span: s,
                    },
                    Instruction::Move {
                        dst: Operand::Local(0),
                        src: Operand::Value(ValueId(1)),
                        span: s,
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(1)),
                        span: s,
                    },
                    Instruction::Drop {
                        src: Operand::Local(0),
                        span: s,
                    },
                    Instruction::Ret {
                        value: None,
                        span: s,
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![LocalSlot {
                name: Some("s".to_string()),
                ty: str_ty.clone(),
                scope_depth: 1,
                quantity: None,
                origin: None,
            }],
            values: vec![
                ValueInfo {
                    ty: str_ty.clone(),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: str_ty,
                    debug_name: None,
                    defining_block: 0,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(func);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("perceus_chain".to_string())),
        args: vec![],
        span: s,
        def: None,
    });

    // Act
    let ir_text = emit_ir_text_for_test(&module, "perceus.yx").expect("emit Perceus/FBIP IR");

    // Assert
    for required in [
        "call ptr @__yx_rt_str_concat_reuse",
        "define internal void @__yx_rc_release_fast(ptr %0)",
        "alwaysinline",
        "@__yx_rt_rc_trace_flag",
        "@__yx_rt_release_destroy",
    ] {
        assert!(
            ir_text.contains(required),
            "Perceus/FBIP IR must contain {required:?}:\n{ir_text}"
        );
    }
    assert!(
        !ir_text.contains("call void @__yx_rc_retain_fast"),
        "Perceus last-use transfer must eliminate retain on Move %0 <- v1:\n{ir_text}"
    );
}
