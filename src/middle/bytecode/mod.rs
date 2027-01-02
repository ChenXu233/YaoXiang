//! Bytecode Intermediate Representation (Low-level IR)
//!
//! This module defines the bytecode IR - a low-level, platform-agnostic
//! representation of compiled YaoXiang code. It serves as the interface
//! between the code generator and the execution backend.
//!
//! Unlike high-level IR (middle/ir.rs), this IR:
//! - Is closer to the actual execution model
//! - Is suitable for serialization
//! - Can be interpreted or compiled further
//!
//! # 字节码域（目录分层 6.7.1b）
//!
//! 本目录是字节码域的唯一归属：`mod.rs` 是字节码 IR，`file.rs` 是 `.42` 容器与
//! 序列化，`decode.rs` 是 `BytecodeFile` → `BytecodeModule` 的解码与模块装配，
//! `opcode.rs` 是唯一 opcode 词表（编码 / 解码 / 词表对拍共用同一组常量）。

mod decode;
pub mod file;
pub mod opcode;

// 测试与被测实现同域（目录分层 6.7.1b'）：字节码 IR 与 .42 序列化的单测住在 `tests/`。
#[cfg(test)]
mod tests;

use std::collections::HashMap;

// Re-export the IR constant-pool type (shared by bytecode, codegen and backends).
// ast::Type 的再导出已随 6.2.2 载体统一删除——字节码不再引用 ast::Type。
pub use crate::middle::ir::ir::ConstValue;

/// Register index in the virtual machine
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Reg(pub u16);

impl Reg {
    /// Create a new register
    pub fn new(index: u16) -> Self {
        Self(index)
    }

    /// Get the register index
    pub fn index(&self) -> u16 {
        self.0
    }
}

impl std::fmt::Display for Reg {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        write!(f, "r{}", self.0)
    }
}

/// Label for jump targets
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Label(pub u32);

impl Label {
    /// Create a new label
    pub fn new(id: u32) -> Self {
        Self(id)
    }

    /// Get the label id
    pub fn id(&self) -> u32 {
        self.0
    }
}

impl std::fmt::Display for Label {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        write!(f, "L{}", self.0)
    }
}

/// Binary operation types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    /// Addition (+)
    Add,
    /// Subtraction (-)
    Sub,
    /// Multiplication (*)
    Mul,
    /// Division (/)
    Div,
    /// Modulo (%)
    Rem,
    /// Bitwise AND (&)
    And,
    /// Bitwise OR (|)
    Or,
    /// Bitwise XOR (^)
    Xor,
    /// Left shift (<<)
    Shl,
    /// Arithmetic right shift (>>)：高位补符号位；前端把有符号 `>>` 落到这里。
    Sar,
    /// Logical right shift (>>>)：高位补零；前端今天不产出，留给无符号右移运算符。
    Shr,
}

/// Unary operation types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    /// Negation (-)
    Neg,
    /// Bitwise NOT (!)
    Not,
}

/// Comparison operation types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareOp {
    /// Equal (==)
    Eq,
    /// Not equal (!=)
    Ne,
    /// Less than (<)
    Lt,
    /// Less than or equal (<=)
    Le,
    /// Greater than (>)
    Gt,
    /// Greater than or equal (>=)
    Ge,
}

/// Bytecode instruction
///
/// This is the low-level instruction format. Each instruction has:
/// - An opcode (operation to perform)
/// - Operands (arguments, if any)
#[derive(Debug, Clone)]
pub enum BytecodeInstr {
    // =====================
    // Control Flow
    // =====================
    /// No-op
    Nop,

    /// Return without value
    Return,

    /// Return with value
    ReturnValue {
        value: Reg,
    },

    /// Yield execution (cooperative scheduling)
    Yield,

    /// Spawn a new concurrent task (dynamic call).
    /// 支持多闭包 + 每任务依赖和资源元数据（RFC-024）
    Spawn {
        dst: Reg,
        closures: Vec<Reg>,
        task_deps: Vec<Vec<u32>>,
        task_resources: Vec<Vec<String>>,
    },

