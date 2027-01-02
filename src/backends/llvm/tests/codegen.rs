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
use crate::middle::ir::ir::Instruction;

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
        (ScalarType::OpaquePtr, "OpaquePtr"),
        (
            ScalarType::LocalShared(ContainerScalar::Int),
            "LocalShared(Int)",
        ),
        (
            ScalarType::LocalWeak(ContainerScalar::Int),
            "LocalWeak(Int)",
        ),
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
            | ScalarType::Closure
            | ScalarType::OpaquePtr
            | ScalarType::LocalShared(_)
            | ScalarType::LocalWeak(_)
            | ScalarType::RecordRef(_) => llvm_type(&context, ty),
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
                predicate_constraint: None,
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
    // 函数名以 `(` 收尾，避免把 main 结尾的 `@__yx_rt_release_global_roots`
    // 清理调用误判成 Option(Int) 的逐值 RC 释放。
    for forbidden in [
        "call void @__yx_rt_retain(",
        "call void @__yx_rt_release(",
        "call ptr @__yx_rt_struct_alloc(",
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
                declared_name: None,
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

/// 证明驱动优化回归（Phase 3 Slice 3.2）：
/// - 精化约束 `0 <= a <= 1000` 与 `0 < d <= 100` 经 PGO 证明 `(a + d) / d` 永不溢出且除数非零，
///   LLVM IR 发射 `add nsw i64` 与直接 `sdiv i64`，零 `with.overflow` / 零除零 trap；
/// - 未精化对照函数仍必须保留完整 `llvm.sadd.with.overflow`、`__yx_rt_div_zero_trap` 与 `__yx_rt_overflow_trap`。
#[test]
fn test_pgo_refined_positive_divisor_and_bounded_arith_eliminate_traps() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::frontend::core::types::const_data::{
        BinOp, ConstExpr, ConstValue as TypeConstValue,
    };
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, LocalSlot, ModuleIR,
        Operand, ValueId, ValueInfo,
    };
    use crate::util::span::Span;

    // Arrange
    let s = Span::dummy();
    let cmp = |var: &str, op: BinOp, val: i128| ConstExpr::BinOp {
        op,
        left: Box::new(ConstExpr::NamedVar(var.to_string())),
        right: Box::new(ConstExpr::Lit(TypeConstValue::Int(val))),
    };
    let bounded_a = MonoType::Refined {
        base: Box::new(MonoType::Int(64)),
        constraint: ConstExpr::BinOp {
            op: BinOp::And,
            left: Box::new(cmp("a", BinOp::Ge, 0)),
            right: Box::new(cmp("a", BinOp::Le, 1000)),
        },
    };
    let pos_d = MonoType::Refined {
        base: Box::new(MonoType::Int(64)),
        constraint: ConstExpr::BinOp {
            op: BinOp::And,
            left: Box::new(cmp("d", BinOp::Gt, 0)),
            right: Box::new(cmp("d", BinOp::Le, 100)),
        },
    };
    let make_fn = |name: &str, p0: MonoType, p1: MonoType| FunctionIR {
        name: name.to_string(),
        def: None,
        params: vec![p0, p1],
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
                    Instruction::Div {
                        dst: Operand::Value(ValueId(1)),
                        lhs: Operand::Value(ValueId(0)),
                        rhs: Operand::Arg(1),
                        span: s,
                    },
                    Instruction::Ret {
                        value: Some(Operand::Value(ValueId(1))),
                        span: s,
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![
                LocalSlot {
                    name: Some("a".to_string()),
                    declared_name: Some("a".to_string()),
                    ty: MonoType::Int(64),
                    scope_depth: 0,
                    quantity: None,
                    origin: None,
                },
                LocalSlot {
                    name: Some("d".to_string()),
                    declared_name: Some("d".to_string()),
                    ty: MonoType::Int(64),
                    scope_depth: 0,
                    quantity: None,
                    origin: None,
                },
            ],
            values: vec![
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

    let mut safe_mod = ModuleIR::default();
    safe_mod
        .functions
        .push(make_fn("safe_calc", bounded_a, pos_d));
    safe_mod.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("safe_calc".to_string())),
        args: vec![
            Operand::Const(ConstValue::Int(10)),
            Operand::Const(ConstValue::Int(2)),
        ],
        span: s,
        def: None,
    });

    let mut unsafe_mod = ModuleIR::default();
    unsafe_mod
        .functions
        .push(make_fn("unsafe_calc", MonoType::Int(64), MonoType::Int(64)));
    unsafe_mod.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("unsafe_calc".to_string())),
        args: vec![
            Operand::Const(ConstValue::Int(10)),
            Operand::Const(ConstValue::Int(2)),
        ],
        span: s,
        def: None,
    });

    // Act
    let safe_ir = emit_ir_text_for_test(&safe_mod, "safe.yx").expect("emit safe PGO IR");
    let unsafe_ir = emit_ir_text_for_test(&unsafe_mod, "unsafe.yx").expect("emit unsafe IR");

    // Assert
    assert!(
        safe_ir.contains("add nsw i64"),
        "proven bounded addition must emit `add nsw i64`:\n{safe_ir}"
    );
    assert!(
        safe_ir.contains("sdiv i64"),
        "proven positive divisor must emit direct `sdiv i64`:\n{safe_ir}"
    );
    for forbidden in [
        "call { i64, i1 } @llvm.sadd.with.overflow.i64",
        "call void @__yx_rt_div_zero_trap",
        "call void @__yx_rt_overflow_trap",
    ] {
        assert!(
            !safe_ir.contains(forbidden),
            "safe_calc must eliminate trap call {forbidden:?}:\n{safe_ir}"
        );
    }
    for required in [
        "call { i64, i1 } @llvm.sadd.with.overflow.i64",
        "call void @__yx_rt_div_zero_trap",
        "call void @__yx_rt_overflow_trap",
    ] {
        assert!(
            unsafe_ir.contains(required),
            "unrefined unsafe_calc must retain runtime check {required:?}:\n{unsafe_ir}"
        );
    }
}

