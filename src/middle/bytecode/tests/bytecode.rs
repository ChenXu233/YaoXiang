//! Bytecode IR unit tests (RFC-009 v9 Borrow/Release token opcodes)
//!
//! Covers:
//! - Instruction size calculations
//! - Register and label Display formatting
//! - Borrow/Release opcode and size mapping
//! - Borrow/Release round-trip encode-decode via `build_and_decode`
//! - 解码保真：Ref / Struct 型不被塌缩（type_table 原样搬运，6.2.2）

use crate::frontend::core::sema::MonoType;
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::mono::{Shape, StructBody};
use crate::middle::bytecode::file::BytecodeInstruction;
use crate::middle::bytecode::opcode;
use crate::middle::bytecode::{BytecodeInstr, BytecodeModule, Label, Reg};
use std::collections::HashMap;
use std::sync::Arc;

// -- 辅助函数与测试数据表（规则 5.3：辅助函数集中在文件顶部）--

/// Helper: build a minimal BytecodeFile with one function containing
/// the given raw BytecodeInstructions, then decode via `From<BytecodeFile>`.
fn build_and_decode(instrs: Vec<BytecodeInstruction>) -> BytecodeModule {
    build_and_decode_typed(instrs, vec![], MonoType::Void, vec![])
}

/// Helper: 同上，但函数签名与类型表由调用方给定。
///
/// 6.2 载体统一：`BytecodeFile` 与 `BytecodeModule` 两侧同为 `MonoType`，
/// 解码必须原样搬运（历史上经有损桥重建，Ref/Struct/Generic 会塌成 Void）。
fn build_and_decode_typed(
    instrs: Vec<BytecodeInstruction>,
    params: Vec<MonoType>,
    return_type: MonoType,
    type_table: Vec<MonoType>,
) -> BytecodeModule {
    use crate::middle::bytecode::file as bcfile;
    let func = bcfile::FunctionCode {
        name: "test_fn".to_string(),
        params,
        return_type,
        instructions: instrs,
        local_count: 0,
        upvalue_count: 0,
        local_names: HashMap::new(),
        debug_map: std::collections::HashMap::new(),
    };
    let file = bcfile::BytecodeFile {
        header: bcfile::FileHeader::default(),
        type_table,
        const_pool: vec![],
        code_section: bcfile::CodeSection {
            functions: vec![func],
        },
        vtables: vec![],
        globals: vec![],
        debug_section: None,
    };
    BytecodeModule::from(file)
}

/// Helper: Point 结构体类型（字段 x/y: i64）——解码保真测试夹具。
fn point_struct_type() -> MonoType {
    MonoType::Struct(crate::frontend::core::sema::StructType::new(
        Nominal::flat(AsRef::<str>::as_ref(&("Point")))
            .expect("type name must be bare and non-empty"),
        Vec::new(),
        Arc::new(StructBody::new(
            Vec::new(),
            vec![
                crate::frontend::core::types::mono::StructFieldInfo {
                    name: "x".to_string(),
                    ty: MonoType::Int(64),
                    quantity: None,
                    is_mut: false,
                    has_default: false,
                },
                crate::frontend::core::types::mono::StructFieldInfo {
                    name: "y".to_string(),
                    ty: MonoType::Int(64),
                    quantity: None,
                    is_mut: false,
                    has_default: false,
                },
            ],
            HashMap::new(),
            vec![],
        )),
        Shape::Synthetic,
    ))
}

/// Helper: assert that the single decoded instruction is `Borrow`
/// with the expected `dst`, `src`, and `mutable` fields.
fn assert_borrow_instr(
    instr: &BytecodeInstr,
    expected_dst: Reg,
    expected_src: Reg,
    expected_mutable: bool,
) {
    match instr {
        BytecodeInstr::Borrow { dst, src, mutable } => {
            assert_eq!(
                *dst, expected_dst,
                "Borrow dst should be {:?}",
                expected_dst
            );
            assert_eq!(
                *src, expected_src,
                "Borrow src should be {:?}",
                expected_src
            );
            assert_eq!(
                *mutable, expected_mutable,
                "Borrow mutable should be {}",
                expected_mutable
            );
        }
        other => panic!("Expected Borrow instruction, got {:?}", other),
    }
}

/// Helper: assert that the single decoded instruction is `Release`
/// with the expected `src` field.
fn assert_release_instr(
    instr: &BytecodeInstr,
    expected_src: Reg,
) {
    match instr {
        BytecodeInstr::Release { src } => {
            assert_eq!(
                *src, expected_src,
                "Release src should be {:?}",
                expected_src
            );
        }
        other => panic!("Expected Release instruction, got {:?}", other),
    }
}

/// Helper: build_and_decode 的单指令便捷封装——解码出唯一一条指令。
fn decode_one(
    op: u8,
    operands: Vec<u8>,
) -> BytecodeInstr {
    let module = build_and_decode(vec![BytecodeInstruction::new(op, operands)]);
    let func = module
        .functions
        .first()
        .expect("build_and_decode 解码应产出 1 个函数");
    func.instructions
        .first()
        .expect("build_and_decode 解码应产出 1 条指令")
        .clone()
}

/// Helper: u16 的小端字节序列。
fn u16le(v: u16) -> [u8; 2] {
    v.to_le_bytes()
}

/// Helper: u32 的小端字节序列。
fn u32le(v: u32) -> [u8; 4] {
    v.to_le_bytes()
}

/// Helper: rc_new_field_positions。
fn assert_rc_new_field_positions() {
    // RcNew: dst(1) + src(1)——两值不同，dst/src 写反即被抓
    match decode_one(opcode::RC_NEW, vec![0x11, 0x22]) {
        BytecodeInstr::RcNew { dst, src } => {
            assert_eq!(dst, Reg(0x11), "RcNew.dst 位置错误（可能 dst/src 写反）");
            assert_eq!(src, Reg(0x22), "RcNew.src 位置错误");
        }
        other => panic!("应为 RcNew，实际 {other:?}"),
    }
}

/// Helper: arc_drop_field_position。
fn assert_arc_drop_field_position() {
    // ArcDrop: 单字段 src（1 字节）
    match decode_one(opcode::ARC_DROP, vec![0xCD]) {
        BytecodeInstr::ArcDrop { src } => {
            assert_eq!(src, Reg(0xCD), "ArcDrop.src 位置错误")
        }
        other => panic!("应为 ArcDrop，实际 {other:?}"),
    }
}

/// Helper: arc_new_field_positions。
fn assert_arc_new_field_positions() {
    // ArcNew: dst(1) + src(1)
    match decode_one(opcode::ARC_NEW, vec![0x05, 0x06]) {
        BytecodeInstr::ArcNew { dst, src } => {
            assert_eq!(dst, Reg(5), "ArcNew.dst 位置错误");
            assert_eq!(src, Reg(6), "ArcNew.src 位置错误");
        }
        other => panic!("应为 ArcNew，实际 {other:?}"),
    }
}

