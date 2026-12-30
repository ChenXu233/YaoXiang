//! Phi 汇合、值语义与局部合并边界测试（自 native_aot.rs 拆分）

use super::*;

#[test]
fn test_native_if_value_merge_matches_vm() {
    // Arrange：if 表达式作值 → 两臂写同一 Local，汇合后读（批次 3.5 前被拒）。
    let source = concat!(
        "use std.assert\n",
        "pick: (c: Bool) -> Int = (c) => {\n",
        "    x = if c { 42 } else { 7 }\n",
        "    x + 1\n",
        "}\n",
        "assert.assert(pick(true) == 43, \"if true yields 43\")\n",
        "assert.assert(pick(false) == 8, \"if false yields 8\")\n",
    );

    // Act
    assert_native_matches_vm(source, "if_value");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_while_merge_value_matches_vm() {
    // Arrange：while 条件里的 and 短路合流产生 Phi（循环头带显式未知 incoming），
    // 汇合值按前驱边登记并由布局落空边进入。
    let source = concat!(
        "use std.assert\n",
        "count: () -> Int = () => {\n",
        "    mut i = 0\n",
        "    while i < 5 and i != 3 {\n",
        "        i = i + 1\n",
        "    }\n",
        "    i\n",
        "}\n",
        "assert.assert(count() == 3, \"while and-merge exits at 3\")\n",
    );

    // Act
    assert_native_matches_vm(source, "while_merge");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_nested_merge_value_matches_vm() {
    // Arrange：嵌套 if 表达式作值 → 两级 Phi 链 + 汇合后的 Local 读。
    let source = concat!(
        "use std.assert\n",
        "score: (s: Int) -> Int = (s) => {\n",
        "    grade = if s >= 90 { 1 } else { if s >= 80 { 2 } else { 3 } }\n",
        "    grade\n",
        "}\n",
        "assert.assert(score(95) == 1, \"grade A\")\n",
        "assert.assert(score(85) == 2, \"grade B\")\n",
        "assert.assert(score(70) == 3, \"grade C\")\n",
    );

    // Act
    assert_native_matches_vm(source, "nested_merge");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_phi_short_circuit_merge_matches_vm() {
    // Arrange：and/or 短路合流产生 Phi（合流块经块尾落空边进入，无 Jmp）。
    let source = concat!(
        "use std.assert\n",
        "both: (a: Bool, b: Bool) -> Bool = (a, b) => a and b\n",
        "either: (a: Bool, b: Bool) -> Bool = (a, b) => a or b\n",
        "assert.assert(both(true, true), \"and tt\")\n",
        "assert.assert(both(true, false) == false, \"and tf\")\n",
        "assert.assert(either(false, true), \"or ft\")\n",
        "assert.assert(either(false, false) == false, \"or ff\")\n",
    );

    // Act
    assert_native_matches_vm(source, "phi_short_circuit");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_phi_failure_path_matches_vm_diagnostic() {
    // Arrange：含 Phi 汇合的函数里发生运行期失败，诊断码与源码行必须与 VM 一致。
    let source = concat!(
        "use std.assert\n",
        "broken: (n: Int) -> Int = (n) => 10 / n\n",
        "choose: (c: Bool) -> Int = (c) => if c { broken(0) } else { 1 }\n",
        "assert.assert(choose(true) == 0)\n",
    );
    let dir = TempDir::new().expect("phi failure tempdir");
    let source_path = dir.path().join("phi_failure.yx");
    std::fs::write(&source_path, source).expect("write phi failure fixture");

    // Act
    let vm = Command::new(test_yx_bin())
        .arg("run")
        .arg(&source_path)
        .output()
        .expect("run VM phi failure fixture");
    let mut outcomes = Vec::new();
    for optimize in [false, true] {
        let output = dir
            .path()
            .join(format!("phi_failure_o{}", u8::from(optimize)));
        build_native_with_options(&source_path, &output, false, optimize)
            .unwrap_or_else(|e| panic!("build phi failure native {optimize}: {e:#}"));
        outcomes.push((optimize, run_native(&output)));
    }

    // Assert
    assert_eq!(
        vm.status.code(),
        Some(1),
        "VM phi failure exit: {}",
        String::from_utf8_lossy(&vm.stderr)
    );
    assert_diagnostic(&vm.stderr, "E6001", &source_path, 2);
    for (optimize, native) in outcomes {
        assert_eq!(
            native.status.code(),
            Some(1),
            "native phi failure exit (optimize={optimize}): {}",
            String::from_utf8_lossy(&native.stderr)
        );
        assert_diagnostic(&native.stderr, "E6001", &source_path, 2);
    }
}

fn simple_value_module(
    ty: yaoxiang::frontend::core::sema::MonoType,
    duplicate: bool,
) -> ModuleIR {
    let mut instructions = vec![Instruction::Load {
        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
        src: Operand::Const(ConstValue::Int(1)),
        span: Span::dummy(),
    }];
    if duplicate {
        instructions.push(Instruction::Load {
            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
            src: Operand::Const(ConstValue::Int(2)),
            span: Span::dummy(),
        });
    }
    instructions.push(Instruction::Ret {
        value: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
        span: Span::dummy(),
    });
    let function = FunctionIR {
        name: "value".to_string(),
        def: None,
        params: vec![],
        return_type: yaoxiang::frontend::core::sema::MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions,
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: vec![yaoxiang::middle::ir::ir::ValueInfo {
                ty,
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
        func: Operand::Const(ConstValue::String("value".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

fn phi_module() -> ModuleIR {
    let function = FunctionIR {
        name: "phi".to_string(),
        def: None,
        params: vec![],
        return_type: yaoxiang::frontend::core::sema::MonoType::Int(64),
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
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            incoming: vec![(0, Operand::Const(ConstValue::Int(1)))],
                            span: Span::dummy(),
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
            values: vec![yaoxiang::middle::ir::ir::ValueInfo {
                ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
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
        func: Operand::Const(ConstValue::String("phi".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

#[test]
fn test_native_rejected_synthetic_ir_preserves_previous_output() {
    // Arrange：先放一个上次成功的产物；不支持类型的合成 IR 仍须在分析层被拒，
    // 且失败构建不得覆盖旧产物——能力扩展不放宽失败语义。
    let dir = TempDir::new().expect("synthetic preserve tempdir");
    let output = dir.path().join("preserved");
    let source = dir.path().join("preserved.yx");
    std::fs::write(&output, b"previous-good-output").expect("seed output");
    let module = simple_value_module(yaoxiang::frontend::core::sema::MonoType::Float(64), false);

    // Act
    let error = compile_ir_to_executable(&module, &source.display().to_string(), &output, false)
        .expect_err("unsupported value type must be rejected");

    // Assert
    assert!(
        error.to_string().contains("ValueId(0)"),
        "rejection must name the unsupported value: {error:#}"
    );
    assert_eq!(
        std::fs::read(&output).expect("read preserved output"),
        b"previous-good-output",
        "rejected build must not overwrite previous output"
    );
}

/// 活的合并值 + 显式未知 incoming：`ssa::materialize_undef` 的 `Load Void`
/// 作为一个前驱的 Phi incoming，Phi 的 dst 被返回（可观察）。
fn live_unknown_incoming_phi_module() -> ModuleIR {
    let function = FunctionIR {
        name: "live_unknown_phi".to_string(),
        def: None,
        params: vec![],
        return_type: yaoxiang::frontend::core::sema::MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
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
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            incoming: vec![(
                                0,
                                Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            )],
                            span: Span::new(Position::new(5, 13), Position::new(5, 14)),
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(1))),
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
            values: vec![
                yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::TypeRef(
                        yaoxiang::frontend::core::types::identity::Nominal::flat("?")
                            .expect("'?' is a valid bare type name"),
                    ),
                    debug_name: None,
                    defining_block: 0,
                },
                yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
                    debug_name: None,
                    defining_block: 1,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(function);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("live_unknown_phi".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

#[test]
fn test_native_live_unknown_incoming_phi_is_rejected_with_location() {
    // Arrange：live Phi + 显式未知 incoming（materialize_undef 的 Load Void）——
    // undef 会成为可观察的未定义值，必须在分析层带位置拒绝，不产生产物。
    let dir = TempDir::new().expect("live unknown phi tempdir");
    let source = dir.path().join("live_unknown.yx");
    let output = dir.path().join("live_unknown");
    let module = live_unknown_incoming_phi_module();

    // Act
    let error = compile_ir_to_executable(&module, &source.display().to_string(), &output, false)
        .expect_err("a live Phi merging an explicit unknown incoming must be rejected");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("native AOT unsupported input")
            && detail.contains(&format!("{}:5:13", source.display())),
        "diagnostic must carry the source position: {detail}"
    );
    assert!(
        detail.contains("explicitly unknown")
            && detail.contains("Void")
            && detail.contains("undef"),
        "diagnostic must explain the observability boundary: {detail}"
    );
    assert!(
        !output.exists(),
        "rejected build must not create a native artifact"
    );
}

#[test]
fn test_native_explicit_unknown_value_is_rejected() {
    // Arrange
    let module = simple_value_module(
        yaoxiang::frontend::core::sema::MonoType::TypeRef(
            yaoxiang::frontend::core::types::identity::Nominal::flat("?")
                .expect("'?' is a valid bare type name"),
        ),
        false,
    );

    // Act
    let detail = compile_error(&module);

    // Assert
    assert!(
        detail.contains("ValueId(0)") && detail.contains("TypeRef(\"?\")"),
        "unknown value diagnostic must name id/type: {detail}"
    );
}

#[test]
fn test_native_unsupported_value_type_is_rejected() {
    // Arrange：容器切片只打开 Vec 与 Dict；Set/Tuple/结构体等其它容器仍在
    // 支持集外（Float 自批次 4.5 起已是标量支持集成员，Dict 自 S4.2 起也
    // 已进入支持集，都不能再当「不支持类型」的样例）。
    let module = simple_value_module(
        yaoxiang::frontend::core::sema::MonoType::Generic {
            name: yaoxiang::frontend::core::types::identity::Nominal::flat("Set")
                .expect("Set is a valid bare type name"),
            args: vec![yaoxiang::frontend::core::sema::MonoType::Int(64)],
        },
        false,
    );

    // Act
    let detail = compile_error(&module);

    // Assert
    assert!(
        detail.contains("ValueId(0)") && detail.contains("Set"),
        "unsupported value diagnostic must name id/type: {detail}"
    );
}

#[test]
fn test_native_multi_definition_value_is_rejected() {
    // Arrange
    let module = simple_value_module(yaoxiang::frontend::core::sema::MonoType::Int(64), true);

    // Act
    let detail = compile_error(&module);

    // Assert
    assert!(
        detail.contains("verification"),
        "multi-definition must fail SSA entry verification: {detail}"
    );
}

#[test]
fn test_native_phi_module_builds_and_runs() {
    // Arrange：合成 IR 的单前驱 Phi（批次 3.5 前被 AOT-3.5 边界拒绝）。
    // O0 与 O2 都跑：优化器会重排汇合边，判据不能只钉在 O0。
    let module = phi_module();

    // Act & Assert
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "phi", optimize);
        let output = run_native(&executable);
        assert!(
            output.status.success(),
            "synthetic Phi module should build and run (O{}): {}",
            u8::from(optimize),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// 合成 IR：菱形 CFG 的 String Phi。两个前驱各载入内容相同的字面量，汇合块用
/// `Phi` 取回并与第三个同内容字面量比较。三处字面量在 LLVM 里是三个不同的
/// 全局，因此这条判据钉住「内容相等，不是指针相等」（批次 4.1）。
fn string_phi_module() -> ModuleIR {
    let function = FunctionIR {
        name: "string_phi".to_string(),
        def: None,
        params: vec![yaoxiang::frontend::core::sema::MonoType::Bool],
        return_type: yaoxiang::frontend::core::sema::MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![Instruction::JmpIfNot {
                        cond: Operand::Arg(0),
                        target: 3,
                        span: Span::dummy(),
                    }],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            src: Operand::Const(ConstValue::String("same".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::Jmp {
                            target: 5,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![3],
                },
                BasicBlock {
                    label: 2,
                    instructions: vec![
                        Instruction::Load {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            src: Operand::Const(ConstValue::String("same".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::Jmp {
                            target: 5,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![3],
                },
                BasicBlock {
                    label: 3,
                    instructions: vec![
                        Instruction::Phi {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
                            incoming: vec![
                                (1, Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
                                (2, Operand::Value(yaoxiang::middle::ir::ir::ValueId(1))),
                            ],
                            span: Span::dummy(),
                        },
                        Instruction::Load {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(3)),
                            src: Operand::Const(ConstValue::String("same".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::Eq {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(4)),
                            lhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
                            rhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(3)),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![Operand::Value(yaoxiang::middle::ir::ir::ValueId(4))],
                            def: None,
                            span: Span::dummy(),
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
                string_value_info(1),
                string_value_info(2),
                string_value_info(3),
                string_value_info(3),
                bool_value_info(3),
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(function);
    for arm in [true, false] {
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("string_phi".to_string())),
            args: vec![Operand::Const(ConstValue::Bool(arm))],
            def: None,
            span: Span::dummy(),
        });
    }
    module
}

#[test]
fn test_native_string_equality_matches_vm() {
    // Arrange：判等按内容比较——独立字面量、经形参、空串，以及同长度同前缀
    // 但后位不同的用例。指针身份在语言层不可观察：S3.2 起字面量各自是带对象
    // 头的只读全局（不再依赖链接器合并），owned 字符串更是各自独立分配——
    // 内容相等与地址相等无关，判据是内容本身。
    let source = concat!(
        "use std.assert\n",
        "same: (s: String) -> Bool = (s) => s == \"same\"\n",
        "differ: (s: String) -> Bool = (s) => s != \"same\"\n",
        "differ_shared: (s: String) -> Bool = (s) => s != \"sAme\"\n",
        "empty: (s: String) -> Bool = (s) => s == \"\"\n",
        "main: () -> Void = {\n",
        "    a = \"same\"\n",
        "    b = \"same\"\n",
        "    assert.assert(a == b, \"two independent literals with identical content compare equal\")\n",
        "    assert.assert(same(a), \"parameter carries the same content\")\n",
        "    assert.assert(differ(\"other\"), \"different content is not equal\")\n",
        "    assert.assert(differ_shared(\"same\"), \"same length and shared first byte still differ\")\n",
        "    assert.assert(empty(\"\"), \"empty strings are equal\")\n",
        "    assert.assert(differ(\"\"), \"empty differs from the non-empty literal\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "string_equality");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_string_ordering_matches_vm() {
    // Arrange：六个算子的顺序语义——前缀、多字节、空串、大小写都是字节序。
    let source = concat!(
        "use std.assert\n",
        "lt: (a: String, b: String) -> Bool = (a, b) => a < b\n",
        "le: (a: String, b: String) -> Bool = (a, b) => a <= b\n",
        "gt: (a: String, b: String) -> Bool = (a, b) => a > b\n",
        "ge: (a: String, b: String) -> Bool = (a, b) => a >= b\n",
        "main: () -> Void = {\n",
        "    assert.assert(lt(\"abc\", \"abd\"), \"same prefix compares the next byte\")\n",
        "    assert.assert(lt(\"a\", \"ab\"), \"a prefix is smaller than its extension\")\n",
        "    assert.assert(gt(\"ab\", \"a\"), \"an extension is greater than its prefix\")\n",
        "    assert.assert(lt(\"\", \"a\"), \"the empty string is the smallest\")\n",
        "    assert.assert(le(\"abc\", \"abc\"), \"equal content is less-or-equal\")\n",
        "    assert.assert(ge(\"abc\", \"abc\"), \"equal content is greater-or-equal\")\n",
        "    assert.assert(gt(\"é\", \"z\"), \"multibyte compares by UTF-8 bytes\")\n",
        "    assert.assert(lt(\"Z\", \"a\"), \"uppercase bytes precede lowercase\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "string_ordering");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_string_compare_through_return_matches_vm() {
    // Arrange：String 经返回值与 if 值汇合后再比较，来源不是字面量。
    let source = concat!(
        "use std.assert\n",
        "pick: (c: Bool) -> String = (c) => {\n",
        "    x = if c { \"yes\" } else { \"no\" }\n",
        "    x\n",
        "}\n",
        "main: () -> Void = {\n",
        "    assert.assert(pick(true) == \"yes\", \"if true merges yes\")\n",
        "    assert.assert(pick(false) != \"yes\", \"if false merges no\")\n",
        "    assert.assert(pick(false) == \"no\", \"merged value compares by content\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "string_return");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_string_phi_merge_compares_by_content() {
    // Arrange：菱形 CFG 的 String Phi；合并值与第三个同内容字面量比较。
    // O0 与 O2 都跑：该判据不能只在 O0 单点成立。
    let module = string_phi_module();

    // Act & Assert
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "string_phi", optimize);
        let output = run_native(&executable);
        assert!(
            output.status.success(),
            "String Phi merged value must compare equal by content (O{}): {}",
            u8::from(optimize),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn test_native_string_operation_outside_slice_is_rejected() {
    // Arrange：`s[i]`（StringGetChar）不在批次 4.1 的支持集内，必须带位置拒绝。
    let dir = TempDir::new().expect("string slice tempdir");
    let source = dir.path().join("string_index.yx");
    let executable = dir.path().join("string_index");
    std::fs::write(
        &source,
        concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    s = \"abc\"\n",
            "    c = s[0]\n",
            "    assert.assert(c == \"a\")\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write unsupported string op fixture");

    // Act
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("StringGetChar stays outside the batch 4.1 support set");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains(&format!("{}:4:", source.display())),
        "rejection must carry the string index position: {detail}"
    );
    assert!(
        detail.contains("StringGetChar"),
        "rejection must identify the unsupported instruction: {detail}"
    );
    assert!(
        !executable.exists(),
        "rejected build must not write a native artifact"
    );
}

#[test]
fn test_native_string_concat_matches_vm() {
    // Arrange：String + String 的真实拼接线是 `Instruction::Add`（VM 在
    // `exec_binary_op` 的 `(String, String)` 分支新建字符串）。覆盖空串、
    // 多字节、内嵌 NUL、链式拼接，以及「owned 结果再与空串拼接」——最后这条
    // 钉住 concat 永远新分配：若空操作数直接返回另一侧的指针，内层缓冲区释放
    // 后外层读取就会悬空。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "use std.string\n",
        "main: () -> Void = {\n",
        "    assert.assert((\"a\" + \"b\") == \"ab\", \"two literals\")\n",
        "    assert.assert((\"\" + \"abc\") == \"abc\", \"empty left operand\")\n",
        "    assert.assert((\"abc\" + \"\") == \"abc\", \"empty right operand\")\n",
        "    assert.assert((\"\" + \"\") == \"\", \"both operands empty\")\n",
        "    assert.assert((\"hé\" + \"llo\") == \"héllo\", \"multibyte payload\")\n",
        "    assert.assert((\"a\\u{0}b\" + \"\\u{0}\") == \"a\\u{0}b\\u{0}\", \"embedded NUL payload\")\n",
        "    assert.assert(((\"a\" + \"b\") + \"c\") == \"abc\", \"chained concat\")\n",
        "    s = (\"a\" + \"b\") + \"\"\n",
        "    assert.assert(string.len(s) == 2, \"empty operand must not alias the owned buffer\")\n",
        "    io.println(\"hello, \" + \"world\")\n",
        "    io.println((\"a\" + \"b\") + \"c\")\n",
        "    io.println(\"\" + \"only\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "string_concat");

    // Assert
    // assert_native_matches_vm 已逐字节比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_string_concat_of_parameters_matches_vm() {
    // Arrange：原「String + String 被拒绝」的夹具转正向——形参上的拼接是
    // 真实程序最常走的形态，必须与 VM 同结果（同一份源码在 VM 上可跑）。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "join: (a: String, b: String) -> String = (a, b) => a + b\n",
        "main: () -> Void = {\n",
        "    assert.assert(join(\"hello, \", \"world\") == \"hello, world\", \"concat\")\n",
        "    io.println(join(\"a\", \"b\"))\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "string_concat_params");

    // Assert
    // assert_native_matches_vm 已断言 VM 与 O0/O2 的退出码与 stdout 一致。
}

#[test]
fn test_native_string_concat_return_of_borrowed_parameter_matches_vm() {
    // Arrange：callee 把**借用**的形参交回调用方（RFC-009 的 Dup 表：String
    // 的返回是复制）。发射层必须先 retain 再交出——否则调用方收养的那份与
    // 形参的那份是同一个引用，两次 Drop 会把缓冲区释放两次。判据同时钉住
    // 直值路径上每份引用恰好释放一次（alloc == free）。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "echo: (s: String) -> String = (s) => s\n",
        "main: () -> Void = {\n",
        "    assert.assert(echo(\"hi\") == \"hi\", \"echo a literal\")\n",
        "    assert.assert(echo(\"a\" + \"b\") == \"ab\", \"echo an owned string\")\n",
        "    io.println(echo(\"x\" + \"y\"))\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "string_concat_echo");

    // Assert
    // 断言 VM/O0/O2 一致且 alloc == free：直值路径上每份引用恰好释放一次。
}

#[test]
fn test_native_string_concat_is_freed_exactly_once() {
    // Arrange：直值路径——拼接结果只被消费一次（输出），随后由 Drop(Value)
    // 释放；alloc == free == 1。
    let source = concat!(
        "use std.io\n",
        "main: () -> Void = {\n",
        "    io.println(\"a\" + \"b\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "string_concat_release");

    // Assert
    // 断言 alloc > 0 且 alloc == free、live == 0（恰好回收一次）。
}

#[test]
fn test_native_string_concat_empty_operand_is_a_new_allocation() {
    // Arrange：concat **永远新分配**——空操作数也不返回操作数指针。判据必须
    // 用表达式形态（结果不落具名槽）：落槽会把槽位的 retain 叠上去，掩盖
    // 「结果与操作数是同一个分配」造成的双重释放。变异「rhs 为空时直接返回
    // lhs 指针」在本判据下必红（trace 报 release of a released object）。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    assert.assert(((\"a\" + \"b\") + \"\") == \"ab\", \"empty operand must not alias the owned buffer\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    let traces = native_owned_rc_traces(source, "string_concat_empty_operand");

    // Assert
    // 内层与外层各一个新分配：alloc == free == 2、live == 0。别名会让两次
    // 释放指向同一块内存，原生进程在 trace 通道直接以 double release 退出。
    for (index, (alloc, free, live)) in traces.into_iter().enumerate() {
        let optimize = ["O0", "O2"][index];
        assert_eq!(
            alloc, 2,
            "each concat allocates a fresh object, including the empty-operand one ({optimize})"
        );
        assert_eq!(
            free, 2,
            "both allocations are released exactly once ({optimize}): alloc={alloc} free={free} live={live}"
        );
        assert_eq!(
            live, 0,
            "no string may stay live after the program ends ({optimize})"
        );
    }
}

#[test]
fn test_native_string_concat_phi_merge_compares_by_content() {
    // Arrange：两条分支各自交出字符串、汇合值经 Phi 与字面量按**内容**判等
    // （不是指针身份）；同时钉住 Phi incoming 的 retain 与汇合值的释放。
    let source = concat!(
        "use std.assert\n",
        "pick: (flag: Bool, a: String, b: String) -> String = (flag, a, b) => if flag { a } else { b }\n",
        "main: () -> Void = {\n",
        "    assert.assert(pick(true, \"a\" + \"b\", \"c\" + \"d\") == \"ab\", \"phi true arm\")\n",
        "    assert.assert(pick(false, \"a\" + \"b\", \"c\" + \"d\") == \"cd\", \"phi false arm\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "string_concat_phi");

    // Assert
    // 合并值经 Phi 后仍按内容比较（__yx_rt_str_eq 不看地址）。
}

#[test]
fn test_native_string_concat_phi_single_use_true_arm_is_released_exactly_once() {
    // Arrange：pick 只走 then 臂——两个拼接实参各分配一次，被选中那份的
    // 引用经 Phi 边**转移**（不再边 retain），全部恰好回收。
    let source = concat!(
        "use std.assert\n",
        "pick: (flag: Bool, a: String, b: String) -> String = (flag, a, b) => if flag { a } else { b }\n",
        "main: () -> Void = {\n",
        "    assert.assert(pick(true, \"a\" + \"b\", \"c\" + \"d\") == \"ab\", \"phi true arm\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_owned_rc_counts(source, "string_concat_phi_true", 2);

    // Assert
    // 修复前 Phi 边 retain 后源值没有释放点：trace 为 alloc=2 free=1 live=1。
}

#[test]
fn test_native_string_concat_phi_single_use_false_arm_is_released_exactly_once() {
    // Arrange：pick 只走 else 臂——该臂在 IR 里按布局落入汇合块（块尾没有
    // Jmp），这条无条件边同样转移；两个拼接各分配一次并恰好回收。
    let source = concat!(
        "use std.assert\n",
        "pick: (flag: Bool, a: String, b: String) -> String = (flag, a, b) => if flag { a } else { b }\n",
        "main: () -> Void = {\n",
        "    assert.assert(pick(false, \"a\" + \"b\", \"c\" + \"d\") == \"cd\", \"phi false arm\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_owned_rc_counts(source, "string_concat_phi_false", 2);

    // Assert
    // 修复前 trace 为 alloc=2 free=1 live=1。
}

#[test]
fn test_native_string_concat_phi_single_use_computed_arms_is_released_exactly_once() {
    // Arrange：两条计算臂各自拼接字面量（字面量是 immortal，不参与计数）；
    // 两次调用各走一条臂：alloc=2、free=2、live=0。
    let source = concat!(
        "use std.assert\n",
        "choose: (flag: Bool) -> String = (flag) => if flag { \"a\" + \"b\" } else { \"c\" + \"d\" }\n",
        "main: () -> Void = {\n",
        "    assert.assert(choose(true) == \"ab\", \"computed true arm\")\n",
        "    assert.assert(choose(false) == \"cd\", \"computed false arm\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_owned_rc_counts(source, "string_concat_phi_computed", 2);

    // Assert
    // 修复前两条计算臂都走边 retain，trace 为 alloc=2 free=0 live=2。
}

#[test]
fn test_native_string_concat_through_global_matches_vm() {
    // Arrange：模块级 String 全局由拼接初始化（批次 4.4 的全局路径与 S3.2
    // 的拼接路径交叉）：init 期分配、写入全局槽、函数内读出比较。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "greeting: String = \"hello\" + \" world\"\n",
        "main: () -> Void = {\n",
        "    assert.assert(greeting == \"hello world\", \"global initializer concat\")\n",
        "    io.println(greeting)\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "string_concat_global");

    // Assert
    // assert_native_matches_vm 已断言 VM 与 O0/O2 的退出码与 stdout 一致。
}

#[test]
fn test_native_string_concat_in_closure_env_is_freed_exactly_once() {
    // Arrange：表达式 lambda 捕获一个 **owned** 字符串——创建点必须 retain
    // 环境字段、LoadUpvalue 必须 retain 读出的值。任一处漏 retain，源值释放
    // 后环境字段（或读出值）就悬空，trace 通道会报重复释放或读到毒化字节。
    // S3.4 起环境析构在环境计数归零时 release 字符串字段，字段不再泄漏。
    let source = concat!(
        "use std.assert\n",
        "capture: (t: String) -> String = ((n: Int) => t)(0)\n",
        "main: () -> Void = {\n",
        "    assert.assert(capture(\"a\" + \"b\") == \"ab\", \"owned string captured by a lambda\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    let traces = native_owned_rc_traces(source, "string_concat_env");

    // Assert
    // 两个分配恰好回收两次：拼接对象由持有者的 Drop 释放，环境对象由
    // Drop(Value) 释放、环境里的字符串字段由环境析构释放（逐字段一次）。
    for (index, (alloc, free, live)) in traces.into_iter().enumerate() {
        let optimize = ["O0", "O2"][index];
        assert_eq!(
            alloc, 2,
            "owned string + closure env are the only allocations ({optimize})"
        );
        assert_eq!(
            free, 2,
            "the closure environment and its captured string reference are each released exactly once ({optimize}): alloc={alloc} free={free} live={live}"
        );
        assert_eq!(
            live, 0,
            "no captured reference may stay live after the program ends ({optimize})"
        );
    }
}

#[test]
fn test_native_closure_env_with_two_string_fields_is_released_exactly_once() {
    // Arrange：一个表达式 lambda 同时捕获两个 **owned** 字符串——环境布局里
    // 有两个 String 字段（S3.4 的多字段形态）。环境析构逐字段 release 恰好
    // 一次：漏一个会留下一个 live 引用，释放两次会让 trace 通道以重复释放退出。
    let source = concat!(
        "use std.assert\n",
        "join: (a: String, b: String) -> String = ((n: Int) => a + b)(0)\n",
        "main: () -> Void = {\n",
        "    assert.assert(join(\"a\" + \"b\", \"c\" + \"d\") == \"abcd\", \"two captured strings\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "closure_env_two_strings");

    // Assert
    // 断言 alloc == free、live == 0：两个环境字段各自 release 恰好一次。
}

#[test]
fn test_native_closure_env_scalar_fields_are_not_released() {
    // Arrange：环境布局里 String 与 Int 字段混排——析构只 release String 字段，
    // 标量字段不参与引用计数、不被当作句柄。把 Int 字段当句柄释放会读到一个
    // 非指针值，trace 通道随即崩溃或报错退出。两个创建站点复用同一闭包目标。
    let source = concat!(
        "use std.assert\n",
        "mixed: (a: String, n: Int) -> String = ((m: Int) => { x = n; a })(0)\n",
        "main: () -> Void = {\n",
        "    assert.assert(mixed(\"a\" + \"b\", 1) == \"ab\", \"String field with an Int field\")\n",
        "    assert.assert(mixed(\"c\" + \"d\", 2) == \"cd\", \"second instance\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "closure_env_mixed_fields");

    // Assert
    // 断言 alloc == free、live == 0：每次调用的 String 字段各释放一次，Int 字段不动。
}

#[test]
fn test_native_curry_env_string_field_is_released_with_environment() {
    // Arrange：curry 包装层把 String 形参按值捕获进堆环境（S6.2a），环境析构
    // 在环境计数归零时 release 该字段（S3.4）。实参用 owned 字符串：字面量是
    // immortal，测不出字段回收；owned 字符串的引用计数归零才走 free。两个创建
    // 站点复用同一闭包目标，析构按目标缓存、只发射一次。
    let source = concat!(
        "use std.assert\n",
        "prefix: (p: String) -> (n: Int) -> String = { p }\n",
        "main: () -> Void = {\n",
        "    assert.assert(prefix(\"a\" + \"b\")(0) == \"ab\", \"owned string captured by a curry env\")\n",
        "    assert.assert(prefix(\"c\" + \"d\")(1) == \"cd\", \"second creation site reuses the environment destroyer\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "curry_env_string_field");

    // Assert
    // 断言 alloc == free、live == 0：拼接对象与该环境字段随最后一个引用回收。
}

#[test]
fn test_native_string_concat_local_slot_is_released_exactly_once() {
    // Arrange：owned 字符串落具名槽，在出口块的最后一次使用之后由
    // `Drop(Local)` 释放（S3.3 第一片）。判据是「恰好一次」，不再接受泄漏。
    let source = concat!(
        "use std.io\n",
        "main: () -> Void = {\n",
        "    s = \"a\" + \"b\"\n",
        "    io.println(s)\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "string_concat_local_release");

    // Assert
    // alloc == free == 1、live == 0，且 VM/O0/O2 的退出码与 stdout 一致。
}

#[test]
fn test_native_local_slot_in_loop_body_is_released_each_iteration() {
    // Arrange：#614 把 for/while 体内局部槽的释放点放在当次迭代作用域出口；
    // 三轮回合各分配一次、各释放一次，不再泄漏。
    let source = concat!(
        "use std.io\n",
        "main: () -> Void = {\n",
        "    mut i = 0\n",
        "    while i < 3 {\n",
        "        s = \"a\" + \"b\"\n",
        "        io.println(s)\n",
        "        i = i + 1\n",
        "    }\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "loop_local_release");

    // Assert
    // alloc == free == 3、live == 0：每轮局部槽恰好回收一次。
}

#[test]
fn test_native_local_slot_released_at_scope_exit_after_all_reads() {
    // Arrange：#614 的释放点在作用域出口，两次读都在 Drop 之前；释放/写零
    // 不得影响第二次读。
    let source = concat!(
        "use std.assert\n",
        "use std.string\n",
        "main: () -> Void = {\n",
        "    s = \"a\" + \"b\"\n",
        "    assert.assert(string.len(s) == 2, \"first use\")\n",
        "    assert.assert(string.len(s) == 2, \"second use\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "local_release_after_reads");

    // Assert
    // alloc == free == 1、live == 0，且两次读都在释放点之前。
}

#[test]
fn test_native_reassigned_string_local_releases_previous_value() {
    // Arrange：局部 String 槽两次重赋值。旧值必须在覆写前释放；终值由作用域
    // 出口的 Drop(Local) 回收，VM 与 O0/O2 的 stdout 仍逐字节一致。
    let source = concat!(
        "use std.io\n",
        "main: () -> Void = {\n",
        "    mut s = \"a\" + \"b\"\n",
        "    s = s + \"c\"\n",
        "    s = s + \"d\"\n",
        "    io.println(s)\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "reassigned_string_local");

    // Assert
    // alloc == free == 3、live == 0：三个拼接结果各释放一次。
}

#[test]
fn test_native_reassigned_vec_local_releases_previous_value() {
    // Arrange：局部 Vec 槽被新列表覆写；容器句柄与旧数据区都必须在写前释放。
    let source = concat!(
        "use std.io\n",
        "main: () -> Void = {\n",
        "    mut xs = [1, 2]\n",
        "    xs = [3, 4, 5]\n",
        "    io.println(xs[0])\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "reassigned_vec_local");

    // Assert
    // alloc == free == 2、live == 0，且 VM/O0/O2 的退出码与 stdout 一致。
}

#[test]
fn test_native_string_literal_local_slot_is_not_zeroed() {
    // Arrange：字面量槽在第一次消费之后有一条 `Drop(Local)`，但同块后面又读。
    // 字面量的 release 是 immortal 空转，但**写零**会改变行为：第二个断言
    // 会读到空串。判据钉住「写零只发生在释放点」。
    let source = concat!(
        "use std.assert\n",
        "use std.string\n",
        "main: () -> Void = {\n",
        "    s = \"héllo\"\n",
        "    assert.assert(string.len(s) == 5, \"len counts code points, not bytes\")\n",
        "    assert.assert(s == \"héllo\", \"literal slot stays readable\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "literal_local_not_zeroed");

    // Assert
    // assert_native_matches_vm 已断言 VM 与 O0/O2 的退出码与 stdout 一致。
}

/// 合成 IR：owned 字符串在**拷贝**与**借用返回**之后的生命周期。
///
/// 真实 Driver 的 `Ret` 操作数恒为临时值（`Load` 产出的新值，拷贝点已
/// retain），所以「拷贝后先释放源」（R2）与「借用操作数作 Ret」（R3 的
/// Shared 分支）两条形态只能由合成 IR 钉住：
///
/// - `Move` 之后 `Drop` 源值，拷贝必须仍然有效；
/// - callee 把借用的形参交回调用方时必须先 retain 再交出，否则两边共享同一个
///   引用，两次 Drop 会把缓冲区释放两次；
/// - 末尾两处 `Drop` 恰好回收一次（alloc == free == 1）。
fn string_copy_module() -> ModuleIR {
    let caller = FunctionIR {
        name: "copy_string".to_string(),
        def: None,
        params: vec![],
        return_type: yaoxiang::frontend::core::sema::MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Add {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        lhs: Operand::Const(ConstValue::String("a".to_string())),
                        rhs: Operand::Const(ConstValue::String("b".to_string())),
                        span: Span::dummy(),
                    },
                    Instruction::Move {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                        src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(2))),
                        func: Operand::Const(ConstValue::String("return_borrowed".to_string())),
                        args: vec![Operand::Value(yaoxiang::middle::ir::ir::ValueId(1))],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Load {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(3)),
                        src: Operand::Const(ConstValue::String("ab".to_string())),
                        span: Span::dummy(),
                    },
                    Instruction::Eq {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(4)),
                        lhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
                        rhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(3)),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![
                            Operand::Value(yaoxiang::middle::ir::ir::ValueId(4)),
                            Operand::Const(ConstValue::String(
                                "string buffer survives a copy and a borrowed return".to_string(),
                            )),
                        ],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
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
                string_value_info(0),
                string_value_info(0),
                string_value_info(0),
                string_value_info(0),
                bool_value_info(0),
            ],
            value_slots: vec![],
        },
    };
    let borrowed = FunctionIR {
        name: "return_borrowed".to_string(),
        def: None,
        params: vec![yaoxiang::frontend::core::sema::MonoType::Generic {
            name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
                .expect("String is a valid bare type name"),
            args: Vec::new(),
        }],
        return_type: yaoxiang::frontend::core::sema::MonoType::Generic {
            name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
                .expect("String is a valid bare type name"),
            args: Vec::new(),
        },
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    // 形参绑定是借用（不 retain）。
                    Instruction::Load {
                        dst: Operand::Local(0),
                        src: Operand::Arg(0),
                        span: Span::dummy(),
                    },
                    // 借用操作数作返回：Shared 口径下是复制（发射层 retain 后交出）。
                    Instruction::Ret {
                        value: Some(Operand::Local(0)),
                        span: Span::dummy(),
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![LocalSlot::temp(
                yaoxiang::frontend::core::sema::MonoType::Generic {
                    name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
                        .expect("String is a valid bare type name"),
                    args: Vec::new(),
                },
            )],
            values: vec![],
            value_slots: vec![],
        },
    };
    ModuleIR {
        entry_function: Some("copy_string".to_string()),
        functions: vec![caller, borrowed],
        ..ModuleIR::default()
    }
}

#[test]
fn test_native_string_copy_and_borrowed_return_survive_release() {
    // Arrange：合成 IR 钉住 R2/R3 的两条字符串分支（形态说明见 string_copy_module）。
    let module = string_copy_module();

    // Act
    for (index, optimize) in [false, true].into_iter().enumerate() {
        let (_dir, executable) = build_synthetic(&module, "string_copy", optimize);
        let output = run_native_with_rc_trace(&executable);

        // Assert
        let stage = ["O0", "O2"][index];
        assert!(
            output.status.success(),
            "synthetic string copy fixture failed ({stage}): {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let trace = parse_rc_trace(&output.stderr);
        assert_eq!(
            trace.alloc, 1,
            "exactly one owned string is allocated ({stage})"
        );
        assert_eq!(
            trace.free, 1,
            "the string is released exactly once after every holder is dropped ({stage}): alloc={} free={} live={}",
            trace.alloc, trace.free, trace.live
        );
        assert_eq!(
            trace.live, 0,
            "no string may stay live after the program ends ({stage})"
        );
    }
}