    /// 从 List 寄存器动态读取闭包并 spawn（RFC-024 §2.4 spawn for）
    SpawnFromList {
        dst: Reg,
        closures_list: Reg,
        task_deps: Vec<Vec<u32>>,
        task_resources: Vec<Vec<String>>,
    },

    /// Unconditional jump
    Jmp {
        target: Label,
    },

    /// Conditional jump (if true)
    JmpIf {
        cond: Reg,
        target: Label,
    },

    /// Conditional jump (if false)
    JmpIfNot {
        cond: Reg,
        target: Label,
    },

    // =====================
    // Register Operations
    // =====================
    /// Register move
    Mov {
        dst: Reg,
        src: Reg,
    },

    /// Load constant
    LoadConst {
        dst: Reg,
        const_idx: u16,
    },

    /// Load local variable
    LoadLocal {
        dst: Reg,
        local_idx: u8,
    },

    /// Store local variable
    StoreLocal {
        local_idx: u8,
        src: Reg,
    },

    /// Load function argument
    LoadArg {
        dst: Reg,
        arg_idx: u8,
    },

    // =====================
    // Global Slots (顶层绑定)
    // =====================
    /// 从全局槽位读取：d. 索引为 u16（全局槽位可远超 256）。
    LoadGlobal {
        dst: Reg,
        global_idx: u16,
    },

    /// 写入全局槽位
    StoreGlobal {
        global_idx: u16,
        src: Reg,
    },

    // =====================
    // Binary Operations
    // =====================
    BinaryOp {
        dst: Reg,
        lhs: Reg,
        rhs: Reg,
        op: BinaryOp,
    },

    UnaryOp {
        dst: Reg,
        src: Reg,
        op: UnaryOp,
    },

    // =====================
    // Comparison
    // =====================
    Compare {
        dst: Reg,
        lhs: Reg,
        rhs: Reg,
        cmp: CompareOp,
    },

    // =====================
    // Memory Operations
    // =====================
    /// Stack allocation
    StackAlloc {
        dst: Reg,
        size: u16,
    },

    /// Heap allocation
    HeapAlloc {
        dst: Reg,
        type_id: u16,
    },

    /// Drop value
    Drop {
        value: Reg,
    },

    /// Get struct field
    GetField {
        dst: Reg,
        src: Reg,
        field_idx: u16,
    },

    /// Set struct field
    SetField {
        src: Reg,
        field_idx: u16,
        value: Reg,
    },

    /// Load element from array/list
    LoadElement {
        dst: Reg,
        array: Reg,
        index: Reg,
    },

    /// Store element to array/list
    StoreElement {
        array: Reg,
        index: Reg,
        value: Reg,
    },

    /// Create list with capacity
    NewListWithCap {
        dst: Reg,
        capacity: u16,
    },

    /// 创建结构体实例
    CreateStruct {
        dst: Reg,
        type_name: String,
        fields: Vec<Reg>,
    },

    /// 创建字典实例
    NewDict {
        dst: Reg,
        keys: Vec<Reg>,
        values: Vec<Reg>,
    },

    /// 创建元组实例（SPEC §3.6）
    NewTuple {
        dst: Reg,
        items: Vec<Reg>,
    },

    /// 创建 Range 值（#302）：dst(2) + start(2) + end(2) + step(2)
    NewRange {
        dst: Reg,
        start: Reg,
        end: Reg,
        step: Reg,
    },

    /// RFC-011a §6: 包装具体值为存在类型变体
    CreateVariant {
        dst: Reg,
        /// 合成变体类型名在常量池中的索引（"Animal$Group"）
        group_idx: u16,
        /// 变体号（编译期类型收集定序）
        variant: u32,
        payload: Reg,
    },
    /// RFC-011a §6: 提取存在类型值的变体号（守卫：非 group 变体值 → 运行时错误）
    VariantTag {
        dst: Reg,
        obj: Reg,
        group_idx: u16,
    },
    /// RFC-011a §6: 提取存在类型变体的负载（守卫同 VariantTag）
    VariantPayload {
        dst: Reg,
        obj: Reg,
        group_idx: u16,
    },