/// 证明驱动优化回归（Phase 3 Slice 3.2）：
/// - 归纳变量 `i = 0; while i < xs.length { ... xs[i] ...; i = i + 1 }` 经 CFG 守卫证明
///   `0 <= i < xs.length`，LLVM IR 中 `LoadIndex` 消除 `@__yx_rt_vec_read_check` 调用；
/// - 动态未守卫索引 `xs[k]` 必须继续保留 `@__yx_rt_vec_read_check`。
#[test]
fn test_pgo_loop_vec_bounds_eliminates_vec_read_check() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, LocalSlot, ModuleIR,
        Operand, ValueId, ValueInfo,
    };
    use crate::util::span::Span;

    // Arrange: 块 0 初始化 i=0，块 1 判断 i < xs.length，块 2 读取 xs[i] 并 i = i + 1 后回跳块 1，块 3 返回。
    let s = Span::dummy();
    let vec_int = MonoType::make_vec(MonoType::Int(64));
    let safe_loop = FunctionIR {
        name: "sum_vec".to_string(),
        def: None,
        params: vec![vec_int.clone()],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                // Block 0 (flat 0..4)
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Local(0),
                            src: Operand::Arg(0),
                            span: s,
                        },
                        Instruction::Store {
                            dst: Operand::Local(1),
                            src: Operand::Const(ConstValue::Int(0)),
                            span: s,
                        },
                        Instruction::Store {
                            dst: Operand::Local(2),
                            src: Operand::Const(ConstValue::Int(0)),
                            span: s,
                        },
                        Instruction::Jmp { target: 4, span: s },
                    ],
                    successors: vec![1],
                },
                // Block 1 (flat 4..8)
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(ValueId(0)),
                            src: Operand::Local(1),
                            span: s,
                        },
                        Instruction::StringLength {
                            dst: Operand::Value(ValueId(1)),
                            src: Operand::Local(0),
                            span: s,
                        },
                        Instruction::Lt {
                            dst: Operand::Value(ValueId(2)),
                            lhs: Operand::Value(ValueId(0)),
                            rhs: Operand::Value(ValueId(1)),
                            span: s,
                        },
                        Instruction::JmpIfNot {
                            cond: Operand::Value(ValueId(2)),
                            target: 15,
                            span: s,
                        },
                    ],
                    successors: vec![2, 3],
                },
                // Block 2 (flat 8..15)
                BasicBlock {
                    label: 2,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(ValueId(3)),
                            src: Operand::Local(1),
                            span: s,
                        },
                        Instruction::LoadIndex {
                            dst: Operand::Value(ValueId(4)),
                            src: Operand::Local(0),
                            index: Operand::Value(ValueId(3)),
                            span: s,
                        },
                        Instruction::Load {
                            dst: Operand::Value(ValueId(5)),
                            src: Operand::Local(2),
                            span: s,
                        },
                        Instruction::Add {
                            dst: Operand::Value(ValueId(6)),
                            lhs: Operand::Value(ValueId(5)),
                            rhs: Operand::Value(ValueId(4)),
                            span: s,
                        },
                        Instruction::Store {
                            dst: Operand::Local(2),
                            src: Operand::Value(ValueId(6)),
                            span: s,
                        },
                        Instruction::Add {
                            dst: Operand::Value(ValueId(7)),
                            lhs: Operand::Value(ValueId(3)),
                            rhs: Operand::Const(ConstValue::Int(1)),
                            span: s,
                        },
                        Instruction::Store {
                            dst: Operand::Local(1),
                            src: Operand::Value(ValueId(7)),
                            span: s,
                        },
                    ],
                    successors: vec![1],
                },
                // Block 3 (flat 15..17)
                BasicBlock {
                    label: 3,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(ValueId(8)),
                            src: Operand::Local(2),
                            span: s,
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(ValueId(8))),
                            span: s,
                        },
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![
                LocalSlot::temp(vec_int.clone()),
                LocalSlot::temp(MonoType::Int(64)),
                LocalSlot::temp(MonoType::Int(64)),
            ],
            values: vec![
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 1,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 1,
                },
                ValueInfo {
                    ty: MonoType::Bool,
                    debug_name: None,
                    defining_block: 1,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 2,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 2,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 2,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 2,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 2,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 3,
                },
            ],
            value_slots: vec![],
        },
    };
    // 给块 2 补回跳 `Jmp 4` 并相应调整 exit target = 16
    let mut safe_loop = safe_loop;
    if let FunctionBody::Code { blocks, .. } = &mut safe_loop.body {
        blocks[1].instructions[3] = Instruction::JmpIfNot {
            cond: Operand::Value(ValueId(2)),
            target: 16,
            span: s,
        };
        blocks[2]
            .instructions
            .push(Instruction::Jmp { target: 4, span: s });
    }

    let caller = FunctionIR {
        name: "caller".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::AllocArray {
                        dst: Operand::Value(ValueId(0)),
                        size: Operand::Const(ConstValue::Int(2)),
                        elem_size: Operand::Const(ConstValue::Int(1)),
                        span: s,
                    },
                    Instruction::Call {
                        dst: Some(Operand::Value(ValueId(1))),
                        func: Operand::Const(ConstValue::String("sum_vec".to_string())),
                        args: vec![Operand::Value(ValueId(0))],
                        span: s,
                        def: None,
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(0)),
                        span: s,
                    },
                    Instruction::Ret {
                        value: Some(Operand::Value(ValueId(1))),
                        span: s,
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: vec![
                ValueInfo {
                    ty: vec_int,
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
    module.functions.push(safe_loop);
    module.functions.push(caller);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("caller".to_string())),
        args: vec![],
        span: s,
        def: None,
    });

    // Act
    let ir_text = emit_ir_text_for_test(&module, "sum_vec.yx").expect("emit PGO loop IR");

    // Assert
    assert!(
        !ir_text.contains("call void @__yx_rt_vec_read_check"),
        "proven in-bounds loop read xs[i] must eliminate @__yx_rt_vec_read_check:\n{ir_text}"
    );
}

