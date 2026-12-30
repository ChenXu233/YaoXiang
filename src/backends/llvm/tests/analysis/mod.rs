//! AOT 分析层单元测试 — 基于 RFC-018 与 `llvm-aot-execution.md` 阶段 1
//!
//! 覆盖 `ValueInfo.ty` 值证据、显式未知/不支持类型、`verify_ssa` 入口、
//! `Phi` 的类型证据与 incoming 判定，以及批次 3.5 收窄后的 `Local` 汇合读边界；
//! 批次 4.1 起覆盖 `String` 六种比较的接受集与混型拒绝边界（依据设计文档
//! 「运行时 ABI 约定（首版）」与「支持集」）；S6.2a 起覆盖 curry 生成的非空
//! `MakeClosure.env` 布局（Int/Bool/Float/String、多站点一致）与 upvalue 指令的
//! 只读边界。S3.3/#614 起覆盖局部槽释放事实：全释放 + 帧前段/重复 Drop/读后 Drop
//! 拒绝 + 非出口/无名/Int 可接受。S4.2 起覆盖 `Dict(K, V)` 的接受集（字面量、
//! 键查/写、`contains`、长度、空字典与具名槽类型事实）与拒绝边界（嵌套键值、
//! `Float` 键、异型键值、容器全局、容器 env、`Contains` 的 `Vec` 口）。目录模块按
//! test-specification 1.1/1.4 声明。

use std::collections::HashSet;

use crate::backends::llvm::analysis::{
    analyze_module, fn_signature, owned_value_rule, owns_heap_object, phi_transfers,
    ContainerScalar, OwnedValueRule, ScalarType,
};
use crate::frontend::core::sema::MonoType;
use crate::frontend::core::types::identity::Nominal;
use crate::middle::ir::ir::{
    BasicBlock, ConstValue, FunctionBody, FunctionIR, GlobalSlot, Instruction, LocalSlot, ModuleIR,
    Operand, ValueId, ValueInfo,
};
use crate::util::span::Span;

/// 带真实行/列的 span：拒绝诊断必须能定位到源码位置。
fn at(
    line: usize,
    column: usize,
) -> Span {
    let position = crate::util::span::Position::new(line, column);
    Span::new(position, position)
}

fn base_function(
    return_type: MonoType,
    values: Vec<ValueInfo>,
    instructions: Vec<Instruction>,
) -> FunctionIR {
    FunctionIR {
        name: "f".to_string(),
        def: None,
        params: vec![],
        return_type,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions,
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values,
            value_slots: vec![],
        },
    }
}

