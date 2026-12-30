//! FBIP、丢弃调用释放、std/fs 与 Rust staticlib 端到端测试（自 native_aot.rs 拆分）

use super::*;

#[test]
fn test_native_fbip_std_list_string_and_shared_cow_match_vm() {
    // Arrange: `Vec(String)` 走 `list.append` / `list.set` / `list.pop` 并在函数借用参数
    // 共享（`refcount > 1`）时自动触发写时拷贝，不篡改调用方原容器且零泄漏。
    let source = concat!(
        "use std.assert\n",
        "use std.list\n",
        "extend_copy: (xs: Vec(String)) -> Vec(String) = (xs) => {\n",
        "    ys = list.append(xs, \"c\" + \"d\")\n",
        "    return ys\n",
        "}\n",
        "main: () -> Void = {\n",
        "    base = [\"a\" + \"b\"]\n",
        "    out = extend_copy(base)\n",
        "    assert.assert(list.len(out) == 2, \"extended len\")\n",
        "    assert.assert(list.get(out, 0) == \"ab\", \"extended elem 0\")\n",
        "    assert.assert(list.get(out, 1) == \"cd\", \"extended elem 1\")\n",
        "    shrunk = list.pop(out)\n",
        "    assert.assert(list.len(shrunk) == 1, \"popped len\")\n",
        "    assert.assert(list.get(shrunk, 0) == \"ab\", \"popped elem 0\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "fbip_list_string_cow");
    assert_native_rc_release(source, "fbip_list_string_cow_rc");
}

/// 合成 IR：直接/间接调用返回 owned String 或 Vec(String)，但调用没有目的地。
/// 两种 ABI 都必须立即释放返回值；Vec 情形还须递归释放元素引用。
fn discarded_call_without_destination_module(
    dynamic: bool,
    vec_string: bool,
) -> ModuleIR {
    let (return_type, callee_values, mut callee_instructions, result) = if vec_string {
        let vec_type = MonoType::make_vec(MonoType::make_string());
        (
            vec_type.clone(),
            vec![
                string_value_info(0),
                ValueInfo {
                    ty: vec_type,
                    debug_name: None,
                    defining_block: 0,
                },
            ],
            vec![
                Instruction::Add {
                    dst: Operand::Value(ValueId(0)),
                    lhs: Operand::Const(ConstValue::String("a".to_string())),
                    rhs: Operand::Const(ConstValue::String("b".to_string())),
                    span: Span::dummy(),
                },
                Instruction::AllocArray {
                    dst: Operand::Value(ValueId(1)),
                    size: Operand::Const(ConstValue::Int(1)),
                    elem_size: Operand::Const(ConstValue::Int(8)),
                    span: Span::dummy(),
                },
                Instruction::StoreIndex {
                    dst: Operand::Value(ValueId(1)),
                    index: Operand::Const(ConstValue::Int(0)),
                    src: Operand::Value(ValueId(0)),
                    span: Span::dummy(),
                },
                Instruction::Drop {
                    src: Operand::Value(ValueId(0)),
                    span: Span::dummy(),
                },
            ],
            ValueId(1),
        )
    } else {
        (
            MonoType::make_string(),
            vec![string_value_info(0)],
            vec![Instruction::Add {
                dst: Operand::Value(ValueId(0)),
                lhs: Operand::Const(ConstValue::String("a".to_string())),
                rhs: Operand::Const(ConstValue::String("b".to_string())),
                span: Span::dummy(),
            }],
            ValueId(0),
        )
    };
    callee_instructions.push(Instruction::Ret {
        value: Some(Operand::Value(result)),
        span: Span::dummy(),
    });
    let callee = FunctionIR {
        name: "make_owned".to_string(),
        def: None,
        params: vec![],
        return_type: return_type.clone(),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: callee_instructions,
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: callee_values,
            value_slots: vec![],
        },
    };
    let (values, mut instructions) = if dynamic {
        (
            vec![ValueInfo {
                ty: MonoType::Fn {
                    params: vec![],
                    return_type: Box::new(return_type),
                },
                debug_name: None,
                defining_block: 0,
            }],
            vec![
                Instruction::MakeClosure {
                    dst: Operand::Value(ValueId(0)),
                    func: "make_owned".to_string(),
                    def: None,
                    env: vec![],
                    span: Span::dummy(),
                },
                Instruction::CallDyn {
                    dst: None,
                    func: Operand::Value(ValueId(0)),
                    args: vec![],
                    span: Span::dummy(),
                },
                Instruction::Drop {
                    src: Operand::Value(ValueId(0)),
                    span: Span::dummy(),
                },
            ],
        )
    } else {
        (
            vec![],
            vec![Instruction::Call {
                dst: None,
                func: Operand::Const(ConstValue::String("make_owned".to_string())),
                args: vec![],
                def: None,
                span: Span::dummy(),
            }],
        )
    };
    instructions.push(Instruction::Ret {
        value: None,
        span: Span::dummy(),
    });
    let main = FunctionIR {
        name: "main".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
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
    };
    ModuleIR {
        entry_function: Some("main".to_string()),
        functions: vec![main, callee],
        ..ModuleIR::default()
    }
}

fn assert_synthetic_owned_allocation_count(
    module: &ModuleIR,
    stem: &str,
    expected_alloc: u64,
) {
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(module, stem, optimize);
        let output = run_native_with_rc_trace(&executable);
        assert!(
            output.status.success(),
            "single-allocation fixture {stem} must run (optimize={optimize}): {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let trace = parse_rc_trace(&output.stderr);
        assert_eq!(
            (trace.alloc, trace.free, trace.live),
            (expected_alloc, expected_alloc, 0),
            "discarded owned result must recursively release every allocation (fixture={stem}, optimize={optimize})"
        );
    }
}

fn assert_synthetic_single_owned_allocation(
    module: &ModuleIR,
    stem: &str,
) {
    assert_synthetic_owned_allocation_count(module, stem, 1);
}

/// 一条真实 owning incoming 与一条显式未知 incoming 合成死 Phi。
/// 未知边在发射层会成为 undef，因此不能把整个 Phi 当作 owning 值释放。
fn owned_dead_unknown_phi_module(
    owned_type: MonoType,
    owned_definition: impl FnOnce(ValueId) -> Instruction,
) -> ModuleIR {
    let function = FunctionIR {
        name: "owned_dead_unknown_phi".to_string(),
        def: None,
        params: vec![MonoType::Bool],
        return_type: MonoType::Void,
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
                            cond: Operand::Arg(0),
                            target: 4,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        owned_definition(ValueId(1)),
                        Instruction::Jmp {
                            target: 5,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![3],
                },
                BasicBlock {
                    label: 2,
                    instructions: vec![Instruction::Jmp {
                        target: 5,
                        span: Span::dummy(),
                    }],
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
                            span: Span::new(Position::new(6, 9), Position::new(6, 9)),
                        },
                        Instruction::Ret {
                            value: None,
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
                        yaoxiang::frontend::core::types::identity::Nominal::flat("?")
                            .expect("'?' is a valid bare type name"),
                    ),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: owned_type.clone(),
                    debug_name: None,
                    defining_block: 1,
                },
                ValueInfo {
                    ty: owned_type,
                    debug_name: None,
                    defining_block: 3,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(function);
    for arm in [true, false] {
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("owned_dead_unknown_phi".to_string())),
            args: vec![Operand::Const(ConstValue::Bool(arm))],
            def: None,
            span: Span::dummy(),
        });
    }
    module
}