#[test]
fn test_pgo_same_target_branch_keeps_div_zero_trap() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, ModuleIR, Operand, ValueId,
        ValueInfo,
    };
    use crate::util::span::Span;

    // Arrange: B1 负向回归——当 `JmpIf` 跳转目标等于 fallthrough 块时，真假两条边汇聚同一目标，
    // 绝不能因后写覆盖先写而误将 `Arg(0) != 0` 带入目标块从而消除除零检查。
    let s = Span::dummy();
    let func = FunctionIR {
        name: "same_target_div".to_string(),
        def: None,
        params: vec![MonoType::Int(64)],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Eq {
                            dst: Operand::Value(ValueId(0)),
                            lhs: Operand::Arg(0),
                            rhs: Operand::Const(ConstValue::Int(0)),
                            span: s,
                        },
                        // 跳转目标 = 块 1（指令 2），与 fallthrough 相同。
                        Instruction::JmpIf {
                            cond: Operand::Value(ValueId(0)),
                            target: 2,
                            span: s,
                        },
                    ],
                    successors: vec![1],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        Instruction::Div {
                            dst: Operand::Value(ValueId(1)),
                            lhs: Operand::Const(ConstValue::Int(10)),
                            rhs: Operand::Arg(0),
                            span: s,
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(ValueId(1))),
                            span: s,
                        },
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
            values: vec![
                ValueInfo {
                    ty: MonoType::Bool,
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 1,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(func);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("same_target_div".to_string())),
        args: vec![Operand::Const(ConstValue::Int(1))],
        span: s,
        def: None,
    });

    // Act
    let ir_text = emit_ir_text_for_test(&module, "same_target.yx").expect("emit same-target IR");

    // Assert
    assert!(
        ir_text.contains("div_zero_trap"),
        "same-target JmpIf must not fabricate non-zero guard and drop div_zero_trap:\n{ir_text}"
    );
}

#[test]
fn test_pgo_renamed_cross_param_refinement_keeps_div_zero_trap() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::frontend::core::types::const_data::{
        BinOp, ConstExpr, ConstValue as TypeConstValue,
    };
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, LocalSlot, ModuleIR,
        Operand, ValueId, ValueInfo,
    };
    use crate::util::span::Span;

    // Arrange: B3 负向回归——声明头 `(a: Int, b: Positive(a))` 的约束变量是 `a`，
    // 即使实现头把第 1 参数改名为 `a`（`locals[1].name = Some("a")`），
    // 其 `declared_name = Some("b")` 不等于 `a`，绝不能误判为自绑定并消除除零 trap。
    let s = Span::dummy();
    let cross_constraint = MonoType::Refined {
        base: Box::new(MonoType::Int(64)),
        constraint: ConstExpr::BinOp {
            op: BinOp::Gt,
            left: Box::new(ConstExpr::NamedVar("a".to_string())),
            right: Box::new(ConstExpr::Lit(TypeConstValue::Int(0))),
        },
    };
    let func = FunctionIR {
        name: "cross_param_div".to_string(),
        def: None,
        params: vec![MonoType::Int(64), cross_constraint],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Div {
                        dst: Operand::Value(ValueId(0)),
                        lhs: Operand::Arg(0),
                        rhs: Operand::Arg(1),
                        span: s,
                    },
                    Instruction::Ret {
                        value: Some(Operand::Value(ValueId(0))),
                        span: s,
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![
                LocalSlot {
                    name: Some("x".to_string()),
                    declared_name: Some("a".to_string()),
                    ty: MonoType::Int(64),
                    scope_depth: 0,
                    quantity: None,
                    origin: None,
                },
                LocalSlot {
                    name: Some("a".to_string()),
                    declared_name: Some("b".to_string()),
                    ty: MonoType::Int(64),
                    scope_depth: 0,
                    quantity: None,
                    origin: None,
                },
            ],
            values: vec![ValueInfo {
                ty: MonoType::Int(64),
                debug_name: None,
                defining_block: 0,
            }],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(func);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("cross_param_div".to_string())),
        args: vec![
            Operand::Const(ConstValue::Int(1)),
            Operand::Const(ConstValue::Int(1)),
        ],
        span: s,
        def: None,
    });

    // Act
    let ir_text = emit_ir_text_for_test(&module, "cross_param.yx").expect("emit cross-param IR");

    // Assert
    assert!(
        ir_text.contains("div_zero_trap"),
        "cross-param refinement under renamed impl header must preserve div_zero_trap:\n{ir_text}"
    );
}