    /// 定长数组构造：分配 N 个元素、以默认值填充（#299 §2）
    NewArray {
        /// 目标寄存器
        dst: Reg,
        /// 元素数量
        count: u32,
    },
    /// membership 谓词（#299 §3）：dst = elem in container → Bool
    Contains {
        dst: Reg,
        elem: Reg,
        container: Reg,
    },

    // =====================
    // Arc Operations
    // =====================
    ArcNew {
        dst: Reg,
        src: Reg,
    },
    RcNew {
        dst: Reg,
        src: Reg,
    },
    ArcClone {
        dst: Reg,
        src: Reg,
    },
    ArcDrop {
        src: Reg,
    },
    /// Create Weak from Arc
    WeakNew {
        dst: Reg,
        src: Reg,
    },
    /// Upgrade Weak to Arc (returns Option)
    WeakUpgrade {
        dst: Reg,
        src: Reg,
    },

    // =====================
    // Borrow Token Operations
    // =====================
    /// Materialize a non-owning reference to an addressable frame slot.
    Borrow {
        dst: Reg,
        src: Reg,
        mutable: bool,
    },
    /// Legacy end-of-borrow marker; does not release the owner.
    Release {
        src: Reg,
    },

    // =====================
    // Function Call
    // =====================
    /// Static dispatch call
    CallStatic {
        dst: Option<Reg>,
        /// 函数表索引（codegen 期解析，解释器按 functions_by_id 直接分发）
        func: u32,
        args: Vec<Reg>,
    },

    /// Native function call (FFI)
    CallNative {
        dst: Option<Reg>,
        func_name: String,
        mechanism: String, // "c" or "rs" — FFI mechanism
        lib: String,       // "libsqlite3" — library name
        symbol: String,    // "sqlite3_open" — C symbol
        args: Vec<Reg>,
    },

    /// Virtual dispatch call
    CallVirt {
        dst: Option<Reg>,
        obj: Reg,
        method_idx: u16,
        args: Vec<Reg>,
    },

    /// Dynamic dispatch call
    CallDyn {
        dst: Option<Reg>,
        obj: Reg,
        name_idx: u16,
        args: Vec<Reg>,
    },

    /// Create closure
    MakeClosure {
        dst: Reg,
        /// 函数表索引（codegen 期解析）
        func: u32,
        env: Vec<Reg>,
    },

    /// Load upvalue
    LoadUpvalue {
        dst: Reg,
        upvalue_idx: u8,
    },

    /// Store upvalue
    StoreUpvalue {
        src: Reg,
        upvalue_idx: u8,
    },

    /// Close upvalue
    CloseUpvalue {
        src: Reg,
    },

    // =====================
    // String Operations
    // =====================
    StringLength {
        dst: Reg,
        src: Reg,
    },
    StringConcat {
        dst: Reg,
        str1: Reg,
        str2: Reg,
    },
    StringEqual {
        dst: Reg,
        str1: Reg,
        str2: Reg,
    },
    StringGetChar {
        dst: Reg,
        src: Reg,
        index: Reg,
    },
    StringFromInt {
        dst: Reg,
        src: Reg,
    },
    StringFromFloat {
        dst: Reg,
        src: Reg,
    },

    // =====================
    // Debug Operations
    // =====================
    /// Bounds check (only in debug mode)
    BoundsCheck {
        array: Reg,
        index: Reg,
    },

    /// Type check (only in debug mode)
    TypeCheck {
        value: Reg,
        type_id: u16,
    },

    /// Cast value to type
    Cast {
        dst: Reg,
        src: Reg,
        target_type_id: u16,
    },

    // =====================
    // Reflection
    // =====================
    TypeOf {
        dst: Reg,
        src: Reg,
    },
}

