//! Phi 类型证据、所有权转移与 Local 汇合读边界测试（自 analysis.rs 拆分）

use super::*;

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

fn drop_value(id: u32) -> Instruction {
    Instruction::Drop {
        src: Operand::Value(ValueId(id)),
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