/// Helper: weak_upgrade_field_positions。
fn assert_weak_upgrade_field_positions() {
    // WeakUpgrade: dst(1) + src(1)
    match decode_one(opcode::WEAK_UPGRADE, vec![0x07, 0x08]) {
        BytecodeInstr::WeakUpgrade { dst, src } => {
            assert_eq!(dst, Reg(7), "WeakUpgrade.dst 位置错误");
            assert_eq!(src, Reg(8), "WeakUpgrade.src 位置错误");
        }
        other => panic!("应为 WeakUpgrade，实际 {other:?}"),
    }
}

/// Helper: drop_field_position。
fn assert_drop_field_position() {
    // Drop: value(1)
    match decode_one(opcode::DROP, vec![0x0A]) {
        BytecodeInstr::Drop { value } => {
            assert_eq!(value, Reg(10), "Drop.value 位置错误")
        }
        other => panic!("应为 Drop，实际 {other:?}"),
    }
}

/// Helper: cast_field_positions。
fn assert_cast_field_positions() {
    // Cast: dst(1) + src(1) + target_type_id(2, 小端)
    match decode_one(opcode::CAST, vec![0x01, 0x02, 0x34, 0x12]) {
        BytecodeInstr::Cast {
            dst,
            src,
            target_type_id,
        } => {
            assert_eq!(dst, Reg(1), "Cast.dst 位置错误");
            assert_eq!(src, Reg(2), "Cast.src 位置错误");
            assert_eq!(target_type_id, 0x1234, "Cast.target_type_id 位置错误");
        }
        other => panic!("应为 Cast，实际 {other:?}"),
    }
}

/// Helper: heap_alloc_field_positions。
fn assert_heap_alloc_field_positions() {
    // HeapAlloc: dst(1) + type_id(2, 小端)
    match decode_one(opcode::HEAP_ALLOC, vec![0x03, 0x78, 0x56]) {
        BytecodeInstr::HeapAlloc { dst, type_id } => {
            assert_eq!(dst, Reg(3), "HeapAlloc.dst 位置错误");
            assert_eq!(type_id, 0x5678, "HeapAlloc.type_id 位置错误");
        }
        other => panic!("应为 HeapAlloc，实际 {other:?}"),
    }
}

/// Helper: bounds_check_field_positions。
fn assert_bounds_check_field_positions() {
    // BoundsCheck: array(1) + index(1)
    match decode_one(opcode::BOUNDS_CHECK, vec![0x07, 0x09]) {
        BytecodeInstr::BoundsCheck { array, index } => {
            assert_eq!(array, Reg(7), "BoundsCheck.array 位置错误");
            assert_eq!(index, Reg(9), "BoundsCheck.index 位置错误");
        }
        other => panic!("应为 BoundsCheck，实际 {other:?}"),
    }
}

/// Helper: string_concat_field_positions。
fn assert_string_concat_field_positions() {
    // StringConcat: dst(1) + str1(1) + str2(1)
    match decode_one(opcode::STRING_CONCAT, vec![0x01, 0x02, 0x03]) {
        BytecodeInstr::StringConcat { dst, str1, str2 } => {
            assert_eq!(dst, Reg(1), "StringConcat.dst 位置错误");
            assert_eq!(str1, Reg(2), "StringConcat.str1 位置错误");
            assert_eq!(str2, Reg(3), "StringConcat.str2 位置错误");
        }
        other => panic!("应为 StringConcat，实际 {other:?}"),
    }
}

/// Helper: new_dict_roundtrip_fields。
fn assert_new_dict_roundtrip_fields() {
    // ── NewDict: dst(2) + pair_count(4) + keys(2*count) + values(2*count) ──
    // dst=3, 1 对: key=5, val=7
    let mut ops = Vec::new();
    ops.extend_from_slice(&u16le(3));
    ops.extend_from_slice(&u32le(1));
    ops.extend_from_slice(&u16le(5));
    ops.extend_from_slice(&u16le(7));
    let m = build_and_decode(vec![BytecodeInstruction::new(opcode::NEW_DICT, ops)]);
    match &m.functions[0].instructions[0] {
        BytecodeInstr::NewDict { dst, keys, values } => {
            assert_eq!(dst.0, 3, "NewDict.dst 位置错误");
            assert_eq!(keys.len(), 1, "NewDict.keys 数量错误");
            assert_eq!(values.len(), 1, "NewDict.values 数量错误");
            assert_eq!(keys[0].0, 5, "NewDict.keys[0] 位置错误");
            assert_eq!(values[0].0, 7, "NewDict.values[0] 位置错误");
        }
        other => panic!("NewDict 解码为 {other:?}（疑静默 Nop 或字段错位）"),
    }
}

/// Helper: new_tuple_roundtrip_fields。
fn assert_new_tuple_roundtrip_fields() {
    // ── NewTuple: dst(2) + item_count(4) + items(2*count) ──
    let mut ops = Vec::new();
    ops.extend_from_slice(&u16le(4));
    ops.extend_from_slice(&u32le(2));
    ops.extend_from_slice(&u16le(9));
    ops.extend_from_slice(&u16le(11));
    let m = build_and_decode(vec![BytecodeInstruction::new(opcode::NEW_TUPLE, ops)]);
    match &m.functions[0].instructions[0] {
        BytecodeInstr::NewTuple { dst, items } => {
            assert_eq!(dst.0, 4, "NewTuple.dst 位置错误");
            assert_eq!(items.len(), 2, "NewTuple.items 数量错误");
            assert_eq!(items[0].0, 9, "NewTuple.items[0] 位置错误");
            assert_eq!(items[1].0, 11, "NewTuple.items[1] 位置错误");
        }
        other => panic!("NewTuple 解码为 {other:?}"),
    }
}

/// Helper: new_range_roundtrip_fields。
fn assert_new_range_roundtrip_fields() {
    // ── NewRange: dst(2) + start(2) + end(2) + step(2) ──
    let mut ops = Vec::new();
    for r in [6u16, 8, 10, 12] {
        ops.extend_from_slice(&u16le(r));
    }
    let m = build_and_decode(vec![BytecodeInstruction::new(opcode::NEW_RANGE, ops)]);
    match &m.functions[0].instructions[0] {
        BytecodeInstr::NewRange {
            dst,
            start,
            end,
            step,
        } => {
            assert_eq!(dst.0, 6, "NewRange.dst 位置错误");
            assert_eq!(start.0, 8, "NewRange.start 位置错误");
            assert_eq!(end.0, 10, "NewRange.end 位置错误");
            assert_eq!(step.0, 12, "NewRange.step 位置错误");
        }
        other => panic!("NewRange 解码为 {other:?}"),
    }
}