impl BytecodeInstr {
    /// Get the opcode for this instruction
    pub fn opcode(&self) -> u8 {
        match self {
            BytecodeInstr::Nop => opcode::NOP,
            BytecodeInstr::Return => opcode::RETURN,
            BytecodeInstr::ReturnValue { .. } => opcode::RETURN_VALUE,
            BytecodeInstr::Yield => opcode::YIELD,
            BytecodeInstr::Spawn { .. } => opcode::SPAWN,
            BytecodeInstr::SpawnFromList { .. } => opcode::SPAWN_FROM_LIST,
            BytecodeInstr::Jmp { .. } => opcode::JMP,
            BytecodeInstr::JmpIf { .. } => opcode::JMP_IF,
            BytecodeInstr::JmpIfNot { .. } => opcode::JMP_IF_NOT,
            BytecodeInstr::Mov { .. } => opcode::MOV,
            BytecodeInstr::LoadConst { .. } => opcode::LOAD_CONST,
            BytecodeInstr::LoadLocal { .. } => opcode::LOAD_LOCAL,
            BytecodeInstr::StoreLocal { .. } => opcode::STORE_LOCAL,
            BytecodeInstr::LoadArg { .. } => opcode::LOAD_ARG,
            BytecodeInstr::LoadGlobal { .. } => opcode::LOAD_GLOBAL,
            BytecodeInstr::StoreGlobal { .. } => opcode::STORE_GLOBAL,
            BytecodeInstr::BinaryOp { op, .. } => match op {
                BinaryOp::Add => opcode::I64_ADD,
                BinaryOp::Sub => opcode::I64_SUB,
                BinaryOp::Mul => opcode::I64_MUL,
                BinaryOp::Div => opcode::I64_DIV,
                BinaryOp::Rem => opcode::I64_REM,
                BinaryOp::And => opcode::I64_AND,
                BinaryOp::Or => opcode::I64_OR,
                BinaryOp::Xor => opcode::I64_XOR,
                BinaryOp::Shl => opcode::I64_SHL,
                BinaryOp::Sar => opcode::I64_SAR,
                BinaryOp::Shr => opcode::I64_SHR,
            },
            // Not 编码 / issue #562：`op` 字段必须区分（Not 与 Neg 分码），
            // 不得静默把 Not 退化为 I64_NEG
            BytecodeInstr::UnaryOp { op, .. } => match op {
                UnaryOp::Neg => opcode::I64_NEG,
                UnaryOp::Not => opcode::I64_NOT,
            },
            BytecodeInstr::Compare { cmp, .. } => match cmp {
                CompareOp::Eq => opcode::I64_EQ,
                CompareOp::Ne => opcode::I64_NE,
                CompareOp::Lt => opcode::I64_LT,
                CompareOp::Le => opcode::I64_LE,
                CompareOp::Gt => opcode::I64_GT,
                CompareOp::Ge => opcode::I64_GE,
            },
            BytecodeInstr::StackAlloc { .. } => opcode::STACK_ALLOC,
            BytecodeInstr::HeapAlloc { .. } => opcode::HEAP_ALLOC,
            BytecodeInstr::Drop { .. } => opcode::DROP,
            BytecodeInstr::GetField { .. } => opcode::GET_FIELD,
            BytecodeInstr::SetField { .. } => opcode::SET_FIELD,
            BytecodeInstr::LoadElement { .. } => opcode::LOAD_ELEMENT,
            BytecodeInstr::StoreElement { .. } => opcode::STORE_ELEMENT,
            BytecodeInstr::NewListWithCap { .. } => opcode::NEW_LIST_WITH_CAP,
            BytecodeInstr::CreateStruct { .. } => opcode::CREATE_STRUCT,
            BytecodeInstr::NewDict { .. } => opcode::NEW_DICT,
            BytecodeInstr::NewTuple { .. } => opcode::NEW_TUPLE,
            BytecodeInstr::NewRange { .. } => opcode::NEW_RANGE,
            BytecodeInstr::CreateVariant { .. } => opcode::CREATE_VARIANT,
            BytecodeInstr::VariantTag { .. } => opcode::VARIANT_TAG,
            BytecodeInstr::VariantPayload { .. } => opcode::VARIANT_PAYLOAD,
            BytecodeInstr::NewArray { .. } => opcode::NEW_ARRAY,
            BytecodeInstr::Contains { .. } => opcode::CONTAINS,
            BytecodeInstr::ArcNew { .. } => opcode::ARC_NEW,
            BytecodeInstr::RcNew { .. } => opcode::RC_NEW,
            BytecodeInstr::ArcClone { .. } => opcode::ARC_CLONE,
            BytecodeInstr::ArcDrop { .. } => opcode::ARC_DROP,
            BytecodeInstr::WeakNew { .. } => opcode::WEAK_NEW,
            BytecodeInstr::WeakUpgrade { .. } => opcode::WEAK_UPGRADE,
            BytecodeInstr::Borrow { .. } => opcode::BORROW,
            BytecodeInstr::Release { .. } => opcode::RELEASE,
            BytecodeInstr::CallStatic { .. } => opcode::CALL_STATIC,
            BytecodeInstr::CallNative { .. } => opcode::CALL_NATIVE,
            BytecodeInstr::CallVirt { .. } => opcode::CALL_VIRT,
            BytecodeInstr::CallDyn { .. } => opcode::CALL_DYN,
            BytecodeInstr::MakeClosure { .. } => opcode::MAKE_CLOSURE,
            BytecodeInstr::LoadUpvalue { .. } => opcode::LOAD_UPVALUE,
            BytecodeInstr::StoreUpvalue { .. } => opcode::STORE_UPVALUE,
            BytecodeInstr::CloseUpvalue { .. } => opcode::CLOSE_UPVALUE,
            BytecodeInstr::StringLength { .. } => opcode::STRING_LENGTH,
            BytecodeInstr::StringConcat { .. } => opcode::STRING_CONCAT,
            BytecodeInstr::StringEqual { .. } => opcode::STRING_EQUAL,
            BytecodeInstr::StringGetChar { .. } => opcode::STRING_GET_CHAR,
            BytecodeInstr::StringFromInt { .. } => opcode::STRING_FROM_INT,
            BytecodeInstr::StringFromFloat { .. } => opcode::STRING_FROM_FLOAT,
            BytecodeInstr::BoundsCheck { .. } => opcode::BOUNDS_CHECK,
            BytecodeInstr::TypeCheck { .. } => opcode::TYPE_CHECK,
            BytecodeInstr::Cast { .. } => opcode::CAST,
            BytecodeInstr::TypeOf { .. } => opcode::TYPE_OF,
        }
    }

