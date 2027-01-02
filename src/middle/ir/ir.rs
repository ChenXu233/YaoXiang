//! Intermediate Representation

// 6.6.12：**IR 层不再持有语法层类型**。此前的最后一处载体 `FunctionBody::TypeDecl`
// 改携 IR 原生的收窄形状 [`TypeDeclBody`]（字段表 + 字节码类型表项），语法层 `ast::Type`
// 在 IR 里彻底消失（6.2 的四处载体、6.6.11 的两个零生产者指令变体之后的历史见
// 提交信息）。
//
// 本文件唯一的 AST 侧 import 是 [`Quantity`]（量词读数 / issue #533）：量词是**绑定
// 事实**的值域（`Option<Quantity>` 与 `ast::Param::quantity` 是同一个事实），不是语法
// 载体——IR 不为它再开一张 `FunctionIR` 旁表，只在 `LocalSlot` 上做投影。
use std::collections::HashMap;

use crate::ast::Quantity;
use crate::frontend::core::sema::MonoType;
use crate::frontend::core::types::identity::DefId;
use crate::frontend::core::types::identity::Nominal;
use crate::util::span::Span;

/// SSA 值标识：函数内稠密编号，单调递增、永不回滚（03-ir-and-criteria.md §值标识方式）。
///
/// 7b.1a 建立表示；7f.1（AOT 分支）起生产构造点已由
/// `middle::ir::ssa::construct_ssa` 落地：按支配边界插入 Phi、按支配关系重命名
/// 值，`Operand::Value` 与值表进入生产 IR；`ValueInfo.defining_block` 记真实
/// 定义块。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ValueId(pub u32);

/// SSA 显式未知类型标记（04-ssa「值标识方式」）：IR 不发明具体类型，也不静默
/// 用 Int(64) 占位；生产端构造 Phi 与校验端判 Phi 类型共用此判定。
pub(crate) fn is_explicit_unknown_type(ty: &MonoType) -> bool {
    matches!(ty, MonoType::TypeRef(name) if name == "?")
}

/// Phi incoming 的已知类型冲突：跳过显式未知，按 MonoType 精确相等比较剩余
/// 已知输入；返回第一对冲突（双方前驱 label + 类型）。生产端（构造 Phi）与
/// 校验端必须共用此判据，避免安全网比生产者更松，并让诊断能定位前驱。
pub(crate) fn first_known_phi_type_conflict<'a>(
    types: impl IntoIterator<Item = (usize, &'a MonoType)>
) -> Option<(usize, &'a MonoType, usize, &'a MonoType)> {
    let mut first: Option<(usize, &MonoType)> = None;
    for (label, ty) in types {
        if is_explicit_unknown_type(ty) {
            continue;
        }
        match first {
            None => first = Some((label, ty)),
            Some((_, previous)) if previous == ty => {}
            Some((previous_label, previous)) => return Some((previous_label, previous, label, ty)),
        }
    }
    None
}

/// Instruction operand
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Operand {
    Const(ConstValue),
    /// SSA 值：函数内稠密编号，唯一定义（03-ir-and-criteria.md §SSA 形态定义）
    Value(ValueId),
    /// 具名局部变量的存储槽：可寻址、允许多次定义（非 SSA 部分）
    Local(usize),
    /// 函数入口的隐式定义（参数即块 0 的定义）
    Arg(usize),
    Global(usize),
}

/// 任务组：组内任务可并行执行，组间串行
#[derive(Debug, Clone)]
pub struct TaskGroup {
    /// 本组内任务在 closures 列表中的索引
    pub task_indices: Vec<usize>,
}

/// spawn 块的编译期执行计划
///
/// `groups` 定义拓扑排序顺序（组 0 先执行）。
/// `task_deps[i]` = 任务 i 依赖的任务索引列表（硬依赖）。
/// `task_resources[i]` = 任务 i 使用的资源变量名列表。
#[derive(Debug, Clone)]
pub struct ExecutionPlan {
    /// 任务组列表，按拓扑排序顺序排列
    /// 第一组无依赖可立即并行，后续组等待前置组完成
    pub groups: Vec<TaskGroup>,
    /// 每个任务的依赖列表，task_deps\[i\] = 任务 i 依赖的任务索引
    pub task_deps: Vec<Vec<usize>>,
    /// 每个任务使用的资源变量名，task_resources\[i\] = 任务 i 的资源变量名
    pub task_resources: Vec<Vec<String>>,
}