#[test]
fn test_pgo_nested_loop_induction_keeps_overflow_trap() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, LocalSlot, ModuleIR,
        Operand, ValueId, ValueInfo,
    };
    use crate::util::span::Span;

    // Arrange: B2 负向回归——外层 `while i < 1` 内部嵌套内层循环对 `i` 递增，
    // 静态写点虽仅 1 处但每轮外层迭代可执行多次，退出后 `i + (i64::MAX - 1)` 必须保留溢出检查。
    let s = Span::dummy();
    let func = FunctionIR {
        name: "nested_inc".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                // B0 (0..1): i = 0
                BasicBlock {
                    label: 0,
                    instructions: vec![Instruction::Store {
                        dst: Operand::Local(0),
                        src: Operand::Const(ConstValue::Int(0)),
                        span: s,
                    }],
                    successors: vec![1],
                },
                // B1 (1..4): outer header: while i < 1 (exit -> B5 = instr 15)
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(ValueId(0)),
                            src: Operand::Local(0),
                            span: s,
                        },
                        Instruction::Lt {
                            dst: Operand::Value(ValueId(1)),
                            lhs: Operand::Value(ValueId(0)),
                            rhs: Operand::Const(ConstValue::Int(1)),
                            span: s,
                        },
                        Instruction::JmpIfNot {
                            cond: Operand::Value(ValueId(1)),
                            target: 15,
                            span: s,
                        },
                    ],
                    successors: vec![2, 5],
                },
                // B2 (4..5): j = 0
                BasicBlock {
                    label: 2,
                    instructions: vec![Instruction::Store {
                        dst: Operand::Local(1),
                        src: Operand::Const(ConstValue::Int(0)),
                        span: s,
                    }],
                    successors: vec![3],
                },
                // B3 (5..8): inner header: while j < 2 (exit -> B1 = instr 1)
                BasicBlock {
                    label: 3,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(ValueId(2)),
                            src: Operand::Local(1),
                            span: s,
                        },
                        Instruction::Lt {
                            dst: Operand::Value(ValueId(3)),
                            lhs: Operand::Value(ValueId(2)),
                            rhs: Operand::Const(ConstValue::Int(2)),
                            span: s,
                        },
                        Instruction::JmpIfNot {
                            cond: Operand::Value(ValueId(3)),
                            target: 1,
                            span: s,
                        },
                    ],
                    successors: vec![4, 1],
                },
                // B4 (8..15): i = i + 1; j = j + 1; jmp B3 (instr 5)
                BasicBlock {
                    label: 4,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(ValueId(4)),
                            src: Operand::Local(0),
                            span: s,
                        },
                        Instruction::Add {
                            dst: Operand::Value(ValueId(5)),
                            lhs: Operand::Value(ValueId(4)),
                            rhs: Operand::Const(ConstValue::Int(1)),
                            span: s,
                        },
                        Instruction::Store {
                            dst: Operand::Local(0),
                            src: Operand::Value(ValueId(5)),
                            span: s,
                        },
                        Instruction::Load {
                            dst: Operand::Value(ValueId(6)),
                            src: Operand::Local(1),
                            span: s,
                        },
                        Instruction::Add {
                            dst: Operand::Value(ValueId(7)),
                            lhs: Operand::Value(ValueId(6)),
                            rhs: Operand::Const(ConstValue::Int(1)),
                            span: s,
                        },
                        Instruction::Store {
                            dst: Operand::Local(1),
                            src: Operand::Value(ValueId(7)),
                            span: s,
                        },
                        Instruction::Jmp { target: 5, span: s },
                    ],
                    successors: vec![3],
                },
                // B5 (15..18): ret i + (i64::MAX - 1)
                BasicBlock {
                    label: 5,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(ValueId(8)),
                            src: Operand::Local(0),
                            span: s,
                        },
                        Instruction::Add {
                            dst: Operand::Value(ValueId(9)),
                            lhs: Operand::Value(ValueId(8)),
                            rhs: Operand::Const(ConstValue::Int((i64::MAX - 1) as i128)),
                            span: s,
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(ValueId(9))),
                            span: s,
                        },
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![
                LocalSlot::temp(MonoType::Int(64)),
                LocalSlot::temp(MonoType::Int(64)),
            ],
            values: vec![
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 1,
                },
                ValueInfo {
                    ty: MonoType::Bool,
                    debug_name: None,
                    defining_block: 1,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 3,
                },
                ValueInfo {
                    ty: MonoType::Bool,
                    debug_name: None,
                    defining_block: 3,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 4,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 4,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 4,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 4,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 5,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 5,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(func);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("nested_inc".to_string())),
        args: vec![],
        span: s,
        def: None,
    });

    // Act
    let ir_text = emit_ir_text_for_test(&module, "nested_inc.yx").expect("emit nested loop IR");

    // Assert: 退出块中 `i + (i64::MAX - 1)` 必须走受检溢出内建，不得被 PGO 误标为 nsw。
    assert!(
        ir_text.contains("@llvm.sadd.with.overflow.i64"),
        "nested loop incrementing outer counter must keep checked overflow intrinsic:\n{ir_text}"
    );
}