fn assert_owned_dead_unknown_phi_rejected(
    module: &ModuleIR,
    stem: &str,
) {
    let mut failures = Vec::new();
    for optimize in [false, true] {
        let dir = TempDir::new().expect("owned unknown Phi rejection tempdir");
        let source = dir.path().join(format!("{stem}.yx"));
        let output = dir.path().join(stem);
        let stage = if optimize { "O2" } else { "O0" };
        match compile_ir_to_executable(module, &source.display().to_string(), &output, optimize) {
            Ok(()) => failures.push(format!("{stage}: accepted")),
            Err(error) => {
                let detail = error.to_string();
                if !(detail.contains("ValueId(2)")
                    && detail.contains("explicitly unknown")
                    && detail.contains("dead owning result")
                    && detail.contains(":6:9"))
                {
                    failures.push(format!("{stage}: wrong diagnostic: {detail}"));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "owned dead Phi with unknown incoming must be rejected with its hazard and position at both optimization levels: {failures:?}"
    );
}

#[test]
fn test_native_dead_string_phi_with_unknown_incoming_is_rejected() {
    // Arrange: String Add 提供真实 owning 边，另一边是物化 undef 的显式未知。
    let module = owned_dead_unknown_phi_module(MonoType::make_string(), |dst| Instruction::Add {
        dst: Operand::Value(dst),
        lhs: Operand::Const(ConstValue::String("a".to_string())),
        rhs: Operand::Const(ConstValue::String("b".to_string())),
        span: Span::dummy(),
    });

    // Act
    assert_owned_dead_unknown_phi_rejected(&module, "dead_string_unknown_phi");

    // Assert: helper 已在 O0/O2 断言带位置拒绝，不接受释放 undef 的模块。
}

#[test]
fn test_native_dead_vec_phi_with_unknown_incoming_is_rejected() {
    // Arrange: Vec 分配提供真实 owning 边，未知边同样不能按 Vec 句柄释放。
    let module = owned_dead_unknown_phi_module(MonoType::make_vec(MonoType::Int(64)), |dst| {
        Instruction::AllocArray {
            dst: Operand::Value(dst),
            size: Operand::Const(ConstValue::Int(0)),
            elem_size: Operand::Const(ConstValue::Int(8)),
            span: Span::dummy(),
        }
    });

    // Act
    assert_owned_dead_unknown_phi_rejected(&module, "dead_vec_unknown_phi");

    // Assert: helper 已在 O0/O2 断言带位置拒绝，不接受释放 undef 的模块。
}

fn string_with_two_discarding_returns_module(arm: bool) -> ModuleIR {
    let function = FunctionIR {
        name: "string_discarding_returns".to_string(),
        def: None,
        params: vec![MonoType::Bool],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Add {
                            dst: Operand::Value(ValueId(0)),
                            lhs: Operand::Const(ConstValue::String("a".to_string())),
                            rhs: Operand::Const(ConstValue::String("b".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::JmpIfNot {
                            cond: Operand::Arg(0),
                            target: 3,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![Instruction::Ret {
                        value: Some(Operand::Value(ValueId(0))),
                        span: Span::dummy(),
                    }],
                    successors: vec![],
                },
                BasicBlock {
                    label: 2,
                    instructions: vec![Instruction::Ret {
                        value: Some(Operand::Value(ValueId(0))),
                        span: Span::dummy(),
                    }],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
            values: vec![string_value_info(0)],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(function);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("string_discarding_returns".to_string())),
        args: vec![Operand::Const(ConstValue::Bool(arm))],
        def: None,
        span: Span::dummy(),
    });
    module
}

#[test]
fn test_native_string_with_two_discarding_returns_is_released_once_per_path() {
    // Arrange: 同一个 owned String 被两个互斥 Void Ret 使用，定义点不能决定释放路径。
    for arm in [false, true] {
        let module = string_with_two_discarding_returns_module(arm);

        // Act
        assert_synthetic_single_owned_allocation(
            &module,
            &format!("string_discarding_returns_{arm}"),
        );

        // Assert: helper 已在 O0/O2 断言当前路径 (alloc, free, live) == (1, 1, 0)。
    }
}

fn cross_block_mutated_vec_with_discarding_return_module() -> ModuleIR {
    let function = FunctionIR {
        name: "cross_block_mutated_vec".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::AllocArray {
                            dst: Operand::Value(ValueId(0)),
                            size: Operand::Const(ConstValue::Int(1)),
                            elem_size: Operand::Const(ConstValue::Int(8)),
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
                        Instruction::StoreIndex {
                            dst: Operand::Value(ValueId(0)),
                            index: Operand::Const(ConstValue::Int(0)),
                            src: Operand::Const(ConstValue::Int(7)),
                            span: Span::dummy(),
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(ValueId(0))),
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
            values: vec![ValueInfo {
                ty: MonoType::make_vec(MonoType::Int(64)),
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
        func: Operand::Const(ConstValue::String("cross_block_mutated_vec".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

#[test]
fn test_native_cross_block_mutated_vec_with_discarding_return_is_released() {
    // Arrange: 分配与 StoreIndex 跨块，Void Ret 必须在使用全部完成后结算 Vec。
    let module = cross_block_mutated_vec_with_discarding_return_module();

    // Act
    assert_synthetic_single_owned_allocation(&module, "cross_block_mutated_vec_ret");

    // Assert: helper 已在 O0/O2 断言 (alloc, free, live) == (1, 1, 0)。
}

#[test]
fn test_native_discarded_direct_call_string_is_released() {
    // Arrange: lower 为表达式语句生成无使用、无 Drop 的 direct Call 结果。
    let source = concat!(
        "make_owned: () -> String = () => \"a\" + \"b\"\n",
        "main: () -> Void = {\n",
        "    make_owned()\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_owned_rc_counts(source, "discarded_direct_call_string", 1);

    // Assert: helper 已比对 VM/O0/O2，并断言 alloc == free == 1、live == 0。
}

#[test]
fn test_native_direct_call_without_destination_releases_string() {
    // Arrange: 合成 IR 强制 direct Call.dst=None，不能依赖死 SSA 登记。
    let module = discarded_call_without_destination_module(false, false);

    // Act
    assert_synthetic_single_owned_allocation(&module, "direct_call_without_destination");

    // Assert: helper 已在 O0/O2 断言 (alloc, free, live) == (1, 1, 0)。
}

#[test]
fn test_native_direct_call_without_destination_releases_vec_string_elements() {
    // Arrange: 无目的地 direct Call 返回 Vec(String)，容器与唯一元素各分配一次。
    let module = discarded_call_without_destination_module(false, true);

    // Act
    assert_synthetic_owned_allocation_count(&module, "direct_call_vec_string", 2);

    // Assert: helper 已在 O0/O2 断言 (alloc, free, live) == (2, 2, 0)。
}

#[test]
fn test_native_discarded_calldyn_string_is_released() {
    // Arrange: 局部 lambda 调用走 CallDyn，表达式语句留下 owned 死 SSA。
    let source = concat!(
        "main: () -> Void = {\n",
        "    f: () -> String = () => \"a\" + \"b\"\n",
        "    f()\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_owned_rc_counts(source, "discarded_calldyn_string", 1);

    // Assert: helper 已比对 VM/O0/O2，并断言唯一字符串恰好回收。
}

#[test]
fn test_native_calldyn_without_destination_releases_string() {
    // Arrange: 返回类型必须来自 callee 的 Fn 类型，而非把 dst=None 当作 Void。
    let module = discarded_call_without_destination_module(true, false);

    // Act
    assert_synthetic_single_owned_allocation(&module, "calldyn_without_destination");

    // Assert: helper 已在 O0/O2 断言 (alloc, free, live) == (1, 1, 0)。
}

#[test]
fn test_native_calldyn_without_destination_releases_vec_string_elements() {
    // Arrange: 无目的地 CallDyn 返回 Vec(String)，必须递归释放容器与元素。
    let module = discarded_call_without_destination_module(true, true);

    // Act
    assert_synthetic_owned_allocation_count(&module, "calldyn_vec_string", 2);

    // Assert: helper 已在 O0/O2 断言 (alloc, free, live) == (2, 2, 0)。
}

#[test]
fn test_native_discarded_string_add_is_released() {
    // Arrange: 后续独立语句使 String Add 成为真正的 0-use 定义，而非 Void Ret 丢弃。
    let source = concat!(
        "main: () -> Void = {\n",
        "    \"a\" + \"b\"\n",
        "    0\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_owned_rc_counts(source, "discarded_string_add", 1);

    // Assert: helper 已比对 VM/O0/O2，并断言唯一拼接结果恰好回收。
}

#[test]
fn test_native_discarded_alloc_array_is_released() {
    // Arrange: AllocArray 的 Vec 是唯一分配，死结果必须释放容器句柄。
    let source = concat!("main: () -> Void = {\n", "    [1, 2]\n", "}\n", "main()\n",);

    // Act
    assert_native_owned_rc_counts(source, "discarded_alloc_array", 1);

    // Assert: helper 已比对 VM/O0/O2，并断言唯一 Vec 恰好回收。
}

#[test]
fn test_native_discarded_make_closure_is_released() {
    // Arrange: 捕获参数的 lambda 只分配一个环境；死闭包释放它拥有的环境。
    let source = concat!(
        "discard_closure: (n: Int) -> Void = {\n",
        "    (x: Int) => n + x\n",
        "}\n",
        "main: () -> Void = {\n",
        "    discard_closure(7)\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_owned_rc_counts(source, "discarded_make_closure", 1);

    // Assert: helper 已比对 VM/O0/O2，并断言唯一环境恰好回收。
}

#[test]
fn test_native_discarded_new_tuple_releases_owned_fields() {
    // Arrange: Tuple 本体是扁平值；唯一分配是其 owned String 字段。
    let source = concat!(
        "main: () -> Void = {\n",
        "    (\"a\" + \"b\",)\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_owned_rc_counts(source, "discarded_new_tuple", 1);

    // Assert: helper 已比对 VM/O0/O2，并断言字段引用恰好回收。
}

#[test]
fn test_native_discarded_create_variant_releases_owned_payload() {
    // Arrange: Enum 本体是扁平值；唯一分配是其 owned String 载荷。
    let source = concat!(
        "use std.option\n",
        "main: () -> Void = {\n",
        "    Option(String).some(\"a\" + \"b\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_owned_rc_counts(source, "discarded_create_variant", 1);

    // Assert: helper 已比对 VM/O0/O2，并断言载荷引用恰好回收。
}

#[test]
fn test_native_discarded_list_get_string_is_released() {
    // Arrange: list.get(String) 为调用方 retain 一份新引用，表达式语句丢弃它也须释放。
    let source = concat!(
        "use std.assert\n",
        "use std.list\n",
        "main: () -> Void = {\n",
        "    xs = [\"a\" + \"b\"]\n",
        "    list.get(xs, 0)\n",
        "    assert.assert(list.get(xs, 0) == \"ab\", \"source vec stays borrowed\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "discarded_list_get_string");
}

#[test]
fn test_native_discarded_list_vec_results_are_released() {
    // Arrange: set/pop 的消费型 Vec 死结果没有 Drop 时，返回引用仍须恰好释放一次。
    let source = concat!(
        "use std.list\n",
        "main: () -> Void = {\n",
        "    list.set([\"a\" + \"b\"], 0, \"c\" + \"d\")\n",
        "    list.pop([\"e\" + \"f\"])\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert: 两种表达式语句都生成无使用、无 Drop 的 owned Value。
    assert_native_rc_balanced(source, "discarded_list_vec_results");
}

#[test]
fn test_native_discarded_list_append_vec_result_is_released() {
    // Arrange: 合成 IR 绕过 lower 的 append→StoreIndex 特化，直驱 StdListOp::Append 的 dst=None。
    let vec_int = MonoType::make_vec(MonoType::Int(64));
    let mut module = ModuleIR::default();
    module.functions.push(FunctionIR {
        name: "main".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::AllocArray {
                        dst: Operand::Value(ValueId(0)),
                        size: Operand::Const(ConstValue::Int(0)),
                        elem_size: Operand::Const(ConstValue::Int(8)),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.list.append".to_string())),
                        args: vec![
                            Operand::Value(ValueId(0)),
                            Operand::Const(ConstValue::Int(1)),
                        ],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(0)),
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
            locals: vec![],
            values: vec![ValueInfo {
                ty: vec_int,
                debug_name: None,
                defining_block: 0,
            }],
            value_slots: vec![],
        },
    });
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("main".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });

    // Act / Assert: FBIP 转移输入后，被丢弃的返回句柄负责释放唯一 Vec。
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "discarded_list_append", optimize);
        let output = run_native_with_rc_trace(&executable);
        assert!(
            output.status.success(),
            "discarded append failed (optimize={optimize}): {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let trace = parse_rc_trace(&output.stderr);
        assert_eq!(
            (trace.alloc, trace.free, trace.live),
            (1, 1, 0),
            "discarded append must release its returned Vec (optimize={optimize})"
        );
    }
}

#[test]
fn test_native_fbip_std_list_shared_caller_vec_stays_unchanged_after_cow() {
    // Arrange: 合成 IR——在保留原容器局部槽 `base`（refcount >= 2）的前提下，
    // 依次对 `base` 执行 `std.list.append` / `std.list.set` / `std.list.pop`，
    // 随后再次通过 `std.list.len(base)` 与 `std.list.get(base, 0)` 直接观察原容器：
    // 确认原容器长度与元素内容完全未被篡改，三个 CoW 结果各自正确，且所有动态 String
    // 与 Vec 句柄零泄漏（alloc == free && live == 0）。
    use yaoxiang::frontend::core::sema::MonoType;
    use yaoxiang::middle::ir::ir::{ValueId, ValueInfo};

    let string_ty = || MonoType::Generic {
        name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
            .expect("String is a valid bare type name"),
        args: Vec::new(),
    };
    let vec_str = || MonoType::make_vec(string_ty());
    let mut values = Vec::new();
    let mut push_val = |ty: MonoType| -> ValueId {
        let id = ValueId(values.len() as u32);
        values.push(ValueInfo {
            ty,
            debug_name: None,
            defining_block: 0,
        });
        id
    };

    let v_ab = push_val(string_ty());
    let v_base_init = push_val(vec_str());
    let v_base_1 = push_val(vec_str());
    let v_cd = push_val(string_ty());
    let v_appended = push_val(vec_str());
    let v_base_2 = push_val(vec_str());
    let v_xy = push_val(string_ty());
    let v_updated = push_val(vec_str());
    let v_base_3 = push_val(vec_str());
    let v_popped = push_val(vec_str());
    let v_base_len_arg = push_val(vec_str());
    let v_base_len = push_val(MonoType::Int(64));
    let v_base_len_ok = push_val(MonoType::Bool);
    let v_base_get_arg = push_val(vec_str());
    let v_base_elem = push_val(string_ty());
    let v_base_elem_ok = push_val(MonoType::Bool);
    let v_app_len_arg = push_val(vec_str());
    let v_app_len = push_val(MonoType::Int(64));
    let v_app_len_ok = push_val(MonoType::Bool);
    let v_app_get_arg = push_val(vec_str());
    let v_app_elem = push_val(string_ty());
    let v_app_elem_ok = push_val(MonoType::Bool);
    let v_upd_get_arg = push_val(vec_str());
    let v_upd_elem = push_val(string_ty());
    let v_upd_elem_ok = push_val(MonoType::Bool);
    let v_pop_len_arg = push_val(vec_str());
    let v_pop_len = push_val(MonoType::Int(64));
    let v_pop_len_ok = push_val(MonoType::Bool);

    let instrs = vec![
        // base = ["a" + "b"]
        Instruction::Add {
            dst: Operand::Value(v_ab),
            lhs: Operand::Const(ConstValue::String("a".to_string())),
            rhs: Operand::Const(ConstValue::String("b".to_string())),
            span: Span::dummy(),
        },
        Instruction::AllocArray {
            dst: Operand::Value(v_base_init),
            size: Operand::Const(ConstValue::Int(1)),
            elem_size: Operand::Const(ConstValue::Int(1)),
            span: Span::dummy(),
        },
        Instruction::StoreIndex {
            dst: Operand::Value(v_base_init),
            index: Operand::Const(ConstValue::Int(0)),
            src: Operand::Value(v_ab),
            span: Span::dummy(),
        },
        Instruction::Store {
            dst: Operand::Local(0),
            src: Operand::Value(v_base_init),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_base_init),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_ab),
            span: Span::dummy(),
        },
        // appended = std.list.append(base, "c" + "d")
        Instruction::Load {
            dst: Operand::Value(v_base_1),
            src: Operand::Local(0),
            span: Span::dummy(),
        },
        Instruction::Add {
            dst: Operand::Value(v_cd),
            lhs: Operand::Const(ConstValue::String("c".to_string())),
            rhs: Operand::Const(ConstValue::String("d".to_string())),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: Some(Operand::Value(v_appended)),
            func: Operand::Const(ConstValue::String("std.list.append".to_string())),
            args: vec![Operand::Value(v_base_1), Operand::Value(v_cd)],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Store {
            dst: Operand::Local(1),
            src: Operand::Value(v_appended),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_appended),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_base_1),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_cd),
            span: Span::dummy(),
        },
        // updated = std.list.set(base, 0, "x" + "y")
        Instruction::Load {
            dst: Operand::Value(v_base_2),
            src: Operand::Local(0),
            span: Span::dummy(),
        },
        Instruction::Add {
            dst: Operand::Value(v_xy),
            lhs: Operand::Const(ConstValue::String("x".to_string())),
            rhs: Operand::Const(ConstValue::String("y".to_string())),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: Some(Operand::Value(v_updated)),
            func: Operand::Const(ConstValue::String("std.list.set".to_string())),
            args: vec![
                Operand::Value(v_base_2),
                Operand::Const(ConstValue::Int(0)),
                Operand::Value(v_xy),
            ],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Store {
            dst: Operand::Local(2),
            src: Operand::Value(v_updated),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_updated),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_base_2),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_xy),
            span: Span::dummy(),
        },
        // popped = std.list.pop(base)
        Instruction::Load {
            dst: Operand::Value(v_base_3),
            src: Operand::Local(0),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: Some(Operand::Value(v_popped)),
            func: Operand::Const(ConstValue::String("std.list.pop".to_string())),
            args: vec![Operand::Value(v_base_3)],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Store {
            dst: Operand::Local(3),
            src: Operand::Value(v_popped),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_popped),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_base_3),
            span: Span::dummy(),
        },
        // 观察原容器 base：长度必须仍为 1，元素 0 必须仍为 "ab"
        Instruction::Load {
            dst: Operand::Value(v_base_len_arg),
            src: Operand::Local(0),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: Some(Operand::Value(v_base_len)),
            func: Operand::Const(ConstValue::String("std.list.len".to_string())),
            args: vec![Operand::Value(v_base_len_arg)],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_base_len_arg),
            span: Span::dummy(),
        },
        Instruction::Eq {
            dst: Operand::Value(v_base_len_ok),
            lhs: Operand::Value(v_base_len),
            rhs: Operand::Const(ConstValue::Int(1)),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
            args: vec![
                Operand::Value(v_base_len_ok),
                Operand::Const(ConstValue::String("base len unchanged".to_string())),
            ],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Load {
            dst: Operand::Value(v_base_get_arg),
            src: Operand::Local(0),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: Some(Operand::Value(v_base_elem)),
            func: Operand::Const(ConstValue::String("std.list.get".to_string())),
            args: vec![
                Operand::Value(v_base_get_arg),
                Operand::Const(ConstValue::Int(0)),
            ],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_base_get_arg),
            span: Span::dummy(),
        },
        Instruction::Eq {
            dst: Operand::Value(v_base_elem_ok),
            lhs: Operand::Value(v_base_elem),
            rhs: Operand::Const(ConstValue::String("ab".to_string())),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
            args: vec![
                Operand::Value(v_base_elem_ok),
                Operand::Const(ConstValue::String("base elem 0 unchanged".to_string())),
            ],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_base_elem),
            span: Span::dummy(),
        },
        // 验证 appended == ["ab", "cd"]
        Instruction::Load {
            dst: Operand::Value(v_app_len_arg),
            src: Operand::Local(1),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: Some(Operand::Value(v_app_len)),
            func: Operand::Const(ConstValue::String("std.list.len".to_string())),
            args: vec![Operand::Value(v_app_len_arg)],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_app_len_arg),
            span: Span::dummy(),
        },
        Instruction::Eq {
            dst: Operand::Value(v_app_len_ok),
            lhs: Operand::Value(v_app_len),
            rhs: Operand::Const(ConstValue::Int(2)),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
            args: vec![
                Operand::Value(v_app_len_ok),
                Operand::Const(ConstValue::String("appended len".to_string())),
            ],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Load {
            dst: Operand::Value(v_app_get_arg),
            src: Operand::Local(1),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: Some(Operand::Value(v_app_elem)),
            func: Operand::Const(ConstValue::String("std.list.get".to_string())),
            args: vec![
                Operand::Value(v_app_get_arg),
                Operand::Const(ConstValue::Int(1)),
            ],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_app_get_arg),
            span: Span::dummy(),
        },
        Instruction::Eq {
            dst: Operand::Value(v_app_elem_ok),
            lhs: Operand::Value(v_app_elem),
            rhs: Operand::Const(ConstValue::String("cd".to_string())),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
            args: vec![
                Operand::Value(v_app_elem_ok),
                Operand::Const(ConstValue::String("appended elem 1".to_string())),
            ],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_app_elem),
            span: Span::dummy(),
        },
        // 验证 updated == ["xy"]
        Instruction::Load {
            dst: Operand::Value(v_upd_get_arg),
            src: Operand::Local(2),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: Some(Operand::Value(v_upd_elem)),
            func: Operand::Const(ConstValue::String("std.list.get".to_string())),
            args: vec![
                Operand::Value(v_upd_get_arg),
                Operand::Const(ConstValue::Int(0)),
            ],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_upd_get_arg),
            span: Span::dummy(),
        },
        Instruction::Eq {
            dst: Operand::Value(v_upd_elem_ok),
            lhs: Operand::Value(v_upd_elem),
            rhs: Operand::Const(ConstValue::String("xy".to_string())),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
            args: vec![
                Operand::Value(v_upd_elem_ok),
                Operand::Const(ConstValue::String("updated elem 0".to_string())),
            ],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_upd_elem),
            span: Span::dummy(),
        },
        // 验证 popped == []
        Instruction::Load {
            dst: Operand::Value(v_pop_len_arg),
            src: Operand::Local(3),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: Some(Operand::Value(v_pop_len)),
            func: Operand::Const(ConstValue::String("std.list.len".to_string())),
            args: vec![Operand::Value(v_pop_len_arg)],
            def: None,
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Value(v_pop_len_arg),
            span: Span::dummy(),
        },
        Instruction::Eq {
            dst: Operand::Value(v_pop_len_ok),
            lhs: Operand::Value(v_pop_len),
            rhs: Operand::Const(ConstValue::Int(0)),
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
            args: vec![
                Operand::Value(v_pop_len_ok),
                Operand::Const(ConstValue::String("popped len".to_string())),
            ],
            def: None,
            span: Span::dummy(),
        },
        // 释放全部 4 个 Vec 槽
        Instruction::Drop {
            src: Operand::Local(3),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Local(2),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Local(1),
            span: Span::dummy(),
        },
        Instruction::Drop {
            src: Operand::Local(0),
            span: Span::dummy(),
        },
        Instruction::Ret {
            value: None,
            span: Span::dummy(),
        },
    ];

    let mut module = ModuleIR::default();
    module.functions.push(FunctionIR {
        name: "main".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: instrs,
                successors: vec![],
            }],
            entry: 0,
            locals: vec![
                LocalSlot::temp(vec_str()),
                LocalSlot::temp(vec_str()),
                LocalSlot::temp(vec_str()),
                LocalSlot::temp(vec_str()),
            ],
            values,
            value_slots: vec![],
        },
    });
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("main".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });

    // Act / Assert
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "fbip_list_shared_preserve", optimize);
        let output = run_native_with_rc_trace(&executable);
        assert!(
            output.status.success(),
            "shared Vec CoW preserve fixture failed (O{}): {}",
            u8::from(optimize),
            String::from_utf8_lossy(&output.stderr)
        );
        let trace = parse_rc_trace(&output.stderr);
        assert!(
            trace.alloc >= 7,
            "expected base + 3 CoW Vec copies + 3 dynamic strings (alloc >= 7), got alloc={} free={} live={} (O{})",
            trace.alloc,
            trace.free,
            trace.live,
            u8::from(optimize)
        );
        assert_eq!(
            trace.alloc,
            trace.free,
            "all dynamic strings and CoW Vec copies must balance (O{}): alloc={} free={} live={}",
            u8::from(optimize),
            trace.alloc,
            trace.free,
            trace.live
        );
        assert_eq!(
            trace.live,
            0,
            "zero heap objects may remain live after shared CoW preserve test (O{}): alloc={} free={} live={}",
            u8::from(optimize),
            trace.alloc,
            trace.free,
            trace.live
        );
    }
}

