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

#[test]
fn test_native_phi_accepts_known_merge_type() {
    // Arrange: block 0 jumps to block 1, which contains a valid Phi.
    let function = FunctionIR {
        name: "f".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![Instruction::Jmp {
                        target: 1,
                        span: Span::dummy(),
                    }],
                    successors: vec![1],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        Instruction::Phi {
                            dst: Operand::Value(ValueId(0)),
                            incoming: vec![(0, Operand::Const(ConstValue::Int(1)))],
                            span: Span::dummy(),
                        },
                        ret_value(0),
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
            values: vec![ValueInfo {
                ty: MonoType::Int(64),
                debug_name: None,
                defining_block: 1,
            }],
            value_slots: vec![],
        },
    };
    let module = module_with(function);

    // Act
    let analysis =
        analyze_module(&module, "phi.yx").expect("a Phi with known incoming types is supported");

    // Assert
    assert_eq!(
        analysis.functions["f"].values[0],
        MonoType::Int(64),
        "Phi destination type must come from ValueInfo.ty"
    );
}

/// 生产端 `materialize_undef` 的汇合形态：入口 `Load Void`（显式未知）作为
/// 一个前驱的 Phi incoming，另一个前驱给已知 Int。
fn phi_with_unknown_incoming_module() -> ModuleIR {
    let function = FunctionIR {
        name: "f".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(ValueId(0)),
                            src: Operand::Const(ConstValue::Void),
                            span: Span::dummy(),
                        },
                        Instruction::JmpIfNot {
                            cond: Operand::Const(ConstValue::Bool(true)),
                            target: 4,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(ValueId(1)),
                            src: Operand::Const(ConstValue::Int(5)),
                            span: Span::dummy(),
                        },
                        Instruction::Jmp {
                            target: 4,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![3],
                },
                BasicBlock {
                    label: 2,
                    instructions: vec![],
                    successors: vec![3],
                },
                BasicBlock {
                    label: 3,
                    instructions: vec![
                        Instruction::Phi {
                            dst: Operand::Value(ValueId(2)),
                            incoming: vec![
                                (1, Operand::Value(ValueId(1))),
                                (2, Operand::Value(ValueId(0))),
                            ],
                            span: at(6, 9),
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(ValueId(2))),
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
            values: vec![
                ValueInfo {
                    ty: MonoType::TypeRef(
                        Nominal::flat("?").expect("'?' is a valid bare type name"),
                    ),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 1,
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
    module_with(function)
}

#[test]
fn test_native_phi_live_unknown_incoming_is_rejected() {
    // Arrange：显式未知 incoming 进入一个被 `Ret` 使用的 Phi——合并值 live，
    // 按 dst 类型物化 undef 会成为可观察的未定义值。
    let module = phi_with_unknown_incoming_module();

    // Act
    let error = analyze_module(&module, "phi_unknown.yx")
        .err()
        .expect("a live Phi merging an explicit unknown incoming must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("ValueId(2)") && detail.contains("explicitly unknown"),
        "live unknown-incoming Phi diagnostic must name the value and the merge: {detail}"
    );
    assert!(
        detail.contains("phi_unknown.yx:6:9"),
        "live unknown-incoming Phi diagnostic must carry the Phi position: {detail}"
    );
    assert!(
        detail.contains("Void") && detail.contains("undef"),
        "diagnostic must explain the VM frame-slot default / undef boundary: {detail}"
    );
}

/// 死的合流值 + 显式未知 incoming：Phi 的 dst 在本函数没有任何使用点，
/// 因此 `undef` 不可观察；该形态保留在支持集内（生产端 while 短路累加器
/// 的循环头 Phi 即此类）。
fn dead_unknown_incoming_phi_module() -> ModuleIR {
    let function = FunctionIR {
        name: "f".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(ValueId(0)),
                            src: Operand::Const(ConstValue::Void),
                            span: Span::dummy(),
                        },
                        Instruction::Jmp {
                            target: 2,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![1],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        Instruction::Phi {
                            dst: Operand::Value(ValueId(1)),
                            incoming: vec![(0, Operand::Value(ValueId(0)))],
                            span: at(6, 9),
                        },
                        Instruction::Ret {
                            value: Some(Operand::Const(ConstValue::Int(7))),
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
            values: vec![
                ValueInfo {
                    ty: MonoType::TypeRef(
                        Nominal::flat("?").expect("'?' is a valid bare type name"),
                    ),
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
    module_with(function)
}

#[test]
fn test_native_phi_dead_unknown_incoming_is_allowed() {
    // Arrange：显式未知 incoming 进入一个没有使用点的 Phi——undef 不可观察，
    // 不触发 live 边界（与生产端 while 短路合流的复现形态一致）。
    let module = dead_unknown_incoming_phi_module();

    // Act
    let analysis = analyze_module(&module, "phi_dead_unknown.yx")
        .expect("a dead Phi with explicit unknown incoming stays inside the support set");

    // Assert
    assert_eq!(
        analysis.functions["f"].values[1],
        MonoType::Int(64),
        "dead Phi destination type must still come from ValueInfo.ty"
    );
}

/// 两块 Phi 夹具：块 0 写入 `entry_instructions` 后 `Jmp` 到块 1；块 1 块首放
/// 给定 `Phi`，随后 `Ret` 其 dst。`Jmp` 的目标是块 1 的展平起点（Phi 下标）。
fn two_block_phi_module(
    entry_instructions: Vec<Instruction>,
    incoming: Vec<(usize, Operand)>,
    phi_type: MonoType,
) -> ModuleIR {
    let phi_index = entry_instructions.len() + 1;
    let mut entry = entry_instructions;
    entry.push(Instruction::Jmp {
        target: phi_index,
        span: Span::dummy(),
    });
    let function = FunctionIR {
        name: "f".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: entry,
                    successors: vec![1],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        Instruction::Phi {
                            dst: Operand::Value(ValueId(0)),
                            incoming,
                            span: at(6, 9),
                        },
                        ret_value(0),
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            // Local(0) 是 `test_native_phi_local_incoming_is_rejected` 的写入槽；
            // 其余夹具不用它，注册槽位不改变分析结论。
            locals: vec![crate::middle::ir::ir::LocalSlot::temp(MonoType::Int(64))],
            values: vec![ValueInfo {
                ty: phi_type,
                debug_name: None,
                defining_block: 1,
            }],
            value_slots: vec![],
        },
    };
    module_with(function)
}

#[test]
fn test_native_phi_entry_block_without_incoming_is_rejected() {
    // Arrange：入口块没有前驱。verify_ssa 允许 incoming 为空的 Phi（前驱数 0 ==
    // incoming 数 0），但 LLVM phi 至少要一条 incoming；分析层必须发射前拒绝。
    let function = base_function(
        MonoType::Int(64),
        vec![ValueInfo {
            ty: MonoType::Int(64),
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            Instruction::Phi {
                dst: Operand::Value(ValueId(0)),
                incoming: Vec::new(),
                span: at(3, 1),
            },
            ret_value(0),
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "phi_entry.yx")
        .err()
        .expect("a Phi without incoming edges must be rejected before emission");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("ValueId(0)") && detail.contains("no incoming"),
        "empty-incoming Phi diagnostic must name the value and the reason: {detail}"
    );
    assert!(
        detail.contains("phi_entry.yx:3:1"),
        "empty-incoming Phi diagnostic must carry the source position: {detail}"
    );
}

#[test]
fn test_native_phi_local_incoming_is_rejected() {
    // Arrange：Phi 的一个输入是 Local 槽（不是 SSA 值）。生产端不会产出这种形态；
    // 发射层无法在前驱终结指令之后插入 load，必须显式拒绝而不是让 LLVM 兜底。
    let module = two_block_phi_module(
        vec![load_local(0, Operand::Const(ConstValue::Int(5)))],
        vec![(0, Operand::Local(0))],
        MonoType::Int(64),
    );

    // Act
    let error = analyze_module(&module, "phi_local.yx")
        .err()
        .expect("a Phi incoming from a Local slot must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("must be an SSA value or constant"),
        "Local-incoming Phi diagnostic must name the supported incoming forms: {detail}"
    );
    assert!(
        detail.contains("phi_local.yx:6:9"),
        "Local-incoming Phi diagnostic must carry the Phi position: {detail}"
    );
}

#[test]
fn test_native_phi_unknown_destination_is_rejected() {
    // Arrange：Phi dst 的值表类型是显式未知 TypeRef("?")。
    let module = two_block_phi_module(
        vec![],
        vec![(0, Operand::Const(ConstValue::Int(1)))],
        MonoType::TypeRef(Nominal::flat("?").expect("'?' is a valid bare type name")),
    );

    // Act
    let error = analyze_module(&module, "phi_unknown_dst.yx")
        .err()
        .expect("a Phi destination with explicit unknown type must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("ValueId(0)") && detail.contains("TypeRef(\"?\")"),
        "unknown Phi destination diagnostic must name value id and original type: {detail}"
    );
}

#[test]
fn test_native_phi_known_type_mismatch_is_rejected() {
    // Arrange：Phi dst 的 ValueInfo 是 Int(64)，前驱给 Bool 常量。
    let module = two_block_phi_module(
        vec![],
        vec![(0, Operand::Const(ConstValue::Bool(true)))],
        MonoType::Int(64),
    );

    // Act
    let error = analyze_module(&module, "phi_type_mismatch.yx")
        .err()
        .expect("a known-type Phi incoming mismatch must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("Bool") && detail.contains("Int"),
        "Phi incoming type mismatch diagnostic must name both types: {detail}"
    );
}

/// 本组 Phi 转移判据的 `String` 值表条目：只关心类型与定义块两个事实。
fn string_value_at(defining_block: usize) -> ValueInfo {
    ValueInfo {
        ty: MonoType::Generic {
            name: Nominal::flat("String").expect("'String' is a valid bare type name"),
            args: Vec::new(),
        },
        debug_name: None,
        defining_block,
    }
}

/// 块 0 的 String 定义：`ValueId(id) = "a" + "b"`（owned 字符串）。
fn string_add(id: u32) -> Instruction {
    Instruction::Add {
        dst: Operand::Value(ValueId(id)),
        lhs: Operand::Const(ConstValue::String("a".to_string())),
        rhs: Operand::Const(ConstValue::String("b".to_string())),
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

fn drop_value(id: u32) -> Instruction {
    Instruction::Drop {
        src: Operand::Value(ValueId(id)),
        span: Span::dummy(),
    }
}

fn jmp_to(target: usize) -> Instruction {
    Instruction::Jmp {
        target,
        span: Span::dummy(),
    }
}

fn jmp_if_not_to(target: usize) -> Instruction {
    Instruction::JmpIfNot {
        cond: Operand::Const(ConstValue::Bool(true)),
        target,
        span: Span::dummy(),
    }
}

/// 两块夹具：块 0（前驱）的指令由调用方给出，块 1 是汇合块——Phi 取块 0 的
/// `ValueId(0)` 作为唯一 incoming，随后 `Ret` 合并值。
fn string_phi_blocks(
    entry: Vec<Instruction>,
    successors: Vec<usize>,
) -> (Vec<BasicBlock>, Vec<ValueInfo>) {
    let blocks = vec![
        BasicBlock {
            label: 0,
            instructions: entry,
            successors,
        },
        BasicBlock {
            label: 1,
            instructions: vec![phi_incoming(0, 0), ret_value(1)],
            successors: vec![],
        },
    ];
    (blocks, vec![string_value_at(0), string_value_at(1)])
}

/// 单用转移判据的模块夹具：块 0 拼出 owned 字符串后以 `Jmp` 进入汇合块，
/// 汇合块只把它交给 Phi 再返回。
fn phi_transfer_module() -> ModuleIR {
    let function = FunctionIR {
        name: "f".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Generic {
            name: Nominal::flat("String").expect("'String' is a valid bare type name"),
            args: Vec::new(),
        },
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![string_add(0), jmp_to(2)],
                    successors: vec![1],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![phi_incoming(0, 0), ret_value(1)],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
            values: vec![string_value_at(0), string_value_at(1)],
            value_slots: vec![],
        },
    };
    module_with(function)
}

#[test]
fn test_native_phi_transfer_single_use_string_is_transferred() {
    // Arrange：块 0 以 Jmp 进入块 1；ValueId(0) 是 String，唯一使用是块 1
    // Phi 的 incoming，且定义块就是前驱块。
    let (blocks, values) = string_phi_blocks(vec![string_add(0), jmp_to(2)], vec![1]);

    // Act
    let transfers = phi_transfers(&blocks, &values);

    // Assert
    assert_eq!(
        transfers,
        HashSet::from([ValueId(0)]),
        "the single-use String incoming must transfer its reference to the Phi"
    );
}

#[test]
fn test_native_phi_transfer_fallthrough_predecessor_is_transferred() {
    // Arrange：lower 的 else 臂块尾没有 Jmp，按布局落入汇合块——这条边仍是
    // 无条件边（发射层补一条到布局下一块的分支），因此同样可以转移。
    let (blocks, values) = string_phi_blocks(vec![string_add(0)], vec![1]);

    // Act
    let transfers = phi_transfers(&blocks, &values);

    // Assert
    assert_eq!(
        transfers,
        HashSet::from([ValueId(0)]),
        "a fallthrough-only predecessor is the same unconditional edge and must transfer"
    );
}

#[test]
fn test_native_phi_transfer_value_with_second_use_is_not_transferred() {
    // Arrange：同一个值在 Drop 里还有一次使用——转移会让第二次使用失去引用。
    let (blocks, values) =
        string_phi_blocks(vec![string_add(0), drop_value(0), jmp_to(3)], vec![1]);

    // Act
    let transfers = phi_transfers(&blocks, &values);

    // Assert
    assert!(
        transfers.is_empty(),
        "a value with a second use must keep the R2 edge retain: {transfers:?}"
    );
}

#[test]
fn test_native_phi_transfer_value_defined_outside_predecessor_is_not_transferred() {
    // Arrange：值定义在块 0，Phi incoming 的前驱是块 1——定义块不是前驱块，
    // 引用并非只在该前驱块内持有，不能转移。
    let blocks = vec![
        BasicBlock {
            label: 0,
            instructions: vec![string_add(0), jmp_to(2)],
            successors: vec![1],
        },
        BasicBlock {
            label: 1,
            instructions: vec![jmp_to(3)],
            successors: vec![2],
        },
        BasicBlock {
            label: 2,
            instructions: vec![phi_incoming(1, 0), ret_value(1)],
            successors: vec![],
        },
    ];
    let values = vec![string_value_at(0), string_value_at(2)];

    // Act
    let transfers = phi_transfers(&blocks, &values);

    // Assert
    assert!(
        transfers.is_empty(),
        "a value defined outside the incoming predecessor must keep the R2 edge retain: {transfers:?}"
    );
}

#[test]
fn test_native_phi_transfer_multi_successor_predecessor_is_not_transferred() {
    // Arrange：定义块有两个后继，Phi 只是其中一条边的汇合点——边上还有
    // 另一条路径，不能把唯一引用直接交给 Phi。
    let blocks = vec![
        BasicBlock {
            label: 0,
            instructions: vec![string_add(0), jmp_if_not_to(4)],
            successors: vec![1, 2],
        },
        BasicBlock {
            label: 1,
            instructions: vec![phi_incoming(0, 0), ret_value(1)],
            successors: vec![],
        },
        BasicBlock {
            label: 2,
            instructions: vec![Instruction::Ret {
                value: Some(Operand::Const(ConstValue::String("z".to_string()))),
                span: Span::dummy(),
            }],
            successors: vec![],
        },
    ];
    let values = vec![string_value_at(0), string_value_at(1)];

    // Act
    let transfers = phi_transfers(&blocks, &values);

    // Assert
    assert!(
        transfers.is_empty(),
        "a predecessor with more than one successor must keep the R2 edge retain: {transfers:?}"
    );
}

#[test]
fn test_native_phi_transfer_conditional_single_successor_is_not_transferred() {
    // Arrange：块尾是条件分支，目标恰好与落空边同为汇合块（块级后继去重后
    // 只剩一个）。这条边不是无条件边，转移会让另一条运行路径失去引用。
    let (blocks, values) = string_phi_blocks(vec![string_add(0), jmp_if_not_to(2)], vec![1]);

    // Act
    let transfers = phi_transfers(&blocks, &values);

    // Assert
    assert!(
        transfers.is_empty(),
        "a conditional terminator must keep the R2 edge retain even when successors dedup: {transfers:?}"
    );
}

#[test]
fn test_native_phi_transfer_closure_incoming_is_not_transferred() {
    // Arrange：同样的单用 incoming 形态，但类型是闭包值。本切片只纳入
    // String；Closure 的边 retain 语义保持不变。
    let closure_type = fn_type(vec![], MonoType::Int(64));
    let blocks = vec![
        BasicBlock {
            label: 0,
            instructions: vec![
                Instruction::MakeClosure {
                    dst: Operand::Value(ValueId(0)),
                    func: "g".to_string(),
                    def: None,
                    env: vec![],
                    span: Span::dummy(),
                },
                jmp_to(2),
            ],
            successors: vec![1],
        },
        BasicBlock {
            label: 1,
            instructions: vec![phi_incoming(0, 0), ret_value(1)],
            successors: vec![],
        },
    ];
    let values = vec![
        ValueInfo {
            ty: closure_type.clone(),
            debug_name: None,
            defining_block: 0,
        },
        ValueInfo {
            ty: closure_type,
            debug_name: None,
            defining_block: 1,
        },
    ];

    // Act
    let transfers = phi_transfers(&blocks, &values);

    // Assert
    assert!(
        transfers.is_empty(),
        "Closure Phi incoming keeps the R2 edge retain in this slice: {transfers:?}"
    );
}

#[test]
fn test_native_phi_transfer_fact_is_carried_by_function_analysis() {
    // Arrange
    let module = phi_transfer_module();

    // Act
    let analysis = analyze_module(&module, "phi_transfer.yx")
        .expect("a single-use String incoming is supported");

    // Assert
    assert_eq!(
        analysis.functions["f"].phi_transfers,
        HashSet::from([ValueId(0)]),
        "the transfer fact must be carried on FunctionAnalysis for the emitter"
    );
}

fn local_merge_module(two_arms: bool) -> ModuleIR {
    let condition = Instruction::JmpIfNot {
        cond: Operand::Const(ConstValue::Bool(true)),
        target: 3,
        span: Span::dummy(),
    };
    let write = |value: i128| Instruction::Load {
        dst: Operand::Local(0),
        src: Operand::Const(ConstValue::Int(value)),
        span: Span::dummy(),
    };
    let jump = |target: usize| Instruction::Jmp {
        target,
        span: Span::dummy(),
    };
    let read = Instruction::Load {
        dst: Operand::Value(ValueId(0)),
        src: Operand::Local(0),
        span: at(9, 5),
    };
    let ret = Instruction::Ret {
        value: None,
        span: Span::dummy(),
    };
    let blocks = if two_arms {
        vec![
            BasicBlock {
                label: 0,
                instructions: vec![condition],
                successors: vec![1, 2],
            },
            BasicBlock {
                label: 1,
                instructions: vec![write(42), jump(5)],
                successors: vec![3],
            },
            BasicBlock {
                label: 2,
                instructions: vec![write(0), jump(5)],
                successors: vec![3],
            },
            BasicBlock {
                label: 3,
                instructions: vec![read, ret],
                successors: vec![],
            },
        ]
    } else {
        vec![
            BasicBlock {
                label: 0,
                instructions: vec![condition],
                successors: vec![1, 2],
            },
            BasicBlock {
                label: 1,
                instructions: vec![write(42), jump(3)],
                successors: vec![2],
            },
            BasicBlock {
                label: 2,
                instructions: vec![read, ret],
                successors: vec![],
            },
        ]
    };
    let function = FunctionIR {
        name: "merge".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks,
            entry: 0,
            locals: vec![crate::middle::ir::ir::LocalSlot::temp(MonoType::Int(64))],
            values: vec![ValueInfo {
                ty: MonoType::Int(64),
                debug_name: None,
                defining_block: if two_arms { 3 } else { 2 },
            }],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(function);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("merge".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

fn local_sequential_module() -> ModuleIR {
    let function = FunctionIR {
        name: "sequential".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Load {
                        dst: Operand::Local(0),
                        src: Operand::Const(ConstValue::Int(1)),
                        span: Span::dummy(),
                    },
                    Instruction::Load {
                        dst: Operand::Value(ValueId(0)),
                        src: Operand::Local(0),
                        span: Span::dummy(),
                    },
                    Instruction::Ret {
                        value: None,
                        span: Span::dummy(),
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![crate::middle::ir::ir::LocalSlot::temp(MonoType::Int(64))],
            values: vec![ValueInfo {
                ty: MonoType::Int(64),
                debug_name: None,
                defining_block: 0,
            }],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(function);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("sequential".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

fn local_loop_module() -> ModuleIR {
    let function = FunctionIR {
        name: "loop".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Local(0),
                            src: Operand::Const(ConstValue::Int(0)),
                            span: Span::dummy(),
                        },
                        Instruction::Jmp {
                            target: 2,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![1],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Local(0),
                            src: Operand::Const(ConstValue::Int(1)),
                            span: Span::dummy(),
                        },
                        Instruction::Load {
                            dst: Operand::Value(ValueId(0)),
                            src: Operand::Local(0),
                            span: Span::dummy(),
                        },
                        Instruction::Jmp {
                            target: 2,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![1],
                },
            ],
            entry: 0,
            locals: vec![crate::middle::ir::ir::LocalSlot::temp(MonoType::Int(64))],
            values: vec![ValueInfo {
                ty: MonoType::Int(64),
                debug_name: None,
                defining_block: 1,
            }],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(function);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("loop".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

#[test]
fn test_native_local_multi_predecessor_write_is_allowed() {
    // Arrange：两臂各写 Local(0)，汇合后读；批次 3.5 起由入口块 alloca 支持。
    let module = local_merge_module(true);

    // Act
    let analysis = analyze_module(&module, "merge_multi.yx")
        .expect("multi-predecessor Local merge is inside the batch 3.5 support set");

    // Assert
    assert!(
        analysis.functions.contains_key("merge"),
        "merged Local function should be analyzed"
    );
}

#[test]
fn test_native_local_read_without_write_on_path_is_rejected() {
    // Arrange：单臂写、另一条路径直接读；VM 帧槽默认值（Void）无法在带类型
    // alloca 上物化，收窄后的边界仍必须显式拒绝。
    let module = local_merge_module(false);

    // Act
    let error = analyze_module(&module, "merge_single.yx")
        .err()
        .expect("a Local read on a path without a write must stay rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("Local(0)") && detail.contains("never written"),
        "narrowed boundary diagnostic must name Local and the reason: {detail}"
    );
    assert!(
        detail.contains("merge_single.yx:9:5"),
        "narrowed boundary diagnostic must carry the read source position: {detail}"
    );
}

#[test]
fn test_native_local_sequential_write_is_allowed() {
    // Arrange
    let module = local_sequential_module();

    // Act
    let analysis = analyze_module(&module, "sequential.yx")
        .expect("a dominating sequential Local write should be accepted");

    // Assert
    assert!(
        analysis.functions.contains_key("sequential"),
        "sequential Local function should be analyzed"
    );
}

#[test]
fn test_native_local_loop_repeated_write_is_allowed() {
    // Arrange
    let module = local_loop_module();

    // Act
    let analysis = analyze_module(&module, "loop_write.yx")
        .expect("loop back-edge writes reusing a dominating slot should be accepted");

    // Assert
    assert!(
        analysis.functions.contains_key("loop"),
        "loop Local function should be analyzed"
    );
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

#[test]
fn test_native_string_equality_comparison_is_accepted() {
    // Arrange：两个 String 值的 Eq/Ne，结果类型是 Bool（内容比较，不比较指针）。
    let function = base_function(
        MonoType::Bool,
        vec![
            string_value_info(0),
            string_value_info(0),
            bool_value_info(0),
            bool_value_info(0),
        ],
        vec![
            load_value(0, Operand::Const(ConstValue::String("lhs".to_string()))),
            load_value(1, Operand::Const(ConstValue::String("rhs".to_string()))),
            Instruction::Eq {
                dst: Operand::Value(ValueId(2)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(2, 5),
            },
            Instruction::Ne {
                dst: Operand::Value(ValueId(3)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(3, 5),
            },
            ret_value(2),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "string_eq.yx")
        .expect("String equality comparison should be inside the support set");

    // Assert
    assert_eq!(
        analysis.functions["f"].values[2],
        MonoType::Bool,
        "String equality must produce a Bool value"
    );
}

#[test]
fn test_native_string_ordering_comparison_is_accepted() {
    // Arrange：两个 String 值的 Lt/Le/Gt/Ge，结果类型是 Bool（字节字典序）。
    let function = base_function(
        MonoType::Bool,
        vec![
            string_value_info(0),
            string_value_info(0),
            bool_value_info(0),
            bool_value_info(0),
            bool_value_info(0),
            bool_value_info(0),
        ],
        vec![
            load_value(0, Operand::Const(ConstValue::String("abc".to_string()))),
            load_value(1, Operand::Const(ConstValue::String("abd".to_string()))),
            Instruction::Lt {
                dst: Operand::Value(ValueId(2)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(2, 5),
            },
            Instruction::Le {
                dst: Operand::Value(ValueId(3)),
                lhs: Operand::Value(ValueId(1)),
                rhs: Operand::Value(ValueId(0)),
                span: at(3, 5),
            },
            Instruction::Gt {
                dst: Operand::Value(ValueId(4)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(4, 5),
            },
            Instruction::Ge {
                dst: Operand::Value(ValueId(5)),
                lhs: Operand::Value(ValueId(1)),
                rhs: Operand::Value(ValueId(0)),
                span: at(5, 5),
            },
            ret_value(3),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "string_ordering.yx")
        .expect("String ordering comparison should be inside the support set");

    // Assert
    assert_eq!(
        analysis.functions["f"].values[5],
        MonoType::Bool,
        "String ordering must produce a Bool value"
    );
}

#[test]
fn test_native_string_mixed_comparison_is_rejected_with_location() {
    // Arrange：String 与 Int 混型判等必须带位置拒绝，不能被当成 String 比较放行。
    let function = base_function(
        MonoType::Bool,
        vec![
            string_value_info(0),
            ValueInfo {
                ty: MonoType::Int(64),
                debug_name: None,
                defining_block: 0,
            },
            bool_value_info(0),
        ],
        vec![
            load_value(0, Operand::Const(ConstValue::String("lhs".to_string()))),
            load_value(1, Operand::Const(ConstValue::Int(1))),
            Instruction::Eq {
                dst: Operand::Value(ValueId(2)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(7, 13),
            },
            ret_value(2),
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "string_mixed.yx")
        .err()
        .expect("mixed String/Int comparison must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("string_mixed.yx:7:13"),
        "rejection must carry the source location: {detail}"
    );
    assert!(
        detail.contains("String") && detail.contains("Int"),
        "rejection must name both operand types: {detail}"
    );
}

fn int_value_info(block: usize) -> ValueInfo {
    ValueInfo {
        ty: MonoType::Int(64),
        debug_name: None,
        defining_block: block,
    }
}

#[test]
fn test_native_int_bitwise_operands_are_accepted() {
    // Arrange：And/Or/Xor 两侧 Int → Int（批次 4.2；按位语义，不检查值范围）。
    let function = base_function(
        MonoType::Int(64),
        vec![
            int_value_info(0),
            int_value_info(0),
            int_value_info(0),
            int_value_info(0),
            int_value_info(0),
        ],
        vec![
            load_value(0, Operand::Const(ConstValue::Int(6))),
            load_value(1, Operand::Const(ConstValue::Int(2))),
            Instruction::And {
                dst: Operand::Value(ValueId(2)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(2, 5),
            },
            Instruction::Or {
                dst: Operand::Value(ValueId(3)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(3, 5),
            },
            Instruction::Xor {
                dst: Operand::Value(ValueId(4)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(4, 5),
            },
            ret_value(4),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "int_bitwise.yx")
        .expect("Int bitwise operands should be inside the support set");

    // Assert
    assert_eq!(
        analysis.functions["f"].values[4],
        MonoType::Int(64),
        "bitwise result must be an Int value"
    );
}

#[test]
fn test_native_shift_operands_are_accepted() {
    // Arrange：Shl/Shr/Sar 两侧 Int → Int（批次 4.2；越界只由运行时失败路径报错）。
    let function = base_function(
        MonoType::Int(64),
        vec![
            int_value_info(0),
            int_value_info(0),
            int_value_info(0),
            int_value_info(0),
            int_value_info(0),
        ],
        vec![
            load_value(0, Operand::Const(ConstValue::Int(1024))),
            load_value(1, Operand::Const(ConstValue::Int(2))),
            Instruction::Shl {
                dst: Operand::Value(ValueId(2)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(2, 5),
            },
            Instruction::Shr {
                dst: Operand::Value(ValueId(3)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(3, 5),
            },
            Instruction::Sar {
                dst: Operand::Value(ValueId(4)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(4, 5),
            },
            ret_value(4),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "int_shift.yx")
        .expect("Int shift operands should be inside the support set");

    // Assert
    assert_eq!(
        analysis.functions["f"].values[4],
        MonoType::Int(64),
        "shift result must be an Int value"
    );
}

#[test]
fn test_native_shift_mixed_operand_is_rejected_with_location() {
    // Arrange：Int 与 Bool 混型的移位必须带位置拒绝。
    let function = base_function(
        MonoType::Int(64),
        vec![
            int_value_info(0),
            ValueInfo {
                ty: MonoType::Bool,
                debug_name: None,
                defining_block: 0,
            },
            int_value_info(0),
        ],
        vec![
            load_value(0, Operand::Const(ConstValue::Int(1))),
            load_value(1, Operand::Const(ConstValue::Bool(true))),
            Instruction::Shl {
                dst: Operand::Value(ValueId(2)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(5, 11),
            },
            ret_value(2),
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "shift_mixed.yx")
        .err()
        .expect("mixed Int/Bool shift must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("shift_mixed.yx:5:11"),
        "rejection must carry the source location: {detail}"
    );
    assert!(
        detail.contains("Int") && detail.contains("Bool"),
        "rejection must name both operand types: {detail}"
    );
}

#[test]
fn test_native_drop_of_argument_operand_is_rejected() {
    // Arrange：`Drop` 只消费拥有值的定义；`Arg` 是借用操作数（callee 不拥有
    // 调用方实参的引用），没有生产者。S3.1 开始 release 后这种形态必须带位置拒绝。
    let mut function = base_function(
        MonoType::Void,
        vec![],
        vec![Instruction::Drop {
            src: Operand::Arg(0),
            span: at(6, 9),
        }],
    );
    function.params = vec![MonoType::Int(64)];
    let module = curry_module(function);

    // Act
    let error = analyze_module(&module, "drop_arg.yx")
        .err()
        .expect("Drop(Arg) must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("Drop of a borrowed operand Arg(0)"),
        "diagnostic must name the borrowed Drop operand: {detail}"
    );
    assert!(
        detail.contains("drop_arg.yx:6:9"),
        "diagnostic must carry the instruction position: {detail}"
    );
}

#[test]
fn test_native_drop_of_constant_operand_is_rejected() {
    // Arrange：`Drop` 打在字面量上同样是借用操作数——没有拥有者，不得释放。
    let function = base_function(
        MonoType::Void,
        vec![],
        vec![Instruction::Drop {
            src: Operand::Const(ConstValue::Int(1)),
            span: at(7, 3),
        }],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "drop_const.yx")
        .err()
        .expect("Drop(Const) must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("Drop of a borrowed operand Const"),
        "diagnostic must name the borrowed Drop operand: {detail}"
    );
    assert!(
        detail.contains("drop_const.yx:7:3"),
        "diagnostic must carry the instruction position: {detail}"
    );
}

#[test]
fn test_native_ret_of_borrowed_closure_argument_is_rejected() {
    // Arrange：R3 的返回是转移——把形参闭包直接 Ret 出去等于交出一个 callee
    // 不拥有的引用；带对象头的类型（Closure）必须带位置拒绝。
    let closure = fn_type(vec![MonoType::Int(64)], MonoType::Int(64));
    let mut function = base_function(
        closure.clone(),
        vec![],
        vec![Instruction::Ret {
            value: Some(Operand::Arg(0)),
            span: at(8, 5),
        }],
    );
    function.params = vec![closure];
    let module = curry_module(function);

    // Act
    let error = analyze_module(&module, "ret_arg.yx")
        .err()
        .expect("Ret(Arg) of a closure value must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("only an owning SSA value can be returned (R3)"),
        "diagnostic must name the transfer rule: {detail}"
    );
    assert!(
        detail.contains("ret_arg.yx:8:5"),
        "diagnostic must carry the instruction position: {detail}"
    );
}

#[test]
fn test_native_ret_of_borrowed_closure_local_is_rejected() {
    // Arrange：闭包先落局部槽、再 Ret 该槽——槽里是借用绑定（D3 不释放局部槽），
    // 交出去同样没有拥有者。带位置拒绝。
    let closure = fn_type(vec![MonoType::Int(64)], MonoType::Int(64));
    let mut function = base_function(
        closure.clone(),
        vec![],
        vec![
            Instruction::Load {
                dst: Operand::Local(0),
                src: Operand::Arg(0),
                span: Span::dummy(),
            },
            Instruction::Ret {
                value: Some(Operand::Local(0)),
                span: at(9, 11),
            },
        ],
    );
    function.params = vec![closure];
    if let FunctionBody::Code { locals, .. } = &mut function.body {
        *locals = vec![LocalSlot::temp(fn_type(
            vec![MonoType::Int(64)],
            MonoType::Int(64),
        ))];
    }
    let module = curry_module(function);

    // Act
    let error = analyze_module(&module, "ret_local.yx")
        .err()
        .expect("Ret(Local) of a closure value must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("only an owning SSA value can be returned (R3)"),
        "diagnostic must name the transfer rule: {detail}"
    );
    assert!(
        detail.contains("ret_local.yx:9:11"),
        "diagnostic must carry the instruction position: {detail}"
    );
}

#[test]
fn test_native_ret_of_owning_closure_value_is_accepted() {
    // Arrange：反例边界——拥有引用的 SSA 闭包值（`MakeClosure` 的结果）仍可
    // 转移返回；拒绝面只覆盖借用操作数，不把闭包返回整类拒掉。
    let closure = fn_type(vec![MonoType::Int(64)], MonoType::Int(64));
    let creator = base_function(
        closure.clone(),
        vec![ValueInfo {
            ty: closure.clone(),
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            Instruction::MakeClosure {
                dst: Operand::Value(ValueId(0)),
                func: "curry_layer".to_string(),
                def: None,
                env: vec![Operand::Const(ConstValue::Int(1))],
                span: at(3, 5),
            },
            Instruction::Ret {
                value: Some(Operand::Value(ValueId(0))),
                span: Span::dummy(),
            },
        ],
    );
    let layer = curry_layer(
        1,
        vec![],
        vec![ValueInfo {
            ty: MonoType::Int(64),
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            load_value(0, Operand::Const(ConstValue::Int(0))),
            ret_value(0),
        ],
    );
    let mut module = curry_module(creator);
    module.functions.push(layer);

    // Act
    let analysis = analyze_module(&module, "ret_owned.yx")
        .expect("returning an owning closure value must stay inside the support set");

    // Assert
    assert_eq!(
        analysis.signatures["f"].return_type,
        ScalarType::Closure,
        "the owning closure return must keep its Closure type"
    );
}

/// String 的单态类型（`ScalarType::from_mono` 只认 `Generic{"String"}`）。
fn string_mono() -> MonoType {
    MonoType::Generic {
        name: Nominal::flat("String").expect("String is a valid bare type name"),
        args: Vec::new(),
    }
}

#[test]
fn test_native_string_concat_add_is_accepted() {
    // Arrange：String + String 是新建字符串（VM 的 `exec_binary_op` 的
    // `(String, String)` 分支），分析层必须接受并给出 String 结果类型。
    let function = base_function(
        string_mono(),
        vec![
            string_value_info(0),
            string_value_info(0),
            string_value_info(0),
        ],
        vec![
            load_value(0, Operand::Const(ConstValue::String("a".to_string()))),
            load_value(1, Operand::Const(ConstValue::String("b".to_string()))),
            Instruction::Add {
                dst: Operand::Value(ValueId(2)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(3, 5),
            },
            ret_value(2),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "string_concat.yx")
        .expect("String + String must be inside the support set");

    // Assert
    assert!(
        analysis.functions["f"].values[2].is_string(),
        "String concatenation must produce a String value, got {:?}",
        analysis.functions["f"].values[2]
    );
}

#[test]
fn test_native_string_subtract_is_rejected_with_location() {
    // Arrange：减法没有字符串语义——`-` 只有数值臂，String 操作数必须带位置拒绝，
    // 不能因为 `+` 开了字符串分支就把其余算术算子一起放开。
    let function = base_function(
        string_mono(),
        vec![
            string_value_info(0),
            string_value_info(0),
            string_value_info(0),
        ],
        vec![
            load_value(0, Operand::Const(ConstValue::String("a".to_string()))),
            load_value(1, Operand::Const(ConstValue::String("b".to_string()))),
            Instruction::Sub {
                dst: Operand::Value(ValueId(2)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(7, 9),
            },
            ret_value(2),
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "string_sub.yx")
        .err()
        .expect("String subtraction must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("arithmetic requires two Int or two Float operands"),
        "rejection must name the numeric-only boundary: {detail}"
    );
    assert!(
        detail.contains("string_sub.yx:7:9"),
        "rejection must carry the subtraction position: {detail}"
    );
}

#[test]
fn test_native_string_return_of_borrowed_local_is_accepted() {
    // Arrange：String 是 Dup 类型（RFC-009：运行时 Arc<str>）——借用操作数作
    // 返回是**复制**（发射层先 retain 再交出），与闭包值的 TransferOnly 口径不同。
    let mut function = base_function(
        string_mono(),
        vec![],
        vec![
            load_local(0, Operand::Arg(0)),
            Instruction::Ret {
                value: Some(Operand::Local(0)),
                span: at(9, 11),
            },
        ],
    );
    function.params = vec![string_mono()];
    if let FunctionBody::Code { locals, .. } = &mut function.body {
        *locals = vec![LocalSlot::temp(string_mono())];
    }
    let module = curry_module(function);

    // Act
    let analysis = analyze_module(&module, "ret_string.yx")
        .expect("returning a borrowed String is a copy (Dup) and must stay inside the support set");

    // Assert
    assert_eq!(
        analysis.signatures["f"].return_type,
        ScalarType::String,
        "the borrowed String return must keep its String type"
    );
}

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

#[test]
fn test_native_exit_block_string_local_drop_is_release_point() {
    // Arrange：单块函数就是出口块；具名 String 槽在最后一次使用之后被 Drop。
    let function = function_with_locals(
        MonoType::Void,
        vec![named_local("s", string_mono())],
        vec![string_value_info(0)],
        vec![
            load_value(0, Operand::Const(ConstValue::String("a".to_string()))),
            load_local(0, Operand::Value(ValueId(0))),
            Instruction::Drop {
                src: Operand::Local(0),
                span: at(4, 5),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "release_exit.yx")
        .expect("an exit-block Drop(Local) on a named String slot is inside the support set");

    // Assert
    assert!(
        analysis.functions.contains_key("f"),
        "the Drop(Local) function must be analyzed"
    );
}

#[test]
fn test_native_drop_then_local_read_is_rejected() {
    // Arrange：Drop 之后同块又读同一槽——释放会让读点看到已释放值，判据必须否决。
    let function = function_with_locals(
        MonoType::Void,
        vec![named_local("s", string_mono())],
        vec![string_value_info(0), string_value_info(0)],
        vec![
            load_value(0, Operand::Const(ConstValue::String("a".to_string()))),
            load_local(0, Operand::Value(ValueId(0))),
            Instruction::Drop {
                src: Operand::Local(0),
                span: at(4, 5),
            },
            load_value(1, Operand::Local(0)),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "drop_then_read.yx")
        .map(|_| ())
        .expect_err("a local read after Drop violates the #614 release fact");

    // Assert
    assert!(
        error.to_string().contains("read after its Drop"),
        "the rejection must name the read-after-Drop violation: {error}"
    );
}

#[test]
fn test_native_double_local_drop_is_rejected() {
    // Arrange：同一出口块内同一槽有两条 Drop——只有最后一条没有后续使用。
    let function = function_with_locals(
        MonoType::Void,
        vec![named_local("s", string_mono())],
        vec![string_value_info(0)],
        vec![
            load_value(0, Operand::Const(ConstValue::String("a".to_string()))),
            load_local(0, Operand::Value(ValueId(0))),
            Instruction::Drop {
                src: Operand::Local(0),
                span: at(4, 5),
            },
            Instruction::Drop {
                src: Operand::Local(0),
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
    let error = analyze_module(&module, "double_drop.yx")
        .map(|_| ())
        .expect_err("two Drop(Local) instructions of the same slot violate the release fact");

    // Assert
    assert!(
        error.to_string().contains("dropped more than once"),
        "the rejection must name the duplicate Drop: {error}"
    );
}

#[test]
fn test_native_non_exit_block_local_drop_is_release_point() {
    // Arrange：块 0 以 Jmp 结束（有后继），Drop 在块 0——释放后还有可达指令。
    let function = FunctionIR {
        name: "f".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        load_value(0, Operand::Const(ConstValue::String("a".to_string()))),
                        load_local(0, Operand::Value(ValueId(0))),
                        Instruction::Drop {
                            src: Operand::Local(0),
                            span: at(4, 5),
                        },
                        Instruction::Jmp {
                            target: 4,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![1],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![Instruction::Ret {
                        value: None,
                        span: Span::dummy(),
                    }],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![named_local("s", string_mono())],
            values: vec![string_value_info(0)],
            value_slots: vec![],
        },
    };
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "drop_non_exit.yx")
        .expect("a Drop in a block with a successor is valid IR");

    // Assert
    assert!(
        analysis.functions.contains_key("f"),
        "the release fact is not restricted to exit blocks after #614"
    );
}

#[test]
fn test_native_parameter_slot_drop_is_rejected() {
    // Arrange：形参槽（帧前段）是调用方借入的引用；释放会与调用方构成双重释放。
    let mut function = function_with_locals(
        MonoType::Void,
        vec![named_local("s", string_mono())],
        vec![],
        vec![
            load_local(0, Operand::Arg(0)),
            Instruction::Drop {
                src: Operand::Local(0),
                span: at(5, 5),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    function.params = vec![string_mono()];
    let module = curry_module(function);

    // Act
    let error = analyze_module(&module, "drop_param.yx")
        .map(|_| ())
        .expect_err("a Drop of the frame-prefix parameter slot must be rejected");

    // Assert
    assert!(
        error.to_string().contains("frame-prefix"),
        "the rejection must name the frame-prefix slot: {error}"
    );
}

#[test]
fn test_native_unnamed_temp_drop_is_release_point() {
    // Arrange：无名临时槽不承载源码变量，没有「槽位自有」证明。
    let function = function_with_locals(
        MonoType::Void,
        vec![LocalSlot::temp(string_mono())],
        vec![string_value_info(0)],
        vec![
            load_value(0, Operand::Const(ConstValue::String("a".to_string()))),
            load_local(0, Operand::Value(ValueId(0))),
            Instruction::Drop {
                src: Operand::Local(0),
                span: at(4, 5),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "drop_temp.yx")
        .expect("a Drop of an unnamed temp slot is valid IR");

    // Assert
    assert!(
        analysis.functions.contains_key("f"),
        "the release fact no longer filters on the slot name after #614"
    );
}

#[test]
fn test_native_int_local_drop_is_no_op() {
    // Arrange：Int 槽没有 LLVM 释放形态（无对象头），Drop 必须保持 no-op。
    let function = function_with_locals(
        MonoType::Void,
        vec![named_local("n", MonoType::Int(64))],
        vec![ValueInfo {
            ty: MonoType::Int(64),
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            load_value(0, Operand::Const(ConstValue::Int(1))),
            load_local(0, Operand::Value(ValueId(0))),
            Instruction::Drop {
                src: Operand::Local(0),
                span: at(4, 5),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let analysis =
        analyze_module(&module, "drop_int.yx").expect("a Drop of an Int local is valid IR");

    // Assert
    assert!(
        analysis.functions.contains_key("f"),
        "a scalar local has no heap object to release; the Drop remains a valid fact"
    );
}

// ===================== S4.3 容器（Tuple）=========================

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

#[test]
fn test_native_tuple_scalar_and_string_fields_are_accepted() {
    // Arrange: (Int, String) 元组字面量；LoadIndex 的结果值表显式未知，
    // 字段类型由 Tuple 形状给出。
    let function = function_with_locals(
        MonoType::Int(64),
        frame_slots(0),
        vec![
            tuple_value_at(vec![MonoType::Int(64), MonoType::make_string()], 0),
            int_value_info(0),
            string_value_info(0),
            unknown_value_at(0),
        ],
        vec![
            load_value(1, Operand::Const(ConstValue::Int(1))),
            load_value(2, Operand::Const(ConstValue::String("x".to_string()))),
            Instruction::NewTuple {
                dst: Operand::Value(ValueId(0)),
                items: vec![Operand::Value(ValueId(1)), Operand::Value(ValueId(2))],
                span: at(2, 5),
            },
            Instruction::LoadIndex {
                dst: Operand::Value(ValueId(3)),
                src: Operand::Value(ValueId(0)),
                index: Operand::Const(ConstValue::Int(0)),
                span: at(3, 5),
            },
            ret_value(3),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "tuple_fields.yx")
        .expect("a (Int, String) tuple with a constant field read is in the support set");

    // Assert
    assert_eq!(
        analysis.functions["f"].instruction_typed_values.get(&3),
        Some(&ScalarType::Int),
        "the tuple field read must take its type from the tuple shape"
    );
}

#[test]
fn test_native_tuple_owns_heap_object_and_signature() {
    // Arrange
    let tuple_type = tuple_mono(vec![MonoType::Int(64), MonoType::make_string()]);
    let scalar = ScalarType::from_mono(&tuple_type).expect("tuple type is in the support set");
    let signature_type = MonoType::Fn {
        params: vec![tuple_type.clone()],
        return_type: Box::new(tuple_type),
    };

    // Act
    let signature = fn_signature(&signature_type).expect("tuple signature is supported");

    // Assert
    assert!(
        owns_heap_object(scalar),
        "a Tuple handle carries an object header and must participate in retain/release"
    );
    assert_eq!(
        owned_value_rule(scalar),
        OwnedValueRule::Shared,
        "Tuple handles use shared ownership like String/Vec/Dict"
    );
    assert!(
        signature.is_some(),
        "a function taking and returning a Tuple must have a supported signature"
    );
}

#[test]
fn test_native_tuple_nested_field_is_rejected_with_location() {
    // Arrange: 外层元组的第 0 个字段本身是 Tuple。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(0),
        vec![
            tuple_value_at(vec![MonoType::Int(64), MonoType::Int(64)], 0),
            tuple_value_at(
                vec![
                    tuple_mono(vec![MonoType::Int(64), MonoType::Int(64)]),
                    MonoType::Int(64),
                ],
                0,
            ),
            int_value_info(0),
        ],
        vec![
            load_value(2, Operand::Const(ConstValue::Int(3))),
            Instruction::NewTuple {
                dst: Operand::Value(ValueId(0)),
                items: vec![Operand::Value(ValueId(2)), Operand::Value(ValueId(2))],
                span: at(2, 5),
            },
            Instruction::NewTuple {
                dst: Operand::Value(ValueId(1)),
                items: vec![Operand::Value(ValueId(0)), Operand::Value(ValueId(2))],
                span: at(2, 5),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "tuple_nested.yx")
        .err()
        .expect("nested tuple fields must stay outside the support set");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("NewTuple field 0 is Tuple"),
        "rejection must name the nested tuple field: {detail}"
    );
    assert!(
        detail.contains(":2:5"),
        "rejection must carry the tuple literal position: {detail}"
    );
}

#[test]
fn test_native_tuple_constant_index_out_of_range_is_rejected_with_location() {
    // Arrange: 2 字段元组的常量索引 2。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(0),
        vec![
            tuple_value_at(vec![MonoType::Int(64), MonoType::Int(64)], 0),
            int_value_info(0),
            unknown_value_at(0),
        ],
        vec![
            load_value(1, Operand::Const(ConstValue::Int(7))),
            Instruction::NewTuple {
                dst: Operand::Value(ValueId(0)),
                items: vec![Operand::Value(ValueId(1)), Operand::Value(ValueId(1))],
                span: at(2, 5),
            },
            Instruction::LoadIndex {
                dst: Operand::Value(ValueId(2)),
                src: Operand::Value(ValueId(0)),
                index: Operand::Const(ConstValue::Int(2)),
                span: at(3, 5),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "tuple_oob.yx")
        .err()
        .expect("a tuple index outside the shape must be rejected");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("Tuple index 2 is out of range"),
        "rejection must name the tuple index boundary: {detail}"
    );
    assert!(
        detail.contains(":3:5"),
        "rejection must carry the LoadIndex position: {detail}"
    );
}

// ===================== S4.1 容器（Vec）=========================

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

#[test]
fn test_native_vec_scalar_literal_index_and_length_are_accepted() {
    // Arrange: 列表字面量（常量长度）→ StoreIndex 原地写 → LoadIndex（值表显式
    // 未知，元素类型由指令形态给出）→ StringLength 读元素数。
    let function = function_with_locals(
        MonoType::Int(64),
        frame_slots(0),
        vec![
            vec_value_at(MonoType::Int(64), 0),
            int_value_info(0),
            int_value_info(0),
            unknown_value_at(0),
            int_value_info(0),
        ],
        vec![
            alloc_array(Operand::Value(ValueId(0)), 3, at(2, 5)),
            load_value(1, Operand::Const(ConstValue::Int(7))),
            load_value(2, Operand::Const(ConstValue::Int(0))),
            Instruction::StoreIndex {
                dst: Operand::Value(ValueId(0)),
                index: Operand::Value(ValueId(2)),
                src: Operand::Value(ValueId(1)),
                span: at(2, 10),
            },
            Instruction::LoadIndex {
                dst: Operand::Value(ValueId(3)),
                src: Operand::Value(ValueId(0)),
                index: Operand::Value(ValueId(2)),
                span: at(2, 14),
            },
            Instruction::StringLength {
                dst: Operand::Value(ValueId(4)),
                src: Operand::Value(ValueId(0)),
                span: at(3, 7),
            },
            ret_value(4),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "vec_literal.yx")
        .expect("a constant-length Vec literal with index writes and reads is in the support set");

    // Assert
    assert_eq!(
        analysis.functions["f"].instruction_typed_values.get(&3),
        Some(&ScalarType::Int),
        "the LoadIndex result type must come from the container element type"
    );
    assert!(
        !analysis.functions["f"].borrowed_index_results.contains(&3),
        "scalar elements carry no ownership, so they are never tracked as borrowed"
    );
}

#[test]
fn test_native_vec_string_element_read_into_untyped_value_is_borrowed() {
    // Arrange: 索引结果在值表里显式未知，且只被判等（只读消费）使用——IR 没有
    // 它的 Drop(Value) 释放事实，AOT 因此按借用读取、不另造持有者。
    let function = function_with_locals(
        MonoType::Bool,
        frame_slots(0),
        vec![
            vec_value_at(string_mono(), 0),
            string_value_info(0),
            int_value_info(0),
            unknown_value_at(0),
            bool_value_info(0),
        ],
        vec![
            alloc_array(Operand::Value(ValueId(0)), 1, at(4, 5)),
            load_value(1, Operand::Const(ConstValue::String("ab".to_string()))),
            load_value(2, Operand::Const(ConstValue::Int(0))),
            Instruction::StoreIndex {
                dst: Operand::Value(ValueId(0)),
                index: Operand::Value(ValueId(2)),
                src: Operand::Value(ValueId(1)),
                span: at(4, 20),
            },
            Instruction::LoadIndex {
                dst: Operand::Value(ValueId(3)),
                src: Operand::Value(ValueId(0)),
                index: Operand::Value(ValueId(2)),
                span: at(5, 12),
            },
            Instruction::Eq {
                dst: Operand::Value(ValueId(4)),
                lhs: Operand::Value(ValueId(3)),
                rhs: Operand::Const(ConstValue::String("ab".to_string())),
                span: at(5, 5),
            },
            ret_value(4),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "vec_string_borrow.yx")
        .expect("a read-only String element read into an untyped value is supported");

    // Assert
    assert_eq!(
        analysis.functions["f"].instruction_typed_values.get(&3),
        Some(&ScalarType::String),
        "the LoadIndex result must be typed from the Vec(String) element type"
    );
    assert!(
        analysis.functions["f"].borrowed_index_results.contains(&3),
        "a read-only untyped String element result must be borrowed (no release fact exists)"
    );
}

#[test]
fn test_native_vec_string_element_returned_is_owned() {
    // Arrange: 索引结果是 Ret 的 SSA 操作数（R3 转移）——它必须自带一份引用，
    // 否则调用方收养的是容器持有的那一份。
    let function = function_with_locals(
        string_mono(),
        frame_slots(0),
        vec![
            vec_value_at(string_mono(), 0),
            int_value_info(0),
            unknown_value_at(0),
        ],
        vec![
            alloc_array(Operand::Value(ValueId(0)), 1, at(2, 5)),
            load_value(1, Operand::Const(ConstValue::Int(0))),
            Instruction::LoadIndex {
                dst: Operand::Value(ValueId(2)),
                src: Operand::Value(ValueId(0)),
                index: Operand::Value(ValueId(1)),
                span: at(2, 12),
            },
            ret_value(2),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "vec_string_return.yx")
        .expect("returning a String element read is a supported transfer position");

    // Assert
    assert!(
        !analysis.functions["f"].borrowed_index_results.contains(&2),
        "a transferred index result must own its reference, not borrow it"
    );
}

#[test]
fn test_native_vec_phi_single_use_incoming_is_transferred() {
    // Arrange: 块 0 分配 Vec(Int) 后以 Jmp 进入块 1；ValueId(0) 的唯一使用是
    // 块 1 Phi 的 incoming（定义块就是前驱块、唯一后继、无条件边）。
    let blocks = vec![
        BasicBlock {
            label: 0,
            instructions: vec![
                alloc_array(Operand::Value(ValueId(0)), 1, Span::dummy()),
                jmp_to(2),
            ],
            successors: vec![1],
        },
        BasicBlock {
            label: 1,
            instructions: vec![phi_incoming(0, 0), ret_value(1)],
            successors: vec![],
        },
    ];
    let values = vec![
        vec_value_at(MonoType::Int(64), 0),
        vec_value_at(MonoType::Int(64), 1),
    ];

    // Act
    let transfers = phi_transfers(&blocks, &values);

    // Assert
    assert_eq!(
        transfers,
        HashSet::from([ValueId(0)]),
        "a single-use Vec incoming must transfer its reference to the Phi"
    );
}

#[test]
fn test_native_vec_owns_heap_object() {
    // Assert: 容器句柄带对象头（拷贝 retain、Drop release），所有权口径与
    // String 同为 Shared；元素类型是 ScalarType 的受限子集，双向转换不给
    // 未受限的标量开口子。
    assert!(
        owns_heap_object(ScalarType::Vec(ContainerScalar::Int)),
        "a Vec handle owns a heap object"
    );
    assert_eq!(
        owned_value_rule(ScalarType::Vec(ContainerScalar::String)),
        OwnedValueRule::Shared,
        "Vec copies share the element area and retain the object"
    );
    assert_eq!(
        ContainerScalar::try_from(ScalarType::Int),
        Ok(ContainerScalar::Int),
        "a scalar element maps to the restricted element type"
    );
    assert_eq!(
        ContainerScalar::try_from(ScalarType::Vec(ContainerScalar::Int)),
        Err(()),
        "a nested Vec is not a valid element type"
    );
}

#[test]
fn test_native_vec_fn_signature_supports_parameters_and_returns() {
    // Arrange: 函数签名里的 Vec 形参与返回位都按同一套支持集校验。
    let ty = fn_type(vec![vec_mono(MonoType::Int(64))], vec_mono(string_mono()));

    // Act
    let signature =
        fn_signature(&ty).expect("Vec parameters and returns are supported function signatures");

    // Assert
    assert_eq!(
        signature,
        Some((
            vec![ScalarType::Vec(ContainerScalar::Int)],
            ScalarType::Vec(ContainerScalar::String)
        )),
        "Vec(Int) parameter and Vec(String) return must round-trip through the signature"
    );
}

#[test]
fn test_native_vec_nested_element_is_rejected_with_location() {
    vec_element_rejection("nested_vec.yx", vec_mono(MonoType::Int(64)));
}

#[test]
fn test_native_vec_dict_element_is_rejected_with_location() {
    vec_element_rejection(
        "dict_vec.yx",
        MonoType::Generic {
            name: Nominal::flat("Dict").expect("'Dict' is a valid bare type name"),
            args: vec![MonoType::Int(64), MonoType::Int(64)],
        },
    );
}

#[test]
fn test_native_vec_set_element_is_rejected_with_location() {
    vec_element_rejection(
        "set_vec.yx",
        MonoType::Generic {
            name: Nominal::flat("Set").expect("'Set' is a valid bare type name"),
            args: vec![MonoType::Int(64)],
        },
    );
}

#[test]
fn test_native_vec_tuple_element_is_rejected_with_location() {
    vec_element_rejection(
        "tuple_vec.yx",
        MonoType::Generic {
            name: Nominal::flat("Tuple").expect("'Tuple' is a valid bare type name"),
            args: vec![MonoType::Int(64)],
        },
    );
}

#[test]
fn test_native_vec_struct_element_is_rejected_with_location() {
    vec_element_rejection(
        "struct_vec.yx",
        MonoType::Generic {
            name: Nominal::flat("Point").expect("'Point' is a valid bare type name"),
            args: vec![],
        },
    );
}

#[test]
fn test_native_vec_closure_element_is_rejected_with_location() {
    vec_element_rejection(
        "closure_vec.yx",
        fn_type(vec![MonoType::Int(64)], MonoType::Int(64)),
    );
}

/// 元素类型超界的公共夹具：AllocArray 的 dst 值表类型是 Vec(element)，
/// 分析层在分配点带位置拒绝，不静默按其它类型物化。
fn vec_element_rejection(
    source_name: &str,
    element: MonoType,
) {
    // Arrange
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(0),
        vec![vec_value_at(element, 0)],
        vec![
            alloc_array(Operand::Value(ValueId(0)), 0, at(6, 3)),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, source_name)
        .err()
        .expect("a Vec element outside the scalar set must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains(&format!("{source_name}:6:3")),
        "rejection must carry the AllocArray position: {detail}"
    );
    assert!(
        detail.contains("container slot type must be Int, Bool, Float or String"),
        "rejection must name the element boundary: {detail}"
    );
}

#[test]
fn test_native_container_global_is_accepted() {
    // Arrange: S4.7 起 Vec 全局是程序生命周期的堆根；分配指令写全局槽。
    let mut module = ModuleIR::default();
    module.globals.push(GlobalSlot {
        name: "xs".to_string(),
        ty: vec_mono(MonoType::Int(64)),
        index: 0,
    });
    module.functions.push(function_with_locals(
        MonoType::Void,
        frame_slots(0),
        vec![],
        vec![
            alloc_array(Operand::Global(0), 1, at(3, 1)),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    ));
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("f".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });

    // Act
    let analysis = analyze_module(&module, "container_global.yx")
        .expect("container globals are inside the AOT support set");

    // Assert
    assert_eq!(
        analysis.globals.get(&0).copied(),
        Some(ScalarType::Vec(ContainerScalar::Int)),
        "the global slot must keep its Vec(Int) handle type"
    );
}

#[test]
fn test_native_closure_env_vec_field_is_accepted() {
    // Arrange: S6.2b 起 Vec 句柄可进闭包环境；环境布局记成 Vec(Int)。
    let closure_ty = fn_type(vec![], MonoType::Int(64));
    let mut creator = base_function(
        closure_ty.clone(),
        vec![ValueInfo {
            ty: closure_ty,
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            Instruction::MakeClosure {
                dst: Operand::Value(ValueId(0)),
                func: "curry_layer".to_string(),
                def: None,
                env: vec![Operand::Local(0)],
                span: at(4, 9),
            },
            ret_value(0),
        ],
    );
    creator.params = vec![vec_mono(MonoType::Int(64))];
    if let FunctionBody::Code { locals, .. } = &mut creator.body {
        *locals = frame_slots(1);
    }
    let layer = curry_layer(
        0,
        vec![],
        vec![],
        vec![Instruction::Ret {
            value: Some(Operand::Const(ConstValue::Int(0))),
            span: Span::dummy(),
        }],
    );
    let mut module = curry_module(creator);
    module.functions.push(layer);

    // Act
    let analysis = analyze_module(&module, "vec_env.yx")
        .expect("a Vec field in a closure environment must be accepted");

    // Assert
    assert_eq!(
        analysis.signatures["curry_layer"].closure_env.as_deref(),
        Some(&[ScalarType::Vec(ContainerScalar::Int)][..]),
        "the environment layout must keep the Vec(Int) handle"
    );
    assert_eq!(
        analysis.functions["curry_layer"].locals.get(&0),
        Some(&ScalarType::Vec(ContainerScalar::Int)),
        "the environment slot 0 must be typed by the recorded layout"
    );
}

#[test]
fn test_native_vec_non_constant_length_is_rejected_with_location() {
    // Arrange: 运行期长度的构造（Vec(T)() 的 len = n 路径）依赖可增长语义，
    // 本片只收常量长度的列表字面量。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(0),
        vec![vec_value_at(MonoType::Int(64), 0)],
        vec![
            Instruction::AllocArray {
                dst: Operand::Value(ValueId(0)),
                size: Operand::Const(ConstValue::Int(-1)),
                elem_size: Operand::Const(ConstValue::Int(1)),
                span: at(7, 2),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "vec_dynamic_len.yx")
        .err()
        .expect("a non-constant or negative length must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("list literals only"),
        "rejection must name the list-literal boundary: {detail}"
    );
    assert!(
        detail.contains("vec_dynamic_len.yx:7:2"),
        "rejection must carry the allocation position: {detail}"
    );
}

#[test]
fn test_native_string_length_on_string_is_rejected_with_location() {
    // Arrange: StringLength 只打开 Vec 的元素数口径；String 的字节数口径没有
    // 本片生产端。
    let function = function_with_locals(
        MonoType::Int(64),
        frame_slots(0),
        vec![string_value_info(0), int_value_info(0)],
        vec![
            load_value(0, Operand::Const(ConstValue::String("ab".to_string()))),
            Instruction::StringLength {
                dst: Operand::Value(ValueId(1)),
                src: Operand::Value(ValueId(0)),
                span: at(9, 4),
            },
            ret_value(1),
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "string_length.yx")
        .err()
        .expect("StringLength on a String is outside the S4.1 slice");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("Vec or Dict container") && detail.contains("String"),
        "rejection must name the container boundary: {detail}"
    );
    assert!(
        detail.contains("string_length.yx:9:4"),
        "rejection must carry the instruction position: {detail}"
    );
}

#[test]
fn test_native_vec_store_index_heterogeneous_element_is_rejected_with_location() {
    // Arrange: 元素类型在分配点固定；写入另一种标量必须带位置拒绝。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(0),
        vec![
            vec_value_at(MonoType::Int(64), 0),
            string_value_info(0),
            int_value_info(0),
        ],
        vec![
            alloc_array(Operand::Value(ValueId(0)), 1, at(3, 5)),
            load_value(1, Operand::Const(ConstValue::String("x".to_string()))),
            load_value(2, Operand::Const(ConstValue::Int(0))),
            Instruction::StoreIndex {
                dst: Operand::Value(ValueId(0)),
                index: Operand::Value(ValueId(2)),
                src: Operand::Value(ValueId(1)),
                span: at(3, 18),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "vec_mixed_store.yx")
        .err()
        .expect("storing a different element type must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("element type is fixed at allocation"),
        "rejection must explain the fixed element type: {detail}"
    );
    assert!(
        detail.contains("vec_mixed_store.yx:3:18"),
        "rejection must carry the store position: {detail}"
    );
}

#[test]
fn test_native_drop_of_borrowed_index_result_is_rejected_with_location() {
    // Arrange: 只读消费的索引结果是借用；Drop 会释放一个不存在的引用。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(0),
        vec![
            vec_value_at(string_mono(), 0),
            int_value_info(0),
            unknown_value_at(0),
        ],
        vec![
            alloc_array(Operand::Value(ValueId(0)), 1, at(2, 5)),
            load_value(1, Operand::Const(ConstValue::Int(0))),
            Instruction::LoadIndex {
                dst: Operand::Value(ValueId(2)),
                src: Operand::Value(ValueId(0)),
                index: Operand::Value(ValueId(1)),
                span: at(2, 12),
            },
            Instruction::Drop {
                src: Operand::Value(ValueId(2)),
                span: at(2, 20),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "borrowed_drop.yx")
        .err()
        .expect("dropping a borrowed index result must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("borrowed index result"),
        "rejection must name the borrow: {detail}"
    );
    assert!(
        detail.contains("borrowed_drop.yx:2:20"),
        "rejection must carry the Drop position: {detail}"
    );
}

#[test]
fn test_native_vec_local_literal_takes_element_type_from_load_fact() {
    // Arrange: 列表字面量直接写具名槽时，指令本身不带元素类型——元素类型由
    // 同一函数里带类型事实的 Load 给出（dst 的值表类型就是槽的类型）。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(1),
        vec![vec_value_at(MonoType::Int(64), 0)],
        vec![
            alloc_array(Operand::Local(0), 1, at(2, 5)),
            load_value(0, Operand::Local(0)),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "vec_local.yx")
        .expect("the element type must come from the typed load of the local slot");

    // Assert
    assert_eq!(
        analysis.functions["f"].locals.get(&0),
        Some(&ScalarType::Vec(ContainerScalar::Int)),
        "the named slot must be typed as Vec(Int) from the load fact"
    );
}

#[test]
fn test_native_vec_local_literal_without_type_fact_is_rejected_with_location() {
    // Arrange: 没有带类型的读/写给出元素类型时，不猜——带分配点位置拒绝。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(1),
        vec![],
        vec![
            alloc_array(Operand::Local(0), 1, at(5, 6)),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "vec_local_untyped.yx")
        .err()
        .expect("a container literal without an element type fact must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("no IR type fact establishes its element type"),
        "rejection must explain the missing element type fact: {detail}"
    );
    assert!(
        detail.contains("vec_local_untyped.yx:5:6"),
        "rejection must carry the allocation position: {detail}"
    );
}

#[test]
fn test_native_moved_container_slot_gets_implicit_exit_release() {
    // Arrange: 容器槽被移出（作实参/绑定）时所有权层不再给它 Drop(Local)；
    // AOT 的调用 ABI 是借用，因此分析层把它记进隐式出口释放集合。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(1),
        vec![vec_value_at(MonoType::Int(64), 0)],
        vec![
            alloc_array(Operand::Local(0), 1, at(2, 5)),
            load_value(0, Operand::Local(0)),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "vec_moved.yx")
        .expect("a moved Vec local slot is supported with an implicit exit release");

    // Assert
    assert_eq!(
        analysis.functions["f"].implicit_local_releases,
        vec![0],
        "the moved container slot must be released at the scope exit"
    );
    assert!(
        !analysis.functions["f"].local_releases.contains(&0),
        "a moved slot has no Drop(Local) fact (the frontend marks it moved)"
    );
}

#[test]
fn test_native_frame_prefix_container_slot_has_no_implicit_release() {
    // Arrange: 形参槽是调用方借入的引用——即使它是容器、且没有 Drop(Local)，
    // 也不能在 callee 出口释放（否则与调用方的释放构成双重释放）。
    let mut function = function_with_locals(
        MonoType::Void,
        frame_slots(1),
        vec![],
        vec![
            load_local(0, Operand::Arg(0)),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    function.params = vec![vec_mono(MonoType::Int(64))];
    let module = curry_module(function);

    // Act
    let analysis = analyze_module(&module, "vec_param.yx")
        .expect("a Vec parameter is a borrow and is supported");

    // Assert
    assert!(
        analysis.functions["f"].implicit_local_releases.is_empty(),
        "frame-prefix slots are borrowed from the caller and never released here"
    );
}

#[test]
fn test_native_vec_local_release_fact_is_recorded() {
    // Arrange: 具名容器槽在作用域出口有一条 Drop(Local)——分析层把槽号记进
    // local_releases，发射层的隐式出口释放判据消费它（有释放事实即不走出口释放）。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(1),
        vec![vec_value_at(MonoType::Int(64), 0)],
        vec![
            alloc_array(Operand::Local(0), 1, at(2, 5)),
            load_value(0, Operand::Local(0)),
            Instruction::Drop {
                src: Operand::Local(0),
                span: at(4, 1),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "vec_release.yx")
        .expect("a Vec local slot with a Drop(Local) is inside the support set");

    // Assert
    assert!(
        analysis.functions["f"].local_releases.contains(&0),
        "the Drop(Local) slot must be recorded for the move-transfer decision"
    );
}

#[test]
fn test_native_std_library_call_is_rejected_with_location() {
    // Arrange: std 库函数（三个内建通道之外）不在 AOT 支持集——在调用点带位置
    // 拒绝；库函数体不进入分析（可能仍是泛型/借用形态）。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(1),
        vec![vec_value_at(MonoType::Int(64), 0)],
        vec![
            alloc_array(Operand::Local(0), 2, at(2, 5)),
            load_value(0, Operand::Local(0)),
            Instruction::Call {
                dst: None,
                func: Operand::Const(ConstValue::String("std.list.push(int64)".to_string())),
                args: vec![Operand::Local(0), Operand::Const(ConstValue::Int(3))],
                def: None,
                span: at(4, 19),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "std_list_push.yx")
        .err()
        .expect("std library functions must stay outside the AOT support set");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("std library function"),
        "rejection must name the std library boundary: {detail}"
    );
    assert!(
        detail.contains("std_list_push.yx:4:19"),
        "rejection must carry the call position: {detail}"
    );
}

// ===================== S4.2 容器（Dict）=========================

/// Dict(K, V) 的 MonoType（键/值位置的标量约束由分析层判定）。
fn dict_mono(
    key: MonoType,
    value: MonoType,
) -> MonoType {
    MonoType::make_dict(key, value)
}

fn dict_value_at(
    key: MonoType,
    value: MonoType,
    defining_block: usize,
) -> ValueInfo {
    ValueInfo {
        ty: dict_mono(key, value),
        debug_name: None,
        defining_block,
    }
}

fn float_value_info(block: usize) -> ValueInfo {
    ValueInfo {
        ty: MonoType::Float(64),
        debug_name: None,
        defining_block: block,
    }
}

fn new_dict(
    dst: Operand,
    keys: Vec<Operand>,
    values: Vec<Operand>,
    span: Span,
) -> Instruction {
    Instruction::NewDict {
        dst,
        keys,
        values,
        span,
    }
}

#[test]
fn test_native_dict_string_key_literal_read_update_insert_are_accepted() {
    // Arrange: Dict(String, Int) 字面量 → 按键读（结果值表显式未知，值类型由
    // 指令形态给出）→ 按键写（新增）→ .length 口径的长度读取 → keys contains。
    let function = function_with_locals(
        MonoType::Bool,
        frame_slots(0),
        vec![
            dict_value_at(string_mono(), MonoType::Int(64), 0),
            string_value_info(0),
            int_value_info(0),
            string_value_info(0),
            int_value_info(0),
            unknown_value_at(0),
            int_value_info(0),
            bool_value_info(0),
        ],
        vec![
            load_value(1, Operand::Const(ConstValue::String("a".to_string()))),
            load_value(2, Operand::Const(ConstValue::Int(1))),
            load_value(3, Operand::Const(ConstValue::String("b".to_string()))),
            load_value(4, Operand::Const(ConstValue::Int(2))),
            new_dict(
                Operand::Value(ValueId(0)),
                vec![Operand::Value(ValueId(1))],
                vec![Operand::Value(ValueId(2))],
                at(2, 5),
            ),
            Instruction::LoadIndex {
                dst: Operand::Value(ValueId(5)),
                src: Operand::Value(ValueId(0)),
                index: Operand::Value(ValueId(1)),
                span: at(2, 12),
            },
            Instruction::StoreIndex {
                dst: Operand::Value(ValueId(0)),
                index: Operand::Value(ValueId(3)),
                src: Operand::Value(ValueId(4)),
                span: at(2, 20),
            },
            Instruction::StringLength {
                dst: Operand::Value(ValueId(6)),
                src: Operand::Value(ValueId(0)),
                span: at(3, 7),
            },
            Instruction::Contains {
                dst: Operand::Value(ValueId(7)),
                elem: Operand::Value(ValueId(3)),
                container: Operand::Value(ValueId(0)),
                span: at(4, 9),
            },
            ret_value(7),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "dict_literal.yx")
        .expect("a homogeneous Dict(String, Int) literal with key reads/writes is supported");

    // Assert
    let function = &analysis.functions["f"];
    assert_eq!(
        function.instruction_typed_values.get(&5),
        Some(&ScalarType::Int),
        "the LoadIndex result type must come from the Dict value type"
    );
    assert!(
        !function.borrowed_index_results.contains(&5),
        "an Int value carries no ownership, so it is never tracked as borrowed"
    );
    assert!(
        function.dict_spill_types.contains(&ContainerScalar::String)
            && function.dict_spill_types.contains(&ContainerScalar::Int),
        "the Dict key/value scalar types must be recorded for the entry-block spill slots"
    );
}

#[test]
fn test_native_dict_string_value_read_into_untyped_value_is_borrowed() {
    // Arrange: Dict(String, String) 的读结果在值表里显式未知，且只被判等
    // （只读消费）使用——IR 没有它的 Drop(Value) 释放事实，按借用读取。
    let function = function_with_locals(
        MonoType::Bool,
        frame_slots(0),
        vec![
            dict_value_at(string_mono(), string_mono(), 0),
            string_value_info(0),
            unknown_value_at(0),
            bool_value_info(0),
        ],
        vec![
            load_value(1, Operand::Const(ConstValue::String("ab".to_string()))),
            new_dict(
                Operand::Value(ValueId(0)),
                vec![Operand::Const(ConstValue::String("k".to_string()))],
                vec![Operand::Value(ValueId(1))],
                at(4, 5),
            ),
            Instruction::LoadIndex {
                dst: Operand::Value(ValueId(2)),
                src: Operand::Value(ValueId(0)),
                index: Operand::Const(ConstValue::String("k".to_string())),
                span: at(5, 12),
            },
            Instruction::Eq {
                dst: Operand::Value(ValueId(3)),
                lhs: Operand::Value(ValueId(2)),
                rhs: Operand::Const(ConstValue::String("ab".to_string())),
                span: at(5, 5),
            },
            ret_value(3),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "dict_string_borrow.yx")
        .expect("a read-only String value read into an untyped value is supported");

    // Assert
    assert_eq!(
        analysis.functions["f"].instruction_typed_values.get(&2),
        Some(&ScalarType::String),
        "the LoadIndex result must be typed from the Dict(String, String) value type"
    );
    assert!(
        analysis.functions["f"].borrowed_index_results.contains(&2),
        "a read-only untyped String value result must be borrowed (no release fact exists)"
    );
}

#[test]
fn test_native_dict_string_value_returned_is_owned() {
    // Arrange: Dict(String, String) 的读结果是 Ret 的 SSA 操作数（R3 转移）——
    // 它必须自带一份引用，否则调用方收养的是字典持有的那一份。
    let function = function_with_locals(
        string_mono(),
        frame_slots(0),
        vec![
            dict_value_at(string_mono(), string_mono(), 0),
            unknown_value_at(0),
        ],
        vec![
            new_dict(
                Operand::Value(ValueId(0)),
                vec![Operand::Const(ConstValue::String("k".to_string()))],
                vec![Operand::Const(ConstValue::String("v".to_string()))],
                at(2, 5),
            ),
            Instruction::LoadIndex {
                dst: Operand::Value(ValueId(1)),
                src: Operand::Value(ValueId(0)),
                index: Operand::Const(ConstValue::String("k".to_string())),
                span: at(2, 12),
            },
            ret_value(1),
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "dict_string_return.yx")
        .expect("returning a String value read is a supported transfer position");

    // Assert
    assert!(
        !analysis.functions["f"].borrowed_index_results.contains(&1),
        "a transferred value result must own its reference, not borrow it"
    );
}

#[test]
fn test_native_dict_phi_single_use_incoming_is_transferred() {
    // Arrange: 块 0 分配 Dict 后以 Jmp 进入块 1；ValueId(0) 的唯一使用是
    // 块 1 Phi 的 incoming（定义块就是前驱块、唯一后继、无条件边）。
    let blocks = vec![
        BasicBlock {
            label: 0,
            instructions: vec![
                new_dict(
                    Operand::Value(ValueId(0)),
                    vec![Operand::Const(ConstValue::String("k".to_string()))],
                    vec![Operand::Const(ConstValue::Int(1))],
                    Span::dummy(),
                ),
                jmp_to(2),
            ],
            successors: vec![1],
        },
        BasicBlock {
            label: 1,
            instructions: vec![
                Instruction::Phi {
                    dst: Operand::Value(ValueId(1)),
                    incoming: vec![(0, Operand::Value(ValueId(0)))],
                    span: Span::dummy(),
                },
                ret_value(1),
            ],
            successors: vec![],
        },
    ];
    let values = vec![
        dict_value_at(string_mono(), MonoType::Int(64), 0),
        dict_value_at(string_mono(), MonoType::Int(64), 1),
    ];

    // Act
    let transfers = phi_transfers(&blocks, &values);

    // Assert
    assert_eq!(
        transfers,
        HashSet::from([ValueId(0)]),
        "a single-use Dict incoming must transfer its reference to the Phi"
    );
}

#[test]
fn test_native_dict_owns_heap_object() {
    // Assert: 字典句柄带对象头（拷贝 retain、Drop release），所有权口径与
    // String/Vec 同为 Shared；运行时的键/值种类标签是跨 ABI 的常量表。
    let dict = ScalarType::Dict {
        key: ContainerScalar::String,
        value: ContainerScalar::Int,
    };
    assert!(owns_heap_object(dict), "a Dict handle owns a heap object");
    assert_eq!(
        owned_value_rule(dict),
        OwnedValueRule::Shared,
        "Dict copies share the entry area and retain the object"
    );
    assert_eq!(
        ContainerScalar::try_from(dict),
        Err(()),
        "a nested Dict is not a valid key/value slot scalar"
    );
    assert_eq!(
        [
            ContainerScalar::Int.runtime_slot_tag(),
            ContainerScalar::Bool.runtime_slot_tag(),
            ContainerScalar::Float.runtime_slot_tag(),
            ContainerScalar::String.runtime_slot_tag(),
        ],
        [0, 1, 2, 3],
        "runtime slot tags are the documented ABI constants"
    );
}

#[test]
fn test_native_dict_fn_signature_supports_parameters_and_returns() {
    // Arrange: 函数签名里的 Dict 形参与返回位都按同一套支持集校验。
    let ty = fn_type(
        vec![dict_mono(string_mono(), MonoType::Int(64))],
        dict_mono(MonoType::Int(64), string_mono()),
    );

    // Act
    let signature =
        fn_signature(&ty).expect("Dict parameters and returns are supported function signatures");

    // Assert
    assert_eq!(
        signature,
        Some((
            vec![ScalarType::Dict {
                key: ContainerScalar::String,
                value: ContainerScalar::Int,
            }],
            ScalarType::Dict {
                key: ContainerScalar::Int,
                value: ContainerScalar::String,
            }
        )),
        "Dict parameters and returns must round-trip through the signature"
    );
}

#[test]
fn test_native_dict_nested_container_value_is_rejected_with_location() {
    // Arrange: 值位置的嵌套容器不在 Dict 值集合内——按 NewDict 的键/值操作数
    // 类型带位置拒绝，不猜布局。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(1),
        vec![vec_value_at(MonoType::Int(64), 0)],
        vec![
            alloc_array(Operand::Value(ValueId(0)), 1, Span::dummy()),
            new_dict(
                Operand::Local(0),
                vec![Operand::Const(ConstValue::String("k".to_string()))],
                vec![Operand::Value(ValueId(0))],
                at(7, 3),
            ),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "dict_nested_value.yx")
        .err()
        .expect("a nested container in the Dict value position must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("Dict value must be Int, Bool, Float or String"),
        "rejection must name the value boundary: {detail}"
    );
    assert!(
        detail.contains("dict_nested_value.yx:7:3"),
        "rejection must carry the literal position: {detail}"
    );
}

#[test]
fn test_native_dict_float_key_is_rejected_with_location() {
    // Arrange: Float 键不在语言支持集内——按 NewDict 的键操作数类型带位置拒绝。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(1),
        vec![float_value_info(0)],
        vec![
            load_value(0, Operand::Const(ConstValue::Float(1.5))),
            new_dict(
                Operand::Local(0),
                vec![Operand::Value(ValueId(0))],
                vec![Operand::Const(ConstValue::Int(1))],
                at(9, 4),
            ),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "dict_float_key.yx")
        .err()
        .expect("a Float Dict key must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("Float keys are outside the S4.2 slice"),
        "rejection must name the Float-key boundary: {detail}"
    );
    assert!(
        detail.contains("dict_float_key.yx:9:4"),
        "rejection must carry the literal position: {detail}"
    );
}

#[test]
fn test_native_dict_heterogeneous_key_is_rejected_with_location() {
    // Arrange: 同一字面量的键类型必须一致（String 之后出现 Int 键）。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(1),
        vec![string_value_info(0), int_value_info(0)],
        vec![
            load_value(0, Operand::Const(ConstValue::String("a".to_string()))),
            load_value(1, Operand::Const(ConstValue::Int(1))),
            new_dict(
                Operand::Local(0),
                vec![Operand::Value(ValueId(0)), Operand::Value(ValueId(1))],
                vec![
                    Operand::Const(ConstValue::Int(1)),
                    Operand::Const(ConstValue::Int(2)),
                ],
                at(3, 8),
            ),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "dict_mixed_keys.yx")
        .err()
        .expect("a heterogeneous key type must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("homogeneous in its key and value types"),
        "rejection must explain the homogeneity requirement: {detail}"
    );
    assert!(
        detail.contains("dict_mixed_keys.yx:3:8"),
        "rejection must carry the literal position: {detail}"
    );
}

#[test]
fn test_native_dict_global_is_accepted() {
    // Arrange: S4.7 起 Dict 全局是程序生命周期的堆根；空字面量的键/值类型
    // 由全局声明给出。
    let mut module = ModuleIR::default();
    module.globals.push(GlobalSlot {
        name: "d".to_string(),
        ty: dict_mono(string_mono(), MonoType::Int(64)),
        index: 0,
    });
    module.functions.push(function_with_locals(
        MonoType::Void,
        frame_slots(0),
        vec![],
        vec![
            new_dict(Operand::Global(0), vec![], vec![], at(3, 1)),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    ));
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("f".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });

    // Act
    let analysis = analyze_module(&module, "dict_global.yx")
        .expect("container globals are inside the AOT support set");

    // Assert
    assert_eq!(
        analysis.globals.get(&0).copied(),
        Some(ScalarType::Dict {
            key: ContainerScalar::String,
            value: ContainerScalar::Int,
        }),
        "the global slot must keep its Dict handle type"
    );
}

#[test]
fn test_native_dict_closure_env_is_accepted() {
    // Arrange: S6.2b 起 Dict 句柄可进闭包环境；环境布局记成 Dict(String, Int)。
    let closure_ty = fn_type(vec![], MonoType::Int(64));
    let mut creator = base_function(
        closure_ty.clone(),
        vec![ValueInfo {
            ty: closure_ty,
            debug_name: None,
            defining_block: 0,
        }],
        vec![
            Instruction::MakeClosure {
                dst: Operand::Value(ValueId(0)),
                func: "curry_layer".to_string(),
                def: None,
                env: vec![Operand::Local(0)],
                span: at(4, 9),
            },
            ret_value(0),
        ],
    );
    creator.params = vec![dict_mono(string_mono(), MonoType::Int(64))];
    if let FunctionBody::Code { locals, .. } = &mut creator.body {
        *locals = frame_slots(1);
    }
    let layer = curry_layer(
        0,
        vec![],
        vec![],
        vec![Instruction::Ret {
            value: Some(Operand::Const(ConstValue::Int(0))),
            span: Span::dummy(),
        }],
    );
    let mut module = curry_module(creator);
    module.functions.push(layer);

    // Act
    let analysis = analyze_module(&module, "dict_env.yx")
        .expect("a Dict field in a closure environment must be accepted");

    // Assert
    assert_eq!(
        analysis.signatures["curry_layer"].closure_env.as_deref(),
        Some(
            &[ScalarType::Dict {
                key: ContainerScalar::String,
                value: ContainerScalar::Int,
            }][..]
        ),
        "the environment layout must keep the Dict handle"
    );
    assert_eq!(
        analysis.functions["curry_layer"].locals.get(&0),
        Some(&ScalarType::Dict {
            key: ContainerScalar::String,
            value: ContainerScalar::Int,
        }),
        "the environment slot 0 must be typed by the recorded layout"
    );
}

#[test]
fn test_native_dict_without_type_fact_is_rejected_with_location() {
    // Arrange: 空字典字面量没有键/值操作数给出类型，目标槽也没有带类型的
    // 读写——不猜键/值类型，带位置拒绝。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(1),
        vec![],
        vec![
            new_dict(Operand::Local(0), vec![], vec![], at(5, 6)),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "dict_untyped.yx")
        .err()
        .expect("an empty Dict literal without a type fact must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("no IR type fact for its key/value types"),
        "rejection must explain the missing key/value type fact: {detail}"
    );
    assert!(
        detail.contains("dict_untyped.yx:5:6"),
        "rejection must carry the literal position: {detail}"
    );
}

#[test]
fn test_native_dict_local_literal_takes_type_from_load_fact() {
    // Arrange: 空字典直接写具名槽时，键/值类型由同一函数里带类型事实的 Load
    // 给出（dst 的值表类型就是槽的类型）。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(1),
        vec![dict_value_at(string_mono(), MonoType::Int(64), 0)],
        vec![
            new_dict(Operand::Local(0), vec![], vec![], at(2, 5)),
            load_value(0, Operand::Local(0)),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "dict_local.yx")
        .expect("the key/value type must come from the typed load of the local slot");

    // Assert
    assert_eq!(
        analysis.functions["f"].locals.get(&0),
        Some(&ScalarType::Dict {
            key: ContainerScalar::String,
            value: ContainerScalar::Int,
        }),
        "the named slot must be typed as Dict(String, Int) from the load fact"
    );
}

#[test]
fn test_native_contains_on_vec_is_rejected_with_location() {
    // Arrange: 本片只打开 Dict 的键成员判定；Vec 的元素成员判定不在 S4.2。
    let function = function_with_locals(
        MonoType::Bool,
        frame_slots(0),
        vec![vec_value_at(MonoType::Int(64), 0), bool_value_info(0)],
        vec![
            alloc_array(Operand::Value(ValueId(0)), 1, at(2, 5)),
            Instruction::Contains {
                dst: Operand::Value(ValueId(1)),
                elem: Operand::Const(ConstValue::Int(1)),
                container: Operand::Value(ValueId(0)),
                span: at(3, 12),
            },
            ret_value(1),
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "vec_contains.yx")
        .err()
        .expect("Contains on a Vec must stay outside the S4.2 slice");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("checks Dict key membership"),
        "rejection must name the Dict-only boundary: {detail}"
    );
    assert!(
        detail.contains("vec_contains.yx:3:12"),
        "rejection must carry the instruction position: {detail}"
    );
}

#[test]
fn test_native_dict_load_index_key_type_mismatch_is_rejected_with_location() {
    // Arrange: 键类型在构造点固定；用 Int 键读 Dict(String, Int) 必须拒绝。
    let function = function_with_locals(
        MonoType::Int(64),
        frame_slots(0),
        vec![
            dict_value_at(string_mono(), MonoType::Int(64), 0),
            int_value_info(0),
            unknown_value_at(0),
        ],
        vec![
            new_dict(
                Operand::Value(ValueId(0)),
                vec![Operand::Const(ConstValue::String("k".to_string()))],
                vec![Operand::Const(ConstValue::Int(1))],
                at(2, 5),
            ),
            load_value(1, Operand::Const(ConstValue::Int(7))),
            Instruction::LoadIndex {
                dst: Operand::Value(ValueId(2)),
                src: Operand::Value(ValueId(0)),
                index: Operand::Value(ValueId(1)),
                span: at(2, 15),
            },
            ret_value(2),
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "dict_key_mismatch.yx")
        .err()
        .expect("a mismatched Dict key type must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("LoadIndex key is Int") && detail.contains("key type is String"),
        "rejection must name both key types: {detail}"
    );
    assert!(
        detail.contains("dict_key_mismatch.yx:2:15"),
        "rejection must carry the index position: {detail}"
    );
}

#[test]
fn test_native_dict_store_index_value_type_mismatch_is_rejected_with_location() {
    // Arrange: 值类型在构造点固定；向 Dict(String, Int) 写 String 必须拒绝。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(0),
        vec![dict_value_at(string_mono(), MonoType::Int(64), 0)],
        vec![
            new_dict(
                Operand::Value(ValueId(0)),
                vec![Operand::Const(ConstValue::String("k".to_string()))],
                vec![Operand::Const(ConstValue::Int(1))],
                at(2, 5),
            ),
            Instruction::StoreIndex {
                dst: Operand::Value(ValueId(0)),
                index: Operand::Const(ConstValue::String("k".to_string())),
                src: Operand::Const(ConstValue::String("v".to_string())),
                span: at(3, 14),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "dict_value_mismatch.yx")
        .err()
        .expect("a mismatched Dict value type must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("StoreIndex value is String") && detail.contains("value type is Int"),
        "rejection must name both value types: {detail}"
    );
    assert!(
        detail.contains("dict_value_mismatch.yx:3:14"),
        "rejection must carry the store position: {detail}"
    );
}

#[test]
fn test_native_moved_dict_slot_gets_implicit_exit_release() {
    // Arrange: 字典槽被移出（作实参/绑定）时所有权层不再给它 Drop(Local)；
    // AOT 的调用 ABI 是借用，分析层因此把它记进隐式出口释放集合。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(1),
        vec![dict_value_at(string_mono(), MonoType::Int(64), 0)],
        vec![
            new_dict(
                Operand::Local(0),
                vec![Operand::Const(ConstValue::String("k".to_string()))],
                vec![Operand::Const(ConstValue::Int(1))],
                at(2, 5),
            ),
            load_value(0, Operand::Local(0)),
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "dict_moved.yx")
        .expect("a moved Dict local slot is supported with an implicit exit release");

    // Assert
    assert_eq!(
        analysis.functions["f"].implicit_local_releases,
        vec![0],
        "the moved dictionary slot must be released at the scope exit"
    );
    assert!(
        !analysis.functions["f"].local_releases.contains(&0),
        "a moved slot has no Drop(Local) fact (the frontend marks it moved)"
    );
}

// ===================== S4.4 容器相等 =====================

#[test]
fn test_native_vec_equality_is_accepted() {
    // Arrange：两个 Vec(Int) 的 Eq 与 Ne；结果类型是 Bool。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(0),
        vec![
            vec_value_at(MonoType::Int(64), 0),
            vec_value_at(MonoType::Int(64), 0),
            bool_value_info(0),
            bool_value_info(0),
        ],
        vec![
            alloc_array(Operand::Value(ValueId(0)), 2, at(2, 5)),
            alloc_array(Operand::Value(ValueId(1)), 2, at(3, 5)),
            Instruction::Eq {
                dst: Operand::Value(ValueId(2)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(4, 5),
            },
            Instruction::Ne {
                dst: Operand::Value(ValueId(3)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(5, 5),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "vec_equality.yx")
        .expect("same-type Vec equality is inside the S4.4 support set");

    // Assert
    assert_eq!(
        analysis.functions["f"]
            .value_type(ValueId(2))
            .expect("the Eq destination carries its Bool type"),
        ScalarType::Bool,
        "Vec Eq writes a Bool result"
    );
}

#[test]
fn test_native_tuple_equality_is_accepted() {
    // Arrange：两个同形状 (Int, String) 的 Eq 与 Ne；字段值各由 Load 定义。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(0),
        vec![
            tuple_value_at(vec![MonoType::Int(64), MonoType::make_string()], 0),
            tuple_value_at(vec![MonoType::Int(64), MonoType::make_string()], 0),
            int_value_info(0),
            string_value_info(0),
            bool_value_info(0),
            bool_value_info(0),
        ],
        vec![
            load_value(2, Operand::Const(ConstValue::Int(1))),
            load_value(3, Operand::Const(ConstValue::String("x".to_string()))),
            Instruction::NewTuple {
                dst: Operand::Value(ValueId(0)),
                items: vec![Operand::Value(ValueId(2)), Operand::Value(ValueId(3))],
                span: at(2, 5),
            },
            Instruction::NewTuple {
                dst: Operand::Value(ValueId(1)),
                items: vec![Operand::Value(ValueId(2)), Operand::Value(ValueId(3))],
                span: at(3, 5),
            },
            Instruction::Eq {
                dst: Operand::Value(ValueId(4)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(4, 5),
            },
            Instruction::Ne {
                dst: Operand::Value(ValueId(5)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(5, 5),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let analysis = analyze_module(&module, "tuple_equality.yx")
        .expect("same-shape Tuple equality is inside the S4.4 support set");

    // Assert
    assert_eq!(
        analysis.functions["f"]
            .value_type(ValueId(4))
            .expect("the Eq destination carries its Bool type"),
        ScalarType::Bool,
        "Tuple Eq writes a Bool result"
    );
}

#[test]
fn test_native_dict_equality_is_rejected_with_location() {
    // Arrange：Dict(String, Int) 的判等不在支持集——VM 在运行期报类型不匹配
    // （E6007），AOT 不把它当作成功语义。
    let function = function_with_locals(
        MonoType::Void,
        frame_slots(0),
        vec![
            dict_value_at(string_mono(), MonoType::Int(64), 0),
            dict_value_at(string_mono(), MonoType::Int(64), 0),
            string_value_info(0),
            int_value_info(0),
            bool_value_info(0),
        ],
        vec![
            load_value(2, Operand::Const(ConstValue::String("a".to_string()))),
            load_value(3, Operand::Const(ConstValue::Int(1))),
            new_dict(
                Operand::Value(ValueId(0)),
                vec![Operand::Value(ValueId(2))],
                vec![Operand::Value(ValueId(3))],
                at(2, 5),
            ),
            new_dict(
                Operand::Value(ValueId(1)),
                vec![Operand::Value(ValueId(2))],
                vec![Operand::Value(ValueId(3))],
                at(3, 5),
            ),
            Instruction::Eq {
                dst: Operand::Value(ValueId(4)),
                lhs: Operand::Value(ValueId(0)),
                rhs: Operand::Value(ValueId(1)),
                span: at(6, 7),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ],
    );
    let module = module_with(function);

    // Act
    let error = analyze_module(&module, "dict_equality.yx")
        .err()
        .expect("Dict equality must stay outside the AOT container slices");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("dictionary equality stays outside"),
        "rejection must name the Dict equality boundary: {detail}"
    );
    assert!(
        detail.contains(":6:7"),
        "rejection must carry the equality position: {detail}"
    );
}

// ===================== S4.5 容器（Struct）=====================

fn struct_mono(
    name: &str,
    fields: Vec<(&str, MonoType)>,
) -> MonoType {
    let body = crate::frontend::core::types::mono::StructBody::new(
        Vec::new(),
        fields
            .into_iter()
            .map(
                |(field_name, ty)| crate::frontend::core::types::mono::StructFieldInfo {
                    name: field_name.to_string(),
                    ty,
                    quantity: None,
                    is_mut: false,
                    has_default: false,
                },
            )
            .collect(),
        std::collections::HashMap::new(),
        Vec::new(),
    );
    MonoType::Struct(crate::frontend::core::types::mono::StructType::new(
        Nominal::flat(name).expect("struct name is bare"),
        Vec::new(),
        std::sync::Arc::new(body),
        crate::frontend::core::types::mono::Shape::Nominal,
    ))
}

#[test]
fn test_native_struct_shape_accepts_scalar_fields() {
    // Arrange: 两个 Int 字段的 Struct。
    let ty = struct_mono(
        "Point",
        vec![("x", MonoType::Int(64)), ("y", MonoType::Int(64))],
    );

    // Act
    let scalar = ScalarType::from_mono(&ty).expect("scalar Struct is inside the S4.5 shape set");

    // Assert
    let ScalarType::Struct(layout) = scalar else {
        panic!("Struct must map to ScalarType::Struct, got {scalar:?}");
    };
    assert_eq!(layout.len(), 2, "the shape must keep both data fields");
    assert_eq!(
        layout.field(0).map(|field| field.scalar()),
        Some(ScalarType::Int),
        "the first field must keep its Int type"
    );
}

#[test]
fn test_native_struct_shape_accepts_string_field() {
    // Arrange: S4.6 起 String 是合法数据字段。
    let ty = struct_mono(
        "Point",
        vec![("name", MonoType::make_string()), ("x", MonoType::Int(64))],
    );
    // Act
    let scalar = ScalarType::from_mono(&ty).expect("String fields are inside the S4.6 shape set");

    // Assert
    let ScalarType::Struct(layout) = scalar else {
        panic!("Struct must map to ScalarType::Struct, got {scalar:?}");
    };
    assert!(!layout.flat, "String-owning Struct must stay a heap handle");
    assert_eq!(
        layout.field(0).map(|field| field.scalar()),
        Some(ScalarType::String),
        "the first field must keep its String type"
    );
}

#[test]
fn test_native_enum_variant_payload_bypassed_guard_is_rejected() {
    // Arrange：构造可绕过 VariantTag 守卫直接跳进 VariantPayload 块的 CFG：
    //   bb0: JmpIf arg0 -> bb2 (unpack, flat 4)
    //   bb1: VariantTag v0 <- arg1; Eq v1 <- v0, 1; JmpIfNot v1 -> bb3 (flat 6)
    //   bb2: VariantPayload v2 <- arg1; Ret v2
    //   bb3: Ret "fallback"
    // bb2 存在绕过守卫的前驱 bb0，交集为空，分析层必须拒绝而非把 Int 载荷误当 String 解包。
    let res_ty = MonoType::Generic {
        name: Nominal::flat("Result").expect("Result name"),
        args: vec![MonoType::Int(64), MonoType::make_string()],
    };
    let function = FunctionIR {
        name: "f".to_string(),
        def: None,
        params: vec![MonoType::Bool, res_ty],
        return_type: MonoType::make_string(),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![Instruction::JmpIf {
                        cond: Operand::Arg(0),
                        target: 4,
                        span: at(1, 1),
                    }],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        Instruction::VariantTag {
                            dst: Operand::Value(ValueId(0)),
                            obj: Operand::Arg(1),
                            group: "Result".to_string(),
                            span: at(2, 1),
                        },
                        Instruction::Eq {
                            dst: Operand::Value(ValueId(1)),
                            lhs: Operand::Value(ValueId(0)),
                            rhs: Operand::Const(ConstValue::Int(1)),
                            span: at(2, 5),
                        },
                        Instruction::JmpIfNot {
                            cond: Operand::Value(ValueId(1)),
                            target: 6,
                            span: at(2, 9),
                        },
                    ],
                    successors: vec![2, 3],
                },
                BasicBlock {
                    label: 2,
                    instructions: vec![
                        Instruction::VariantPayload {
                            dst: Operand::Value(ValueId(2)),
                            obj: Operand::Arg(1),
                            group: "Result".to_string(),
                            span: at(3, 1),
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(ValueId(2))),
                            span: at(3, 5),
                        },
                    ],
                    successors: vec![],
                },
                BasicBlock {
                    label: 3,
                    instructions: vec![Instruction::Ret {
                        value: Some(Operand::Const(ConstValue::String("fallback".to_string()))),
                        span: at(4, 1),
                    }],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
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
                    ty: MonoType::TypeRef(Nominal::flat("?").expect("unknown marker")),
                    debug_name: None,
                    defining_block: 2,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(function);
    module.entry_function = Some("f".to_string());

    // Act
    let error = analyze_module(&module, "bypass.yx")
        .err()
        .expect("VariantPayload reachable via unguarded bypass edge must be rejected");

    // Assert
    let detail = error.to_string();
    assert!(
        detail.contains("no dominating VariantTag guard"),
        "rejection must explain the missing dominating VariantTag guard: {detail}"
    );
}

#[test]
fn test_native_enum_backward_jmpifnot_does_not_panic() {
    // Arrange：后向跳转 `JmpIfNot`（target=0 < idx）指向循环头，不能触发切片越界 panic。
    let res_ty = MonoType::Generic {
        name: Nominal::flat("Result").expect("Result name"),
        args: vec![MonoType::Int(64), MonoType::make_string()],
    };
    let function = FunctionIR {
        name: "loop_tag".to_string(),
        def: None,
        params: vec![res_ty],
        return_type: MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::VariantTag {
                            dst: Operand::Value(ValueId(0)),
                            obj: Operand::Arg(0),
                            group: "Result".to_string(),
                            span: at(1, 1),
                        },
                        Instruction::Eq {
                            dst: Operand::Value(ValueId(1)),
                            lhs: Operand::Value(ValueId(0)),
                            rhs: Operand::Const(ConstValue::Int(0)),
                            span: at(1, 5),
                        },
                        Instruction::JmpIfNot {
                            cond: Operand::Value(ValueId(1)),
                            target: 0,
                            span: at(1, 9),
                        },
                    ],
                    successors: vec![0, 1],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        Instruction::VariantPayload {
                            dst: Operand::Value(ValueId(2)),
                            obj: Operand::Arg(0),
                            group: "Result".to_string(),
                            span: at(2, 1),
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(ValueId(2))),
                            span: at(2, 5),
                        },
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
            values: vec![
                ValueInfo {
                    ty: MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                },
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
    module.functions.push(function);
    module.entry_function = Some("loop_tag".to_string());

    // Act
    let analysis = analyze_module(&module, "backedge.yx")
        .expect("backward JmpIfNot on tag guard must not panic");

    // Assert
    assert!(
        analysis.functions["loop_tag"]
            .variant_payloads
            .contains_key(&3),
        "fallthrough VariantPayload after backward JmpIfNot must resolve variant 0 cleanly"
    );
}

#[test]
fn test_native_local_written_from_arg_is_not_stolen() {
    // Arrange：覆盖 Case A（无 Drop(Local) 单读单写）与 Case B（带 Drop(Local) 且读后覆写）
    // 两条 Perceus 窃取候选路径：非帧前段局部槽 Local(1) 由 Arg(0) 直接写入后，
    // 两条路径都必须因 `arg_written_locals` 守卫而禁止窃取（撤销该守卫本测试必红）。
    let str_ty = MonoType::make_string();
    let make_locals = || {
        vec![
            LocalSlot {
                name: Some("arg0".to_string()),
                declared_name: None,
                ty: str_ty.clone(),
                scope_depth: 0,
                quantity: None,
                origin: None,
            },
            LocalSlot {
                name: Some("copy".to_string()),
                declared_name: None,
                ty: str_ty.clone(),
                scope_depth: 1,
                quantity: None,
                origin: None,
            },
        ]
    };
    let make_values = || {
        vec![
            ValueInfo {
                ty: str_ty.clone(),
                debug_name: None,
                defining_block: 0,
            },
            ValueInfo {
                ty: str_ty.clone(),
                debug_name: None,
                defining_block: 0,
            },
        ]
    };

    // Case A：无 Drop(Local(1))，唯一读后不再使用 Local(1)
    let fn_case_a = FunctionIR {
        name: "f_case_a".to_string(),
        def: None,
        params: vec![str_ty.clone()],
        return_type: str_ty.clone(),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Load {
                        dst: Operand::Local(1),
                        src: Operand::Arg(0),
                        span: at(1, 1),
                    },
                    Instruction::Load {
                        dst: Operand::Value(ValueId(0)),
                        src: Operand::Local(1),
                        span: at(2, 1),
                    },
                    Instruction::Add {
                        dst: Operand::Value(ValueId(1)),
                        lhs: Operand::Value(ValueId(0)),
                        rhs: Operand::Const(ConstValue::String("".to_string())),
                        span: at(3, 1),
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(0)),
                        span: at(4, 1),
                    },
                    Instruction::Ret {
                        value: Some(Operand::Value(ValueId(1))),
                        span: at(5, 1),
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: make_locals(),
            values: make_values(),
            value_slots: vec![],
        },
    };

    // Case B：带 Drop(Local(1))，且读后在同一块内覆写 Local(1)
    let fn_case_b = FunctionIR {
        name: "f_case_b".to_string(),
        def: None,
        params: vec![str_ty.clone()],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Load {
                        dst: Operand::Local(1),
                        src: Operand::Arg(0),
                        span: at(1, 1),
                    },
                    Instruction::Load {
                        dst: Operand::Value(ValueId(0)),
                        src: Operand::Local(1),
                        span: at(2, 1),
                    },
                    Instruction::Add {
                        dst: Operand::Value(ValueId(1)),
                        lhs: Operand::Value(ValueId(0)),
                        rhs: Operand::Const(ConstValue::String("!".to_string())),
                        span: at(3, 1),
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(0)),
                        span: at(4, 1),
                    },
                    Instruction::Store {
                        dst: Operand::Local(1),
                        src: Operand::Value(ValueId(1)),
                        span: at(5, 1),
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(1)),
                        span: at(6, 1),
                    },
                    Instruction::Drop {
                        src: Operand::Local(1),
                        span: at(7, 1),
                    },
                    Instruction::Ret {
                        value: None,
                        span: at(8, 1),
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: make_locals(),
            values: make_values(),
            value_slots: vec![],
        },
    };

    let mut module_a = ModuleIR::default();
    module_a.functions.push(fn_case_a);
    module_a.entry_function = Some("f_case_a".to_string());

    let mut module_b = ModuleIR::default();
    module_b.functions.push(fn_case_b);
    module_b.entry_function = Some("f_case_b".to_string());

    // Act
    let analysis_a = analyze_module(&module_a, "arg_copy_a.yx").expect("valid arg copy module A");
    let analysis_b = analyze_module(&module_b, "arg_copy_b.yx").expect("valid arg copy module B");

    // Assert
    assert!(
        analysis_a.functions["f_case_a"]
            .perceus_local_steals
            .is_empty(),
        "Case A local slot written from Arg must never be stolen by Perceus: {:?}",
        analysis_a.functions["f_case_a"].perceus_local_steals
    );
    assert!(
        analysis_b.functions["f_case_b"]
            .perceus_local_steals
            .is_empty(),
        "Case B local slot written from Arg must never be stolen by Perceus: {:?}",
        analysis_b.functions["f_case_b"].perceus_local_steals
    );
}