fn module_with(function: FunctionIR) -> ModuleIR {
    let mut module = ModuleIR::default();
    module.functions.push(function);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("f".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

fn load_value(
    id: u32,
    src: Operand,
) -> Instruction {
    Instruction::Load {
        dst: Operand::Value(ValueId(id)),
        src,
        span: Span::dummy(),
    }
}

fn load_local(
    slot: usize,
    src: Operand,
) -> Instruction {
    Instruction::Load {
        dst: Operand::Local(slot),
        src,
        span: Span::dummy(),
    }
}

fn ret_value(id: u32) -> Instruction {
    Instruction::Ret {
        value: Some(Operand::Value(ValueId(id))),
        span: Span::dummy(),
    }
}

#[test]
fn test_native_value_type_known_scalar_passes() {
    // Arrange
    let function = base_function(
        MonoType::Int(64),
        vec![ValueInfo {
            ty: MonoType::Int(64),
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            load_value(0, Operand::Const(ConstValue::Int(1))),
            ret_value(0),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis =
        analyze_module(&module, "value_known.yx").expect("known scalar value should be accepted");

    // Assert
    assert_eq!(
        analysis.functions["f"].values[0],
        MonoType::Int(64),
        "known value type must be carried from ValueInfo"
    );
}

#[test]
fn test_native_explicit_unknown_value_is_rejected() {
    // Arrange
    let function = base_function(
        MonoType::Int(64),
        vec![ValueInfo {
            ty: MonoType::TypeRef(Nominal::flat("?").expect("'?' is a valid bare type name")),
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            load_value(0, Operand::Const(ConstValue::Int(1))),
            ret_value(0),
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "value_unknown.yx")
        .err()
        .expect("explicit unknown value type must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("ValueId(0)") && detail.contains("TypeRef(\"?\")"),
        "diagnostic must include value id and original type: {detail}"
    );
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

/// 以 curry 包装层为模块入口的模块：可达性从 `entry_function` 出发，
/// init 里不必凑出与形参对齐的调用实参（本组判据只跑分析层）。
fn curry_module(creator: FunctionIR) -> ModuleIR {
    let name = creator.name.clone();
    ModuleIR {
        entry_function: Some(name),
        functions: vec![creator],
        ..Default::default()
    }
}

/// 帧前段的槽位表：`env` 槽 + 形参槽。`verify_ssa` 的槽位越界判据要求
/// `locals` 表长覆盖被引用的槽号，故夹具按帧前段长度补齐（类型只是占位）。
fn frame_slots(count: usize) -> Vec<LocalSlot> {
    (0..count)
        .map(|_| LocalSlot::temp(MonoType::Int(64)))
        .collect()
}

/// curry 包装层：本层形参 `Local(0)` 作 env，返回下一层的函数值。
fn curry_creator(
    env: Vec<Operand>,
    span: Span,
) -> FunctionIR {
    let mut creator = base_function(
        MonoType::Void,
        vec![
            ValueInfo {
                ty: fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
                debug_name: None,
                defining_block: 0,
            },
            ValueInfo {
                ty: fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
                debug_name: None,
                defining_block: 0,
            },
        ],
        vec![
            Instruction::MakeClosure {
                dst: Operand::Value(ValueId(0)),
                func: "curry_layer".to_string(),
                def: None,
                env,
                span,
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    creator.params = vec![MonoType::Int(64), MonoType::Bool];
    creator.return_type = fn_type(vec![MonoType::Int(64)], MonoType::Int(64));
    if let FunctionBody::Code { locals, .. } = &mut creator.body {
        *locals = frame_slots(2);
    }
    creator
}

/// 被 curry 创建的闭包层：帧前段 `0..env_len` 是 env 槽，形参在 `env_len..`。
fn curry_layer(
    env_len: usize,
    params: Vec<MonoType>,
    values: Vec<ValueInfo>,
    instructions: Vec<Instruction>,
) -> FunctionIR {
    let mut layer = base_function(MonoType::Int(64), values, instructions);
    layer.name = "curry_layer".to_string();
    if let FunctionBody::Code { locals, .. } = &mut layer.body {
        *locals = frame_slots(env_len + params.len());
    }
    layer.params = params;
    layer
}

#[test]
fn test_native_curry_env_layout_is_recorded() {
    // Arrange：包装层的 env 操作数带既有类型事实（形参 Int），闭包层按同一布局
    // 铺帧前段并读两个槽（env 槽 0 + 形参槽 1）。
    let creator = curry_creator(vec![Operand::Local(0)], at(3, 5));
    let layer = curry_layer(
        1,
        vec![MonoType::Int(64)],
        vec![],
        vec![
            Instruction::Add {
                dst: Operand::Local(1),
                lhs: Operand::Local(0),
                rhs: Operand::Local(1),
                span: at(4, 9),
            },
            Instruction::Ret {
                value: Some(Operand::Local(1)),
                span: Span::dummy(),
            },
        ],
    );
    let mut module = curry_module(creator);
    module.functions.push(layer);

    // Act
    let analysis = analyze_module(&module, "curry_env.yx")
        .expect("a curry-generated environment must be accepted");

    // Assert
    assert_eq!(
        analysis.signatures["curry_layer"].closure_env.as_deref(),
        Some(&[ScalarType::Int][..]),
        "the environment layout must come from the creation-site operand types"
    );
    assert_eq!(
        analysis.functions["curry_layer"].locals.get(&0),
        Some(&ScalarType::Int),
        "the environment slot 0 must be typed by the recorded layout"
    );
}

#[test]
fn test_native_native_function_value_is_rejected() {
    // Arrange：std 原生函数值（不在本模块的 MakeClosure 目标集合里）。
    let function = base_function(
        MonoType::Void,
        vec![ValueInfo {
            ty: fn_type(vec![], MonoType::Void),
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            Instruction::MakeClosure {
                dst: Operand::Value(ValueId(0)),
                func: "std.io.println".to_string(),
                def: None,
                env: vec![],
                span: at(4, 9),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "native_value.yx")
        .err()
        .expect("native function value must be rejected");

    // Assert：native 函数值的拒绝发生在模块级预检（`MakeClosure` 的目标必须是本模块
    // 函数），不是逐站点的那条防御性判据——两者是同一条边界，诊断文案取可达的那条。
    let detail = error.to_string();
    assert!(
        detail.contains("is not a module function"),
        "diagnostic must name the native function-value boundary: {detail}"
    );
    assert!(
        detail.contains("std.io.println"),
        "diagnostic must name the rejected target: {detail}"
    );
}

#[test]
fn test_native_load_upvalue_outside_env_is_rejected() {
    // Arrange：普通函数（没有隐藏 env）里的 LoadUpvalue 没有环境可读，带位置拒绝。
    let function = base_function(
        MonoType::Int(64),
        vec![ValueInfo {
            ty: MonoType::Int(64),
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            Instruction::LoadUpvalue {
                dst: Operand::Value(ValueId(0)),
                upvalue_idx: 0,
                span: at(5, 3),
            },
            ret_value(0),
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "upvalue.yx")
        .err()
        .expect("LoadUpvalue without an environment must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("LoadUpvalue(0) is outside this closure's environment (0 field(s))"),
        "diagnostic must name the missing environment: {detail}"
    );
    assert!(
        detail.contains("upvalue.yx:5:3"),
        "diagnostic must carry the instruction position: {detail}"
    );
}

#[test]
fn test_native_store_upvalue_is_rejected_with_position() {
    // Arrange：curry 的环境是只读值捕获，写入需要可变捕获语义——带位置拒绝。
    let creator = curry_creator(vec![Operand::Local(0)], at(3, 5));
    let layer = curry_layer(
        1,
        vec![MonoType::Int(64)],
        vec![],
        vec![
            Instruction::StoreUpvalue {
                src: Operand::Local(1),
                upvalue_idx: 0,
                span: at(7, 11),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let mut module = curry_module(creator);
    module.functions.push(layer);

    // Act
    let error = analyze_module(&module, "store_upvalue.yx")
        .err()
        .expect("StoreUpvalue must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("StoreUpvalue is outside the native AOT support set"),
        "diagnostic must name the read-only environment boundary: {detail}"
    );
    assert!(
        detail.contains("store_upvalue.yx:7:11"),
        "diagnostic must carry the instruction position: {detail}"
    );
}

#[test]
fn test_native_load_upvalue_unknown_destination_is_rejected() {
    // Arrange：env 布局已知（Int），但 `LoadUpvalue` 的 dst 在值表里是显式未知——
    // L4 不用 env 布局回填值表类型，带位置拒绝（不静默替生产端定型）。
    let creator = curry_creator(vec![Operand::Local(0)], at(3, 5));
    let layer = curry_layer(
        1,
        vec![MonoType::Int(64)],
        vec![ValueInfo {
            ty: MonoType::TypeRef(Nominal::flat("?").expect("'?' is a valid bare type name")),
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            Instruction::LoadUpvalue {
                dst: Operand::Value(ValueId(0)),
                upvalue_idx: 0,
                span: at(8, 13),
            },
            Instruction::Ret {
                value: Some(Operand::Local(1)),
                span: Span::dummy(),
            },
        ],
    );
    let mut module = curry_module(creator);
    module.functions.push(layer);

    // Act
    let error = analyze_module(&module, "upvalue_unknown.yx")
        .err()
        .expect("an explicitly unknown LoadUpvalue destination must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("whose ValueInfo type is explicitly unknown"),
        "diagnostic must name the unknown value-table type: {detail}"
    );
    assert!(
        detail.contains("upvalue_unknown.yx:8:13"),
        "diagnostic must carry the instruction position: {detail}"
    );
}

#[test]
fn test_native_load_upvalue_typed_destination_is_accepted() {
    // Arrange：与未知类型负例同构，但生产端已经给出 LoadUpvalue 结果类型。
    let creator = curry_creator(vec![Operand::Local(0)], at(3, 5));
    let layer = curry_layer(
        1,
        vec![MonoType::Int(64)],
        vec![ValueInfo {
            ty: MonoType::Int(64),
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            Instruction::LoadUpvalue {
                dst: Operand::Value(ValueId(0)),
                upvalue_idx: 0,
                span: at(8, 13),
            },
            Instruction::Ret {
                value: Some(Operand::Local(1)),
                span: Span::dummy(),
            },
        ],
    );
    let mut module = curry_module(creator);
    module.functions.push(layer);

    // Act
    let analysis = analyze_module(&module, "upvalue_typed.yx")
        .expect("a typed LoadUpvalue destination must be accepted");

    // Assert
    assert_eq!(
        analysis.functions["curry_layer"].values[0],
        MonoType::Int(64),
        "AOT must preserve the production-side upvalue value type"
    );
}

#[test]
fn test_native_closure_env_layout_mismatch_is_rejected() {
    // Arrange：同一闭包目标的两个创建点给出不同布局（Int vs Bool）——隐藏 env
    // ABI 只有一套布局，第二个站点必须带位置拒绝。
    let mut creator = curry_creator(vec![Operand::Local(0)], at(3, 5));
    let FunctionBody::Code { blocks, .. } = &mut creator.body else {
        panic!("curry creator is a code body");
    };
    blocks[0].instructions.insert(
        1,
        Instruction::MakeClosure {
            dst: Operand::Value(ValueId(1)),
            func: "curry_layer".to_string(),
            def: None,
            env: vec![Operand::Local(1)],
            span: at(6, 7),
        },
    );
    let layer = curry_layer(
        1,
        vec![],
        vec![],
        vec![Instruction::Ret {
            value: None,
            span: Span::dummy(),
        }],
    );
    let mut module = curry_module(creator);
    module.functions.push(layer);

    // Act
    let error = analyze_module(&module, "env_mismatch.yx")
        .err()
        .expect("inconsistent environment layouts must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("has env layout [Bool] here but [Int] at an earlier creation site"),
        "diagnostic must name both layouts: {detail}"
    );
    assert!(
        detail.contains("env_mismatch.yx:6:7"),
        "diagnostic must carry the offending creation site: {detail}"
    );
}

#[test]
fn test_native_closure_env_function_value_is_rejected() {
    // Arrange：env 操作数是函数值（Closure）——本片环境边界只开到
    // Int/Bool/Float/String，带位置拒绝，不静默当 Void。
    let mut creator = curry_creator(vec![Operand::Local(0)], at(2, 1));
    creator.params = vec![fn_type(vec![MonoType::Int(64)], MonoType::Int(64))];
    let layer = curry_layer(
        1,
        vec![],
        vec![],
        vec![Instruction::Ret {
            value: None,
            span: Span::dummy(),
        }],
    );
    let mut module = curry_module(creator);
    module.functions.push(layer);

    // Act
    let error = analyze_module(&module, "env_closure.yx")
        .err()
        .expect("a function-valued environment field must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("closure environment boundary covers"),
        "diagnostic must name the environment type boundary: {detail}"
    );
    assert!(
        detail.contains("env_closure.yx:2:1"),
        "diagnostic must carry the creation-site position: {detail}"
    );
}

#[test]
fn test_native_unsupported_value_type_is_rejected() {
    // Arrange
    let function = base_function(
        MonoType::Int(64),
        // 容器类型仍在支持集外（`Float` 自批次 4.5 起已是标量支持集成员，不能再当
        // 「不支持类型」的样例）。
        vec![ValueInfo {
            ty: MonoType::Generic {
                name: Nominal::flat("List").expect("List is a valid bare type name"),
                args: vec![MonoType::Int(64)],
            },
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            load_value(0, Operand::Const(ConstValue::Int(1))),
            ret_value(0),
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "value_unsupported.yx")
        .err()
        .expect("unsupported value type must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("ValueId(0)") && detail.contains("List"),
        "diagnostic must include value id and unsupported type: {detail}"
    );
}

#[test]
fn test_native_multi_definition_value_is_rejected_by_verify_ssa() {
    // Arrange
    let function = base_function(
        MonoType::Int(64),
        vec![ValueInfo {
            ty: MonoType::Int(64),
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            load_value(0, Operand::Const(ConstValue::Int(1))),
            load_value(0, Operand::Const(ConstValue::Int(2))),
            ret_value(0),
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "value_double.yx")
        .err()
        .expect("multi-definition value must fail SSA entry verification");

    // Assert
    assert!(
        error.to_string().contains("verification"),
        "diagnostic must identify SSA verification: {error}"
    );
}

// ── 跨子模块共享构造助手 ────────────────────────────────────

fn string_mono() -> MonoType {
    MonoType::Generic {
        name: Nominal::flat("String").expect("String is a valid bare type name"),
        args: Vec::new(),
    }
}

fn jmp_to(target: usize) -> Instruction {
    Instruction::Jmp {
        target,
        span: Span::dummy(),
    }
}

/// 汇合块的 Phi：dst 固定 `ValueId(1)`，唯一 incoming 取前驱 `label` 的源值。
fn phi_incoming(
    label: usize,
    source: u32,
) -> Instruction {
    Instruction::Phi {
        dst: Operand::Value(ValueId(1)),
        incoming: vec![(label, Operand::Value(ValueId(source)))],
        span: Span::dummy(),
    }
}

/// String 类型的值表项：批次 4.1 的六种比较都要求两侧取到同一具体类型。
fn string_value_info(block: usize) -> ValueInfo {
    ValueInfo {
        ty: MonoType::Generic {
            name: Nominal::flat("String").expect("String is a valid bare type name"),
            args: Vec::new(),
        },
        debug_name: None,
        defining_block: block,
    }
}

fn bool_value_info(block: usize) -> ValueInfo {
    ValueInfo {
        ty: MonoType::Bool,
        debug_name: None,
        defining_block: block,
    }
}

fn int_value_info(block: usize) -> ValueInfo {
    ValueInfo {
        ty: MonoType::Int(64),
        debug_name: None,
        defining_block: block,
    }
}

/// String 的单态类型（`ScalarType::from_mono` 只认 `Generic{"String"}`）。
/// 具名局部槽：只有 `name=Some` 的槽可能是局部释放点（Q2）。
fn named_local(
    name: &str,
    ty: MonoType,
) -> LocalSlot {
    LocalSlot {
        name: Some(name.to_string()),
        declared_name: None,
        ty,
        scope_depth: 0,
        quantity: None,
        origin: None,
    }
}

/// 单块函数 + 自定义槽位表（`base_function` 的 locals 是空表）。
fn function_with_locals(
    return_type: MonoType,
    locals: Vec<LocalSlot>,
    values: Vec<ValueInfo>,
    instructions: Vec<Instruction>,
) -> FunctionIR {
    let mut function = base_function(return_type, values, instructions);
    if let FunctionBody::Code { locals: slots, .. } = &mut function.body {
        *slots = locals;
    }
    function
}

fn tuple_mono(fields: Vec<MonoType>) -> MonoType {
    MonoType::make_tuple(fields)
}

fn tuple_value_at(
    fields: Vec<MonoType>,
    defining_block: usize,
) -> ValueInfo {
    ValueInfo {
        ty: tuple_mono(fields),
        debug_name: None,
        defining_block,
    }
}

/// Vec(T) 的 MonoType（源名 List 已由前端归一为 Vec，见
/// MonoType::source_container_face）。
fn vec_mono(element: MonoType) -> MonoType {
    MonoType::make_vec(element)
}

fn vec_value_at(
    element: MonoType,
    defining_block: usize,
) -> ValueInfo {
    ValueInfo {
        ty: vec_mono(element),
        debug_name: None,
        defining_block,
    }
}

fn unknown_value_at(defining_block: usize) -> ValueInfo {
    ValueInfo {
        ty: MonoType::TypeRef(Nominal::flat("?").expect("'?' is a valid bare type name")),
        debug_name: None,
        defining_block,
    }
}

fn alloc_array(
    dst: Operand,
    length: i128,
    span: Span,
) -> Instruction {
    Instruction::AllocArray {
        dst,
        size: Operand::Const(ConstValue::Int(length)),
        elem_size: Operand::Const(ConstValue::Int(1)),
        span,
    }
}

mod dict_and_struct;
mod phi_and_locals;
mod scalars_and_drops;
mod tuple_and_vec;