#[test]
fn test_pgo_invalidates_branch_guard_when_local_overwritten_before_jump() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, LocalSlot, ModuleIR,
        Operand, ValueId, ValueInfo,
    };
    use crate::util::span::Span;

    // Arrange: B6 负向回归——比较 `Local(0) != 0` 后，在 `JmpIf` 之前把 `Local(0)` 覆写为 0；
    // 守卫必须在覆写时失效，跳转目标块 B2 内的 `10 / Local(0)` 必须保留除零 trap。
    let s = Span::dummy();
    let func = FunctionIR {
        name: "stale_guard_div".to_string(),
        def: None,
        params: vec![MonoType::Int(64)],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                // B0 (0..4): Local(0) = Arg(0); v0 = (Local(0) != 0); Local(0) = 0; JmpIf v0 -> B2 (instr 5)
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Store {
                            dst: Operand::Local(0),
                            src: Operand::Arg(0),
                            span: s,
                        },
                        Instruction::Ne {
                            dst: Operand::Value(ValueId(0)),
                            lhs: Operand::Local(0),
                            rhs: Operand::Const(ConstValue::Int(0)),
                            span: s,
                        },
                        Instruction::Store {
                            dst: Operand::Local(0),
                            src: Operand::Const(ConstValue::Int(0)),
                            span: s,
                        },
                        Instruction::JmpIf {
                            cond: Operand::Value(ValueId(0)),
                            target: 5,
                            span: s,
                        },
                    ],
                    successors: vec![1, 2],
                },
                // B1 (4..5): Ret 0
                BasicBlock {
                    label: 1,
                    instructions: vec![Instruction::Ret {
                        value: Some(Operand::Const(ConstValue::Int(0))),
                        span: s,
                    }],
                    successors: vec![],
                },
                // B2 (5..7): v1 = 10 / Local(0); Ret v1
                BasicBlock {
                    label: 2,
                    instructions: vec![
                        Instruction::Div {
                            dst: Operand::Value(ValueId(1)),
                            lhs: Operand::Const(ConstValue::Int(10)),
                            rhs: Operand::Local(0),
                            span: s,
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(ValueId(1))),
                            span: s,
                        },
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![LocalSlot::temp(MonoType::Int(64))],
            values: vec![
                ValueInfo {
                    ty: MonoType::Bool,
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 2,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(func);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("stale_guard_div".to_string())),
        args: vec![Operand::Const(ConstValue::Int(1))],
        span: s,
        def: None,
    });

    // Act
    let ir_text = emit_ir_text_for_test(&module, "stale_guard.yx").expect("emit stale-guard IR");

    // Assert
    assert!(
        ir_text.contains("div_zero_trap"),
        "overwriting Local(0) between compare and JmpIf must invalidate guard and keep div_zero_trap:\n{ir_text}"
    );
}

/// 病史：越域 Guard 不得通过 clamp 删除算术检查。
fn emit_out_of_i64_guard_arithmetic(operation: Instruction) -> String {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, ModuleIR, Operand, ValueId,
        ValueInfo,
    };
    use crate::util::span::Span;

    // `2^63` 在 LLVM 发射层以 `i64::MIN` 位形装载，不能用来收窄 i64 抽象区间。
    let s = Span::dummy();
    let func = FunctionIR {
        name: "out_of_i64_guard".to_string(),
        def: None,
        params: vec![MonoType::Int(64)],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Ge {
                            dst: Operand::Value(ValueId(0)),
                            lhs: Operand::Arg(0),
                            rhs: Operand::Const(ConstValue::Int((i64::MAX as i128) + 1)),
                            span: s,
                        },
                        // B2 从扁平指令索引 3 开始。
                        Instruction::JmpIf {
                            cond: Operand::Value(ValueId(0)),
                            target: 3,
                            span: s,
                        },
                    ],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![Instruction::Ret {
                        value: Some(Operand::Const(ConstValue::Int(0))),
                        span: s,
                    }],
                    successors: vec![],
                },
                BasicBlock {
                    label: 2,
                    instructions: vec![
                        operation,
                        Instruction::Ret {
                            value: Some(Operand::Value(ValueId(1))),
                            span: s,
                        },
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
            values: vec![
                ValueInfo {
                    ty: MonoType::Bool,
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 2,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(func);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("out_of_i64_guard".to_string())),
        args: vec![Operand::Const(ConstValue::Int(0))],
        span: s,
        def: None,
    });

    emit_ir_text_for_test(&module, "out_of_i64_guard.yx")
        .expect("emit IR with an out-of-i64 comparison guard")
}

#[test]
fn test_pgo_out_of_i64_guard_keeps_div_zero_trap() {
    use crate::middle::ir::ir::{ConstValue, Instruction, Operand, ValueId};
    use crate::util::span::Span;

    // Arrange
    let division = Instruction::Div {
        dst: Operand::Value(ValueId(1)),
        lhs: Operand::Const(ConstValue::Int(10)),
        rhs: Operand::Arg(0),
        span: Span::dummy(),
    };

    // Act
    let ir_text = emit_out_of_i64_guard_arithmetic(division);

    // Assert：`x = 0` 时实际 Guard 为真，必须保留除零检查。
    assert!(
        ir_text.contains("call void @__yx_rt_div_zero_trap"),
        "out-of-i64 comparison must not remove the division trap:\n{ir_text}"
    );
}

#[test]
fn test_pgo_out_of_i64_guard_keeps_sub_overflow_trap() {
    use crate::middle::ir::ir::{ConstValue, Instruction, Operand, ValueId};
    use crate::util::span::Span;

    // Arrange
    let subtraction = Instruction::Sub {
        dst: Operand::Value(ValueId(1)),
        lhs: Operand::Arg(0),
        rhs: Operand::Const(ConstValue::Int(1)),
        span: Span::dummy(),
    };

    // Act
    let ir_text = emit_out_of_i64_guard_arithmetic(subtraction);

    // Assert
    assert!(
        ir_text.contains("call { i64, i1 } @llvm.ssub.with.overflow.i64"),
        "out-of-i64 comparison must not remove the subtraction overflow check:\n{ir_text}"
    );
}