/// Helper: create_variant_roundtrip_fields。
fn assert_create_variant_roundtrip_fields() {
    // ── CreateVariant: dst(2) + group_idx(2) + variant(4) + payload(2) ──
    // 注意 group_idx 是 **2 字节**（编码器 `as u16`），variant 才是 4 字节
    let mut ops = Vec::new();
    ops.extend_from_slice(&u16le(13));
    ops.extend_from_slice(&u16le(2));
    ops.extend_from_slice(&u32le(1));
    ops.extend_from_slice(&u16le(14));
    let m = build_and_decode(vec![BytecodeInstruction::new(opcode::CREATE_VARIANT, ops)]);
    match &m.functions[0].instructions[0] {
        BytecodeInstr::CreateVariant {
            dst,
            group_idx,
            variant,
            payload,
        } => {
            assert_eq!(dst.0, 13, "CreateVariant.dst 位置错误");
            assert_eq!(*group_idx, 2, "CreateVariant.group_idx 位置错误");
            assert_eq!(*variant, 1, "CreateVariant.variant 位置错误");
            assert_eq!(payload.0, 14, "CreateVariant.payload 位置错误");
        }
        other => panic!("CreateVariant 解码为 {other:?}"),
    }
}

/// Helper: create_struct_roundtrip_fields。
fn assert_create_struct_roundtrip_fields() {
    // ── CreateStruct: dst(1) + type_name_idx(4) + field_count(1) + fields(2*count) ──
    // 注意 dst 是 **1 字节**，type_name_idx 是 4 字节，field_count 是 1 字节
    let mut ops = vec![4u8];
    ops.extend_from_slice(&0u32.to_le_bytes()); // type_name_idx（常量池 0，空池→回退名）
    ops.push(2u8); // field_count
    ops.extend_from_slice(&21u16.to_le_bytes());
    ops.extend_from_slice(&22u16.to_le_bytes());
    let m = build_and_decode(vec![BytecodeInstruction::new(opcode::CREATE_STRUCT, ops)]);
    match &m.functions[0].instructions[0] {
        BytecodeInstr::CreateStruct { dst, fields, .. } => {
            assert_eq!(dst.0, 4, "CreateStruct.dst 位置错误");
            assert_eq!(fields.len(), 2, "CreateStruct.fields 数量错误");
            assert_eq!(fields[0].0, 21, "CreateStruct.fields[0] 位置错误");
            assert_eq!(fields[1].0, 22, "CreateStruct.fields[1] 位置错误");
        }
        other => panic!("CreateStruct 解码为 {other:?}"),
    }
}

/// Helper: make_closure_roundtrip_fields。
fn assert_make_closure_roundtrip_fields() {
    // ── MakeClosure: dst(1) + func_id(4) + env_count(1) + env(2*count) ──
    let mut ops = vec![5u8];
    ops.extend_from_slice(&9u32.to_le_bytes()); // func_id
    ops.push(1u8); // env_count
    ops.extend_from_slice(&31u16.to_le_bytes());
    let m = build_and_decode(vec![BytecodeInstruction::new(opcode::MAKE_CLOSURE, ops)]);
    match &m.functions[0].instructions[0] {
        BytecodeInstr::MakeClosure { dst, func, env } => {
            assert_eq!(dst.0, 5, "MakeClosure.dst 位置错误");
            assert_eq!(*func, 9, "MakeClosure.func 位置错误");
            assert_eq!(env.len(), 1, "MakeClosure.env 数量错误");
            assert_eq!(env[0].0, 31, "MakeClosure.env[0] 位置错误");
        }
        other => panic!("MakeClosure 解码为 {other:?}"),
    }
}

/// Helper: set_field_roundtrip_fields。
fn assert_set_field_roundtrip_fields() {
    // ── SetField: src(1) + field_idx(2 LE) + value(1) ──
    // 与 GET_FIELD 同构（dst(1) + src(1) + field(2 LE)）；**不是**全 u16。
    // 编码器 translate_store_field 的写法即此（低字节在前）。
    let ops = vec![41u8, 7u8, 0u8, 42u8]; // src=41, field_idx=7 (LE), value=42
    let m = build_and_decode(vec![BytecodeInstruction::new(opcode::SET_FIELD, ops)]);
    match &m.functions[0].instructions[0] {
        BytecodeInstr::SetField {
            src,
            field_idx,
            value,
        } => {
            assert_eq!(src.0, 41, "SetField.src 位置错误");
            assert_eq!(*field_idx, 7, "SetField.field_idx 位置错误");
            assert_eq!(value.0, 42, "SetField.value 位置错误");
        }
        other => panic!("SetField 解码为 {other:?}"),
    }
}

/// Helper: 从 opcode.rs 源码取出全部 pub const opcode 名。
fn defined_opcode_names(opcode_src: &str) -> std::collections::BTreeSet<String> {
    opcode_src
        .lines()
        .filter_map(|l| l.trim().strip_prefix("pub const "))
        .filter_map(|rest| rest.split_once(':'))
        .map(|(name, _)| name.trim().to_string())
        .collect()
}