/// Instruction
#[derive(Debug, Clone)]
pub enum Instruction {
    Move {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    /// Materialize a non-owning reference to a stable, addressable frame slot.
    Borrow {
        dst: Operand,
        src: Operand,
        mutable: bool,
        span: Span,
    },
    Load {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    Store {
        dst: Operand,
        src: Operand,
        /// Source span for error reporting
        span: Span,
    },
    Push {
        src: Operand,
        span: Span,
    },
    Pop {
        dst: Operand,
        span: Span,
    },
    Dup {
        span: Span,
    },
    Swap {
        span: Span,
    },
    Add {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    Sub {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    Mul {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    Div {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        /// Source span for error reporting
        span: Span,
    },
    Mod {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        /// Source span for error reporting
        span: Span,
    },
    // =====================
    // 位运算指令
    // =====================
    And {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    Or {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    Xor {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    /// 左移：低位补零；位移量按 32 位无符号解释后必须小于 64。
    Shl {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    /// 逻辑右移：高位补零。前端不产出（留给未来的无符号右移运算符）。
    Shr {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    /// 算术右移：高位补符号位。`Int` 的 `>>` 落到本变体。
    Sar {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    Neg {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    Not {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    Eq {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    Ne {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    Lt {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    Le {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    Gt {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    Ge {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    Jmp {
        target: usize,
        span: Span,
    },
    JmpIf {
        cond: Operand,
        target: usize,
        span: Span,
    },
    JmpIfNot {
        cond: Operand,
        target: usize,
        span: Span,
    },
    Call {
        dst: Option<Operand>,
        func: Operand,
        args: Vec<Operand>,
        /// 静态调用目标的绑定身份（字节码函数为 Some；std 原生/外部名为 None，按名走 FFI）
        def: Option<DefId>,
        /// Source span for error reporting
        span: Span,
    },
    // =====================
    // 虚函数调用指令
    // =====================
    /// 虚方法调用：通过 vtable 查找方法
    /// obj: 对象寄存器
    /// method_name: 方法名
    /// args: 包含 obj 的完整参数列表
    CallVirt {
        dst: Option<Operand>,
        obj: Operand,
        method_name: String,
        args: Vec<Operand>,
        /// Source span for error reporting
        span: Span,
    },
    /// 动态调用：直接调用寄存器中的函数值（闭包）
    CallDyn {
        dst: Option<Operand>,
        func: Operand,
        args: Vec<Operand>,
        /// Source span for error reporting
        span: Span,
    },
    // 注意：根据 RFC-008，await 不是关键字
    // CallAsync 和 Await 指令已移除，由运行时自动处理
    Ret {
        value: Option<Operand>,
        span: Span,
    },
    Alloc {
        dst: Operand,
        size: Operand,
        span: Span,
    },
    Free {
        src: Operand,
        span: Span,
    },
    AllocArray {
        dst: Operand,
        size: Operand,
        elem_size: Operand,
        span: Span,
    },
    /// 定长数组构造（#299 §2）：分配 N 个 Void 占位元素，
    /// 由字面量上下文落点生成——仅当 Array(T,N) 注解直接作用于 List 字面量
    AllocFixedArray {
        dst: Operand,
        count: usize,
        span: Span,
    },
    LoadField {
        dst: Operand,
        src: Operand,
        field: usize,
        /// Source span for error reporting
        span: Span,
    },
    StoreField {
        dst: Operand,
        field: usize,
        src: Operand,
        /// 结构体类型名（用于字段可变性检查）
        type_name: Option<String>,
        /// 字段名（用于错误信息）
        field_name: Option<String>,
        /// Source span for error reporting
        span: Span,
    },
    LoadIndex {
        dst: Operand,
        src: Operand,
        index: Operand,
        /// Source span for error reporting
        span: Span,
    },
    StoreIndex {
        dst: Operand,
        index: Operand,
        src: Operand,
        /// Source span for error reporting
        span: Span,
    },
    /// membership 谓词（#299 §3）：`dst = elem in container` → Bool
    /// 容器：List/Array/Tuple 线性扫、Dict 键查、String 子串；
    /// Range 不走此指令——lower 直接脱糖成比较链
    Contains {
        dst: Operand,
        elem: Operand,
        container: Operand,
        span: Span,
    },
    // 注意：迭代器协议已通过 Call 指令实现，无需独立的 IR 指令
    /// Spawn a new task (for cycle detection: track args and result)
    Spawn {
        /// 每个直接子表达式对应一个闭包
        closures: Vec<Operand>,
        /// 编译期生成的执行计划
        plan: ExecutionPlan,
        /// spawn 块返回值寄存器
        result: Operand,
        span: Span,
    },
    /// 从 List 寄存器动态读取闭包并 spawn（RFC-024 §2.4 spawn for）
    SpawnFromList {
        /// 闭包列表寄存器（运行时动态填充）
        closures_list: Operand,
        /// 编译期生成的执行计划
        plan: ExecutionPlan,
        /// spawn 块返回值寄存器
        result: Operand,
        span: Span,
    },
    Yield {
        span: Span,
    },
    // Phase 5 additions
    HeapAlloc {
        dst: Operand,
        type_id: usize,
        span: Span,
    },
    /// 创建结构体实例
    /// type_name: 结构体类型名
    /// fields: 各字段值的操作数（按字段顺序）
    CreateStruct {
        dst: Operand,
        type_name: String,
        fields: Vec<Operand>,
        span: Span,
    },
    /// 创建字典实例
    /// keys: 键的操作数列表
    /// values: 值的操作数列表（与 keys 一一对应）
    NewDict {
        dst: Operand,
        keys: Vec<Operand>,
        values: Vec<Operand>,
        span: Span,
    },
    /// 创建元组实例（SPEC §3.6）
    /// items: 各元素的操作数列表（按元素顺序）
    NewTuple {
        dst: Operand,
        items: Vec<Operand>,
        span: Span,
    },
    /// 创建 Range 值（#302）：三标量不可变记录，正式运行时身份
    NewRange {
        dst: Operand,
        start: Operand,
        end: Operand,
        step: Operand,
        span: Span,
    },
    /// RFC-011a §6: 包装具体值为存在类型变体（Animal$Group.Dog(payload)）。
    /// group: 合成变体类型名（接口名 + "$Group"）；variant: 编译期类型收集定序的变体号
    CreateVariant {
        dst: Operand,
        group: String,
        variant: u32,
        payload: Operand,
        span: Span,
    },
    /// RFC-011a §6: 提取存在类型值的变体号（Int）。守卫：obj 必须是 group 的
    /// 变体值，否则运行时报错——漏包装在运行时守卫层显式暴露，绝不静默错数据
    VariantTag {
        dst: Operand,
        obj: Operand,
        group: String,
        span: Span,
    },
    /// RFC-011a §6: 提取存在类型变体的负载（守卫同 VariantTag）
    VariantPayload {
        dst: Operand,
        obj: Operand,
        group: String,
        span: Span,
    },
    MakeClosure {
        dst: Operand,
        func: String,
        /// 闭包目标函数的绑定身份（生成期 intern，必有值；测试手工构造可为 None）
        def: Option<DefId>,
        env: Vec<Operand>,
        span: Span,
    },
    /// Drop a value (ownership-based cleanup)
    Drop {
        src: Operand,
        span: Span,
    },
    /// Create Arc (atomic reference count = 1)
    ArcNew {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    /// Create Rc (non-atomic reference count = 1)
    RcNew {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    /// Clone Arc (atomic reference count + 1)
    ArcClone {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    /// Drop Arc (atomic reference count - 1, free if zero)
    ArcDrop {
        src: Operand,
        span: Span,
    },
    // =====================
    // unsafe 块和裸指针指令
    // =====================
    /// Mark the start of an unsafe block
    UnsafeBlockStart {
        span: Span,
    },
    /// Mark the end of an unsafe block
    UnsafeBlockEnd {
        span: Span,
    },
    /// Create raw pointer from value: ptr = &value
    PtrFromRef {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    /// Dereference pointer: value = *ptr
    PtrDeref {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    /// Store through pointer: *ptr = value
    PtrStore {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    /// Load from pointer: value = *ptr (combined deref and load)
    PtrLoad {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    // =====================
    // 字符串指令
    // =====================
    StringLength {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    StringConcat {
        dst: Operand,
        lhs: Operand,
        rhs: Operand,
        span: Span,
    },
    /// #385 定案 D3：`s[i]` —— 标量值（码点）下标取字符，产出**单字符
    /// String**（单字符统一用 String 表示，与 chars()/substring 同域）；
    /// 越界/负索引运行时报 E6003。
    StringGetChar {
        dst: Operand,
        src: Operand,
        index: Operand,
        span: Span,
    },
    StringFromInt {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    StringFromFloat {
        dst: Operand,
        src: Operand,
        span: Span,
    },
    // =====================
    // 闭包 Upvalue 指令
    // =====================
    LoadUpvalue {
        dst: Operand,
        upvalue_idx: usize,
        span: Span,
    },
    StoreUpvalue {
        src: Operand,
        upvalue_idx: usize,
        span: Span,
    },
    CloseUpvalue {
        src: Operand,
        span: Span,
    },
    // =====================
    // SSA 汇合
    // =====================
    /// 汇合点：每个前驱基本块提供该值的一个定义（03-ir-and-criteria.md §`Phi` 作为新
    /// `Instruction` 变体）。
    ///
    /// 构造约定：
    /// - `dst` 必为 [`Operand::Value`]；
    /// - `incoming` 按前驱 block label **升序**排列（构造时保证，便于规范化；
    ///   `verify_ssa` 检查、`normalize` 渲染前再排序）。
    ///
    /// 本批（7b.1a）只引入变体：lowering 生产构造点 0，translator 的消费臂是
    /// 带不变量注释的占位，真翻译归 7b.3（提交信息）。
    Phi {
        dst: Operand,
        incoming: Vec<(usize, Operand)>,
        span: Span,
    },
}

impl Instruction {
    /// 指令的源码位置。
    ///
    /// 刻意**不设通配臂**：新增变体若忘了带 span，此处编译失败，
    /// 而不是静默退化到"无位置"。这是位置信息可信的唯一强制手段。
    pub fn span(&self) -> Span {
        match self {
            Instruction::Move { span, .. } => *span,
            Instruction::Borrow { span, .. } => *span,
            Instruction::Load { span, .. } => *span,
            Instruction::Store { span, .. } => *span,
            Instruction::Push { span, .. } => *span,
            Instruction::Pop { span, .. } => *span,
            Instruction::Dup { span, .. } => *span,
            Instruction::Swap { span, .. } => *span,
            Instruction::Add { span, .. } => *span,
            Instruction::Sub { span, .. } => *span,
            Instruction::Mul { span, .. } => *span,
            Instruction::Div { span, .. } => *span,
            Instruction::Mod { span, .. } => *span,
            Instruction::And { span, .. } => *span,
            Instruction::Or { span, .. } => *span,
            Instruction::Xor { span, .. } => *span,
            Instruction::Shl { span, .. } => *span,
            Instruction::Shr { span, .. } => *span,
            Instruction::Sar { span, .. } => *span,
            Instruction::Neg { span, .. } => *span,
            Instruction::Not { span, .. } => *span,
            Instruction::Eq { span, .. } => *span,
            Instruction::Ne { span, .. } => *span,
            Instruction::Lt { span, .. } => *span,
            Instruction::Le { span, .. } => *span,
            Instruction::Gt { span, .. } => *span,
            Instruction::Ge { span, .. } => *span,
            Instruction::Jmp { span, .. } => *span,
            Instruction::JmpIf { span, .. } => *span,
            Instruction::JmpIfNot { span, .. } => *span,
            Instruction::Call { span, .. } => *span,
            Instruction::CallVirt { span, .. } => *span,
            Instruction::CallDyn { span, .. } => *span,
            Instruction::Ret { span, .. } => *span,
            Instruction::Alloc { span, .. } => *span,
            Instruction::Free { span, .. } => *span,
            Instruction::AllocArray { span, .. } => *span,
            Instruction::AllocFixedArray { span, .. } => *span,
            Instruction::LoadField { span, .. } => *span,
            Instruction::StoreField { span, .. } => *span,
            Instruction::LoadIndex { span, .. } => *span,
            Instruction::StoreIndex { span, .. } => *span,
            Instruction::Contains { span, .. } => *span,
            Instruction::Spawn { span, .. } => *span,
            Instruction::SpawnFromList { span, .. } => *span,
            Instruction::Yield { span, .. } => *span,
            Instruction::HeapAlloc { span, .. } => *span,
            Instruction::CreateStruct { span, .. } => *span,
            Instruction::NewDict { span, .. } => *span,
            Instruction::NewTuple { span, .. } => *span,
            Instruction::NewRange { span, .. } => *span,
            Instruction::CreateVariant { span, .. } => *span,
            Instruction::VariantTag { span, .. } => *span,
            Instruction::VariantPayload { span, .. } => *span,
            Instruction::MakeClosure { span, .. } => *span,
            Instruction::Drop { span, .. } => *span,
            Instruction::ArcNew { span, .. } => *span,
            Instruction::RcNew { span, .. } => *span,
            Instruction::ArcClone { span, .. } => *span,
            Instruction::ArcDrop { span, .. } => *span,
            Instruction::UnsafeBlockStart { span, .. } => *span,
            Instruction::UnsafeBlockEnd { span, .. } => *span,
            Instruction::PtrFromRef { span, .. } => *span,
            Instruction::PtrDeref { span, .. } => *span,
            Instruction::PtrStore { span, .. } => *span,
            Instruction::PtrLoad { span, .. } => *span,
            Instruction::StringLength { span, .. } => *span,
            Instruction::StringConcat { span, .. } => *span,
            Instruction::StringGetChar { span, .. } => *span,
            Instruction::StringFromInt { span, .. } => *span,
            Instruction::StringFromFloat { span, .. } => *span,
            Instruction::LoadUpvalue { span, .. } => *span,
            Instruction::StoreUpvalue { span, .. } => *span,
            Instruction::CloseUpvalue { span, .. } => *span,
            Instruction::Phi { span, .. } => *span,
        }
    }

    /// 遍历本条指令的**全部操作数位**（定义位与使用位一视同仁），供 IR→IR 变换
    /// 统一改写（槽位重排、常量物化等）。
    ///
    /// 与 `verify` 的 def/use 提取不是同一问题：那两处回答「这个操作数是被定义还是
    /// 被使用」（数据流判据），本函数只回答「这个变体有哪些操作数位」。变换侧不需要
    /// 区分——重排槽号要改所有位，物化被擦除的编译期槽也只按「所有位」扫一遍。
    ///
    /// 新增指令变体时必须在这里补臂（穷尽 match，无通配臂）。
    pub fn for_each_operand_mut(
        &mut self,
        f: &mut impl FnMut(&mut Operand),
    ) {
        match self {
            Instruction::Move { dst, src, .. }
            | Instruction::Borrow { dst, src, .. }
            | Instruction::Load { dst, src, .. }
            | Instruction::Store { dst, src, .. }
            | Instruction::Neg { dst, src, .. }
            | Instruction::Not { dst, src, .. }
            | Instruction::LoadField { dst, src, .. }
            | Instruction::ArcNew { dst, src, .. }
            | Instruction::RcNew { dst, src, .. }
            | Instruction::ArcClone { dst, src, .. }
            | Instruction::PtrFromRef { dst, src, .. }
            | Instruction::PtrDeref { dst, src, .. }
            | Instruction::PtrStore { dst, src, .. }
            | Instruction::PtrLoad { dst, src, .. }
            | Instruction::StringLength { dst, src, .. }
            | Instruction::StringFromInt { dst, src, .. }
            | Instruction::StringFromFloat { dst, src, .. } => {
                f(dst);
                f(src);
            }
            Instruction::Add { dst, lhs, rhs, .. }
            | Instruction::Sub { dst, lhs, rhs, .. }
            | Instruction::Mul { dst, lhs, rhs, .. }
            | Instruction::Div { dst, lhs, rhs, .. }
            | Instruction::Mod { dst, lhs, rhs, .. }
            | Instruction::And { dst, lhs, rhs, .. }
            | Instruction::Or { dst, lhs, rhs, .. }
            | Instruction::Xor { dst, lhs, rhs, .. }
            | Instruction::Shl { dst, lhs, rhs, .. }
            | Instruction::Shr { dst, lhs, rhs, .. }
            | Instruction::Sar { dst, lhs, rhs, .. }
            | Instruction::Eq { dst, lhs, rhs, .. }
            | Instruction::Ne { dst, lhs, rhs, .. }
            | Instruction::Lt { dst, lhs, rhs, .. }
            | Instruction::Le { dst, lhs, rhs, .. }
            | Instruction::Gt { dst, lhs, rhs, .. }
            | Instruction::Ge { dst, lhs, rhs, .. }
            | Instruction::StringConcat { dst, lhs, rhs, .. } => {
                f(dst);
                f(lhs);
                f(rhs);
            }
            Instruction::Pop { dst, .. }
            | Instruction::AllocFixedArray { dst, .. }
            | Instruction::HeapAlloc { dst, .. }
            | Instruction::LoadUpvalue { dst, .. } => f(dst),
            Instruction::Push { src, .. }
            | Instruction::Free { src, .. }
            | Instruction::Drop { src, .. }
            | Instruction::ArcDrop { src, .. }
            | Instruction::StoreUpvalue { src, .. }
            | Instruction::CloseUpvalue { src, .. } => f(src),
            Instruction::Dup { .. }
            | Instruction::Swap { .. }
            | Instruction::Jmp { .. }
            | Instruction::Yield { .. }
            | Instruction::UnsafeBlockStart { .. }
            | Instruction::UnsafeBlockEnd { .. } => {}
            Instruction::JmpIf { cond, .. } | Instruction::JmpIfNot { cond, .. } => f(cond),
            Instruction::Call {
                dst, func, args, ..
            }
            | Instruction::CallDyn {
                dst, func, args, ..
            } => {
                if let Some(d) = dst {
                    f(d);
                }
                f(func);
                for a in args {
                    f(a);
                }
            }
            Instruction::CallVirt { dst, obj, args, .. } => {
                if let Some(d) = dst {
                    f(d);
                }
                f(obj);
                for a in args {
                    f(a);
                }
            }
            Instruction::Ret { value, .. } => {
                if let Some(v) = value {
                    f(v);
                }
            }
            Instruction::Alloc { dst, size, .. } => {
                f(dst);
                f(size);
            }
            Instruction::AllocArray {
                dst,
                size,
                elem_size,
                ..
            } => {
                f(dst);
                f(size);
                f(elem_size);
            }
            Instruction::StoreField { dst, src, .. } => {
                f(dst);
                f(src);
            }
            Instruction::LoadIndex {
                dst, src, index, ..
            } => {
                f(dst);
                f(src);
                f(index);
            }
            Instruction::StoreIndex {
                dst, index, src, ..
            } => {
                f(dst);
                f(index);
                f(src);
            }
            Instruction::Contains {
                dst,
                elem,
                container,
                ..
            } => {
                f(dst);
                f(elem);
                f(container);
            }
            Instruction::Spawn {
                closures, result, ..
            } => {
                for c in closures {
                    f(c);
                }
                f(result);
            }
            Instruction::SpawnFromList {
                closures_list,
                result,
                ..
            } => {
                f(closures_list);
                f(result);
            }
            Instruction::CreateStruct { dst, fields, .. } => {
                f(dst);
                for x in fields {
                    f(x);
                }
            }
            Instruction::NewDict {
                dst, keys, values, ..
            } => {
                f(dst);
                for k in keys {
                    f(k);
                }
                for v in values {
                    f(v);
                }
            }
            Instruction::NewTuple { dst, items, .. } => {
                f(dst);
                for i in items {
                    f(i);
                }
            }
            Instruction::NewRange {
                dst,
                start,
                end,
                step,
                ..
            } => {
                f(dst);
                f(start);
                f(end);
                f(step);
            }
            Instruction::CreateVariant { dst, payload, .. } => {
                f(dst);
                f(payload);
            }
            Instruction::VariantTag { dst, obj, .. }
            | Instruction::VariantPayload { dst, obj, .. } => {
                f(dst);
                f(obj);
            }
            Instruction::MakeClosure { dst, env, .. } => {
                f(dst);
                for e in env {
                    f(e);
                }
            }
            Instruction::StringGetChar {
                dst, src, index, ..
            } => {
                f(dst);
                f(src);
                f(index);
            }
            // `dst` 是定义位，每个 `incoming` 输入是使用位——本函数一视同仁。
            Instruction::Phi { dst, incoming, .. } => {
                f(dst);
                for (_, op) in incoming {
                    f(op);
                }
            }
        }
    }
}

impl Instruction {
    /// 槽位语义判定哲学：def = 槽位本身被赋予新值（之后读该槽得到新值）；
    /// use = 槽位当前值被读取。StoreField / StoreIndex / PtrStore 的 dst 是
    /// 容器/指针（读），写入的是其内部字段而非槽位本身。
    pub fn def_operands(&self) -> Vec<&Operand> {
        match self {
            Instruction::Move { dst, .. }
            | Instruction::Borrow { dst, .. }
            | Instruction::Load { dst, .. }
            | Instruction::Store { dst, .. }
            | Instruction::Pop { dst, .. }
            | Instruction::Neg { dst, .. }
            | Instruction::Not { dst, .. }
            | Instruction::Alloc { dst, .. }
            | Instruction::AllocArray { dst, .. }
            | Instruction::AllocFixedArray { dst, .. }
            | Instruction::LoadField { dst, .. }
            | Instruction::LoadIndex { dst, .. }
            | Instruction::Contains { dst, .. }
            | Instruction::HeapAlloc { dst, .. }
            | Instruction::CreateStruct { dst, .. }
            | Instruction::NewDict { dst, .. }
            | Instruction::NewTuple { dst, .. }
            | Instruction::NewRange { dst, .. }
            | Instruction::CreateVariant { dst, .. }
            | Instruction::VariantTag { dst, .. }
            | Instruction::VariantPayload { dst, .. }
            | Instruction::MakeClosure { dst, .. }
            | Instruction::ArcNew { dst, .. }
            | Instruction::RcNew { dst, .. }
            | Instruction::ArcClone { dst, .. }
            | Instruction::PtrFromRef { dst, .. }
            | Instruction::PtrDeref { dst, .. }
            | Instruction::PtrLoad { dst, .. }
            | Instruction::StringLength { dst, .. }
            | Instruction::StringConcat { dst, .. }
            | Instruction::StringGetChar { dst, .. }
            | Instruction::StringFromInt { dst, .. }
            | Instruction::StringFromFloat { dst, .. }
            | Instruction::LoadUpvalue { dst, .. } => vec![dst],
            Instruction::Add { dst, .. }
            | Instruction::Sub { dst, .. }
            | Instruction::Mul { dst, .. }
            | Instruction::Div { dst, .. }
            | Instruction::Mod { dst, .. }
            | Instruction::And { dst, .. }
            | Instruction::Or { dst, .. }
            | Instruction::Xor { dst, .. }
            | Instruction::Shl { dst, .. }
            | Instruction::Shr { dst, .. }
            | Instruction::Sar { dst, .. }
            | Instruction::Eq { dst, .. }
            | Instruction::Ne { dst, .. }
            | Instruction::Lt { dst, .. }
            | Instruction::Le { dst, .. }
            | Instruction::Gt { dst, .. }
            | Instruction::Ge { dst, .. } => vec![dst],
            Instruction::Call { dst, .. }
            | Instruction::CallVirt { dst, .. }
            | Instruction::CallDyn { dst, .. } => dst.iter().collect(),
            Instruction::Spawn { result, .. } | Instruction::SpawnFromList { result, .. } => {
                vec![result]
            }
            Instruction::Push { .. }
            | Instruction::Dup { .. }
            | Instruction::Swap { .. }
            | Instruction::Jmp { .. }
            | Instruction::JmpIf { .. }
            | Instruction::JmpIfNot { .. }
            | Instruction::Ret { .. }
            | Instruction::Free { .. }
            | Instruction::StoreField { .. }
            | Instruction::StoreIndex { .. }
            | Instruction::Yield { .. }
            | Instruction::Drop { .. }
            | Instruction::ArcDrop { .. }
            | Instruction::UnsafeBlockStart { .. }
            | Instruction::UnsafeBlockEnd { .. }
            | Instruction::PtrStore { .. }
            | Instruction::StoreUpvalue { .. }
            | Instruction::CloseUpvalue { .. } => Vec::new(),
            // Phi 的 dst 是 SSA 值的定义点（07 第一层「值定义唯一性」的 def 面）
            Instruction::Phi { dst, .. } => vec![dst],
        }
    }

    pub fn use_operands(&self) -> Vec<&Operand> {
        match self {
            Instruction::Move { src, .. }
            | Instruction::Borrow { src, .. }
            | Instruction::Load { src, .. }
            | Instruction::Store { src, .. }
            | Instruction::Push { src, .. }
            | Instruction::Neg { src, .. }
            | Instruction::Not { src, .. }
            | Instruction::Free { src, .. }
            | Instruction::Drop { src, .. }
            | Instruction::ArcDrop { src, .. }
            | Instruction::PtrLoad { src, .. }
            | Instruction::StringLength { src, .. }
            | Instruction::StringFromInt { src, .. }
            | Instruction::StringFromFloat { src, .. }
            | Instruction::StoreUpvalue { src, .. }
            | Instruction::CloseUpvalue { src, .. } => vec![src],
            Instruction::Add { lhs, rhs, .. }
            | Instruction::Sub { lhs, rhs, .. }
            | Instruction::Mul { lhs, rhs, .. }
            | Instruction::Div { lhs, rhs, .. }
            | Instruction::Mod { lhs, rhs, .. }
            | Instruction::And { lhs, rhs, .. }
            | Instruction::Or { lhs, rhs, .. }
            | Instruction::Xor { lhs, rhs, .. }
            | Instruction::Shl { lhs, rhs, .. }
            | Instruction::Shr { lhs, rhs, .. }
            | Instruction::Sar { lhs, rhs, .. }
            | Instruction::Eq { lhs, rhs, .. }
            | Instruction::Ne { lhs, rhs, .. }
            | Instruction::Lt { lhs, rhs, .. }
            | Instruction::Le { lhs, rhs, .. }
            | Instruction::Gt { lhs, rhs, .. }
            | Instruction::Ge { lhs, rhs, .. }
            | Instruction::StringConcat { lhs, rhs, .. } => vec![lhs, rhs],
            Instruction::Pop { .. }
            | Instruction::Dup { .. }
            | Instruction::Swap { .. }
            | Instruction::Jmp { .. }
            | Instruction::Yield { .. }
            | Instruction::UnsafeBlockStart { .. }
            | Instruction::UnsafeBlockEnd { .. }
            | Instruction::LoadUpvalue { .. } => Vec::new(),
            Instruction::JmpIf { cond, .. } | Instruction::JmpIfNot { cond, .. } => vec![cond],
            Instruction::Call { func, args, .. } | Instruction::CallDyn { func, args, .. } => {
                let mut v = vec![func];
                v.extend(args);
                v
            }
            Instruction::CallVirt { obj, args, .. } => {
                let mut v = vec![obj];
                v.extend(args);
                v
            }
            Instruction::Ret { value, .. } => value.iter().collect(),
            Instruction::Alloc { size, .. } => vec![size],
            Instruction::AllocArray {
                size, elem_size, ..
            } => vec![size, elem_size],
            Instruction::AllocFixedArray { .. } => Vec::new(),
            Instruction::LoadField { src, .. } => vec![src],
            // StoreField/StoreIndex：dst 是容器（读），写入其内部而非槽位本身
            Instruction::StoreField { dst, src, .. } => vec![dst, src],
            Instruction::LoadIndex { src, index, .. } => vec![src, index],
            Instruction::StoreIndex {
                dst, index, src, ..
            } => vec![dst, index, src],
            Instruction::Contains {
                elem, container, ..
            } => vec![elem, container],
            Instruction::Spawn { closures, .. } => closures.iter().collect(),
            Instruction::SpawnFromList { closures_list, .. } => vec![closures_list],
            Instruction::HeapAlloc { .. } => Vec::new(),
            Instruction::CreateStruct { fields, .. } => fields.iter().collect(),
            Instruction::NewDict { keys, values, .. } => keys.iter().chain(values.iter()).collect(),
            Instruction::NewTuple { items, .. } => items.iter().collect(),
            Instruction::NewRange {
                start, end, step, ..
            } => vec![start, end, step],
            Instruction::CreateVariant { payload, .. } => vec![payload],
            Instruction::VariantTag { obj, .. } | Instruction::VariantPayload { obj, .. } => {
                vec![obj]
            }
            Instruction::MakeClosure { env, .. } => env.iter().collect(),
            Instruction::ArcNew { src, .. }
            | Instruction::RcNew { src, .. }
            | Instruction::ArcClone { src, .. } => {
                vec![src]
            }
            Instruction::PtrFromRef { src, .. } | Instruction::PtrDeref { src, .. } => vec![src],
            Instruction::PtrStore { dst, src, .. } => vec![dst, src],
            Instruction::StringGetChar { src, index, .. } => vec![src, index],
            // Phi 的每个 incoming 输入都是使用点（来自前驱的值）
            Instruction::Phi { incoming, .. } => incoming.iter().map(|(_, op)| op).collect(),
        }
    }
}

/// 基本块：一段连续指令 + 块级 CFG 出边。
///
/// 生产构造点一律走 [`partition_blocks`]（lower / codegen 的唯一块构造入口）：
/// `label` 按布局序稠密发放（0..N-1），`successors` 是按块尾终结指令与布局推导
/// 的**块级后继**。两套坐标并存：块级 CFG 用块 `label` 作边端点，而
/// `Jmp` / `JmpIf` / `JmpIfNot` 的 `target` 仍是函数内展平的**绝对指令下标**
/// （[`partition_blocks`] 是两者之间唯一的映射点）。
#[derive(Debug, Clone)]
pub struct BasicBlock {
    pub label: usize,
    pub instructions: Vec<Instruction>,
    /// 块级后继：块 `label` 集，升序去重（`verify_ssa` 的块级前驱由它反推）。
    pub successors: Vec<usize>,
}

/// 把展平的指令序列切成真实基本块，并填好块级 CFG。
///
/// 这是 `lower` / `codegen` 的**唯一**块构造入口（禁令三：切分与出边规则不得在
/// 调用点各写一份）。设计依据：03-ir-and-criteria.md §目标设计「`Phi` 作为新 `Instruction`
/// 变体」三条构造约束之二——`Phi` 的 incoming 键是块 `label`，前驱集从
/// [`BasicBlock::successors`] 反推，故块必须是真基本块且 CFG 必须真实。
///
/// 切分点（leader）：
/// 1. 函数入口（下标 0）；
/// 2. 每条 `Jmp` / `JmpIf` / `JmpIfNot` 的目标下标（越界目标跳过——那是
///    `verify` 的「jump 目标存在」判据该报的违规，不是本函数的职责）；
/// 3. 每条跳转 / `Ret` 之后的下一条指令。
///
/// 块级出边只看块尾终结指令与指令布局（块之间按 `blocks` 顺序相邻，故「下一条
/// 指令所属块」= 布局上的下一块）：
/// - `Jmp` → 目标指令所属块；
/// - `JmpIf` / `JmpIfNot` → 目标指令所属块 + 布局上的下一块（落空边）；
/// - `Ret` → 无出边；
/// - 其余块尾（布局落空）→ 布局上的下一块；末块的落空不产生边。
///
/// 边连的是块 `label`，所以「块内跳转」在切分后不存在（跳转目标必是 leader ⇒
/// 必是新块首）；自环只来自「跳转目标正是本块块首」的真循环。跳转目标的
/// **坐标不变**（仍是展平绝对指令下标），因此 `translator` 的
/// `global_ir_index` 回填表、`verify` 的指令级 CFG 与 `.42` 字节码都不受影响
/// （提交信息）。
pub fn partition_blocks(instructions: Vec<Instruction>) -> Vec<BasicBlock> {
    let total = instructions.len();
    if total == 0 {
        // 空体保持「一块、label 0、无出边」的形态（既有渲染与翻译路径对空体的
        // 处理都基于这个形态）。
        return vec![BasicBlock {
            label: 0,
            instructions: Vec::new(),
            successors: Vec::new(),
        }];
    }

    // 1. 标记 leader
    let mut is_leader = vec![false; total];
    is_leader[0] = true;
    for (i, instr) in instructions.iter().enumerate() {
        let (target, ends_block) = match instr {
            Instruction::Jmp { target, .. } => (Some(*target), true),
            Instruction::JmpIf { target, .. } | Instruction::JmpIfNot { target, .. } => {
                (Some(*target), true)
            }
            Instruction::Ret { .. } => (None, true),
            _ => (None, false),
        };
        if let Some(target) = target {
            if target < total {
                is_leader[target] = true;
            }
        }
        if ends_block && i + 1 < total {
            is_leader[i + 1] = true;
        }
    }

    // 2. 切分；同时记下「展平指令下标 → 块 label」的唯一映射
    let mut blocks: Vec<BasicBlock> = Vec::new();
    let mut label_of_index = vec![0usize; total];
    let mut current_block = 0usize;
    for (i, instr) in instructions.into_iter().enumerate() {
        if is_leader[i] {
            blocks.push(BasicBlock {
                label: blocks.len(),
                instructions: Vec::new(),
                successors: Vec::new(),
            });
            current_block = blocks.len() - 1;
        }
        label_of_index[i] = blocks[current_block].label;
        blocks[current_block].instructions.push(instr);
    }

    // 3. 块级出边
    let block_count = blocks.len();
    for index in 0..block_count {
        let fallthrough = blocks.get(index + 1).map(|next| next.label);
        let mut successors: Vec<usize> = Vec::new();
        match blocks[index].instructions.last() {
            Some(Instruction::Jmp { target, .. }) => {
                if let Some(block) = label_of_index.get(*target) {
                    successors.push(*block);
                }
            }
            Some(Instruction::JmpIf { target, .. } | Instruction::JmpIfNot { target, .. }) => {
                if let Some(block) = label_of_index.get(*target) {
                    successors.push(*block);
                }
                successors.extend(fallthrough);
            }
            Some(Instruction::Ret { .. }) => {}
            _ => successors.extend(fallthrough),
        }
        successors.sort_unstable();
        successors.dedup();
        blocks[index].successors = successors;
    }
    blocks
}

/// SSA 值信息（03-ir-and-criteria.md §值标识方式）：与 `locals` 并存的**值表**。
///
/// `locals` 承载可寻址具名变量（可能多次定义），本表承载单定义 SSA 值
/// （`Operand::Value`）——locals 的存在不违反 SSA，它就是 SSA 之外的存储部分
/// （LLVM 的 alloca 模型）。
///
/// 7b.1b 建立结构与访问器；7f.1（AOT 分支）起生产侧由
/// `middle::ir::ssa::construct_ssa` 真实填充（Phi/重命名值与真实
/// `defining_block`），`verify_ssa` 读取该表做一致性检查。
#[derive(Debug, Clone)]
pub struct ValueInfo {
    /// 值类型（收敛后的单一 `MonoType`）
    pub ty: MonoType,
    /// 调试名（来自被消除的具名槽位），`None` 表示纯临时值
    pub debug_name: Option<String>,
    /// 定义所在基本块的 label
    pub defining_block: usize,
}

/// 函数体形态
///
/// RFC-010 §328：`{}` 在 YaoXiang 中是依赖驱动计算单元。
/// 当返回类型是 `Type` 时，`{}` 是类型字面量（字段/变体列表）；
/// 当返回类型是值类型时，`{}` 是代码块（指令序列）。
#[derive(Debug, Clone)]
pub enum FunctionBody {
    /// 返回值是值 → {} 是代码块
    Code {
        blocks: Vec<BasicBlock>,
        entry: usize,
        locals: Vec<LocalSlot>,
        /// SSA 值表（与 `locals` 并存；7b.2 起由 `next_temp_reg` 生产 `Operand::Value`）
        values: Vec<ValueInfo>,
        /// 值 → 寄存器槽的**过渡映射**（7b.2 引入；与 `values` 同索引，index = `ValueId`）。
        ///
        /// 槽号由 lowering 既有的临时槽分配器（`next_temp` / `temp_high_water` /
        /// 三处语句级回收）给出——7b.2 不改分配语义，故这里原样记录，使 codegen 能还原
        /// 与改动前相同的字节码槽号（C4 行为等价）。7b.4 的线性扫描分配器接管后
        /// 重算本表（提交信息）。
        value_slots: Vec<usize>,
    },
    /// 返回值是类型 → {} 是类型字面量
    ///
    /// 载荷是 IR 原生的收窄形状（[`TypeDeclBody`]）：只保留 IR 真正消费的信息，
    /// 不再携带语法层 `ast::Type`。
    TypeDecl { body: TypeDeclBody },
}

/// 类型声明的 IR 原生载体（收窄）。
///
/// **收窄口径**：IR 只消费三样东西——① 字段的个数与顺序；② 每个字段的
/// 类型（`MonoType`）；③ 该类型在字节码类型表里的项（[`TypeDeclBody::self_type`]）。
/// **默认值表达式 / const 界表达式 / 匿名方法绑定 / span 一律不进**：默认值在
/// `lower` 已降级成指令、const 界在类型检查层消费、匿名绑定在 `register_type_bindings`
/// 另有归宿；span 只在源码诊断里有意义，而 IR 快照按文本比对（保留 span 会让快照
/// 携带源码偏移，见 03-ir-and-criteria §快照「剥离 Span」一项此前并未真正成立）。
#[derive(Debug, Clone)]
pub struct TypeDeclBody {
    /// 字段表：顺序 = 构造参数序
    pub fields: Vec<TypeDeclField>,
    /// 该类型在字节码类型表（`BytecodeModule::type_table`）里的项
    pub self_type: MonoType,
    /// 声明类型的**身份**（module + 定义名；类型身份）。
    ///
    /// 由 lower 按定义所在单元的模块键给出（单文件 = 平路径），是构造器
    /// 合成面唯一可用的身份来源——codegen 不能把 IR 函数名（可能已限定）
    /// 按点切分反解（类型身份禁止按点处理身份串）。
    pub identity: crate::frontend::core::types::identity::Nominal,
    /// 单参数精化谓词声明的约束体（如 `Positive: (x: Int) -> Type = { x > 0 }` 的 `x > 0`），
    /// 由 `sema::predicate_resolver::collect_predicate_defs` 单源提取，仅供后端 PGO 消费；
    /// 非谓词声明恒为 `None`，`normalize_module` 不打印（零快照影响）。
    pub predicate_constraint: Option<Box<crate::frontend::core::types::const_data::ConstExpr>>,
}

/// 类型声明的一个字段（IR 原生）。
///
/// 字段名与 `is_mut` / `has_default` 只服务**快照与诊断可读性**，不参与任何 IR 决策；
/// 默认值**表达式**不进本结构（见 [`TypeDeclBody`] 的收窄口径）。
#[derive(Debug, Clone)]
pub struct TypeDeclField {
    /// 字段名。IR 不按名查找；AST 侧字段恒有名字，故这里不是 `Option`。
    pub name: String,
    /// 字段类型（构造参数类型；AST→`MonoType` 的降级在 `lower` 完成）
    pub ty: MonoType,
    /// 字段可变性标记（快照显示用）
    pub is_mut: bool,
    /// 是否有默认值**标记**（默认值表达式不进载体，它在 `lower` 已降级成指令）
    pub has_default: bool,
    /// 量词读数（6.9.5-B.1a / H1）：`Some(Zero)` = witness 字段，`None` = data 字段。
    ///
    /// 只服务快照与后续阶段的判定输入；B.1a 的所有构造点都写 `None`
    ///（witness 的产出入 B.2）。
    pub quantity: Option<crate::ast::Quantity>,
    /// 是否为**函数类型字段**（方法）。
    ///
    /// SPEC `type-system.md:443`：函数类型字段不生成构造参数。载体必须能表达这个
    /// 区分；但 `translator::synthesize_constructor` 目前仍按历史行为把两类字段都算
    /// 进构造参数（已知不一致，登记见提交信息——本轮不改行为）。
    pub is_method: bool,
}

/// 生成帧身份。
///
/// 一次**嵌套函数体**生成（函数 / 方法 / lambda / 匿名绑定 / 柯里层）对应一个帧号，
/// 由 `lower::scope::NestedBodyGuard` 的两个构造函数发放；同一帧内登记的全部槽位
/// 共享同一个号码。
///
/// 与 `DefId` 的分工：`DefId` 是**绑定名**的身份（`assign_defs` 按最终名字 intern，
/// mono 特化重命名后失效）；帧号是**生成期槽位表归属**的身份，与名字无关，也不受
/// mono 改名影响。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FrameId(pub u32);

/// 局部变量槽位：类型 + 源码名 + 作用域深度 + 登记帧。
///
/// `name` 为 `None` 表示编译器内部临时寄存器（无对应源码变量）。
/// 用 `Option` 而非空串：调用方必须显式处理“无名字”，
/// 避免 `""` 被当成合法名字传播到诊断里。
#[derive(Debug, Clone)]
pub struct LocalSlot {
    /// 源码变量名（实现体侧参数/局部名）；临时寄存器为 None
    pub name: Option<String>,
    /// 声明头侧绑定的形参名（如 `f: (a: Int, b: Positive(a)) -> Int = (x, a) => ...`
    /// 中第 0 槽为 `Some("a")`、第 1 槽为 `Some("b")`）；未命名/临时槽为 `None`。
    /// 供 PGO 等下游校验精化谓词自绑定身份，避免实现头改名触发同名碰撞。
    pub declared_name: Option<String>,
    pub ty: MonoType,
    /// 作用域深度（0 = 函数参数层），供嵌套作用域重名消歧
    pub scope_depth: usize,
    /// 该槽绑定的**量词事实**（量词读数 / issue #533）。
    ///
    /// 具名绑定取声明侧同一份事实（`ast::Param::quantity` 的投影）；临时槽与
    /// 无名来源为 `None`（= 未解析，不是「默认 q=1」）。擦除前识别 q=0 引用靠它，
    /// 故它是**绑定事实的 IR 侧投影**，不是第二张旁表：`FunctionIR` 不挂 quantity 表。
    pub quantity: Option<Quantity>,
    /// 登记该槽的**生成帧**（见 [`FrameId`]）——槽位身份，不是名字。
    ///
    /// 一张槽位表里出现两种帧号 = 该表被两个函数体生成期共用（lower 的
    /// `cur_locals` save/restore 失败）。这正是「内层隔离」不变量要抓的形态，
    /// 它在判据里取代了「按名字求交集」。
    ///
    /// `None` = 无生成来源：只出现在手工构造的测试 IR 与 mono/codegen 合成的
    /// 槽位上——不参与判定（「未解析」不是「本帧」）。
    pub origin: Option<FrameId>,
}

impl LocalSlot {
    /// 无名槽位（编译器临时寄存器），无生成帧归属。
    pub fn temp(ty: MonoType) -> Self {
        Self {
            name: None,
            declared_name: None,
            ty,
            scope_depth: 0,
            quantity: None,
            origin: None,
        }
    }

    /// 无名槽位，且**归属指定生成帧**：`lower` 在自己的帧内补空槽时用它。
    ///
    /// 与 [`Self::temp`] 的区别是身份：`temp` 表示「无来源」（手工 IR / 合成槽），
    /// 本构造函数表示「本帧登记的空槽」——泄漏判定靠的正是这个区别。
    pub fn temp_in(
        ty: MonoType,
        origin: FrameId,
    ) -> Self {
        Self {
            name: None,
            declared_name: None,
            ty,
            scope_depth: 0,
            quantity: None,
            origin: Some(origin),
        }
    }
}

/// Function IR
#[derive(Debug, Clone)]
pub struct FunctionIR {
    pub name: String,
    /// 绑定身份（生成期经 SymbolTable intern；测试手工构造可为 None）
    pub def: Option<DefId>,
    pub params: Vec<MonoType>,
    pub return_type: MonoType,
    pub body: FunctionBody,
    /// 泛型参数列表
    /// Some(["T", "U"]) 表示泛型函数定义
    /// None 表示普通函数或已特化函数
    pub generic_params: Option<Vec<String>>,
}

impl FunctionIR {
    /// 迭代所有指令（TypeDecl 返回空迭代器）
    pub fn all_instructions(&self) -> Box<dyn Iterator<Item = &Instruction> + '_> {
        match &self.body {
            FunctionBody::Code { blocks, .. } => {
                Box::new(blocks.iter().flat_map(|block| block.instructions.iter()))
            }
            FunctionBody::TypeDecl { .. } => Box::new(std::iter::empty()),
        }
    }

    /// 获取基本块列表（仅 Code 体有效）
    pub fn blocks(&self) -> &[BasicBlock] {
        match &self.body {
            FunctionBody::Code { blocks, .. } => blocks,
            FunctionBody::TypeDecl { .. } => &[],
        }
    }

    /// 获取可变基本块列表（仅 Code 体有效）
    pub fn blocks_mut(&mut self) -> &mut Vec<BasicBlock> {
        match &mut self.body {
            FunctionBody::Code { blocks, .. } => blocks,
            FunctionBody::TypeDecl { .. } => panic!("blocks_mut called on TypeDecl"),
        }
    }

    /// 获取局部变量槽位（仅 Code 体有效）
    pub fn locals(&self) -> &[LocalSlot] {
        match &self.body {
            FunctionBody::Code { locals, .. } => locals,
            FunctionBody::TypeDecl { .. } => &[],
        }
    }

    /// 获取 SSA 值表（仅 Code 体有效）
    pub fn values(&self) -> &[ValueInfo] {
        match &self.body {
            FunctionBody::Code { values, .. } => values,
            FunctionBody::TypeDecl { .. } => &[],
        }
    }

    /// 获取可变 SSA 值表（仅 Code 体有效）
    pub fn values_mut(&mut self) -> &mut Vec<ValueInfo> {
        match &mut self.body {
            FunctionBody::Code { values, .. } => values,
            FunctionBody::TypeDecl { .. } => panic!("values_mut called on TypeDecl"),
        }
    }

    /// 获取值 → 寄存器槽的过渡映射（仅 Code 体有效；index = ValueId）
    pub fn value_slots(&self) -> &[usize] {
        match &self.body {
            FunctionBody::Code { value_slots, .. } => value_slots,
            FunctionBody::TypeDecl { .. } => &[],
        }
    }

    /// 获取入口基本块索引（仅 Code 体有效）
    pub fn entry(&self) -> usize {
        match &self.body {
            FunctionBody::Code { entry, .. } => *entry,
            FunctionBody::TypeDecl { .. } => 0,
        }
    }

    /// 判断是否是类型定义（而非代码函数）
    pub fn is_type_decl(&self) -> bool {
        matches!(self.body, FunctionBody::TypeDecl { .. })
    }
}

/// Constant value
#[derive(Debug, Clone)]
pub enum ConstValue {
    Void,
    Bool(bool),
    Int(i128),
    Float(f64),
    Char(char),
    String(String),
    Bytes(Vec<u8>),
    LibraryRef {
        mechanism: String,
        lib: String,
    },
    ExternRef {
        mechanism: String,
        lib: String,
        symbol: String,
    },
    /// 原生函数作值（#492）：按限定名引用的原生导出（std 内建）。
    ///
    /// IR/字节码只承载**名字**——原生函数的身份就是它在 FFI 注册表里的限定名；
    /// 运行时物化为 [`crate::backends::common::RuntimeValue::NativeFunction`]，
    /// `CallDyn` 按名分发。FFI 元数据（mechanism/lib/symbol）不在这里复制第二份：
    /// 直接调用仍由 codegen 的元数据缓存解析（`CallNative` 同一来源）。
    NativeFn(String),
}

impl ConstValue {
    /// 常量的单态类型（无稳定 `MonoType` 对应时 `None`）。
    ///
    /// 单一来源：lower 的值表类型推导与 verify 的类型一致判据共用本方法
    /// （提交信息）。
    pub fn mono_type(&self) -> Option<MonoType> {
        match self {
            Self::Void => Some(MonoType::Void),
            Self::Bool(_) => Some(MonoType::Bool),
            Self::Int(_) => Some(MonoType::Int(64)),
            Self::Float(_) => Some(MonoType::Float(64)),
            Self::Char(_) => Some(MonoType::Char),
            Self::String(_) => Some(MonoType::Generic {
                name: Nominal::flat(AsRef::<str>::as_ref(&("String")))
                    .expect("type name must be bare and non-empty"),
                args: Vec::new(),
            }),
            // Bytes / 原生函数值 / FFI 引用无稳定 MonoType 对应（信息不足）。
            Self::Bytes(_)
            | Self::LibraryRef { .. }
            | Self::ExternRef { .. }
            | Self::NativeFn(_) => None,
        }
    }
}

impl PartialEq for ConstValue {
    fn eq(
        &self,
        other: &Self,
    ) -> bool {
        match (self, other) {
            (Self::Void, Self::Void) => true,
            (Self::Bool(l0), Self::Bool(r0)) => l0 == r0,
            (Self::Int(l0), Self::Int(r0)) => l0 == r0,
            (Self::Float(l0), Self::Float(r0)) => l0.to_bits() == r0.to_bits(),
            (Self::Char(l0), Self::Char(r0)) => l0 == r0,
            (Self::String(l0), Self::String(r0)) => l0 == r0,
            (Self::Bytes(l0), Self::Bytes(r0)) => l0 == r0,
            (
                Self::LibraryRef {
                    mechanism: l0,
                    lib: l1,
                },
                Self::LibraryRef {
                    mechanism: r0,
                    lib: r1,
                },
            ) => l0 == r0 && l1 == r1,
            (Self::NativeFn(l0), Self::NativeFn(r0)) => l0 == r0,
            (
                Self::ExternRef {
                    mechanism: l0,
                    lib: l1,
                    symbol: l2,
                },
                Self::ExternRef {
                    mechanism: r0,
                    lib: r1,
                    symbol: r2,
                },
            ) => l0 == r0 && l1 == r1 && l2 == r2,
            _ => false,
        }
    }
}

impl Eq for ConstValue {}

impl std::hash::Hash for ConstValue {
    fn hash<H: std::hash::Hasher>(
        &self,
        state: &mut H,
    ) {
        core::mem::discriminant(self).hash(state);
        match self {
            Self::Void => {}
            Self::Bool(b) => b.hash(state),
            Self::Int(i) => i.hash(state),
            Self::Float(f) => f.to_bits().hash(state),
            Self::Char(c) => c.hash(state),
            Self::String(s) => s.hash(state),
            Self::Bytes(b) => b.hash(state),
            Self::NativeFn(name) => name.hash(state),
            Self::LibraryRef { mechanism, lib } => {
                mechanism.hash(state);
                lib.hash(state);
            }
            Self::ExternRef {
                mechanism,
                lib,
                symbol,
            } => {
                mechanism.hash(state);
                lib.hash(state);
                symbol.hash(state);
            }
        }
    }
}

/// FFI 库绑定 — 编译期链接的外部库
#[derive(Debug, Clone)]
pub struct FfiLibBinding {
    pub id: usize,
    pub mechanism: String,
    pub lib_name: String,
}

/// FFI 绑定 — 不透明类型或外部函数
#[derive(Debug, Clone)]
pub enum FfiBinding {
    /// 不透明类型绑定: SqliteDb: Type = lib("sym")
    TypeBinding {
        type_name: String,
        lib_id: usize,
        symbol: String,
    },
    /// 函数绑定: open: sig = lib("sym")
    FuncBinding {
        func_name: String,
        lib_id: usize,
        symbol: String,
        /// 声明侧参数类型列表（供 AOT C ABI 直接声明与编组）
        params: Vec<MonoType>,
        /// 声明侧返回类型（供 AOT C ABI 直接声明与编组）
        return_type: MonoType,
    },
}

/// 模块级全局槽位（顶层绑定）。
///
/// 顶层绑定编译为「一个槽位 + 一条初始化指令」：初始化指令在模块初始化
/// 序列中运行时求值并写入槽位，读取处走 `Operand::Global(idx)`。
#[derive(Debug, Clone)]
pub struct GlobalSlot {
    /// 绑定名（多文件模式下为限定名 `{module}.{name}`）
    pub name: String,
    /// 绑定类型
    pub ty: MonoType,
    /// 绝对槽位号（`Operand::Global(index)` 的值）。
    /// 多文件模式下由编排器预先分配，各文件共享同一布局，故跨文件引用
    /// 与定义方用同一个索引；单文件模式下即本文件内的声明顺序。
    pub index: usize,
}

/// Module IR
#[derive(Debug, Clone, Default)]
pub struct ModuleIR {
    /// 模块级全局槽位（顶层绑定）。索引即 `Operand::Global(idx)` 的槽位号。
    pub globals: Vec<GlobalSlot>,
    pub functions: Vec<FunctionIR>,
    /// 模块初始化序列：按依赖顺序求值并写入全局槽位的指令。
    /// 入口执行前先跑它（Script 模式下它本身就是程序）。
    pub init: Vec<Instruction>,
    /// `init` 每段所属的源文件序号（`source_files` 下标）。
    ///
    /// 多文件下 `init` 是各文件初始化序列的拼接，而 `Instruction` 只带
    /// Span（行/列）不带文件——没有本表就只能给所有段挂同一个 file_id，
    /// 报错指向错误的文件。#368 遗留项。
    /// 段数与 `init` 等长（每条指令一个条目）；单文件模式为空（恒 file_id 0）。
    pub init_file_ids: Vec<usize>,
    /// 模块初始化序列的局部槽位表（含源码名）。
    ///
    /// 顶层语句是 Script 模式下的程序主体，`for` 循环变量等会占用真实局部槽位；
    /// 槽位号即 `init` 指令里的寄存器号，与 `FunctionIR.body.locals` 同构。
    /// 供 codegen 给合成函数 `__yx_module_init` 生成调试信息（#368）。
    pub init_locals: Vec<LocalSlot>,
    /// FFI 库绑定 — 编译期链接的外部库
    pub ffi_libs: Vec<FfiLibBinding>,
    /// FFI 绑定 — 不透明类型或外部函数
    pub ffi_bindings: Vec<FfiBinding>,
    /// RFC-029: 入口函数的完整限定名（多文件模式）。None 时回退到查找 "main"。
    pub entry_function: Option<String>,
    /// 多文件模式：源文件路径列表（orchestrator 发现顺序），索引即 debug span 的
    /// file_id。单文件模式为空（translator 固定 file_id 0，由 CLI 装入伤口）。
    pub source_files: Vec<String>,
    /// 多文件模式：函数名 → source_files 索引（链接时按来源模块记录，#252）。
    /// mono 特化的新函数名不在表中，查询回退 0。
    pub function_files: HashMap<String, usize>,
}