#[test]
fn test_extern_c_static_abi_emits_direct_declarations_and_cstr_marshalling() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::frontend::core::types::identity::Nominal;
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FfiBinding, FfiLibBinding, FunctionBody, FunctionIR, Instruction,
        ModuleIR, Operand, ValueId, ValueInfo,
    };
    use crate::util::span::Span;

    // Arrange: 构造包含标量 C 函数、不透明句柄创建/消费函数、String 隔离编组函数的 IR 模块。
    let s = Span::dummy();
    let handle_ty = MonoType::TypeRef(Nominal::flat("Handle").expect("Handle name"));
    let str_ty = MonoType::make_string();
    let caller = FunctionIR {
        name: "run_c_calls".to_string(),
        def: None,
        params: vec![MonoType::Int(64)],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Call {
                        dst: Some(Operand::Value(ValueId(0))),
                        func: Operand::Const(ConstValue::String("c_add".to_string())),
                        args: vec![Operand::Arg(0), Operand::Const(ConstValue::Int(7))],
                        span: s,
                        def: None,
                    },
                    Instruction::Call {
                        dst: Some(Operand::Value(ValueId(1))),
                        func: Operand::Const(ConstValue::String("make_handle".to_string())),
                        args: vec![],
                        span: s,
                        def: None,
                    },
                    Instruction::Call {
                        dst: Some(Operand::Value(ValueId(2))),
                        func: Operand::Const(ConstValue::String("use_handle".to_string())),
                        args: vec![Operand::Value(ValueId(1))],
                        span: s,
                        def: None,
                    },
                    Instruction::Call {
                        dst: Some(Operand::Value(ValueId(3))),
                        func: Operand::Const(ConstValue::String("c_greet".to_string())),
                        args: vec![Operand::Const(ConstValue::String("world".to_string()))],
                        span: s,
                        def: None,
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(3)),
                        span: s,
                    },
                    Instruction::Add {
                        dst: Operand::Value(ValueId(4)),
                        lhs: Operand::Value(ValueId(0)),
                        rhs: Operand::Value(ValueId(2)),
                        span: s,
                    },
                    Instruction::Ret {
                        value: Some(Operand::Value(ValueId(4))),
                        span: s,
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: vec![
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: handle_ty.clone(),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: str_ty.clone(),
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
    module.ffi_libs.push(FfiLibBinding {
        id: 0,
        mechanism: "c".to_string(),
        lib_name: "libdemo.a".to_string(),
    });
    module.ffi_bindings.push(FfiBinding::TypeBinding {
        type_name: "Handle".to_string(),
        lib_id: 0,
        symbol: "demo_handle".to_string(),
    });
    module.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "c_add".to_string(),
        lib_id: 0,
        symbol: "demo_add_i64".to_string(),
        params: vec![MonoType::Int(64), MonoType::Int(64)],
        return_type: MonoType::Int(64),
    });
    module.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "make_handle".to_string(),
        lib_id: 0,
        symbol: "demo_handle_new".to_string(),
        params: vec![],
        return_type: handle_ty.clone(),
    });
    module.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "use_handle".to_string(),
        lib_id: 0,
        symbol: "demo_handle_val".to_string(),
        params: vec![handle_ty],
        return_type: MonoType::Int(32),
    });
    module.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "c_greet".to_string(),
        lib_id: 0,
        symbol: "demo_greet".to_string(),
        params: vec![str_ty.clone()],
        return_type: str_ty,
    });
    module.functions.push(caller);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("run_c_calls".to_string())),
        args: vec![Operand::Const(ConstValue::Int(1))],
        span: s,
        def: None,
    });

    // Act
    let ir_text = emit_ir_text_for_test(&module, "ffi_direct.yx").expect("emit direct C ABI IR");

    // Assert: 零 trampoline 直接声明并调用真实 C 符号，String 走临时区隔离编组。
    for needle in [
        "declare i64 @demo_add_i64(i64, i64)",
        "declare ptr @demo_handle_new()",
        "declare i32 @demo_handle_val(ptr)",
        "declare ptr @demo_greet(ptr)",
        "call i64 @demo_add_i64(",
        "call ptr @demo_handle_new()",
        "call i32 @demo_handle_val(",
        "call ptr @__yx_rt_cstr_acquire(",
        "call void @__yx_rt_cstr_release(",
        "call ptr @__yx_rt_str_from_cstr(",
    ] {
        assert!(
            ir_text.contains(needle),
            "expected {needle:?} in direct C ABI LLVM IR:\n{ir_text}"
        );
    }
    let copy_pos = ir_text
        .find("call ptr @__yx_rt_str_from_cstr(")
        .expect("str_from_cstr call must exist");
    let release_pos = ir_text
        .find("call void @__yx_rt_cstr_release(")
        .expect("cstr_release call must exist");
    assert!(
        copy_pos < release_pos,
        "return CStr copy must run BEFORE releasing temp input cstr buffers to avoid UAF:\n{ir_text}"
    );
}