/// Helper: 取出解码器源码中「匹配臂」上出现的 opcode::NAME（后随 => 才算匹配臂）。
fn decoder_match_arm_opcodes(decoder_src: &str) -> std::collections::BTreeSet<String> {
    decoder_src
        .match_indices("opcode::")
        .filter_map(|(i, _)| {
            let rest = &decoder_src[i + "opcode::".len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            // 只认「匹配臂」：后随 =>
            if rest[name.len()..].trim_start().starts_with("=>") {
                Some(name)
            } else {
                None
            }
        })
        .collect()
}

/// 快照：**无 translator 编码器**的 opcode 全集。
///
/// 每个条目都经核查确认「解码/执行已实现、前端未接通」，详见 plan 文档 D8。
const EXPECTED_UNENCODED: &[&str] = &[
    // 借用令牌（RFC-009 v9）：解码器 + 执行器 + 往返测试齐备
    "BORROW",
    "RELEASE",
    // 越界检查：有解码 + 执行，ir_gen 不产出
    "BOUNDS_CHECK",
    // 异常族：只剩 THROW 有解码 + 执行，ir_gen 不产出（RFC-030 的
    // assert-as-raise 前向预留，P10 S6 单列待裁决）。同族另外两个 opcode 值
    // 已随 P10 S6 从词表回收（无生产者，回收理由见 opcode.rs 的回收注释）。
    "THROW",
    // 弱引用：有解码 + 执行
    "WEAK_NEW",
    "WEAK_UPGRADE",
    // 字符串相等：有解码 + 执行，当前走别处
    "STRING_EQUAL",
    // 运行时类型查询：有解码 + 执行
    "TYPE_OF",
    // 占位 opcode：仅在显示名表出现，非真实指令
    "LABEL",
    // 6.6.11 的**连带后果**（不是「预留路径」，不要照「将来占位」读）：IR 侧的
    // `Instruction::Cast` / `TypeTest` 两个**零生产者**死变体删除后，CAST / TYPE_CHECK
    // 失去它们**唯一**的 translator 编码器（原 `Cast { .. } => translate_cast(..)` 与
    // `TypeTest { .. } => … vec![0, 0, 0]` 两臂）。此刻三件事**同时**成立：
    //   ① 无 IR 生产者（IR 侧已无对应变体，`ir_gen` 从不构造）；
    //   ② 解释器无 handler（`src/backends/interpreter/` 内 grep CAST / TYPE_CHECK 零命中）；
    //   ③ 解码器与往返测试仍在（`BytecodeInstr::Cast`，见本文件 :208 / :626）。
    // ⇒ 将来若要重新接通，必须**三处同补**（translator 编码器 + IR 生产者 + 解释器 handler）；
    //   只补编码器而不删本表，会让 `test_opcodes_without_encoder_are_documented` 的
    //   `newly_encoded` 分支变红（见该测试的第三条断言）。
    "CAST",
    "TYPE_CHECK",
];

// Instruction Size

#[test]
fn test_nop_size_is_one_byte() {
    // Arrange
    let nop = BytecodeInstr::Nop;
    // Act
    let size = nop.size();
    // Assert
    assert_eq!(
        size, 1,
        "Nop instruction should occupy exactly 1 byte (opcode only)"
    );
}

// Display Formatting

#[test]
fn test_reg_display_format() {
    // Arrange / Act / Assert
    assert_eq!(
        format!("{}", Reg(0)),
        "r0",
        "Reg(0) should display as \"r0\""
    );
    assert_eq!(
        format!("{}", Reg(15)),
        "r15",
        "Reg(15) should display as \"r15\""
    );
}

#[test]
fn test_label_display_format() {
    // Arrange / Act / Assert
    assert_eq!(
        format!("{}", Label(0)),
        "L0",
        "Label(0) should display as \"L0\""
    );
    assert_eq!(
        format!("{}", Label(10)),
        "L10",
        "Label(10) should display as \"L10\""
    );
}

// Borrow/Release Opcode Mapping

#[test]
fn test_borrow_immutable_opcode_is_borrow() {
    // Arrange
    let instr = BytecodeInstr::Borrow {
        dst: Reg(1),
        src: Reg(2),
        mutable: false,
    };
    // Act
    let opcode = instr.opcode();
    // Assert
    assert_eq!(
        opcode,
        opcode::BORROW,
        "Immutable Borrow should map to opcode::BORROW"
    );
}

// Borrow/Release Round-trip Tests

#[test]
fn test_borrow_roundtrip_immutable() {
    // Arrange: encode Borrow dst=1, src=2, mutable=false
    let encoded = BytecodeInstruction::new(
        opcode::BORROW,
        vec![1, 0, 2, 0, 0], // dst=1 LE, src=2 LE, mutable=false
    );
    // Act
    let module = build_and_decode(vec![encoded]);
    let instrs = &module.functions[0].instructions;
    // Assert
    assert_eq!(
        module.functions.len(),
        1,
        "Module should contain exactly 1 function"
    );
    assert_eq!(
        instrs.len(),
        1,
        "Function should contain exactly 1 instruction"
    );
    assert_borrow_instr(&instrs[0], Reg(1), Reg(2), false);
}

#[test]
fn test_borrow_roundtrip_mutable() {
    // Arrange: encode Borrow dst=1, src=2, mutable=true
    let encoded = BytecodeInstruction::new(
        opcode::BORROW,
        vec![1, 0, 2, 0, 1], // dst=1 LE, src=2 LE, mutable=true
    );
    // Act
    let module = build_and_decode(vec![encoded]);
    let instrs = &module.functions[0].instructions;
    // Assert
    assert_eq!(
        instrs.len(),
        1,
        "Function should contain exactly 1 instruction"
    );
    assert_borrow_instr(&instrs[0], Reg(1), Reg(2), true);
}

#[test]
fn test_release_roundtrip() {
    // Arrange: encode Release src=3
    let encoded = BytecodeInstruction::new(
        opcode::RELEASE,
        vec![3, 0], // src=3 LE
    );
    // Act
    let module = build_and_decode(vec![encoded]);
    let instrs = &module.functions[0].instructions;
    // Assert
    assert_eq!(
        instrs.len(),
        1,
        "Function should contain exactly 1 instruction"
    );
    assert_release_instr(&instrs[0], Reg(3));
}

#[test]
fn test_borrow_release_combined_roundtrip() {
    // Arrange: Borrow(dst=5, src=10, mutable=true) followed by Release(src=5)
    let borrow_instr = BytecodeInstruction::new(
        opcode::BORROW,
        vec![5, 0, 10, 0, 1], // dst=5, src=10, mutable=true
    );
    let release_instr = BytecodeInstruction::new(
        opcode::RELEASE,
        vec![5, 0], // src=5
    );
    // Act
    let module = build_and_decode(vec![borrow_instr, release_instr]);
    let instrs = &module.functions[0].instructions;
    // Assert
    assert_eq!(
        instrs.len(),
        2,
        "Function should contain exactly 2 instructions"
    );
    assert_borrow_instr(&instrs[0], Reg(5), Reg(10), true);
    assert_release_instr(&instrs[1], Reg(5));
}

// ── 6.2.2 解码保真：Ref / Struct 不得被塌缩 ─────────────────────

/// 解码产物 `BytecodeModule.type_table` 必须原样保留不可变 `Ref(i64)`。
///
/// 回归防线：6.2.2 之前解码期把 MonoType 降级重建为 ast::Type，Ref 会被塌成 Void——
/// 「函数确实返回 Void」与「类型在解码期丢失」因此无法区分。
#[test]
fn test_decode_preserves_immutable_ref_in_type_table() {
    // Arrange: 类型表放不可变 Ref(i64)（有损降级时代会塌成 Void）
    let ref_ty = MonoType::Ref {
        mutable: false,
        inner: Box::new(MonoType::Int(64)),
    };

    // Act
    let module = build_and_decode_typed(vec![], vec![], MonoType::Void, vec![ref_ty.clone()]);

    // Assert: 解码不得把 Ref 坍缩为 Void
    assert!(
        matches!(module.type_table[0], MonoType::Ref { mutable: false, .. }),
        "解码不得把 Ref 坍缩为 Void：type_table[0] = {:?}",
        module.type_table[0]
    );
    assert_eq!(
        module.type_table,
        vec![ref_ty],
        "解码不得把 Ref 坍缩为 Void：类型表应原样保留不可变 Ref(i64)"
    );
}

/// 可变 `Ref(String)` 同样必须原样保留（String 走 Generic 表示，一并覆盖）。
#[test]
fn test_decode_preserves_mutable_ref_in_type_table() {
    // Arrange
    let ref_ty = MonoType::Ref {
        mutable: true,
        inner: Box::new(MonoType::make_string()),
    };

    // Act
    let module = build_and_decode_typed(vec![], vec![], MonoType::Void, vec![ref_ty.clone()]);

    // Assert: 解码不得把 Ref 坍缩为 Void（可变性也必须保留）
    assert!(
        matches!(module.type_table[0], MonoType::Ref { mutable: true, .. }),
        "解码不得把 Ref 坍缩为 Void：type_table[0] = {:?}",
        module.type_table[0]
    );
    assert_eq!(
        module.type_table,
        vec![ref_ty],
        "解码不得把 Ref 坍缩为 Void：类型表应原样保留可变 Ref(String)"
    );
}

/// 结构体类型同样必须原样保留（Struct 是另一类「无 ast::Type 对应形态」的类型）。
#[test]
fn test_decode_preserves_struct_in_type_table() {
    // Arrange: Point 结构体（字段 x/y: i64）
    let struct_ty = point_struct_type();

    // Act
    let module = build_and_decode_typed(vec![], vec![], MonoType::Void, vec![struct_ty.clone()]);

    // Assert: 解码不得把 Struct 坍缩为 Void
    assert!(
        matches!(module.type_table[0], MonoType::Struct(_)),
        "解码不得把 Struct 坍缩为 Void：type_table[0] = {:?}",
        module.type_table[0]
    );
    assert_eq!(
        module.type_table,
        vec![struct_ty],
        "解码不得把 Struct 坍缩为 Void：类型表应原样保留 Point"
    );
}

// ── 6.2 载体统一：解码原样搬运签名与类型表 ──────────────────────

/// 解码产物 `BytecodeModule` 的签名与类型表必须与 `BytecodeFile` 逐字段相等。
///
/// 历史：解码期曾把 MonoType 降级重建为 ast::Type，Ref/Struct/Enum/TypeVar/
/// TypeRef/Union/Intersection/AssocType 与非 String|Bytes|Tuple 的 Generic
/// 都被塌成 Void（有损桥接表见 docs/src/dev/architecture/03-type-unification.md §2.1）——
/// 该降级桥已于 6.2.2 删除，类型表与函数签名不再丢结构。
#[test]
fn test_decode_preserves_ref_struct_generic_signature_types() {
    // Arrange: 三类「有损桥会塌成 Void」的类型——&i64、Point 结构体、Vec(i64)
    let ref_ty = MonoType::Ref {
        mutable: false,
        inner: Box::new(MonoType::Int(64)),
    };
    let struct_ty = point_struct_type();
    let generic_ty = MonoType::make_list(MonoType::Int(64));

    // Act
    let module = build_and_decode_typed(
        vec![],
        vec![ref_ty.clone(), struct_ty.clone(), generic_ty.clone()],
        ref_ty.clone(),
        vec![struct_ty.clone(), generic_ty.clone()],
    );

    // Assert: 逐字段原样搬运（任一字段塌成 Void 即失败）
    assert_eq!(
        module.functions[0].params,
        vec![ref_ty.clone(), struct_ty.clone(), generic_ty.clone()],
        "解码后的形参应保持 &i64 / Point / Vec(i64) 原样，不得塌缩为 Void"
    );
    assert_eq!(
        module.functions[0].return_type, ref_ty,
        "解码后的返回类型应保持 &i64 原样，不得塌缩为 Void"
    );
    assert_eq!(
        module.type_table,
        vec![struct_ty, generic_ty],
        "解码后的类型表应保持 Point / Vec(i64) 原样，不得塌缩为 Void"
    );
}

// ── 编解码漂移护栏 ────────────────────────────────────────────

/// 字段级校验：解码器把各字段放在正确位置。
///
/// 上方的种类比对无法发现「字段顺序写反」——例如 `RcNew { dst, src }` 若
/// 按 `src, dst` 解码，种类仍是 `RcNew` 但值已互换。本测试用互不相同的
/// 操作数值逐字段断言。
///
/// **字节布局以编码器为准**（`translator.rs` 的 `translate_*`）：
/// 编码器经 `to_reg` 产出寄存器号，上限 255（`operand.rs` 的
/// register_overflow 检查），故**寄存器恒为 1 字节**；类型号/长度等
/// 非寄存器字段才是 2 字节小端。
/// 注：`opcode.rs` 的 `OPCODE_INFO.size`（`BytecodeInstr::size()` 的固定部分）
/// 不是字节布局依据——它与落盘字节数不是同一事实（见 `BytecodeInstr::size` 的
/// 文档）。判据只能是 `translator.rs` 的 `translate_*`；曾据旧 size 表实现导致
/// 全部字段错位。
#[test]
fn test_decode_places_fields_in_correct_positions() {
    // Arrange / Act / Assert：各指令的「解码 + 字段位置断言」见辅助函数
    assert_rc_new_field_positions();
    assert_arc_drop_field_position();
    assert_arc_new_field_positions();
    assert_weak_upgrade_field_positions();
    assert_drop_field_position();
    assert_cast_field_positions();
    assert_heap_alloc_field_positions();
    assert_bounds_check_field_positions();
    assert_string_concat_field_positions();
}

/// 解码覆盖面哨兵：`opcode.rs` 定义的每个 opcode 都应有解码分支。
///
/// 背景：解码器曾只覆盖 57/83 个 opcode，其余落到静默兜底变 `Nop`——
/// `RC_NEW`(0x89) 即因此让弱引用功能静默失效（见 #D2）。兜底改为 panic 后，
/// 遗漏会表现为运行到该指令才崩，本测试把它提前到测试期。
///
/// 无例外：RFC-039 D32 回收 `SWITCH`（0x06）后，词表里每个 opcode 都有解码分支。
/// 历史上 `SWITCH` 既是唯一「有定义、无解码」的 opcode，也是唯一需要白名单的项——
/// 白名单随它的回收一并删除，判据恢复为完整子集关系。
#[test]
fn test_all_opcodes_have_decode_branch() {
    // Arrange: 从源码读取 opcode 定义与 bytecode.rs 的解码分支
    let opcode_src = include_str!("../opcode.rs");
    let decoder_src = include_str!("../mod.rs");
    let defined = defined_opcode_names(opcode_src);
    let decoded = decoder_match_arm_opcodes(decoder_src);

    // Act: 断言前者是后者的子集（无白名单：D32 回收 SWITCH 后不再有例外）。
    let missing: Vec<&String> = defined.iter().filter(|op| !decoded.contains(*op)).collect();

    // Assert
    assert!(
        missing.is_empty(),
        "以下 opcode 已定义但无解码分支（会落到 panic 兜底，应在 mod.rs 的 From<BytecodeFile> 补分支）：{missing:?}\n\
         已定义 {} 个，有解码分支 {} 个",
        defined.len(),
        decoded.len()
    );
}

/// `OPCODE_INFO` 满覆盖对拍：每个 `pub const` opcode 恰好一项，固定长度逐项对齐。
///
/// 判据（RFC-039 F7/F8）：`BytecodeInstr::size()` 的固定部分只有 `opcode.rs` 的
/// `OPCODE_INFO` 一处事实。本测试是「码 → 长度」这张表的**满覆盖**哨兵（不是抽样）：
/// 表项数与常量数必须相等、每项的固定长度必须等于期望值。期望值按
/// `BytecodeInstr::size()` 的固定部分人工核对（含 opcode 字节本身）。
#[test]
fn test_opcode_table_covers_every_constant_with_expected_size() {
    // Arrange：常量声明面（与构建门禁同一解析口径）+ 人工核对的期望长度
    let opcode_src = include_str!("../opcode.rs");
    let defined = defined_opcode_names(opcode_src);
    let expected: &[(&str, usize)] = &[
        ("Nop", 1),
        ("Return", 1),
        ("ReturnValue", 3),
        ("Jmp", 5),
        ("JmpIf", 5),
        ("JmpIfNot", 5),
        ("Yield", 1),
        ("Label", 5),
        ("Spawn", 5),
        ("SpawnFromList", 5),
        ("Mov", 5),
        ("LoadConst", 5),
        ("LoadLocal", 4),
        ("StoreLocal", 4),
        ("LoadArg", 4),
        ("Borrow", 6),
        ("Release", 3),
        ("LoadGlobal", 5),
        ("StoreGlobal", 5),
        ("I64Add", 7),
        ("I64Sub", 7),
        ("I64Mul", 7),
        ("I64Div", 7),
        ("I64Rem", 7),
        ("I64And", 7),
        ("I64Or", 7),
        ("I64Xor", 7),
        ("I64Shl", 7),
        ("I64Sar", 7),
        ("I64Shr", 7),
        ("I64Neg", 5),
        ("I64Not", 5),
        ("I64Eq", 7),
        ("I64Ne", 7),
        ("I64Lt", 7),
        ("I64Le", 7),
        ("I64Gt", 7),
        ("I64Ge", 7),
        ("HeapAlloc", 4),
        ("StackAlloc", 2),
        ("Drop", 2),
        ("GetField", 5),
        ("SetField", 5),
        ("LoadElement", 5),
        ("StoreElement", 5),
        ("CreateStruct", 7),
        ("NewListWithCap", 5),
        ("ArcNew", 3),
        ("ArcClone", 3),
        ("ArcDrop", 2),
        ("WeakNew", 5),
        ("WeakUpgrade", 5),
        ("CallStatic", 5),
        ("CallVirt", 5),
        ("CallDyn", 5),
        ("MakeClosure", 5),
        ("LoadUpvalue", 4),
        ("StoreUpvalue", 4),
        ("CloseUpvalue", 3),
        ("CallNative", 5),
        ("NewDict", 7),
        ("RcNew", 3),
        ("NewTuple", 7),
        ("NewArray", 6),
        ("Contains", 4),
        ("NewRange", 9),
        ("StringLength", 5),
        ("StringConcat", 5),
        ("StringEqual", 5),
        ("StringGetChar", 5),
        ("StringFromInt", 5),
        ("StringFromFloat", 5),
        ("Throw", 3),
        ("BoundsCheck", 5),
        ("TypeCheck", 5),
        ("Cast", 5),
        ("TypeOf", 5),
        ("CreateVariant", 11),
        ("VariantTag", 7),
        ("VariantPayload", 7),
    ];

    // Act
    let table: Vec<(&str, u8, usize)> = opcode::OPCODE_INFO
        .iter()
        .map(|info| (info.name, info.code, info.size))
        .collect();

    // Assert 1：表项数 == 常量数（漏登记 / 多登记都在此红）
    assert_eq!(
        table.len(),
        defined.len(),
        "OPCODE_INFO 项数必须等于 opcode.rs 的 opcode 常量数（新增 opcode 必须同提交登记表项）：表里有 {:?}",
        table.iter().map(|(name, _, _)| *name).collect::<Vec<_>>()
    );
    // Assert 2：期望清单与表一一对应（数量 + 双向名字比对，避免两侧同时漏同一项）
    assert_eq!(
        table.len(),
        expected.len(),
        "期望长度清单必须覆盖 OPCODE_INFO 的每一项：表 {} 项，期望 {} 项",
        table.len(),
        expected.len()
    );
    for (name, _) in expected {
        assert!(
            table.iter().any(|(table_name, _, _)| table_name == name),
            "期望长度清单里的 {name} 在 OPCODE_INFO 里没有对应表项"
        );
    }
    // Assert 3：每项固定长度与期望一致（长度是编码事实，改它必须给出理由）
    for (name, code, size) in &table {
        let want = expected
            .iter()
            .find(|(expected_name, _)| expected_name == name)
            .map(|(_, want)| *want)
            .unwrap_or_else(|| {
                panic!("OPCODE_INFO 的 {name}（0x{code:02X}）不在期望长度清单里：新增 opcode 必须补期望值")
            });
        assert_eq!(
            *size, want,
            "opcode {name}（0x{code:02X}）的固定长度与期望不一致：表 {size}，期望 {want}"
        );
    }
}

/// `BytecodeInstr::size()` 的构造式：权威表固定长度 + 变长尾部，逐类抽样对拍。
///
/// 与 `test_opcode_table_covers_every_constant_with_expected_size` 互补：那条钉
/// 「表值」，本条钉「表值确实是 `size()` 的固定部分」——每种变长尾部各取一例，
/// 任何重复计数 / 漏计数都会红（期望值按 `size()` 的定义手算）。
#[test]
fn test_instruction_size_equals_table_plus_variable_tail() {
    // Arrange：固定形态 + 每类变长尾部各一例
    let cases: Vec<(BytecodeInstr, usize, &str)> = vec![
        (BytecodeInstr::Nop, 1, "Nop 只有 opcode 字节"),
        (
            BytecodeInstr::ReturnValue { value: Reg(0) },
            3,
            "ReturnValue = 表 3（固定，无尾部）",
        ),
        (
            BytecodeInstr::Throw { error: Reg(0) },
            3,
            "Throw = 表 3（固定，无尾部）",
        ),
        (
            BytecodeInstr::CallStatic {
                dst: None,
                func: 7,
                args: vec![Reg(0), Reg(1)],
            },
            9,
            "CallStatic = 表 5 + 实参 2*2",
        ),
        (
            BytecodeInstr::CallNative {
                dst: None,
                func_name: "puts".to_string(),
                mechanism: String::new(),
                lib: String::new(),
                symbol: String::new(),
                args: vec![Reg(0)],
            },
            11,
            "CallNative 无 FFI 元数据 = 表 5 + 名 4 + 实参 2",
        ),
        (
            BytecodeInstr::MakeClosure {
                dst: Reg(0),
                func: 1,
                env: vec![Reg(1)],
            },
            7,
            "MakeClosure = 表 5 + 环境 2",
        ),
        (
            BytecodeInstr::CreateStruct {
                dst: Reg(0),
                type_name: "Pt".to_string(),
                fields: vec![Reg(1)],
            },
            11,
            "CreateStruct = 表 7 + 类型名 2 + 字段 2",
        ),
        (
            BytecodeInstr::NewDict {
                dst: Reg(0),
                keys: vec![Reg(1)],
                values: vec![Reg(2)],
            },
            11,
            "NewDict = 表 7 + 键 4*1",
        ),
        (
            BytecodeInstr::NewTuple {
                dst: Reg(0),
                items: vec![Reg(1), Reg(2)],
            },
            11,
            "NewTuple = 表 7 + 元素 2*2",
        ),
        (
            BytecodeInstr::SpawnFromList {
                dst: Reg(0),
                closures_list: Reg(1),
                task_deps: vec![],
                task_resources: vec![],
            },
            13,
            "SpawnFromList 空表 = 表 5 + 两张条数前缀 4+4",
        ),
        (
            BytecodeInstr::Spawn {
                dst: Reg(0),
                closures: vec![Reg(1)],
                task_deps: vec![vec![1]],
                task_resources: vec![vec!["ffi".to_string()]],
            },
            34,
            "Spawn = 表 5 + 闭包 2 + 依赖表 4+8 + 资源表 4+11",
        ),
    ];

    // Act / Assert：size() 必须等于「表值 + 变长尾部」
    for (instr, want, why) in &cases {
        assert_eq!(
            instr.size(),
            *want,
            "size() 与「表值 + 变长尾部」不一致：{why}；指令 {instr:?}"
        );
    }
}

/// 「码 → 名字」「码 → 长度」两条查询都只读权威表，表外码不 panic。
///
/// 判据：`opcode_name` / `opcode_size` 若各自再写一份 match，这里会与表不一致；
/// 0xA0/0xA1 已回收、0xFF 从未分配，两者都必须落 `Unknown` / `None`。
#[test]
fn test_opcode_name_and_size_read_from_authoritative_table() {
    // Arrange / Act / Assert 1：表内每一项两条查询都回落到表值
    for info in opcode::OPCODE_INFO {
        assert_eq!(
            opcode::opcode_name(info.code),
            info.name,
            "opcode_name(0x{:02X}) 必须等于表项名（名字的唯一来源是 OPCODE_INFO）",
            info.code
        );
        assert_eq!(
            opcode::opcode_size(info.code),
            Some(info.size),
            "opcode_size(0x{:02X}) 必须等于表项长度（长度的唯一来源是 OPCODE_INFO）",
            info.code
        );
    }
    // Assert 2：表外码（已回收 0xA0/0xA1 与从未分配 0xFF）不得回落到任何表项
    for code in [0xA0u8, 0xA1, 0xFF] {
        assert_eq!(
            opcode::opcode_name(code),
            "Unknown",
            "表外码 0x{code:02X} 的转储名必须是 Unknown（不得 panic、不得借用别的表项）"
        );
        assert_eq!(
            opcode::opcode_size(code),
            None,
            "表外码 0x{code:02X} 没有长度（不得回落到别的码）"
        );
    }
}

/// 未被往返测试覆盖的**解码布局**——补测（2026-09-19）。
///
/// 方法：把 82 个 opcode 按「解码器读取的操作数偏移 + 读取方式」分组，
/// 得 18 组布局；其中 **7 组没有任何成员被往返测试覆盖**：
///
/// | 布局（偏移） | 读取 | 代表指令 |
/// |---|---|---|
/// | `[0, 2]` | u16, u32 | `NEW_DICT` / `NEW_TUPLE` / `SPAWN` |
/// | `[0, 1, 5]` | u32 | `CREATE_STRUCT` / `MAKE_CLOSURE` |
/// | `[0, 1, 5, 6]` | u32 | `CALL_STATIC` |
/// | `[0, 1, 5, 6, 9, 13, 17, 18]` | u32 | `CALL_NATIVE` |
/// | `[0, 2, 4, 6]` | u16 | `NEW_RANGE` |
/// | `[0, 2, 4, 8]` | u16, u32 | `CREATE_VARIANT` |
/// | `[0, 1, 3]` | u16 | `SET_FIELD` |
///
/// 这些恰是**带多字节索引的复杂指令**，也是历史上「编码器产出、解码器
/// 字段错位」的高发区（曾致 24 个 opcode 静默变 Nop、`StringConcat.str1`
/// 读出 0）。故逐个补往返测试。
///
/// 判据：编码字节序列**手工按 translator 的 `to_le_bytes()` 顺序写出**
/// （不调用编码器），再断言解码结果的**每个字段值**——这样既能捕获
/// 「解码器与编码器约定不一致」，也能捕获字段位置错乱。
#[test]
fn test_untested_decode_layouts_roundtrip() {
    // Arrange / Act / Assert：4 组布局各自「手工写字节 -> 解码 -> 逐字段断言」
    assert_new_dict_roundtrip_fields();
    assert_new_tuple_roundtrip_fields();
    assert_new_range_roundtrip_fields();
    assert_create_variant_roundtrip_fields();
}

/// 其余 3 种未被覆盖的解码布局补测（2026-09-19）。
///
/// 覆盖 `[0,1,5]`（`CREATE_STRUCT` / `MAKE_CLOSURE`）与 `[0,1,3]`（`SET_FIELD`）。
#[test]
fn test_remaining_untested_layouts_roundtrip() {
    // Arrange / Act / Assert：3 组布局各自「手工写字节 -> 解码 -> 逐字段断言」
    assert_create_struct_roundtrip_fields();
    assert_make_closure_roundtrip_fields();
    assert_set_field_roundtrip_fields();
}

/// `CallStatic` 往返（布局 `[0,1,5,6]` 的唯一成员，故单独测）。
///
/// 格式：dst(1) + func_id(4 LE) + base_arg_reg(1) + arg_count(1) + args(2*count)
/// 注意 `dst` 是 **1 字节**（与容器类的 2 字节不同）——这正是 D4 记录的陷阱。
#[test]
fn test_call_static_layout_roundtrip() {
    use crate::middle::bytecode::opcode;
    use crate::middle::bytecode::BytecodeInstr;

    // Arrange: dst=2, func_id=7, base=0, 2 个参数（reg 3、reg 4）
    let mut ops = vec![2u8];
    ops.extend_from_slice(&7u32.to_le_bytes());
    ops.push(0u8);
    ops.push(2u8);
    ops.extend_from_slice(&3u16.to_le_bytes());
    ops.extend_from_slice(&4u16.to_le_bytes());

    // Act
    let m = build_and_decode(vec![BytecodeInstruction::new(opcode::CALL_STATIC, ops)]);

    // Assert
    match &m.functions[0].instructions[0] {
        BytecodeInstr::CallStatic { dst, func, args } => {
            assert_eq!(dst.map(|r| r.0), Some(2), "CallStatic.dst 位置错误");
            assert_eq!(*func, 7, "CallStatic.func 位置错误");
            assert_eq!(args.len(), 2, "CallStatic.args 数量错误");
            assert_eq!(args[0].0, 3, "CallStatic.args[0] 位置错误");
            assert_eq!(args[1].0, 4, "CallStatic.args[1] 位置错误");
        }
        other => panic!("CallStatic 解码为 {other:?}"),
    }
}

/// `CallNative` 往返（布局 `[0,1,5,6,9,13,17,18]` 的唯一成员）。
///
/// 两种格式：无 FFI 元数据（短）与有 FFI 元数据（长，多 12 字节的
/// mechanism/lib/symbol 常量索引）。**长格式的字段位置最易错**，
/// 故此处测长格式。
#[test]
fn test_call_native_ffi_layout_roundtrip() {
    use crate::middle::bytecode::opcode;
    use crate::middle::bytecode::BytecodeInstr;

    // Arrange: dst=1, name_idx=3, mech=4, lib=5, sym=6, base=0, count=1, arg=reg 8
    let mut ops = vec![1u8];
    ops.extend_from_slice(&3u32.to_le_bytes()); // func_name_idx
    ops.extend_from_slice(&4u32.to_le_bytes()); // mechanism
    ops.extend_from_slice(&5u32.to_le_bytes()); // lib
    ops.extend_from_slice(&6u32.to_le_bytes()); // symbol
    ops.push(0u8); // base_arg_reg
    ops.push(1u8); // arg_count
    ops.extend_from_slice(&8u16.to_le_bytes()); // arg reg

    // Act
    let m = build_and_decode(vec![BytecodeInstruction::new(opcode::CALL_NATIVE, ops)]);

    // Assert
    match &m.functions[0].instructions[0] {
        BytecodeInstr::CallNative { dst, args, .. } => {
            assert_eq!(dst.map(|r| r.0), Some(1), "CallNative.dst 位置错误");
            assert_eq!(args.len(), 1, "CallNative.args 数量错误");
            assert_eq!(args[0].0, 8, "CallNative.args[0] 位置错误");
        }
        other => panic!("CallNative 解码为 {other:?}"),
    }
}

/// 编码器覆盖面哨兵：记录**无 translator 编码器**的 opcode 全集。
///
/// 与解码覆盖面哨兵互补——那个查「定义 vs 解码」，本测试查「定义 vs 编码」。
///
/// 这些 opcode 的解码器与执行器大多已实现，但 `translator.rs` 不产出它们
/// （`ir_gen` 前端不构造对应 IR），故属**预留路径**而非缺陷。本测试的作用：
/// 1. 把「未启用路径」的全集固化为断言——新增此类 opcode 时会被发现
/// 2. 若将来接通某个前端，该 opcode 应从此表**移除**（表示已启用），
///    使这张表始终是「当前未启用」的准确快照
///
/// 判定方式：扫描 `translator.rs` 是否出现 `opcode::NAME`。这是近似判据，
/// 只会在「误报为已编码」时使断言更严（要求移除表项），不会漏报。
#[test]
fn test_opcodes_without_encoder_are_documented() {
    // Arrange: 读取 opcode 定义与编码器源码
    let opcode_src = include_str!("../opcode.rs");
    let translator_src = include_str!("../../passes/codegen/translator.rs");
    let defined = defined_opcode_names(opcode_src);

    // Act: 找出 translator.rs 中未出现的 opcode
    let unencoded: std::collections::BTreeSet<String> = defined
        .iter()
        .filter(|name| !translator_src.contains(&format!("opcode::{name}")))
        .cloned()
        .collect();

    // Assert: 与 EXPECTED_UNENCODED 快照完全一致
    let expected: std::collections::BTreeSet<String> =
        EXPECTED_UNENCODED.iter().map(|s| s.to_string()).collect();

    let newly_unencoded: Vec<&String> = unencoded.difference(&expected).collect();
    let newly_encoded: Vec<&String> = expected.difference(&unencoded).collect();

    assert!(
        newly_unencoded.is_empty(),
        "以下 opcode 无 translator 编码器但未登记——若是新预留路径请加入          EXPECTED_UNENCODED 并核查解码/执行是否齐备；若是缺陷请补编码器：{newly_unencoded:?}"
    );
    assert!(
        newly_encoded.is_empty(),
        "以下 opcode 已出现在 translator.rs 中（疑似已接通前端），请从          EXPECTED_UNENCODED 移除，使本表保持为「当前未启用」的准确快照：{newly_encoded:?}"
    );
}

// -- 一元指令分码（RFC-039 D33 / issue #562）--

/// `I64_NOT` 解码还原 `UnaryOp::Not`，dst/src 字段位置保真。
///
/// 缺陷形态：Not 与 Neg 同发 `I64_NEG`，解码一律还原 `UnaryOp::Neg`——
/// 编码/解码往返把逻辑非改写为取负（issue #562）。分码后往返保真。
#[test]
fn test_decode_i64_not_restores_unary_op_not() {
    // Arrange / Act / Assert
    match decode_one(opcode::I64_NOT, vec![0x11, 0x22]) {
        BytecodeInstr::UnaryOp { dst, src, op } => {
            assert_eq!(dst, Reg(0x11), "I64Not.dst 位置错误（可能 dst/src 写反）");
            assert_eq!(src, Reg(0x22), "I64Not.src 位置错误");
            assert!(
                matches!(op, crate::middle::bytecode::UnaryOp::Not),
                "I64_NOT 必须解码为 UnaryOp::Not，实际 {op:?}"
            );
        }
        other => panic!("I64_NOT 应解码为 UnaryOp，实际 {other:?}"),
    }
}

/// 对照锚：`I64_NEG` 解码仍还原 `UnaryOp::Neg`（分码只加新臂，既有 Neg
/// 解码行为逐字不变）。
#[test]
fn test_decode_i64_neg_restores_unary_op_neg() {
    // Arrange / Act / Assert
    match decode_one(opcode::I64_NEG, vec![0x33, 0x44]) {
        BytecodeInstr::UnaryOp { dst, src, op } => {
            assert_eq!(dst, Reg(0x33), "I64Neg.dst 位置错误");
            assert_eq!(src, Reg(0x44), "I64Neg.src 位置错误");
            assert!(
                matches!(op, crate::middle::bytecode::UnaryOp::Neg),
                "I64_NEG 必须解码为 UnaryOp::Neg，实际 {op:?}"
            );
        }
        other => panic!("I64_NEG 应解码为 UnaryOp，实际 {other:?}"),
    }
}

/// `opcode()` 必须区分 `UnaryOp` 的 `op` 字段（RFC-039 D33 的直接验收）：
/// Neg → `I64_NEG`，Not → `I64_NOT`，不得共用同码。
#[test]
fn test_opcode_method_distinguishes_unary_op_field() {
    // Arrange
    use crate::middle::bytecode::UnaryOp;
    let neg = BytecodeInstr::UnaryOp {
        dst: Reg(0),
        src: Reg(1),
        op: UnaryOp::Neg,
    };
    let not = BytecodeInstr::UnaryOp {
        dst: Reg(0),
        src: Reg(1),
        op: UnaryOp::Not,
    };

    // Act
    let neg_code = neg.opcode();
    let not_code = not.opcode();

    // Assert
    assert_eq!(neg_code, opcode::I64_NEG, "UnaryOp::Neg 应映射 I64_NEG");
    assert_eq!(not_code, opcode::I64_NOT, "UnaryOp::Not 应映射 I64_NOT");
    assert_ne!(
        neg_code, not_code,
        "取负与逻辑非必须分码——同码即编码/解码往返有损（issue #562）"
    );
}