#[test]
fn test_native_tuple_load_field_string_survives_tuple_drop_and_return() {
    // Arrange: 合成 IR 复现 Tuple LoadField 读取动态 String 字段后立即 Drop 原 Tuple
    // 再经 Ret 返回该 String 的路径——LoadField 必须为非借用 String 字段获取独立引用，
    // 避免 Drop(Tuple) 提前释放并毒化字符串（UAF），且调用方释放后 alloc == free == 1、live == 0。
    use yaoxiang::frontend::core::sema::MonoType;
    use yaoxiang::middle::ir::ir::{ValueId, ValueInfo};

    let string_ty = || MonoType::Generic {
        name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
            .expect("String is a valid bare type name"),
        args: Vec::new(),
    };
    let tuple_ty = || MonoType::make_tuple(vec![string_ty(), MonoType::Int(64)]);

    let extract_fn = FunctionIR {
        name: "extract_str".to_string(),
        def: None,
        params: vec![],
        return_type: string_ty(),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Add {
                        dst: Operand::Value(ValueId(0)),
                        lhs: Operand::Const(ConstValue::String("hel".to_string())),
                        rhs: Operand::Const(ConstValue::String("lo".to_string())),
                        span: Span::dummy(),
                    },
                    Instruction::NewTuple {
                        dst: Operand::Value(ValueId(1)),
                        items: vec![
                            Operand::Value(ValueId(0)),
                            Operand::Const(ConstValue::Int(42)),
                        ],
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(0)),
                        span: Span::dummy(),
                    },
                    Instruction::LoadField {
                        dst: Operand::Value(ValueId(2)),
                        src: Operand::Value(ValueId(1)),
                        field: 0,
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(1)),
                        span: Span::dummy(),
                    },
                    Instruction::Ret {
                        value: Some(Operand::Value(ValueId(2))),
                        span: Span::dummy(),
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: vec![
                ValueInfo {
                    ty: string_ty(),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: tuple_ty(),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: string_ty(),
                    debug_name: None,
                    defining_block: 0,
                },
            ],
            value_slots: vec![],
        },
    };

    let main_fn = FunctionIR {
        name: "main".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Call {
                        dst: Some(Operand::Value(ValueId(0))),
                        func: Operand::Const(ConstValue::String("extract_str".to_string())),
                        args: vec![],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Eq {
                        dst: Operand::Value(ValueId(1)),
                        lhs: Operand::Value(ValueId(0)),
                        rhs: Operand::Const(ConstValue::String("hello".to_string())),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![
                            Operand::Value(ValueId(1)),
                            Operand::Const(ConstValue::String(
                                "extracted string survives tuple drop".to_string(),
                            )),
                        ],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(0)),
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
            locals: vec![],
            values: vec![
                ValueInfo {
                    ty: string_ty(),
                    debug_name: None,
                    defining_block: 0,
                },
                ValueInfo {
                    ty: MonoType::Bool,
                    debug_name: None,
                    defining_block: 0,
                },
            ],
            value_slots: vec![],
        },
    };

    let mut module = ModuleIR::default();
    module.functions.push(extract_fn);
    module.functions.push(main_fn);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("main".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });

    // Act / Assert
    for optimize in [false, true] {
        let (_dir, executable) =
            build_synthetic(&module, "tuple_load_field_string_survives_drop", optimize);
        let output = run_native_with_rc_trace(&executable);
        assert!(
            output.status.success(),
            "Tuple LoadField String after Drop(Tuple) failed (O{}): {}",
            u8::from(optimize),
            String::from_utf8_lossy(&output.stderr)
        );
        let trace = parse_rc_trace(&output.stderr);
        assert_eq!(
            (trace.alloc, trace.free, trace.live),
            (1, 1, 0),
            "dynamic string extracted via LoadField must be allocated and freed exactly once (O{})",
            u8::from(optimize)
        );
    }
}