#[test]
fn test_extern_c_rejects_unverified_transparent_struct_abi() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::frontend::core::types::identity::Nominal;
    use crate::middle::ir::ir::{
        FfiBinding, FfiLibBinding, FunctionBody, FunctionIR, ModuleIR, TypeDeclBody, TypeDeclField,
    };

    // Arrange: 3 字段 24B 结构体与异构 (Int, Float) 结构体均超出已验证 C ABI 白名单。
    let make_field = |name: &str, ty: MonoType| TypeDeclField {
        name: name.to_string(),
        ty,
        is_mut: false,
        has_default: false,
        quantity: None,
        is_method: false,
    };

    let triple_id = Nominal::flat("Triple").expect("valid Triple nominal");
    let mut module_triple = ModuleIR::default();
    module_triple.ffi_libs.push(FfiLibBinding {
        id: 0,
        mechanism: "c".to_string(),
        lib_name: "libdemo.a".to_string(),
    });
    module_triple.functions.push(FunctionIR {
        name: "Triple".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::TypeDecl {
            body: TypeDeclBody {
                fields: vec![
                    make_field("a", MonoType::Int(64)),
                    make_field("b", MonoType::Int(64)),
                    make_field("c", MonoType::Int(64)),
                ],
                self_type: MonoType::TypeRef(triple_id.clone()),
                identity: triple_id.clone(),
                predicate_constraint: None,
            },
        },
    });
    module_triple.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "sum_triple".to_string(),
        lib_id: 0,
        symbol: "c_sum_triple".to_string(),
        params: vec![MonoType::TypeRef(triple_id)],
        return_type: MonoType::Int(64),
    });

    let mixed_id = Nominal::flat("Mixed").expect("valid Mixed nominal");
    let mut module_mixed = ModuleIR::default();
    module_mixed.ffi_libs.push(FfiLibBinding {
        id: 0,
        mechanism: "c".to_string(),
        lib_name: "libdemo.a".to_string(),
    });
    module_mixed.functions.push(FunctionIR {
        name: "Mixed".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::TypeDecl {
            body: TypeDeclBody {
                fields: vec![
                    make_field("a", MonoType::Int(64)),
                    make_field("b", MonoType::Float(64)),
                ],
                self_type: MonoType::TypeRef(mixed_id.clone()),
                identity: mixed_id.clone(),
                predicate_constraint: None,
            },
        },
    });
    module_mixed.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "take_mixed".to_string(),
        lib_id: 0,
        symbol: "c_take_mixed".to_string(),
        params: vec![MonoType::TypeRef(mixed_id)],
        return_type: MonoType::Int(64),
    });

    let pair_id = Nominal::flat("Pair").expect("valid Pair nominal");
    let mut module_reg_spill = ModuleIR::default();
    module_reg_spill.ffi_libs.push(FfiLibBinding {
        id: 0,
        mechanism: "c".to_string(),
        lib_name: "libdemo.a".to_string(),
    });
    module_reg_spill.functions.push(FunctionIR {
        name: "Pair".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::TypeDecl {
            body: TypeDeclBody {
                fields: vec![
                    make_field("x", MonoType::Int(64)),
                    make_field("y", MonoType::Int(64)),
                ],
                self_type: MonoType::TypeRef(pair_id.clone()),
                identity: pair_id.clone(),
                predicate_constraint: None,
            },
        },
    });
    module_reg_spill.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "read_pair".to_string(),
        lib_id: 0,
        symbol: "c_read_pair".to_string(),
        params: vec![
            MonoType::Int(64),
            MonoType::Int(64),
            MonoType::Int(64),
            MonoType::Int(64),
            MonoType::Int(64),
            MonoType::TypeRef(pair_id),
        ],
        return_type: MonoType::Int(64),
    });

    // Act
    let err_triple = emit_ir_text_for_test(&module_triple, "triple.yx")
        .expect_err("24B 3-field struct must be rejected from direct C ABI");
    let err_mixed = emit_ir_text_for_test(&module_mixed, "mixed.yx")
        .expect_err("heterogeneous (Int, Float) struct must be rejected from direct C ABI");
    let err_spill = emit_ir_text_for_test(&module_reg_spill, "pair_spill.yx")
        .expect_err("2-field struct after 5 GPR args must be rejected to prevent SysV stack split");

    // Assert
    assert!(
        err_triple.to_string().contains("homogeneous 64-bit scalar"),
        "expected homogeneous C ABI rejection for Triple, got: {err_triple:#}"
    );
    assert!(
        err_mixed.to_string().contains("homogeneous 64-bit scalar"),
        "expected homogeneous C ABI rejection for Mixed, got: {err_mixed:#}"
    );
    assert!(
        err_spill.to_string().contains("6-GPR window"),
        "expected register window rejection for read_pair, got: {err_spill:#}"
    );
}