    /// 指令的字节数：权威表的固定长度 + 变长尾部。
    ///
    /// 「码 → 固定长度」的唯一事实在 `opcode.rs` 的 `OPCODE_INFO`——本函数只做
    /// [`opcode::opcode_size`] 的一次查表，再加按元素个数伸缩的尾部；**不再**按变体
    /// 各写一份长度常数（那曾是一张与编码器不符、又被误当解码依据的表）。
    ///
    /// 注意：这不是 `.42` 落盘时每条指令的字节数（那个由
    /// `BytecodeInstruction::encoded_size` 决定：opcode 1 + 操作数长度前缀 2 + 操作数）。
    pub fn size(&self) -> usize {
        let code = self.opcode();
        let fixed = opcode::opcode_size(code).unwrap_or_else(|| {
            panic!(
                "BytecodeInstr::opcode() 返回了未登记的码 0x{code:02X}：每个 opcode 必须在 \
                 opcode.rs 的 OPCODE_INFO 里有一项（构建期 opcode_gate 同判）"
            )
        });
        fixed + self.variable_tail_size()
    }

    /// 变长尾部的字节数：只有「按元素个数伸缩」的形态非零。
    ///
    /// 固定部分（含 opcode 字节）已在权威表里；本函数只表达每元素的宽度
    ///（实参/字段 2 字节、任务依赖 4 字节、资源名 4 字节长度前缀 + 字节），
    /// 因此全仓「码 → 长度」的常数只剩 `OPCODE_INFO` 一处。
    fn variable_tail_size(&self) -> usize {
        match self {
            BytecodeInstr::Spawn {
                closures,
                task_deps,
                task_resources,
                ..
            } => {
                let mut tail = closures.len() * 2;
                tail += 4; // task_deps 条数前缀
                for deps in task_deps {
                    tail += 4 + deps.len() * 4;
                }
                tail += 4; // task_resources 条数前缀
                for res in task_resources {
                    tail += 4; // 该任务的资源条数前缀
                    for r in res {
                        tail += 4 + r.len();
                    }
                }
                tail
            }
            BytecodeInstr::SpawnFromList {
                task_deps,
                task_resources,
                ..
            } => {
                // dst(2) + closures_list(2) 已计入固定部分，这里只剩两张任务描述表
                let mut tail = 4; // task_deps 条数前缀
                for deps in task_deps {
                    tail += 4 + deps.len() * 4;
                }
                tail += 4; // task_resources 条数前缀
                for res in task_resources {
                    tail += 4; // 该任务的资源条数前缀
                    for r in res {
                        tail += 4 + r.len();
                    }
                }
                tail
            }
            BytecodeInstr::CreateStruct {
                fields, type_name, ..
            } => type_name.len() + fields.len() * 2,
            BytecodeInstr::NewDict { keys, .. } => keys.len() * 4,
            BytecodeInstr::NewTuple { items, .. } => items.len() * 2,
            BytecodeInstr::CallStatic { args, .. }
            | BytecodeInstr::CallVirt { args, .. }
            | BytecodeInstr::CallDyn { args, .. } => args.len() * 2,
            BytecodeInstr::CallNative {
                args,
                func_name,
                mechanism,
                ..
            } => {
                let ffi = if mechanism.is_empty() { 0 } else { 12 };
                func_name.len() + args.len() * 2 + ffi
            }
            BytecodeInstr::MakeClosure { env, .. } => env.len() * 2,
            _ => 0,
        }
    }
}

