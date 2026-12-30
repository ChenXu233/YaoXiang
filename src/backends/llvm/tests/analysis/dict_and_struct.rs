//! S4.2 Dict、S4.4 容器相等与 S4.5 Struct/Enum 分析层测试（自 analysis.rs 拆分）

use super::*;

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