#[test]
fn test_native_pgo_refined_division_and_loop_vec_sum_match_vm() {
    // Arrange: 覆盖 Phase 3 Slice 3.2 端到端 PGO 路径——精化正整数除数（免除零/溢出检查）、
    // 常量上界归纳循环（免递增溢出检查）与 `while i < xs.length` 遍历（免 Vec 越界检查），
    // O0/O2 输出必须与 VM 逐字等价且零堆泄漏。
    let source = concat!(
        "use std.assert\n",
        "use std.list\n",
        "Positive: (x: Int) -> Type = { x > 0 }\n",
        "div_pos: (a: Int, d: Positive(d)) -> Int = (a, d) => a / d\n",
        "sum_loop: (xs: Vec(Int)) -> Int = (xs) => {\n",
        "    mut i = 0\n",
        "    mut acc = 0\n",
        "    while i < xs.length {\n",
        "        acc = acc + xs[i]\n",
        "        i = i + 1\n",
        "    }\n",
        "    return acc\n",
        "}\n",
        "main: () -> Void = {\n",
        "    xs = [10, 20, 30, 40]\n",
        "    total = sum_loop(xs)\n",
        "    assert.assert(total == 100, \"loop sum\")\n",
        "    assert.assert(div_pos(total, 4) == 25, \"refined positive div\")\n",
        "    mut k = 0\n",
        "    mut s = 0\n",
        "    while k < 100 {\n",
        "        s = s + (k * 2 + 1)\n",
        "        k = k + 1\n",
        "    }\n",
        "    assert.assert(s == 10000, \"bounded loop arith\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "pgo_refined_and_loop");
    assert_native_rc_balanced(source, "pgo_refined_and_loop_rc");
}

#[test]
fn test_native_pgo_renamed_cross_param_and_nested_loop_still_trap() {
    // Arrange: 端到端验证 B2 与 B3 负向场景在 O0/O2 下均与 VM 一致触发 trap（绝不误消检查）。
    let cross_param_source = concat!(
        "Positive: (x: Int) -> Type = { x > 0 }\n",
        "f: (a: Int, b: Positive(a)) -> Int = (x, a) => x / a\n",
        "main: () -> Int = {\n",
        "    return f(1, 0)\n",
        "}\n",
        "main()\n",
    );
    let nested_overflow_source = concat!(
        "main: () -> Int = {\n",
        "    mut i = 0\n",
        "    while i < 1 {\n",
        "        mut j = 0\n",
        "        while j < 2 {\n",
        "            i = i + 1\n",
        "            j = j + 1\n",
        "        }\n",
        "    }\n",
        "    return i + 9223372036854775806\n",
        "}\n",
        "main()\n",
    );

    // Act & Assert: 精确断言正常退出码 1 与预期运行时诊断码（排除 SIGFPE 等异常信号终止误判）
    for (stem, source, expected_code, expected_msg) in [
        (
            "pgo_cross_param_trap",
            cross_param_source,
            "E6001",
            "division by zero",
        ),
        (
            "pgo_nested_loop_overflow",
            nested_overflow_source,
            "E6007",
            "overflow",
        ),
    ] {
        let (_vm_dir, vm_src, _) = build(source, &format!("{stem}_vm"), false);
        let vm = Command::new(test_yx_bin())
            .arg("run")
            .arg(&vm_src)
            .output()
            .expect("run VM trap fixture");
        let vm_stderr = String::from_utf8_lossy(&vm.stderr);
        assert!(!vm.status.success(), "VM must trap on {stem}, got success");
        assert!(
            vm_stderr.contains(expected_code) || vm_stderr.to_lowercase().contains(expected_msg),
            "VM stderr for {stem} must report {expected_code}/{expected_msg}, got: {vm_stderr}"
        );
        for optimize in [false, true] {
            let (_dir, _src, exe) = build(source, stem, optimize);
            let native = run_native(&exe);
            let native_stderr = String::from_utf8_lossy(&native.stderr);
            assert_eq!(
                native.status.code(),
                Some(1),
                "native AOT must exit cleanly via runtime trap (code=1, not signal) on {stem} (optimize={optimize}), stderr={native_stderr}"
            );
            assert!(
                native_stderr.contains(expected_code)
                    && native_stderr.to_lowercase().contains(expected_msg),
                "native AOT stderr for {stem} (optimize={optimize}) must report {expected_code} + {expected_msg}, got: {native_stderr}"
            );
        }
    }
}

#[test]
#[cfg(not(windows))]
fn test_native_extern_c_non_optional_null_returns_fail() {
    // Arrange: RFC-026 §4.5——非可选不透明句柄与 String 收到 C NULL 时都必须失败。
    let dir = TempDir::new().expect("create null opaque return tempdir");
    let c_path = dir.path().join("null_handle.c");
    let obj_path = dir.path().join("null_handle.o");
    let archive_path = dir.path().join("libnull_handle.a");
    std::fs::write(
        &c_path,
        concat!(
            "#include <stddef.h>\n",
            "typedef struct null_handle null_handle;\n",
            "null_handle *always_null(void) { return NULL; }\n",
            "const char *always_null_c_string(void) { return NULL; }\n",
            "const char *empty_c_string(void) { return \"\"; }\n",
        ),
    )
    .expect("write null_handle.c");
    let cc = std::env::var_os("YAOXIANG_CC").unwrap_or_else(|| std::ffi::OsString::from("cc"));
    let cc_out = Command::new(&cc)
        .args(["-std=c11", "-O2", "-fPIC", "-c"])
        .arg(&c_path)
        .arg("-o")
        .arg(&obj_path)
        .output()
        .expect("compile null_handle.c");
    assert!(
        cc_out.status.success(),
        "compiling null_handle.c failed: {}",
        String::from_utf8_lossy(&cc_out.stderr)
    );
    let ar_out = Command::new("ar")
        .arg("rcs")
        .arg(&archive_path)
        .arg(&obj_path)
        .output()
        .expect("archive libnull_handle.a");
    assert!(
        ar_out.status.success(),
        "archiving libnull_handle.a failed: {}",
        String::from_utf8_lossy(&ar_out.stderr)
    );
    let source = dir.path().join("null_handle.yx");
    let source_text = format!(
        concat!(
            "null_lib = Native.c(\"{}\")\n",
            "NullHandle: Type = null_lib(\"null_handle\")\n",
            "always_null: () -> NullHandle = null_lib(\"always_null\")\n",
            "main: () -> Void = {{\n",
            "    always_null()\n",
            "}}\n",
            "main()\n",
        ),
        archive_path.display()
    );
    std::fs::write(&source, &source_text).expect("write null_handle.yx");

    // Act / Assert: O0/O2 均正常 exit 1，不把 NULL 当成功句柄继续执行。
    for optimize in [false, true] {
        let executable = dir
            .path()
            .join(if optimize { "null_o2" } else { "null_o0" });
        build_native_with_options(&source, &executable, false, optimize)
            .unwrap_or_else(|e| panic!("build null opaque return (optimize={optimize}): {e:#}"));
        let native = run_native(&executable);
        let stderr = String::from_utf8_lossy(&native.stderr);
        assert_eq!(
            native.status.code(),
            Some(1),
            "NULL opaque return must fail cleanly (optimize={optimize}): {stderr}"
        );
        assert_diagnostic(&native.stderr, "E6005", &source, 5);
        assert!(
            stderr.contains("always_null") && stderr.contains("returned null"),
            "NULL diagnostic must name the symbol and cause (optimize={optimize}): {stderr}"
        );
    }

    let empty_source = dir.path().join("empty_c_string.yx");
    let empty_source_text = format!(
        concat!(
            "use std.assert\n",
            "null_lib = Native.c(\"{}\")\n",
            "empty_c_string: () -> String = null_lib(\"empty_c_string\")\n",
            "main: () -> Void = {{\n",
            "    assert.assert(empty_c_string() == \"\", \"empty C string\")\n",
            "}}\n",
            "main()\n",
        ),
        archive_path.display()
    );
    std::fs::write(&empty_source, &empty_source_text).expect("write empty_c_string.yx");
    let null_source = dir.path().join("null_c_string.yx");
    let null_source_text = format!(
        concat!(
            "null_lib = Native.c(\"{}\")\n",
            "always_null_c_string: () -> String = null_lib(\"always_null_c_string\")\n",
            "main: () -> Void = {{\n",
            "    always_null_c_string()\n",
            "}}\n",
            "main()\n",
        ),
        archive_path.display()
    );
    std::fs::write(&null_source, &null_source_text).expect("write null_c_string.yx");

    // Act / Assert: 空串是正常非 NULL 对照；真正的 NULL 在 O0/O2 下都明确 exit 1。
    for optimize in [false, true] {
        let empty_exe = dir
            .path()
            .join(if optimize { "empty_o2" } else { "empty_o0" });
        build_native_with_options(&empty_source, &empty_exe, false, optimize)
            .unwrap_or_else(|e| panic!("build empty C string (optimize={optimize}): {e:#}"));
        let empty = run_native_with_rc_trace(&empty_exe);
        assert!(
            empty.status.success(),
            "empty C string must remain valid (optimize={optimize}): {}",
            String::from_utf8_lossy(&empty.stderr)
        );
        let empty_trace = parse_rc_trace(&empty.stderr);
        assert_eq!(
            (empty_trace.alloc, empty_trace.free, empty_trace.live),
            (1, 1, 0),
            "empty C string copy must be released (optimize={optimize})"
        );

        let null_exe = dir.path().join(if optimize {
            "null_str_o2"
        } else {
            "null_str_o0"
        });
        build_native_with_options(&null_source, &null_exe, false, optimize)
            .unwrap_or_else(|e| panic!("build NULL C string (optimize={optimize}): {e:#}"));
        let null = run_native(&null_exe);
        let stderr = String::from_utf8_lossy(&null.stderr);
        assert_eq!(
            null.status.code(),
            Some(1),
            "NULL C string must fail cleanly (optimize={optimize}): {stderr}"
        );
        assert!(
            stderr.contains("FFI C string return is NULL for a non-nullable String"),
            "NULL C string diagnostic must be explicit (optimize={optimize}): {stderr}"
        );
    }
}

#[test]
#[cfg(not(windows))]
fn test_native_static_c_archive_with_yx_bindgen_end_to_end() {
    // Arrange: Phase 4 端到端闭环——
    // 1) 编译真实 C 源码为静态库 `libdemo.a`（含不透明句柄、透明纯标量结构体、String 隔离编组、浮点与 32/64 位整数）；
    // 2) 调用 `yx-bindgen` 从 `demo.h` 机械生成 `.yx` 绑定；
    // 3) YaoXiang 原生 AOT (O0/O2) 直接静态链接 `libdemo.a`，运行并验证结果精确且 YX_RC_TRACE 零堆泄漏。
    let dir = TempDir::new().expect("create static C FFI tempdir");
    let header_path = dir.path().join("demo.h");
    let c_path = dir.path().join("demo.c");
    let obj_path = dir.path().join("demo.o");
    let archive_path = dir.path().join("libdemo.a");
    let bindings_path = dir.path().join("demo_bindings.yx");

    let header_src = concat!(
        "#pragma once\n",
        "#include <stdint.h>\n",
        "typedef struct demo_counter demo_counter;\n",
        "typedef struct demo_point {\n",
        "    int64_t x;\n",
        "    int64_t y;\n",
        "} demo_point;\n",
        "demo_counter *demo_counter_new(int64_t init);\n",
        "int64_t demo_counter_add(demo_counter *c, int64_t delta);\n",
        "void demo_counter_free(demo_counter *c);\n",
        "demo_point demo_point_make(int64_t x, int64_t y);\n",
        "int64_t demo_point_manhattan(demo_point p);\n",
        "int32_t demo_str_bytes(const char *s);\n",
        "const char *demo_static_greeting(const char *name);\n",
        "const char *demo_identity(const char *s);\n",
        "const char *demo_tail(const char *s);\n",
        "int8_t demo_neg_i8(void);\n",
        "int64_t demo_widen_i8(int8_t a);\n",
        "int16_t demo_neg_i16(void);\n",
        "int64_t demo_widen_i16(int16_t a);\n",
        "double demo_hypot_sq(double a, double b);\n",
    );
    let c_src = concat!(
        "#include <stdlib.h>\n",
        "#include <string.h>\n",
        "#include \"demo.h\"\n",
        "struct demo_counter { int64_t value; };\n",
        "demo_counter *demo_counter_new(int64_t init) {\n",
        "    demo_counter *c = (demo_counter *)malloc(sizeof(demo_counter));\n",
        "    if (c != NULL) c->value = init;\n",
        "    return c;\n",
        "}\n",
        "int64_t demo_counter_add(demo_counter *c, int64_t delta) {\n",
        "    c->value += delta;\n",
        "    return c->value;\n",
        "}\n",
        "void demo_counter_free(demo_counter *c) { free(c); }\n",
        "demo_point demo_point_make(int64_t x, int64_t y) {\n",
        "    demo_point p = { x, y };\n",
        "    return p;\n",
        "}\n",
        "int64_t demo_point_manhattan(demo_point p) {\n",
        "    int64_t ax = p.x < 0 ? -p.x : p.x;\n",
        "    int64_t ay = p.y < 0 ? -p.y : p.y;\n",
        "    return ax + ay;\n",
        "}\n",
        "int32_t demo_str_bytes(const char *s) { return (int32_t)strlen(s); }\n",
        "const char *demo_static_greeting(const char *name) {\n",
        "    return strcmp(name, \"YaoXiang\") == 0 ? \"hello_yx\" : \"other\";\n",
        "}\n",
        "const char *demo_identity(const char *s) { return s; }\n",
        "const char *demo_tail(const char *s) { return s[0] != '\\0' ? s + 1 : s; }\n",
        "int8_t demo_neg_i8(void) { return (int8_t)-1; }\n",
        "int64_t demo_widen_i8(int8_t a) { return (int64_t)a; }\n",
        "int16_t demo_neg_i16(void) { return (int16_t)-321; }\n",
        "int64_t demo_widen_i16(int16_t a) { return (int64_t)a; }\n",
        "double demo_hypot_sq(double a, double b) { return a * a + b * b; }\n",
    );
    std::fs::write(&header_path, header_src).expect("write demo.h");
    std::fs::write(&c_path, c_src).expect("write demo.c");

    let cc = std::env::var_os("YAOXIANG_CC").unwrap_or_else(|| std::ffi::OsString::from("cc"));
    let cc_out = Command::new(&cc)
        .args(["-std=c11", "-O2", "-fPIC", "-c"])
        .arg(&c_path)
        .arg("-o")
        .arg(&obj_path)
        .output()
        .expect("compile demo.c");
    assert!(
        cc_out.status.success(),
        "compiling demo.c failed: {}",
        String::from_utf8_lossy(&cc_out.stderr)
    );
    let ar_out = Command::new("ar")
        .arg("rcs")
        .arg(&archive_path)
        .arg(&obj_path)
        .output()
        .expect("archive libdemo.a");
    assert!(
        ar_out.status.success(),
        "archiving libdemo.a failed: {}",
        String::from_utf8_lossy(&ar_out.stderr)
    );

    let bindgen_cfg = yaoxiang::bindgen::BindgenConfig {
        header: header_path.clone(),
        lib: archive_path.display().to_string(),
        output: Some(bindings_path.clone()),
        target: yaoxiang::bindgen::TargetAbi::host(),
        lib_var: Some("demo".to_string()),
        preprocess: false,
        include_dirs: vec![],
    };
    let generated = yaoxiang::bindgen::generate_bindings(&bindgen_cfg)
        .expect("yx-bindgen must generate bindings for demo.h");
    assert_eq!(generated.opaque_count, 1, "expected 1 opaque handle");
    assert_eq!(generated.struct_count, 1, "expected 1 transparent struct");
    assert_eq!(generated.function_count, 14, "expected 14 C functions");

    let main_yx = dir.path().join("main.yx");
    let full_source = format!(
        concat!(
            "use std.assert\n",
            "use std.io\n",
            "{}\n",
            "main: () -> Void = {{\n",
            "    c = demo_counter_new(10)\n",
            "    v1 = demo_counter_add(c, 32)\n",
            "    assert.assert(v1 == 42, \"opaque handle counter add\")\n",
            "    demo_counter_free(c)\n",
            "    p = demo_point_make(-12, 30)\n",
            "    assert.assert(p.x == -12, \"transparent struct field x\")\n",
            "    assert.assert(p.y == 30, \"transparent struct field y\")\n",
            "    m = demo_point_manhattan(p)\n",
            "    assert.assert(m == 42, \"transparent struct pass to C\")\n",
            "    n = demo_str_bytes(\"hello\")\n",
            "    n_empty = demo_str_bytes(\"\")\n",
            "    assert.assert(n != n_empty, \"i32 C call non-empty vs empty\")\n",
            "    assert.assert(n == demo_str_bytes(\"world\"), \"i32 C call equal length\")\n",
            "    g = demo_static_greeting(\"YaoXiang\")\n",
            "    assert.assert(g == \"hello_yx\", \"cstr return copy\")\n",
            "    demo_static_greeting(\"discarded\")\n",
            "    echoed = demo_identity(\"echo_me\")\n",
            "    assert.assert(echoed == \"echo_me\", \"cstr returning input ptr must not UAF\")\n",
            "    tailed = demo_tail(\"abc\")\n",
            "    assert.assert(tailed == \"bc\", \"cstr returning offset into input ptr must not UAF\")\n",
            "    w8 = demo_widen_i8(demo_neg_i8())\n",
            "    assert.assert(w8 == -1, \"signed int8_t -1 must sign-extend across C ABI\")\n",
            "    w16 = demo_widen_i16(demo_neg_i16())\n",
            "    assert.assert(w16 == -321, \"signed int16_t -321 must sign-extend across C ABI\")\n",
            "    h2 = demo_hypot_sq(3.0, 4.0)\n",
            "    assert.assert(h2 == 25.0, \"f64 C call\")\n",
            "    io.println(g)\n",
            "}}\n",
            "main()\n",
        ),
        generated.code
    );
    std::fs::write(&main_yx, &full_source).expect("write main.yx");

    // Act & Assert: O0 与 O2 静态链接运行且 RC 零泄漏
    for optimize in [false, true] {
        let exe = dir
            .path()
            .join(if optimize { "demo_o2" } else { "demo_o0" });
        build_native_with_options(&main_yx, &exe, false, optimize).unwrap_or_else(|e| {
            panic!(
                "native static C build failed (optimize={optimize}): {e:#}\nsource:\n{full_source}"
            )
        });
        let out = Command::new(&exe)
            .env("YX_RC_TRACE", "1")
            .output()
            .expect("run static C FFI executable");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "static C FFI binary failed (optimize={optimize}): stderr={stderr}"
        );
        assert_eq!(
            stdout.trim(),
            "hello_yx",
            "unexpected stdout from static C FFI binary (optimize={optimize})"
        );
        let trace = parse_rc_trace(&out.stderr);
        assert_eq!(
            trace.alloc, trace.free,
            "static C FFI string marshalling must leak zero heap objects (optimize={optimize}): stderr={stderr}"
        );
        assert!(
            trace.alloc >= 1,
            "returned C string must be allocated into YaoXiang managed heap (optimize={optimize}): stderr={stderr}"
        );
    }
}