/// Bytecode function
#[derive(Debug, Clone)]
pub struct BytecodeFunction {
    /// Function name
    pub name: String,
    /// Parameter types（6.2 载体统一：签名与类型检查产物同载体 MonoType，
    /// 解码原样搬运，不再经有损桥重建）
    pub params: Vec<crate::frontend::core::sema::MonoType>,
    /// Return type（同上）
    pub return_type: crate::frontend::core::sema::MonoType,
    /// Number of local variables
    pub local_count: usize,
    /// 局部变量名（槽位下标 → 源码名）；仅具名变量，临时寄存器不入表
    pub local_names: HashMap<usize, String>,
    /// Number of upvalues
    pub upvalue_count: usize,
    /// Instructions
    pub instructions: Vec<BytecodeInstr>,
    /// Label to instruction index mapping
    pub labels: HashMap<Label, usize>,
    /// Debug info: mapping from IP to Span
    pub debug_map: HashMap<usize, crate::util::span::DebugSpan>,
}

/// Bytecode module
#[derive(Debug, Clone)]
pub struct BytecodeModule {
    /// Module name
    pub name: String,
    /// Constant pool
    pub constants: Vec<ConstValue>,
    /// Functions defined in this module
    pub functions: Vec<BytecodeFunction>,
    /// Type table（6.2 载体统一：与函数签名同载体 MonoType，解码原样搬运）
    pub type_table: Vec<crate::frontend::core::sema::MonoType>,
    /// 编译期类型方法表（type_name → [(裸方法名, 函数表索引)]）。
    /// 解释器加载期直建 vtable 缓存，分发全程按函数表索引。
    pub vtables: Vec<(String, Vec<(String, u32)>)>,
    /// Global variables
    pub globals: Vec<GlobalInfo>,
    /// Entry point function index
    pub entry_point: Option<usize>,
    /// 模块初始化函数索引（T2）：执行入口前先调用它——顶层绑定的求值
    /// （全局槽位写入）在其中完成。无顶层绑定时为 None。
    pub init_function: Option<usize>,
    /// Debug sources（#327）：带 DebugSection 的 .42 直跑时用于渲染栈帧源码上下文；
    /// 无 DebugSection（构建未带 --debug-info）时为 None，渲染降级为无片段
    pub debug_sources: Option<crate::util::span::SourceMap>,
    /// 全局槽位名表（槽位号 → 顶层绑定名，#368）。
    /// 供诊断层反查「顶层 `a[i]` 里的 `i` 叫什么」——局部名表盖不到全局槽位。
    /// v3 调试段带该表；v1/v2 产物为空表。
    pub global_names: std::collections::HashMap<usize, String>,
}

