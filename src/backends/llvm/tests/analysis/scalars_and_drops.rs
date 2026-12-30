//! String 比较/拼接、位运算、闭包所有权与局部槽释放测试（自 analysis.rs 拆分）

use super::*;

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

#[test]
fn test_native_flat_local_shared_is_not_classified_as_std_ownership() {
    // Arrange：RFC-009 §3.2/§3.3 与 02-frontend §类型身份要求按定义模块区分共享句柄；
    // 无模块键的同名 LocalShared(Int) 不得被误判为 std.ownership.LocalShared。
    let flat_local_shared = MonoType::Generic {
        name: Nominal::flat("LocalShared").expect("flat LocalShared nominal"),
        args: vec![MonoType::Int(64)],
    };

    // Act
    let result = ScalarType::from_mono(&flat_local_shared);

    // Assert
    let err = result.expect_err(
        "flat LocalShared(Int) without std.ownership module identity must be rejected, \
         not misclassified as std.ownership.LocalShared",
    );
    assert!(
        err.to_string().contains("LocalShared"),
        "rejection must identify the unsupported LocalShared type: {err}"
    );
}

#[test]
fn test_native_flat_weak_and_option_payload_are_not_classified_as_std_ownership() {
    // Arrange：无模块键的 Weak(std.ownership.LocalShared(Int)) 与 Option(flat LocalShared(Int))
    // 均不得被误判为 std.ownership 的控制块句柄。
    let std_local_shared = MonoType::Generic {
        name: Nominal::item("std.ownership", "LocalShared").expect("std.ownership LocalShared"),
        args: vec![MonoType::Int(64)],
    };
    let flat_weak = MonoType::Generic {
        name: Nominal::flat("Weak").expect("flat Weak nominal"),
        args: vec![std_local_shared],
    };
    let flat_local_shared = MonoType::Generic {
        name: Nominal::flat("LocalShared").expect("flat LocalShared nominal"),
        args: vec![MonoType::Int(64)],
    };
    let option_of_flat = MonoType::Generic {
        name: Nominal::item("std.option", "Option").expect("std.option Option"),
        args: vec![flat_local_shared],
    };
    for (case_name, ty, expected_token) in [
        ("flat_weak", flat_weak, "Weak"),
        ("option_flat_local_shared", option_of_flat, "LocalShared"),
    ] {
        // Act
        let result = ScalarType::from_mono(&ty);

        // Assert
        let err = result.expect_err(&format!(
            "{case_name}: flat ownership type without std.ownership module identity must be rejected"
        ));
        assert!(
            err.to_string().contains(expected_token),
            "{case_name}: rejection must identify the unsupported {expected_token} type: {err}"
        );
    }
}

#[test]
fn test_native_qualified_std_ownership_local_shared_and_weak_are_accepted() {
    // Arrange：正对照——携带 std.ownership 模块身份的 LocalShared、Weak 与 Option(LocalShared)
    // 必须继续被 AOT 接受。
    let std_local_shared = MonoType::Generic {
        name: Nominal::item("std.ownership", "LocalShared").expect("std.ownership LocalShared"),
        args: vec![MonoType::Int(64)],
    };
    let std_weak = MonoType::Generic {
        name: Nominal::item("std.ownership", "Weak").expect("std.ownership Weak"),
        args: vec![std_local_shared.clone()],
    };
    let option_std_local = MonoType::Generic {
        name: Nominal::item("std.option", "Option").expect("std.option Option"),
        args: vec![std_local_shared.clone()],
    };
    let signature_type = MonoType::Fn {
        params: vec![std_local_shared, std_weak, option_std_local],
        return_type: Box::new(MonoType::Void),
    };

    // Act
    let (params, ret) = fn_signature(&signature_type)
        .expect("qualified std.ownership LocalShared/Weak/Option(LocalShared) must be accepted")
        .expect("Fn type must yield signature");

    // Assert
    assert_eq!(
        params[0],
        ScalarType::LocalShared(ContainerScalar::Int),
        "std.ownership.LocalShared(Int) must classify as ScalarType::LocalShared(Int)"
    );
    assert_eq!(
        params[1],
        ScalarType::LocalWeak(ContainerScalar::Int),
        "std.ownership.Weak(std.ownership.LocalShared(Int)) must classify as ScalarType::LocalWeak(Int)"
    );
    assert!(
        matches!(params[2], ScalarType::Enum(_)),
        "Option(std.ownership.LocalShared(Int)) must classify as ScalarType::Enum, got {:?}",
        params[2]
    );
    assert_eq!(
        ret,
        ScalarType::Void,
        "return type Void must remain ScalarType::Void"
    );
}