#[test]
fn test_extern_c_rejects_cross_library_symbol_collision_and_nul_bytes() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::middle::ir::ir::{FfiBinding, FfiLibBinding, ModuleIR};

    // Arrange: 跨库同名 C 符号、同库签名冲突、含 NUL 符号名以及含 NUL 库名。
    let mut collision_mod = ModuleIR::default();
    collision_mod.ffi_libs.push(FfiLibBinding {
        id: 0,
        mechanism: "c".to_string(),
        lib_name: "liba.a".to_string(),
    });
    collision_mod.ffi_libs.push(FfiLibBinding {
        id: 1,
        mechanism: "c".to_string(),
        lib_name: "libb.a".to_string(),
    });
    collision_mod.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "a_ver".to_string(),
        lib_id: 0,
        symbol: "get_version".to_string(),
        params: vec![],
        return_type: MonoType::Int(64),
    });
    collision_mod.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "b_ver".to_string(),
        lib_id: 1,
        symbol: "get_version".to_string(),
        params: vec![],
        return_type: MonoType::Int(64),
    });

    let mut sig_conflict_mod = ModuleIR::default();
    sig_conflict_mod.ffi_libs.push(FfiLibBinding {
        id: 0,
        mechanism: "c".to_string(),
        lib_name: "liba.a".to_string(),
    });
    sig_conflict_mod.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "f_i32".to_string(),
        lib_id: 0,
        symbol: "same_sym".to_string(),
        params: vec![MonoType::Int(32)],
        return_type: MonoType::Int(64),
    });
    sig_conflict_mod.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "f_f64".to_string(),
        lib_id: 0,
        symbol: "same_sym".to_string(),
        params: vec![MonoType::Float(64)],
        return_type: MonoType::Int(64),
    });

    let mut nul_mod = ModuleIR::default();
    nul_mod.ffi_libs.push(FfiLibBinding {
        id: 0,
        mechanism: "c".to_string(),
        lib_name: "liba.a".to_string(),
    });
    nul_mod.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "bad_sym".to_string(),
        lib_id: 0,
        symbol: "puts\0extra".to_string(),
        params: vec![],
        return_type: MonoType::Int(32),
    });

    let mut nul_lib_mod = ModuleIR::default();
    nul_lib_mod.ffi_libs.push(FfiLibBinding {
        id: 0,
        mechanism: "c".to_string(),
        lib_name: "liba.a\0evil".to_string(),
    });

    // Act
    let collision_err = emit_ir_text_for_test(&collision_mod, "collision.yx")
        .expect_err("same C symbol bound to two different libraries must be rejected");
    let sig_conflict_err = emit_ir_text_for_test(&sig_conflict_mod, "sig_conflict.yx")
        .expect_err("same C symbol bound with conflicting signatures must be rejected");
    let nul_err = emit_ir_text_for_test(&nul_mod, "nul.yx")
        .expect_err("C symbol containing NUL byte must be rejected");
    let nul_lib_err = emit_ir_text_for_test(&nul_lib_mod, "nul_lib.yx")
        .expect_err("FFI library name containing NUL byte must be rejected");

    // Assert
    assert!(
        collision_err.to_string().contains("multiple libraries"),
        "expected cross-library collision message, got: {collision_err:#}"
    );
    assert!(
        sig_conflict_err.to_string().contains("conflicting C ABI"),
        "expected conflicting signature message, got: {sig_conflict_err:#}"
    );
    assert!(
        nul_err.to_string().contains("NUL"),
        "expected NUL symbol rejection message, got: {nul_err:#}"
    );
    assert!(
        nul_lib_err.to_string().contains("NUL"),
        "expected NUL library name rejection message, got: {nul_lib_err:#}"
    );
}

#[test]
fn test_extern_c_narrow_signed_int_and_bool_emit_signext_zeroext_attributes() {
    use crate::backends::llvm::emit_ir_text_for_test;
    use crate::frontend::core::sema::MonoType;
    use crate::middle::ir::ir::{
        BasicBlock, ConstValue, FfiBinding, FfiLibBinding, FunctionBody, FunctionIR, Instruction,
        ModuleIR, Operand, ValueId, ValueInfo,
    };
    use crate::util::span::Span;

    // Arrange: 窄有符号整数 I8/I16 参数和返回值必须带 `signext`，Bool 必须带 `zeroext`。
    let s = Span::dummy();
    let caller = FunctionIR {
        name: "call_narrow".to_string(),
        def: None,
        params: vec![MonoType::Int(64), MonoType::Bool],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Call {
                        dst: Some(Operand::Value(ValueId(0))),
                        func: Operand::Const(ConstValue::String("c_widen".to_string())),
                        args: vec![Operand::Arg(0), Operand::Arg(0), Operand::Arg(1)],
                        span: s,
                        def: None,
                    },
                    Instruction::Ret {
                        value: Some(Operand::Value(ValueId(0))),
                        span: s,
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: vec![ValueInfo {
                ty: MonoType::Int(64),
                debug_name: None,
                defining_block: 0,
            }],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.ffi_libs.push(FfiLibBinding {
        id: 0,
        mechanism: "c".to_string(),
        lib_name: "libdemo.a".to_string(),
    });
    module.ffi_bindings.push(FfiBinding::FuncBinding {
        func_name: "c_widen".to_string(),
        lib_id: 0,
        symbol: "demo_widen_narrow".to_string(),
        params: vec![MonoType::Int(8), MonoType::Int(16), MonoType::Bool],
        return_type: MonoType::Int(8),
    });
    module.functions.push(caller);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("call_narrow".to_string())),
        args: vec![
            Operand::Const(ConstValue::Int(-1)),
            Operand::Const(ConstValue::Bool(true)),
        ],
        span: s,
        def: None,
    });

    // Act
    let ir_text = emit_ir_text_for_test(&module, "narrow_ext.yx").expect("emit narrow ABI IR");

    // Assert
    assert!(
        ir_text
            .contains("declare signext i8 @demo_widen_narrow(i8 signext, i16 signext, i8 zeroext)"),
        "external declaration must carry signext/zeroext attributes:\n{ir_text}"
    );
    assert!(
        ir_text.contains("call signext i8 @demo_widen_narrow(i8 signext "),
        "call site must carry matching signext/zeroext attributes:\n{ir_text}"
    );
    assert!(
        ir_text.contains("i16 signext ") && ir_text.contains("i8 zeroext "),
        "call site must include signext on i16 and zeroext on bool:\n{ir_text}"
    );
}