/// Global variable information
///
/// # 字段与 .42（v5）的对应关系
///
/// - `name` / `ty`：随 `.42` 全局表落盘（表序即槽位号）。`ty` 与
///   `BytecodeFunction.params` / `return_type` **同载体**（都是 `MonoType`，6.2 载体统一）；
///   `.42` 写侧把它编成类型号（`file::mono_type_id`），读侧解回 `MonoType`
///   （`file::type_id_to_monotype`）——消费端因此不需要再认识「类型号」这个概念，
///   也不会把它误当 `type_table` 下标。
/// - `initializer`：**不落盘**。顶层绑定的初始化由模块初始化序列在运行时求值
///   （`lower/globals.rs` 的 `generate_global_var_ir`：任意表达式求值后
///   `Store(Global(idx))`），编译期常量折叠只是优化；把它再存一份就是同一事实的第二来源。
/// - `is_mutable`：**不落盘**。可变性的事实源是 AST 的 `Assign.is_mut`（`mut` 关键字），
///   它在 `lower` 阶段没有进 `GlobalSlot`（IR 无该字段），故 codegen 拿不到——载入产物
///   恒为 `false`，含义是「未跟踪」而不是「不可变」。要让 .42 携带它，先让 IR 携带。
#[derive(Debug, Clone)]
pub struct GlobalInfo {
    /// Variable name
    pub name: String,
    /// Variable type（与函数签名同载体；.42 写侧编类型号，读侧解回）
    pub ty: crate::frontend::core::sema::MonoType,
    /// Initial value (if compile-time constant)
    pub initializer: Option<ConstValue>,
    /// Is mutable
    pub is_mutable: bool,
}

impl BytecodeModule {
    /// Create a new empty module
    pub fn new(name: String) -> Self {
        Self {
            name,
            constants: Vec::new(),
            functions: Vec::new(),
            type_table: Vec::new(),
            vtables: Vec::new(),
            globals: Vec::new(),
            entry_point: None,
            init_function: None,
            debug_sources: None,
            global_names: std::collections::HashMap::new(),
        }
    }

    /// Add a constant and return its index
    pub fn add_constant(
        &mut self,
        value: ConstValue,
    ) -> u16 {
        let idx = self.constants.len() as u16;
        self.constants.push(value);
        idx
    }

    /// Add a function and return its index
    pub fn add_function(
        &mut self,
        func: BytecodeFunction,
    ) -> usize {
        let idx = self.functions.len();
        self.functions.push(func);
        idx
    }
}

impl std::fmt::Display for BinaryOp {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        match self {
            BinaryOp::Add => write!(f, "Add"),
            BinaryOp::Sub => write!(f, "Sub"),
            BinaryOp::Mul => write!(f, "Mul"),
            BinaryOp::Div => write!(f, "Div"),
            BinaryOp::Rem => write!(f, "Rem"),
            BinaryOp::And => write!(f, "And"),
            BinaryOp::Or => write!(f, "Or"),
            BinaryOp::Xor => write!(f, "Xor"),
            BinaryOp::Shl => write!(f, "Shl"),
            BinaryOp::Sar => write!(f, "Sar"),
            BinaryOp::Shr => write!(f, "Shr"),
        }
    }
}
