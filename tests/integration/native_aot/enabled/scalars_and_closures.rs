//! 标量运算、位移、全局与闭包环境测试（自 native_aot.rs 拆分）

use super::*;

#[test]
fn test_native_int_bitwise_matches_vm() {
    // Arrange：And/Or/Xor 覆盖负数、大数、0 与 -1（二进制补码按位语义）。
    let source = concat!(
        "use std.assert\n",
        "band: (a: Int, b: Int) -> Int = (a, b) => a & b\n",
        "bor: (a: Int, b: Int) -> Int = (a, b) => a | b\n",
        "bxor: (a: Int, b: Int) -> Int = (a, b) => a ^ b\n",
        "main: () -> Void = {\n",
        "    assert.assert(band(6, 2) == 2, \"and keeps the shared bits\")\n",
        "    assert.assert(bor(6, 2) == 6, \"or unions the bits\")\n",
        "    assert.assert(bxor(6, 2) == 4, \"xor keeps the differing bits\")\n",
        "    assert.assert(band(-1, 255) == 255, \"and with -1 keeps the low byte\")\n",
        "    assert.assert(bor(0, -1) == -1, \"or with -1 fills every bit\")\n",
        "    assert.assert(bxor(-1, 255) == -256, \"xor with -1 complements\")\n",
        "    assert.assert(band(-8, -4) == -8, \"and of two negatives\")\n",
        "    assert.assert(bor(-8, 7) == -1, \"or of two negatives fills every bit\")\n",
        "    assert.assert(bxor(0, 0) == 0, \"xor of zeros is zero\")\n",
        "    assert.assert(band(4611686018427387904, 4611686018427387904) == 4611686018427387904, \"and of a large power of two\")\n",
        "    assert.assert(bxor(4611686018427387904, 1) == 4611686018427387905, \"xor keeps the large bit\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "int_bitwise");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_shift_left_matches_vm() {
    // Arrange：左移覆盖 0/1/63 位移量与负数 lhs；值溢出不是错误（位被移出）。
    let source = concat!(
        "use std.assert\n",
        "shl: (a: Int, n: Int) -> Int = (a, n) => a << n\n",
        "shr: (a: Int, n: Int) -> Int = (a, n) => a >> n\n",
        "main: () -> Void = {\n",
        "    assert.assert(shl(1, 0) == 1, \"shift by zero keeps the value\")\n",
        "    assert.assert(shl(1, 1) == 2, \"shift by one doubles\")\n",
        "    assert.assert(shl(1, 63) < 0, \"the top bit becomes the sign bit\")\n",
        "    assert.assert(shr(shl(1, 63), 63) == -1, \"arithmetic shift sees the sign bit\")\n",
        "    assert.assert(shl(-1, 1) == -2, \"negative lhs shifts its bits\")\n",
        "    assert.assert(shl(-5, 2) == -20, \"negative lhs by two\")\n",
        "    assert.assert(shl(12344, 63) == 0, \"an even lhs loses every bit at 63\")\n",
        "    assert.assert(shl(0, 63) == 0, \"zero stays zero\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "shift_left");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_shift_right_matches_vm() {
    // Arrange：右移覆盖 0/1/63 位移量与负数 lhs。`>>` 是有符号算术右移：
    // 前端降到 `Sar`，AOT 发 `ashr`，负数的符号位保持。
    let source = concat!(
        "use std.assert\n",
        "shr: (a: Int, n: Int) -> Int = (a, n) => a >> n\n",
        "min_value: () -> Int = () => 0 - 9223372036854775807 - 1\n",
        "main: () -> Void = {\n",
        "    assert.assert(shr(1024, 0) == 1024, \"shift by zero keeps the value\")\n",
        "    assert.assert(shr(1024, 1) == 512, \"positive lhs halves\")\n",
        "    assert.assert(shr(1024, 63) == 0, \"every set bit leaves at 63\")\n",
        "    assert.assert(shr(-8, 1) == -4, \"negative lhs keeps the sign bit\")\n",
        "    assert.assert(shr(-1, 63) == -1, \"negative one stays negative one\")\n",
        "    assert.assert(shr(min_value(), 63) == -1, \"the sign bit reaches every position\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "shift_right");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_shift_out_of_range_matches_vm_diagnostic() {
    // Arrange：位移量 64 与 -1 越界；VM 报 E6007 并带移位语句的源码位置，
    // AOT 必须同码同位置失败，而不是静默 wrap。
    for (amount, stem) in [("64", "shift_64"), ("-1", "shift_neg1")] {
        let dir = TempDir::new().expect("shift out of range tempdir");
        let source_path = dir.path().join(format!("{stem}.yx"));
        let o0_path = dir.path().join(format!("{stem}_o0"));
        let o2_path = dir.path().join(format!("{stem}_o2"));
        let source = concat!(
            "use std.assert\n",
            "shl: (a: Int, n: Int) -> Int = (a, n) => a << n\n",
            "main: () -> Void = {\n",
            "    assert.assert(shl(1, AMOUNT) == 0)\n",
            "}\n",
            "main()\n",
        )
        .replace("AMOUNT", amount);
        std::fs::write(&source_path, source).expect("write shift out of range fixture");

        // Act
        build_native_with_options(&source_path, &o0_path, false, false)
            .unwrap_or_else(|e| panic!("build {stem} O0: {e:#}"));
        build_native_with_options(&source_path, &o2_path, false, true)
            .unwrap_or_else(|e| panic!("build {stem} O2: {e:#}"));
        let vm = Command::new(test_yx_bin())
            .arg("run")
            .arg(&source_path)
            .output()
            .expect("run VM shift out of range fixture");

        // Assert
        assert_eq!(
            vm.status.code(),
            Some(1),
            "VM {stem} exit: {}",
            String::from_utf8_lossy(&vm.stderr)
        );
        assert_diagnostic(&vm.stderr, "E6007", &source_path, 3);
        let vm_line = diagnostic_line(&vm.stderr, &source_path)
            .unwrap_or_else(|| panic!("VM {stem} diagnostic must carry a line"));
        for (optimize, path) in [("O0", &o0_path), ("O2", &o2_path)] {
            let native = run_native(path);
            assert_eq!(
                native.status.code(),
                Some(1),
                "native {optimize} {stem} exit: {}",
                String::from_utf8_lossy(&native.stderr)
            );
            // 位置必须与 VM 逐项一致：诊断位置来自前端 span，不由后端另定。
            assert_diagnostic(&native.stderr, "E6007", &source_path, vm_line);
        }
    }
}

#[test]
fn test_native_shift_amount_truncates_like_vm() {
    // Arrange：VM 以位移量的 u32 截断值判定范围，因此 2^32 等价于 0、
    // 2^32+1 等价于 1。AOT 必须按同一口径发射，不能直接拿 i64 与 64 比较。
    let source = concat!(
        "use std.assert\n",
        "shr: (a: Int, n: Int) -> Int = (a, n) => a >> n\n",
        "main: () -> Void = {\n",
        "    assert.assert(shr(1024, 4294967296) == 1024, \"amount 2^32 behaves like 0\")\n",
        "    assert.assert(shr(1024, 4294967297) == 512, \"amount 2^32+1 behaves like 1\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "shift_amount_truncate");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

/// 合成 IR：单条右移指令 + 与 `expected` 的相等断言，不通过就以 E6005 退出。
/// `arithmetic` 选变体：`true` = `Sar`（`>>` 的 lowering 目标，算术右移），
/// `false` = `Shr`（逻辑右移，前端今天不产出）。两条变体对同一负数必须给出
/// 不同结果，这是本判据的区分点。
fn right_shift_probe_module(
    arithmetic: bool,
    expected: i128,
) -> ModuleIR {
    let target = if arithmetic { "sar_probe" } else { "shr_probe" };
    let shift = if arithmetic {
        Instruction::Sar {
            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
            lhs: Operand::Const(ConstValue::Int(-8)),
            rhs: Operand::Const(ConstValue::Int(1)),
            span: Span::dummy(),
        }
    } else {
        Instruction::Shr {
            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
            lhs: Operand::Const(ConstValue::Int(-8)),
            rhs: Operand::Const(ConstValue::Int(1)),
            span: Span::dummy(),
        }
    };
    let function = FunctionIR {
        name: target.to_string(),
        def: None,
        params: vec![],
        return_type: yaoxiang::frontend::core::sema::MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    shift,
                    Instruction::Eq {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                        lhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        rhs: Operand::Const(ConstValue::Int(expected)),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![Operand::Value(yaoxiang::middle::ir::ir::ValueId(1))],
                        def: None,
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
                yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                },
                yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::Bool,
                    debug_name: None,
                    defining_block: 0,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(function);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String(target.to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

fn sar_module() -> ModuleIR {
    right_shift_probe_module(true, -4)
}

fn shr_module() -> ModuleIR {
    right_shift_probe_module(false, 9_223_372_036_854_775_804)
}

#[test]
fn test_native_sar_instruction_uses_arithmetic_shift() {
    // Arrange：合成 IR 固定 Sar 变体；O0 与 O2 都跑，受检移位的守卫在优化下
    // 也不许退化成静默 wrap。
    let module = sar_module();

    // Act & Assert
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "sar_probe", optimize);
        let output = run_native(&executable);
        assert!(
            output.status.success(),
            "Sar must emit the arithmetic right shift (-8 >> 1 == -4) (O{}): {}",
            u8::from(optimize),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn test_native_shr_instruction_uses_logical_shift() {
    // Arrange：合成 IR 固定 Shr 变体（前端不产出），期望逻辑右移的高位补零
    // 结果 0x7FFF_FFFF_FFFF_FFFC；若发射成算术右移会得到 -4 而断言失败。
    let module = shr_module();

    // Act & Assert
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "shr_probe", optimize);
        let output = run_native(&executable);
        assert!(
            output.status.success(),
            "Shr must emit the logical right shift (-8 >>> 1 == 0x7FFF_FFFF_FFFF_FFFC) (O{}): {}",
            u8::from(optimize),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// 合成 IR：Void 全局槽位（模块声明）与 Void 局部槽位的读取。Void 没有 LLVM 形态，
/// 读取按类型物化为 Void——判据是「不依赖缺指针兜底」的那条显式规则。
fn void_slots_module() -> ModuleIR {
    let mut module = ModuleIR::default();
    module.globals.push(GlobalSlot {
        name: "g".to_string(),
        ty: yaoxiang::frontend::core::sema::MonoType::Void,
        index: 0,
    });
    module.functions.push(FunctionIR {
        name: "void_probe".to_string(),
        def: None,
        params: vec![],
        return_type: yaoxiang::frontend::core::sema::MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Store {
                        dst: Operand::Global(0),
                        src: Operand::Const(ConstValue::Void),
                        span: Span::dummy(),
                    },
                    Instruction::Load {
                        dst: Operand::Local(0),
                        src: Operand::Const(ConstValue::Void),
                        span: Span::dummy(),
                    },
                    // 读 Void 全局槽位（旧实现在这里静默返回 Void，现按类型规则物化）。
                    Instruction::Move {
                        dst: Operand::Local(1),
                        src: Operand::Global(0),
                        span: Span::dummy(),
                    },
                    // 读 Void 局部槽位（旧实现的 load_slot 兜底）。
                    Instruction::Move {
                        dst: Operand::Local(2),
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
            locals: vec![
                LocalSlot::temp(yaoxiang::frontend::core::sema::MonoType::Void),
                LocalSlot::temp(yaoxiang::frontend::core::sema::MonoType::Void),
                LocalSlot::temp(yaoxiang::frontend::core::sema::MonoType::Void),
            ],
            values: vec![],
            value_slots: vec![],
        },
    });
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("void_probe".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

/// 合成 IR：已声明 Int 全局槽位的读取（非 Void 槽位必须由 declare_globals 物化）。
fn int_global_module() -> ModuleIR {
    let mut module = ModuleIR::default();
    module.globals.push(GlobalSlot {
        name: "g".to_string(),
        ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
        index: 0,
    });
    module.functions.push(FunctionIR {
        name: "int_global_probe".to_string(),
        def: None,
        params: vec![],
        return_type: yaoxiang::frontend::core::sema::MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Load {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        src: Operand::Global(0),
                        span: Span::dummy(),
                    },
                    Instruction::Eq {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                        lhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        rhs: Operand::Const(ConstValue::Int(7)),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![Operand::Value(yaoxiang::middle::ir::ir::ValueId(1))],
                        def: None,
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
                yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                },
                yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::Bool,
                    debug_name: None,
                    defining_block: 0,
                },
            ],
            value_slots: vec![],
        },
    });
    module.init.push(Instruction::Store {
        dst: Operand::Global(0),
        src: Operand::Const(ConstValue::Int(7)),
        span: Span::dummy(),
    });
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("int_global_probe".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

/// 合成 IR：模块级 String 全局槽的 `Drop(Global)`（S3.4 的发射消费面）。
///
/// 性质：String 全局槽与局部槽同一形态——Drop 读槽值 → release → 写零。写零
/// 之后读该槽得到空串（`{null, 0}`），`__yx_rt_str_eq` 对长度为 0 的两侧
/// 返回相等且不解引用空指针。两条变异各破坏一半：少了 release 时 alloc == 1、
/// free == 0（live == 1）；少了写零时释放后的缓冲区被 trace 通道毒化，记录
/// 长度仍是 2，与空串比较失败。
///
/// 为什么是合成 IR：lower 今天没有 `Drop(Global)` 生产者（零站点），生产端
/// 不在本片；发射层的消费面只能由合成 IR 直接驱动。
fn string_global_drop_module() -> ModuleIR {
    let mut module = ModuleIR::default();
    module.globals.push(GlobalSlot {
        name: "g".to_string(),
        ty: yaoxiang::frontend::core::sema::MonoType::Generic {
            name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
                .expect("String is a valid bare type name"),
            args: Vec::new(),
        },
        index: 0,
    });
    module.functions.push(FunctionIR {
        name: "string_global_drop_probe".to_string(),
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
                    Instruction::Store {
                        dst: Operand::Global(0),
                        src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        span: Span::dummy(),
                    },
                    // 写入点 retain 过一份引用，这里释放源值自己的那一份。
                    Instruction::Drop {
                        src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: Operand::Global(0),
                        span: Span::dummy(),
                    },
                    Instruction::Eq {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                        lhs: Operand::Global(0),
                        rhs: Operand::Const(ConstValue::String(String::new())),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![
                            Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            Operand::Const(ConstValue::String(
                                "a dropped String global reads as the empty string".to_string(),
                            )),
                        ],
                        def: None,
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
            values: vec![string_value_info(0), bool_value_info(0)],
            value_slots: vec![],
        },
    });
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("string_global_drop_probe".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

/// 合成 IR：标量全局槽的 `Drop(Global)` 是 no-op（S3.4）。
///
/// 性质：`Int`/`Bool` 没有对象头，Drop 既不 release 也不改写槽位——Drop 之后
/// 读到的仍是原值。`Float` 全局不在全局边界内（分析层按批次 4.5 的边界拒绝），
/// 与 Int/Bool 同一份类型判定 `owns_heap_object`：标量一律 no-op，不为 Float
/// 另立一条路径。
fn scalar_global_drop_module() -> ModuleIR {
    let mut module = ModuleIR::default();
    module.globals.push(GlobalSlot {
        name: "i".to_string(),
        ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
        index: 0,
    });
    module.globals.push(GlobalSlot {
        name: "b".to_string(),
        ty: yaoxiang::frontend::core::sema::MonoType::Bool,
        index: 1,
    });
    module.functions.push(FunctionIR {
        name: "scalar_global_drop_probe".to_string(),
        def: None,
        params: vec![],
        return_type: yaoxiang::frontend::core::sema::MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Drop {
                        src: Operand::Global(0),
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: Operand::Global(1),
                        span: Span::dummy(),
                    },
                    Instruction::Eq {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        lhs: Operand::Global(0),
                        rhs: Operand::Const(ConstValue::Int(7)),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![
                            Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            Operand::Const(ConstValue::String(
                                "an Int global keeps its value across Drop(Global)".to_string(),
                            )),
                        ],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Eq {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                        lhs: Operand::Global(1),
                        rhs: Operand::Const(ConstValue::Bool(true)),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![
                            Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            Operand::Const(ConstValue::String(
                                "a Bool global keeps its value across Drop(Global)".to_string(),
                            )),
                        ],
                        def: None,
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
            values: vec![bool_value_info(0), bool_value_info(0)],
            value_slots: vec![],
        },
    });
    module.init.push(Instruction::Store {
        dst: Operand::Global(0),
        src: Operand::Const(ConstValue::Int(7)),
        span: Span::dummy(),
    });
    module.init.push(Instruction::Store {
        dst: Operand::Global(1),
        src: Operand::Const(ConstValue::Bool(true)),
        span: Span::dummy(),
    });
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("scalar_global_drop_probe".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

#[test]
fn test_native_void_slot_reads_are_explicit() {
    // Arrange：Void 全局与 Void 局部各读一次；两处都不再有「缺指针 → Void」兜底。
    let module = void_slots_module();

    // Act & Assert
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "void_slots", optimize);
        let output = run_native(&executable);
        assert!(
            output.status.success(),
            "Void slot reads must build and run (O{}): {}",
            u8::from(optimize),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn test_native_declared_int_global_read_is_materialized() {
    // Arrange：已声明 Int 全局由 declare_globals 物化指针，读取必须拿到值而非 Void。
    let module = int_global_module();

    // Act & Assert
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "int_global", optimize);
        let output = run_native(&executable);
        assert!(
            output.status.success(),
            "a declared Int global must read back its stored value (O{}): {}",
            u8::from(optimize),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn test_native_global_string_drop_is_released_and_zeroed() {
    // Arrange：合成 IR——owned 字符串写进模块级 String 全局槽，Drop(Global)
    // 读槽 → release → 写零；随后读该槽与空串比较（槽被写零的直接观察点）。
    let module = string_global_drop_module();

    // Act
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "string_global_drop", optimize);
        let output = run_native_with_rc_trace(&executable);

        // Assert
        assert!(
            output.status.success(),
            "String global Drop(Global) fixture failed (optimize={optimize}): {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let trace = parse_rc_trace(&output.stderr);
        assert_eq!(
            trace.alloc, 1,
            "the owned string written into the global is the only allocation (optimize={optimize})"
        );
        assert_eq!(
            trace.free, 1,
            "Drop(Global) releases the slot's reference exactly once (optimize={optimize}): alloc={} free={} live={}",
            trace.alloc, trace.free, trace.live
        );
        assert_eq!(
            trace.live, 0,
            "the dropped global must not stay live after the program ends (optimize={optimize})"
        );
    }
}

#[test]
fn test_native_global_scalar_drop_is_no_op() {
    // Arrange：合成 IR——Int 与 Bool 全局槽各一条 Drop(Global)：标量没有对象头，
    // Drop 不改写槽位；Drop 之后读到的仍是 init 写入的原值。
    let module = scalar_global_drop_module();

    // Act
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "scalar_global_drop", optimize);
        let output = run_native(&executable);

        // Assert
        assert!(
            output.status.success(),
            "scalar global Drop(Global) must be a no-op (O{}): {}",
            u8::from(optimize),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn test_native_undeclared_global_read_is_rejected() {
    // Arrange：读一个模块从未声明的全局槽位——内部的 verify_ssa 闸门先按槽位
    // 越界点名拒绝，发射层收不到这条读取，也就不可能静默物化 Void。
    let mut module = ModuleIR::default();
    module.functions.push(FunctionIR {
        name: "bad_read".to_string(),
        def: None,
        params: vec![],
        return_type: yaoxiang::frontend::core::sema::MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Load {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        src: Operand::Global(3),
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
            values: vec![yaoxiang::middle::ir::ir::ValueInfo {
                ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
                debug_name: None,
                defining_block: 0,
            }],
            value_slots: vec![],
        },
    });
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("bad_read".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    let dir = TempDir::new().expect("undeclared global tempdir");
    let source = dir.path().join("undeclared_global.yx");
    let executable = dir.path().join("undeclared_global");

    // Act
    let error =
        compile_ir_to_executable(&module, &source.display().to_string(), &executable, false)
            .expect_err("a read of an undeclared global slot must be rejected");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("global 槽位 3"),
        "rejection must name the undeclared slot: {detail}"
    );
    assert!(
        !executable.exists(),
        "rejected build must not write a native artifact"
    );
}

#[test]
fn test_native_non_capturing_closure_matches_vm() {
    // Arrange：非捕获闭包的四条路径——作实参、嵌套调用、Int/Bool/String/Void 四种
    // 签名、以及闭包结果参与 stdout。值形状是 `{fnptr, envptr=null}`，调用走间接调用。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "\n",
        "apply_int: (h_int: (Int) -> Int, value_int: Int) -> Int = (h_int, value_int) => h_int(value_int)\n",
        "apply_bool: (h_bool: (Int, Int) -> Bool, lhs_int: Int, rhs_int: Int) -> Bool = (h_bool, lhs_int, rhs_int) => h_bool(lhs_int, rhs_int)\n",
        "apply_str: (h_str: (String) -> String) -> String = (h_str) => h_str(\"x\")\n",
        "twice: (h_twice: (Int) -> Int, seed_int: Int) -> Int = (h_twice, seed_int) => h_twice(h_twice(seed_int))\n",
        "run_void: (h_void: (Int) -> Void, arg_int: Int) -> Void = (h_void, arg_int) => h_void(arg_int)\n",
        "\n",
        "main: () -> Void = {\n",
        "    assert.assert(apply_int((x) => x - 1, 10) == 9, \"int closure\")\n",
        "    assert.assert(apply_bool((a, b) => a < b, 1, 2), \"bool closure\")\n",
        "    assert.assert(apply_str((s) => s) == \"x\", \"string closure\")\n",
        "    assert.assert(twice((n) => n + 1, 3) == 5, \"nested closure calls\")\n",
        "    run_void((v) => { }, 5)\n",
        "    io.println(apply_int((x) => x * 3, 14))\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "closure_non_capturing");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout（末行 `42`）。
}

#[test]
fn test_native_local_lambda_binding_matches_vm() {
    // Arrange：局部 lambda 绑定后再调用——#599 后 lower 保留 Fn 类型、降 CallDyn，
    // 值先落具名局部槽，再 Load 成函数值调用。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    f = (x: Int) => x + 1\n",
        "    assert.assert(f(2) == 3, \"local lambda binding\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "closure_local_binding");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_returned_closure_matches_vm() {
    // Arrange：返回闭包——#600 后闭包体最后表达式有确定类型，make() 返回 Fn，
    // 调用链 make()(2) 走 CallDyn。
    let source = concat!(
        "use std.assert\n",
        "make: () -> (Int) -> Int = { (x) => x + 1 }\n",
        "main: () -> Void = {\n",
        "    assert.assert(make()(2) == 3, \"returned closure\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "closure_returned");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_same_named_fn_params_match_vm() {
    // Arrange：两个函数都用同名 h、签名不同——#601 后 local 类型按绑定身份，
    // CallDyn 各自核对 Fn{[Int],Int} / Fn{[String],[String]}。
    let source = concat!(
        "use std.assert\n",
        "apply_int: (h: (Int) -> Int, n: Int) -> Int = (h, n) => h(n)\n",
        "apply_str: (h: (String) -> String, s: String) -> String = (h, s) => h(s)\n",
        "main: () -> Void = {\n",
        "    assert.assert(apply_int((x) => x + 1, 2) == 3, \"same name int\")\n",
        "    assert.assert(apply_str((s) => s, \"x\") == \"x\", \"same name str\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "closure_same_named_fn_params");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_float_return_and_closure_same_module_matches_vm() {
    // Arrange：#609 的最小形态——同一模块里既有 Float 返回位函数，又有闭包体。
    // 修复前 L3 值表按同名形参串型（fdiv 的 x 与闭包形参同名），AOT 按
    // ValueId 类型不符带位置拒绝；修复后值表与指令结果一致，可直接编译。
    let source = concat!(
        "use std.assert\n",
        "fdiv: (x: Float) -> Float = { x / 2.0 }\n",
        "main: () -> Void = {\n",
        "    bump: (Int) -> Int = (x) => x + 1\n",
        "    assert.assert(fdiv(4.0) == 2.0, \"float function in same module\")\n",
        "    assert.assert(bump(1) == 2, \"closure in same module\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "float_return_and_closure");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_curry_env_matches_vm() {
    // Arrange：curry 生成的非空 env——包装层把本层形参按值拷贝进堆环境，
    // 闭包层经隐藏 env 指针铺帧前段（env 槽在前、IR 形参在后）并读捕获值。
    // 覆盖 Int/String/Bool/Float 四种 env 字段、三层 curry、部分应用、
    // 两个实例互不串味、curry 值作实参，以及 stdout 逐字节一致。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "use std.string\n",
        "\n",
        "add: (a: Int) -> (b: Int) -> Int = { a + b }\n",
        "graded: (a: Int) -> (b: Int) -> (c: Int) -> Int = { a * 100 + b * 10 + c }\n",
        "prefix: (p: String) -> (n: Int) -> String = { p }\n",
        "gate: (f: Bool) -> (x: Bool) -> Bool = { f }\n",
        "bump: (h: (Int) -> Int, x: Int) -> Int = (h, x) => h(x)\n",
        "\n",
        "main: () -> Void = {\n",
        "    assert.assert(add(10)(10) == 20, \"curried f(10)(10) == 20\")\n",
        "    add5 = add(5)\n",
        "    add7 = add(7)\n",
        "    assert.assert(add5(1) == 6, \"first curry instance keeps its own env\")\n",
        "    assert.assert(add7(1) == 8, \"second curry instance keeps its own env\")\n",
        "    assert.assert(add5(add7(1)) == 13, \"two instances compose\")\n",
        "    assert.assert(graded(1)(2)(3) == 123, \"three-layer curry\")\n",
        "    partial = graded(1)(2)\n",
        "    assert.assert(partial(9) == 129, \"partial application keeps both captured layers\")\n",
        "    assert.assert(prefix(\"hi\")(0) == \"hi\", \"String env round trip\")\n",
        "    assert.assert(string.len(prefix(\"abc\")(7)) == 3, \"String env keeps its byte length\")\n",
        "    assert.assert(gate(true)(false), \"Bool env true\")\n",
        "    assert.assert(!gate(false)(true), \"Bool env false\")\n",
        "    assert.assert(bump(add(10), 5) == 15, \"curry value passed as an argument\")\n",
        "    io.println(add5(2))\n",
        "    io.println(add7(2))\n",
        "    io.println(graded(9)(8)(7))\n",
        "    io.println(string.len(prefix(\"hello\")(1)))\n",
        "}\n",
        "main()\n",
    );

    // Float 的 env 字段单独一个模块，隔离 env 字段判据；同模块形态由
    // `test_native_float_return_and_closure_same_module_matches_vm` 覆盖（#609）。
    let float_source = concat!(
        "use std.assert\n",
        "use std.string\n",
        "half: (d: Float) -> (x: Float) -> Float = { x / d }\n",
        "main: () -> Void = {\n",
        "    assert.assert(half(2.0)(3.0) == 1.5, \"Float env\")\n",
        "    assert.assert(half(4.0)(10.0) == 2.5, \"Float env second instance\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "curry_env");
    assert_native_matches_vm(float_source, "curry_float_env");

    // Assert
    // 两次比对都已覆盖 VM 与 O0/O2 的退出码与 stdout：第一个模块的末四行是
    // 7 / 9 / 987 / 5（两个 curry 实例各自的环境互不串味），第二个模块无输出。
}

#[test]
fn test_native_curry_env_is_freed_when_closure_dies() {
    // Arrange：直接调用形态——包装层创建 env（refcount = 1）→ Ret 转移 →
    // 调用方 Call 的 dst 收养 → 最后一次使用后的 Drop 释放。VM/O0/O2 的
    // 退出码与 stdout 仍逐项一致，且 alloc == free。
    let source = concat!(
        "use std.assert\n",
        "add: (a: Int) -> (b: Int) -> Int = { a + b }\n",
        "main: () -> Void = {\n",
        "    assert.assert(add(10)(10) == 20, \"direct curried call\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_release(source, "curry_env_release_direct");

    // Assert
    // assert_native_rc_release 已断言 VM/O0/O2 一致与 alloc == free == 1。
}

#[test]
fn test_native_curry_env_without_string_fields_is_not_released_extra() {
    // Arrange：同一程序里既有 Int-only 环境、又有 String 字段环境。前者没有
    // 字段要 release（环境登记 null 析构），后者的析构恰好释放一个字符串。
    // 若 Int 环境也走字段释放，或析构被调用两次，trace 通道会以重复释放 /
    // 释放已释放对象的非零退出码结束。
    let source = concat!(
        "use std.assert\n",
        "add: (a: Int) -> (b: Int) -> Int = { a + b }\n",
        "prefix: (p: String) -> (n: Int) -> String = { p }\n",
        "main: () -> Void = {\n",
        "    assert.assert(add(10)(10) == 20, \"Int-only environment\")\n",
        "    assert.assert(prefix(\"a\" + \"b\")(0) == \"ab\", \"String-field environment\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "curry_env_without_string_fields");

    // Assert
    // 断言 alloc == free、live == 0：Int 环境的标量字段不参与计数。
}

#[test]
fn test_native_curry_env_passed_as_argument_is_not_freed_by_callee() {
    // Arrange：实参借用——callee 的形参绑定（`Load Local <- Arg`）不 retain，
    // callee 内 Load 一次 retain、Drop 一次 release；caller 在调用后 Drop 自己
    // 的引用，env 恰好回收一次。若形参绑定也 retain，caller 释放后仍留一份引用
    // → 计数不归零、alloc > free。
    let source = concat!(
        "use std.assert\n",
        "add: (a: Int) -> (b: Int) -> Int = { a + b }\n",
        "bump: (h: (Int) -> Int, x: Int) -> Int = (h, x) => h(x)\n",
        "main: () -> Void = {\n",
        "    assert.assert(bump(add(10), 5) == 15, \"curry value passed as an argument\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_release(source, "curry_env_release_argument");

    // Assert
    // assert_native_rc_release 已断言 VM/O0/O2 一致与 alloc == free。
}

#[test]
fn test_native_curry_env_copy_keeps_environment_alive() {
    // Arrange：合成 IR（R2 的拷贝点）——`Move` 之后先 `Drop` 源值，再调用
    // 拷贝：缺少 retain 时拷贝变成悬空句柄（trace 通道报重复释放，或读到已
    // 毒化的环境字段而断言失败）；末尾 `Drop` 拷贝恰好回收一次。
    let module = closure_copy_module();

    // Act
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "closure_copy", optimize);
        let output = run_native_with_rc_trace(&executable);

        // Assert
        assert!(
            output.status.success(),
            "closure copy fixture failed (optimize={optimize}): {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let trace = parse_rc_trace(&output.stderr);
        assert_eq!(
            trace.alloc, 1,
            "exactly one environment is created (optimize={optimize})"
        );
        assert_eq!(
            trace.free, 1,
            "the copy owns the last reference and releases it exactly once (optimize={optimize})"
        );
        assert_eq!(
            trace.live, 0,
            "the environment must not stay live after the program ends (optimize={optimize})"
        );
    }
}

#[test]
fn test_native_closure_env_copy_releases_fields_with_last_reference() {
    // Arrange：合成 IR——字符串字段随环境拷贝转移，源字符串与源闭包先被释放，
    // 拷贝仍能读到捕获值；最后一个环境引用释放时析构回收字段。
    let module = closure_string_env_copy_module();

    // Act
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "closure_string_env_copy", optimize);
        let output = run_native_with_rc_trace(&executable);

        // Assert
        assert!(
            output.status.success(),
            "closure string env copy fixture failed (optimize={optimize}): {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let trace = parse_rc_trace(&output.stderr);
        assert_eq!(
            trace.alloc, 2,
            "one owned string + one environment are created (optimize={optimize})"
        );
        assert_eq!(
            trace.free, 2,
            "the captured field is released with the last environment reference (optimize={optimize}): alloc={} free={} live={}",
            trace.alloc, trace.free, trace.live
        );
        assert_eq!(
            trace.live, 0,
            "the captured field must not stay live after the program ends (optimize={optimize})"
        );
    }
}

/// 合成 IR：Closure 型 Phi 的边拷贝（R2）与边 retain 的发射位置。
///
/// 性质：`Phi` 的 incoming 是前驱出口的一次**拷贝**，带对象头的值必须在边上取走
/// 一个引用；这条 retain 属于前驱块，必须排在**终结指令之前**——LLVM 不允许基本块
/// 在终结指令之后再出现指令，排在之后会让整个模块 `verify` 失败。合并值与源定义
/// 是两个独立的持有者，各 `Drop` 一次后计数归零。
///
/// 为什么必须成立：与实现选择无关——基本块形态与「每个持有者恰好 release 一次」
/// 都由 `Phi` 的边语义直接推出。两个变异各自破坏其中一条：retain 落到终结指令
/// 之后 → 模块非法；删掉边 retain → 合并值的 `Drop` 释放了源定义仍持有的引用，
/// 源定义的 `Drop` 变成重复释放（trace 通道报错退出）。
///
/// 为什么这是最便宜的观察点：真实 Driver 不生产 Closure 型 Phi（闭包值要么落
/// 局部槽、要么作为实参/返回值转移），这条路径只能由合成 IR 制造；合成 IR 直接
/// 驱动 `compile_ir_to_executable`，把判据钉在 L4 的发射顺序与运行时记账上。
fn closure_phi_module() -> ModuleIR {
    let closure_type = || yaoxiang::frontend::core::sema::MonoType::Fn {
        params: vec![],
        return_type: Box::new(yaoxiang::frontend::core::sema::MonoType::Int(64)),
    };
    let layer = FunctionIR {
        name: "phi_layer".to_string(),
        def: None,
        params: vec![],
        return_type: yaoxiang::frontend::core::sema::MonoType::Int(64),
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::LoadUpvalue {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        upvalue_idx: 0,
                        span: Span::dummy(),
                    },
                    Instruction::Ret {
                        value: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
                        span: Span::dummy(),
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![LocalSlot::temp(
                yaoxiang::frontend::core::sema::MonoType::Int(64),
            )],
            values: vec![yaoxiang::middle::ir::ir::ValueInfo {
                ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
                debug_name: None,
                defining_block: 0,
            }],
            value_slots: vec![],
        },
    };
    // 块布局：0 建闭包后按条件分两条边，1/2 只落边，3 汇合并释放。
    // `Jmp`/`JmpIfNot` 的 target 是展平指令下标：块 2 的首条指令是第 3 条，
    // 块 3 的首条指令是第 4 条。
    let function = FunctionIR {
        name: "phi_closure".to_string(),
        def: None,
        params: vec![yaoxiang::frontend::core::sema::MonoType::Bool],
        return_type: yaoxiang::frontend::core::sema::MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::MakeClosure {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            func: "phi_layer".to_string(),
                            def: None,
                            env: vec![Operand::Const(ConstValue::Int(7))],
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
                    instructions: vec![Instruction::Jmp {
                        target: 4,
                        span: Span::dummy(),
                    }],
                    successors: vec![3],
                },
                BasicBlock {
                    label: 2,
                    instructions: vec![Instruction::Jmp {
                        target: 4,
                        span: Span::dummy(),
                    }],
                    successors: vec![3],
                },
                BasicBlock {
                    label: 3,
                    instructions: vec![
                        Instruction::Phi {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            incoming: vec![
                                (1, Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
                                (2, Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
                            ],
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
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
                yaoxiang::middle::ir::ir::ValueInfo {
                    ty: closure_type(),
                    debug_name: None,
                    defining_block: 0,
                },
                yaoxiang::middle::ir::ir::ValueInfo {
                    ty: closure_type(),
                    debug_name: None,
                    defining_block: 3,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(function);
    module.functions.push(layer);
    // 两条 incoming 各走一次：一次走块 1 的边，一次走块 2 的边。
    for arm in [true, false] {
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("phi_closure".to_string())),
            args: vec![Operand::Const(ConstValue::Bool(arm))],
            def: None,
            span: Span::dummy(),
        });
    }
    module
}

#[test]
fn test_native_closure_phi_edge_retain_is_released_exactly_once() {
    // Arrange：每次调用分配一个环境；边 retain 让合并值持有第二份引用，
    // 合并值与源定义各 Drop 一次，两次调用合计 alloc = free = 2、live = 0。
    let module = closure_phi_module();

    // Act
    for optimize in [false, true] {
        let (_dir, executable) = build_synthetic(&module, "closure_phi", optimize);
        let output = run_native_with_rc_trace(&executable);

        // Assert
        let stage = if optimize { "O2" } else { "O0" };
        assert!(
            output.status.success(),
            "closure Phi fixture must run ({stage}); a missing edge retain turns the \
             source definition's Drop into a double release: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let trace = parse_rc_trace(&output.stderr);
        assert_eq!(
            trace.alloc, 2,
            "each call allocates exactly one closure environment ({stage}): \
             alloc={} free={} live={}",
            trace.alloc, trace.free, trace.live
        );
        assert_eq!(
            trace.free, 2,
            "the edge copy and the source definition release the environment exactly \
             once each ({stage}): alloc={} free={} live={}",
            trace.alloc, trace.free, trace.live
        );
        assert_eq!(
            trace.live, 0,
            "no closure environment may stay live after the program ends ({stage}): \
             alloc={} free={} live={}",
            trace.alloc, trace.free, trace.live
        );
    }
}
