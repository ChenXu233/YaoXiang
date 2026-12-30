//! S4.3 Tuple 与 S4.1 Vec 容器分析层测试（自 analysis.rs 拆分）

use super::*;

// ===================== S4.3 容器（Tuple）=========================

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