#[test]
#[cfg(not(windows))]
fn test_native_static_rust_staticlib_end_to_end() {
    // Arrange: 用宿主 rustc 编译真实 Rust `staticlib` (`librust_math.a`)，
    // 通过 `Native.c(".../librust_math.a")` 零开销静态链接进 YaoXiang 原生可执行文件。
    let dir = TempDir::new().expect("create Rust staticlib tempdir");
    let rs_path = dir.path().join("rust_math.rs");
    let archive_path = dir.path().join("librust_math.a");
    let yx_path = dir.path().join("call_rust.yx");

    let rust_src = concat!(
        "#[no_mangle]\n",
        "pub extern \"C\" fn rust_fma_i64(a: i64, b: i64, c: i64) -> i64 {\n",
        "    a.wrapping_mul(b).wrapping_add(c)\n",
        "}\n",
        "#[no_mangle]\n",
        "pub extern \"C\" fn rust_scale_f64(x: f64, k: f64) -> f64 {\n",
        "    x * k + 1.5\n",
        "}\n",
    );
    std::fs::write(&rs_path, rust_src).expect("write rust_math.rs");

    let rustc = Command::new("rustc")
        .args(["--crate-type=staticlib", "--edition=2021", "-O"])
        .arg(&rs_path)
        .arg("-o")
        .arg(&archive_path)
        .output()
        .expect("invoke rustc to build staticlib");
    assert!(
        rustc.status.success(),
        "rustc staticlib failed: {}",
        String::from_utf8_lossy(&rustc.stderr)
    );

    let yx_src = format!(
        concat!(
            "use std.assert\n",
            "use std.io\n",
            "rlib = Native.c(\"{}\")\n",
            "rust_fma_i64: (a: Int64, b: Int64, c: Int64) -> Int64 = rlib(\"rust_fma_i64\")\n",
            "rust_scale_f64: (x: Float64, k: Float64) -> Float64 = rlib(\"rust_scale_f64\")\n",
            "main: () -> Void = {{\n",
            "    v = rust_fma_i64(6, 7, 100)\n",
            "    assert.assert(v == 142, \"Rust staticlib i64 FMA\")\n",
            "    f = rust_scale_f64(4.0, 2.5)\n",
            "    assert.assert(f == 11.5, \"Rust staticlib f64 scale\")\n",
            "    io.println(v)\n",
            "}}\n",
            "main()\n",
        ),
        archive_path.display()
    );
    std::fs::write(&yx_path, &yx_src).expect("write call_rust.yx");

    // Act & Assert
    for optimize in [false, true] {
        let exe = dir
            .path()
            .join(if optimize { "rust_o2" } else { "rust_o0" });
        build_native_with_options(&yx_path, &exe, false, optimize).unwrap_or_else(|e| {
            panic!("native build linking Rust staticlib failed (optimize={optimize}): {e:#}")
        });
        let out = run_native(&exe);
        assert!(
            out.status.success(),
            "Rust staticlib executable failed (optimize={optimize}): {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "142",
            "unexpected output from Rust staticlib binary (optimize={optimize})"
        );
    }
}
