//! AOT-3.1 的值证据与能力边界（批次 3.5 起含 SSA 汇合映射）。
//!
//! 只消费经 `verify_ssa` 校验的 `ModuleIR`：`Operand::Value` 的类型取
//! `ValueInfo.ty`，`Local` 保持存储语义；本模块不重建 SSA 或类型，也不把
//! 类型证明交给 LLVM 猜测。显式未知与不支持类型按能力边界返回带值 id 的诊断。
//!
//! 汇合映射（批次 3.5）：`Phi` 的 dst 与 incoming 的类型证据同样取
//! `ValueInfo.ty`；显式未知输入（`is_explicit_unknown_type`）只在合并值没有
//! 使用点（不可观察）时放行，live 合并值则带位置显式拒绝——不把不可证明的 VM
//! 帧槽默认值物化成 `undef`。`Local` 的多前驱写—汇合读由发射层把 alloca 提升
//! 到入口块实现，本模块只保留「读点在某条路径上没有写」这一真正不支持的形态。
//!
//! 局部槽释放（S3.3 / #614）：释放事实的唯一来源是 L3——每个局部槽恰好一条
//! `Drop(Local)`、边界在变量作用域出口（for 迭代变量归当次迭代末尾）、之后任何
//! 路径都不再读同槽。L4 因此不再按「出口块 / 块内其后无同槽使用 / 具名」过滤；
//! 本模块只断言这三条上游事实（`check_local_release_facts`），发射层对每条
//! `Drop(Local)` 按槽类型执行 release + 写零（标量槽天然 no-op）。

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use anyhow::{anyhow, bail, Result};

use crate::frontend::core::sema::MonoType;
use crate::frontend::core::types::identity::Nominal;
use crate::middle::ir::ir::{
    is_explicit_unknown_type, BasicBlock, ConstValue, FunctionBody, Instruction, LocalSlot,
    ModuleIR, Operand, ValueId, ValueInfo,
};
use crate::middle::ir::verify::verify_ssa;
use crate::util::span::Span;

// `ContainerScalar::Struct(u32)` 的嵌套布局下标让 `EnumLayout` 的定长 [8]
// 载荷数组随之变大；ScalarType 全量按值传递/Copy，避免引入间接层是当前
// 嵌套 Struct 形状的既定取舍。
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScalarType {
    Void,
    Int,
    Bool,
    Float,
    String,
    /// `Vec(T)` 的指针句柄（S4.1）：LLVM 形态是 `ptr`，所有权走对象头引用
    /// 计数（`owns_heap_object` 为真），拷贝共享同一份元素区。
    Vec(ContainerScalar),
    /// `Dict(K, V)` 的指针句柄（S4.2）：LLVM 形态是 `ptr`，所有权走对象头
    /// 引用计数（`owns_heap_object` 为真），拷贝共享同一份条目区。键只收
    /// `Int`/`Bool`/`String`，值收四个标量（`from_mono` 处判定）。
    Dict {
        key: ContainerScalar,
        value: ContainerScalar,
    },
    /// `Tuple(...)` 的栈/寄存器扁平 SSA 值（Phase 2 A3）：LLVM 形态是扁平结构体
    /// `{ field0, ... }`，不再分配 32B 堆对象头。纯标量元组零 RC；含 `String` 字段时
    /// `owns_heap_object` 为真，由发射层按字段级执行 retain/release。字段数 1–4。
    Tuple(TupleShape),
    /// `Struct`（S4.5 + Phase 2 A4）：
    /// - `layout.flat == true`（模块内从未被 `StoreField` 写入的只读记录）：
    ///   LLVM 形态为扁平 SSA 结构体 `{ field0, ... }`，零堆分配、零 RC；
    /// - `layout.flat == false`（存在 `StoreField` 写入的可变记录）：
    ///   保持 `ptr` 堆句柄与对象头 RC，确保 `&mut` 别名写回对所有引用可见。
    Struct(StructLayout),
    /// The address of the record payload, without any ownership of that payload.
    RecordRef(StructLayout),
    /// `Enum` / 和类型（Phase 2 A5）：栈/寄存器扁平标签联合 `{ i32 }`（全单位变体）
    /// 或 `{ i32, [N x i64] }`（带载荷变体），零堆对象头。无 owned 载荷时零 RC；
    /// 含 `String` 载荷时按 tag 条件执行 retain/release。支持 1–8 个变体。
    Enum(EnumLayout),
    /// 函数值（批次 5.1 的非捕获闭包）：LLVM 形态是 `{ fnptr, envptr }`，
    /// 非捕获时 `envptr` 为 null。签名不在这里——调用点的参数/返回类型从
    /// `ValueInfo.ty` 的 `MonoType::Fn` 逐项核对（见 `fn_signature`）。
    Closure,
    /// RFC-026 不透明外部句柄（Phase 4）：LLVM 形态是裸 `ptr`，永不解引用、零 RC。
    OpaquePtr,
    /// `std.ownership.LocalShared(T)` 非原子强引用句柄（C2）：LLVM 形态是载荷 `ptr`
    /// （前 32B 为 `YxLocalSharedBlock`）。所有 dup/drop 由前端降级为显式原生调用，
    /// 因此 `owned_value_rule` 为 `None`，避免与隐式 RC 双重计数。
    LocalShared(ContainerScalar),
    /// `std.ownership.Weak(LocalShared(T))` 非原子弱引用句柄（C2）：LLVM 形态是载荷 `ptr`。
    LocalWeak(ContainerScalar),
}

/// Phase 4 / RFC-026：静态链接 C ABI 参数与返回值的精确机器表示。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CAbiType {
    Void,
    I8,
    I16,
    I32,
    I64,
    F32,
    F64,
    Bool,
    /// YaoXiang `String` ↔ C `const char*`（调用期临时区隔离复制）
    CStr,
    /// 不透明外部句柄 ↔ C `void*`
    OpaquePtr,
    /// 只读纯标量扁平 Struct ↔ C struct 值传/值返（零堆分配）
    FlatStruct(StructLayout),
}

/// 经分析校验的 C ABI 外部函数调用规格。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ExternCFuncSpec {
    pub(super) symbol: String,
    pub(super) lib_name: String,
    pub(super) params: Vec<(ScalarType, CAbiType)>,
    pub(super) return_type: (ScalarType, CAbiType),
}

/// 容器槽位的标量集合（S4.1 起）：`Vec(T)` 的元素与 `Dict(K, V)` 的键/值都按
/// 这份受限集合校验。**位置约束**在各自的容器构造点判定——`Dict` 的键不含
/// `Float`、键/值都不能是嵌套容器——集合本体只在这里一份。
///
/// 这是 `ScalarType` 的**受限子集**——两边不各写一份名单，而是用
/// `From`/`TryFrom` 双向转换。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ContainerScalar {
    Int,
    Bool,
    Float,
    String,
    /// 嵌套 Struct 字段：全局布局表下标。仅 Struct 字段形状使用；
    /// Vec/Dict 槽位的 `from_mono` 仍只产生前四个标量。
    Struct(u32),
}

impl ContainerScalar {
    /// 槽位位置的标量映射：只收四个标量，其余类型（含嵌套容器、聚合与
    /// 闭包值）在这里拒绝；调用方负责补源码位置与位置约束。
    fn from_mono(ty: &MonoType) -> Result<Self> {
        match ty {
            MonoType::Int(64) => Ok(Self::Int),
            MonoType::Bool => Ok(Self::Bool),
            MonoType::Float(64) => Ok(Self::Float),
            other if other.is_string() => Ok(Self::String),
            other => bail!(
                "container slot type must be Int, Bool, Float or String; got {other:?} \
                 (nested containers, aggregates and closure values are outside the AOT container slices)"
            ),
        }
    }

    pub(super) fn scalar(self) -> ScalarType {
        ScalarType::from(self)
    }

    /// 运行时槽位种类标签（`Dict` 的 `key_kind`/`value_kind`）。
    ///
    /// 与 `runtime.c` 的 `YX_DICT_SLOT_*` 逐值一致，是跨 ABI 的常量表：两侧
    /// 各写一份值、由设计文档「容器（Dict）」的 ABI 表对账——与对象头
    /// `kind` 标签同一形态。
    pub(super) fn runtime_slot_tag(self) -> u64 {
        match self {
            Self::Int => 0,
            Self::Bool => 1,
            Self::Float => 2,
            Self::String => 3,
            Self::Struct(_) => {
                unreachable!("nested Struct fields never use runtime container slot tags")
            }
        }
    }
}

impl From<ContainerScalar> for ScalarType {
    fn from(slot: ContainerScalar) -> Self {
        match slot {
            ContainerScalar::Int => Self::Int,
            ContainerScalar::Bool => Self::Bool,
            ContainerScalar::Float => Self::Float,
            ContainerScalar::String => Self::String,
            ContainerScalar::Struct(id) => Self::Struct(struct_field_layout(id)),
        }
    }
}

/// 嵌套 Struct 字段布局的进程内驻留表（S4.6 递归形状）。`ContainerScalar` 必须
/// 保持 Copy，嵌套字段用不透明下标引用完整的 `StructLayout`；相同布局驻留到
/// 同一 id，使 `StructLayout` 的 Eq/Hash 仍按结构身份工作。
static STRUCT_FIELD_LAYOUTS: OnceLock<Mutex<Vec<StructLayout>>> = OnceLock::new();

fn intern_struct_field_layout(layout: StructLayout) -> u32 {
    let table = STRUCT_FIELD_LAYOUTS.get_or_init(|| Mutex::new(Vec::new()));
    let mut guard = table.lock().expect("Struct layout table poisoned");
    if let Some(index) = guard.iter().position(|existing| *existing == layout) {
        return index as u32;
    }
    guard.push(layout);
    (guard.len() - 1) as u32
}

fn struct_field_layout(id: u32) -> StructLayout {
    let table = STRUCT_FIELD_LAYOUTS.get_or_init(|| Mutex::new(Vec::new()));
    let guard = table.lock().expect("Struct layout table poisoned");
    *guard
        .get(id as usize)
        .expect("nested Struct layout id must be registered before use")
}

impl TryFrom<ScalarType> for ContainerScalar {
    type Error = ();

    fn try_from(ty: ScalarType) -> std::result::Result<Self, Self::Error> {
        match ty {
            ScalarType::Int => Ok(Self::Int),
            ScalarType::Bool => Ok(Self::Bool),
            ScalarType::Float => Ok(Self::Float),
            ScalarType::String => Ok(Self::String),
            _ => Err(()),
        }
    }
}

/// `Tuple(...)` 的形状（S4.3）：字段数 1–4，字段只收 `ContainerScalar` 的
/// 四个标量。用定长数组而不是堆表，`ScalarType` 保持 `Copy`，分析层与发射层
/// 共享同一份形状值；字段类型不另写第二份名单。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct TupleShape {
    fields: [ContainerScalar; 8],
    len: u8,
}

/// Struct 布局（S4.5 + Phase 2 A4）：字段形状与是否栈扁平值表示。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct StructLayout {
    pub(super) shape: StructShape,
    /// `true` = 模块内从未被 `StoreField` 写入，映射为扁平 LLVM SSA struct（零堆分配/零 RC）；
    /// `false` = 存在 `StoreField` 写入，保持堆对象头指针句柄以确保别名写回可见。
    pub(super) flat: bool,
}

impl StructLayout {
    pub(super) fn len(self) -> usize {
        self.shape.len()
    }

    pub(super) fn field(
        self,
        index: usize,
    ) -> Option<ContainerScalar> {
        self.shape.field(index)
    }

    pub(super) fn fields(self) -> std::iter::Take<std::array::IntoIter<ContainerScalar, 8>> {
        self.shape.fields()
    }
}

/// Struct 数据字段的形状（S4.5 第一片）：与 Tuple 共用同一份定长字段形状。
/// 对象 kind 区别两者，字段布局不另写一份。
pub(super) type StructShape = TupleShape;

impl TupleShape {
    fn from_mono(ty: &MonoType) -> Result<Self> {
        let MonoType::Generic { args, .. } = ty else {
            bail!("Tuple shape requires a tuple type; got {ty:?}");
        };
        if args.is_empty() || args.len() > 4 {
            bail!(
                "Tuple must have 1 to 4 fields; got {ty:?} \
                 (arbitrary-arity tuples are outside the S4.3 slice)"
            );
        }
        let mut fields = [ContainerScalar::Int; 8];
        for (index, arg) in args.iter().enumerate() {
            fields[index] = ContainerScalar::from_mono(arg)?;
        }
        Ok(Self {
            fields,
            len: args.len() as u8,
        })
    }

    pub(super) fn len(self) -> usize {
        self.len as usize
    }

    pub(super) fn field(
        self,
        index: usize,
    ) -> Option<ContainerScalar> {
        (index < self.len()).then_some(self.fields[index])
    }

    pub(super) fn fields(self) -> std::iter::Take<std::array::IntoIter<ContainerScalar, 8>> {
        self.fields.into_iter().take(self.len())
    }

    /// 该形状是否含拥有堆资源的字段（目前为 `String`）。
    /// 全标量 Tuple 零堆资源，不参与 retain/release。
    pub(super) fn has_owned_fields(self) -> bool {
        self.fields()
            .any(|field| matches!(field, ContainerScalar::String | ContainerScalar::Struct(_)))
    }

    fn from_slice(args: &[MonoType]) -> Result<Self> {
        if args.is_empty() || args.len() > 4 {
            bail!("Tuple must have 1 to 4 fields; got {} fields", args.len());
        }
        let mut fields = [ContainerScalar::Int; 8];
        for (index, arg) in args.iter().enumerate() {
            fields[index] = ContainerScalar::from_mono(arg)?;
        }
        Ok(Self {
            fields,
            len: args.len() as u8,
        })
    }
}

/// 和类型单个变体的载荷形状（Phase 2 A5）：单位（`Void`）、单标量、2–4 元扁平 `Tuple` 或 `LocalShared` 句柄。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum EnumPayload {
    Void,
    Scalar(ContainerScalar),
    Tuple(TupleShape),
    LocalShared(ContainerScalar),
}

fn is_std_ownership_type(
    name: &Nominal,
    bare: &str,
) -> bool {
    name.module() == "std.ownership" && name.bare() == bare
}

impl EnumPayload {
    fn from_mono(ty: &MonoType) -> Result<Self> {
        match ty {
            MonoType::Void | MonoType::Never => Ok(Self::Void),
            MonoType::Generic { name, args }
                if is_std_ownership_type(name, "LocalShared") && args.len() == 1 =>
            {
                Ok(Self::LocalShared(ContainerScalar::from_mono(&args[0])?))
            }
            MonoType::Generic { .. } if ty.is_tuple() => {
                Ok(Self::Tuple(TupleShape::from_mono(ty)?))
            }
            MonoType::Refined { base, .. }
            | MonoType::Literal {
                base_type: base, ..
            } => Self::from_mono(base),
            other => Ok(Self::Scalar(ContainerScalar::from_mono(other)?)),
        }
    }

    fn from_variant_params(params: &[MonoType]) -> Result<Self> {
        match params.len() {
            0 => Ok(Self::Void),
            1 => Self::from_mono(&params[0]),
            2..=4 => Ok(Self::Tuple(TupleShape::from_slice(params)?)),
            count => bail!("Enum variant must have 0 to 4 payload fields; got {count} fields"),
        }
    }

    pub(super) fn as_scalar_type(self) -> ScalarType {
        match self {
            Self::Void => ScalarType::Void,
            Self::Scalar(scalar) => scalar.scalar(),
            Self::Tuple(shape) => ScalarType::Tuple(shape),
            Self::LocalShared(payload) => ScalarType::LocalShared(payload),
        }
    }

    pub(super) fn has_owned_fields(self) -> bool {
        match self {
            Self::Void | Self::LocalShared(_) => false,
            Self::Scalar(scalar) => scalar == ContainerScalar::String,
            Self::Tuple(shape) => shape.has_owned_fields(),
        }
    }

    /// 载荷在扁平栈联合体中占用的 64 位字数（8 字节对齐）。
    pub(super) fn slot_words(self) -> usize {
        match self {
            Self::Void => 0,
            Self::LocalShared(_) => 1,
            Self::Scalar(ContainerScalar::String) => 2,
            Self::Scalar(ContainerScalar::Int | ContainerScalar::Bool | ContainerScalar::Float) => {
                1
            }
            Self::Scalar(ContainerScalar::Struct(_)) => {
                unreachable!("Enum payloads never contain nested Struct fields")
            }
            Self::Tuple(shape) => shape
                .fields()
                .map(|field| {
                    if field == ContainerScalar::String {
                        2
                    } else {
                        1
                    }
                })
                .sum(),
        }
    }
}

/// 和类型扁平栈布局（Phase 2 A5）：1–8 个变体，定长 `Copy` 以便沿 `ScalarType` 传递。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct EnumLayout {
    variants: [EnumPayload; 8],
    len: u8,
}

impl EnumLayout {
    pub(super) fn from_variants(list: &[EnumPayload]) -> Result<Self> {
        if list.is_empty() || list.len() > 8 {
            bail!(
                "Enum must have 1 to 8 variants in the Phase 2 AOT slice; got {}",
                list.len()
            );
        }
        let mut variants = [EnumPayload::Void; 8];
        for (index, payload) in list.iter().enumerate() {
            variants[index] = *payload;
        }
        Ok(Self {
            variants,
            len: list.len() as u8,
        })
    }

    pub(super) fn len(self) -> usize {
        self.len as usize
    }

    pub(super) fn variant(
        self,
        index: usize,
    ) -> Option<EnumPayload> {
        (index < self.len()).then_some(self.variants[index])
    }

    pub(super) fn variants(self) -> std::iter::Take<std::array::IntoIter<EnumPayload, 8>> {
        self.variants.into_iter().take(self.len())
    }

    /// 全部变体中最大的载荷字数（0 = 纯单位枚举，如 `Color`）。
    pub(super) fn payload_words(self) -> usize {
        self.variants()
            .map(EnumPayload::slot_words)
            .max()
            .unwrap_or(0)
    }

    /// 是否至少有一个变体携带需要引用计数的堆字段（如 `String`）。
    pub(super) fn has_owned_payloads(self) -> bool {
        self.variants().any(EnumPayload::has_owned_fields)
    }

    /// 当且仅当恰好一个变体带有非 `Void` 载荷时返回其序号与载荷形状（如 `Option(T)`）。
    pub(super) fn unique_non_void_variant(self) -> Option<(u32, EnumPayload)> {
        let mut found = None;
        for (index, payload) in self.variants().enumerate() {
            if payload != EnumPayload::Void {
                if found.is_some() {
                    return None;
                }
                found = Some((index as u32, payload));
            }
        }
        found
    }
}

/// 识别和类型 `TypeDecl`：非空字段列表、且每个字段都是返回本类型名的变体构造器函数。
fn is_sum_type_decl(
    name: &str,
    body: &crate::middle::ir::ir::TypeDeclBody,
) -> bool {
    if body.fields.is_empty() {
        return false;
    }
    let bare = body.identity.bare();
    body.fields.iter().all(|field| {
        matches!(
            &field.ty,
            MonoType::Fn { return_type, .. }
                if matches!(
                    return_type.as_ref(),
                    MonoType::TypeRef(ret) if ret.bare() == bare || ret.bare() == name
                ) || matches!(
                    return_type.as_ref(),
                    MonoType::Generic { name: ret, .. } if ret.bare() == bare || ret.bare() == name
                )
        )
    })
}

fn enum_layout_from_type_decl(
    name: &str,
    body: &crate::middle::ir::ir::TypeDeclBody,
) -> Option<std::result::Result<EnumLayout, String>> {
    if !is_sum_type_decl(name, body) {
        return None;
    }
    let mut payloads = Vec::with_capacity(body.fields.len());
    for field in &body.fields {
        let MonoType::Fn { params, .. } = &field.ty else {
            return Some(Err(format!(
                "Enum variant {:?} does not have a constructor signature",
                field.name
            )));
        };
        match EnumPayload::from_variant_params(params) {
            Ok(payload) => payloads.push(payload),
            Err(error) => {
                return Some(Err(format!("variant {:?}: {error}", field.name)));
            }
        }
    }
    Some(EnumLayout::from_variants(&payloads).map_err(|e| e.to_string()))
}

fn enum_type_name_of_mono(ty: &MonoType) -> Option<&str> {
    match ty {
        MonoType::Enum(e) => Some(e.name.bare()),
        MonoType::TypeRef(name) => Some(name.bare()),
        MonoType::Generic { name, args } if args.is_empty() => Some(name.bare()),
        MonoType::Ref { inner, .. }
        | MonoType::Refined { base: inner, .. }
        | MonoType::Literal {
            base_type: inner, ..
        } => enum_type_name_of_mono(inner),
        _ => None,
    }
}

fn builtin_enum_layout_from_mono(ty: &MonoType) -> Option<Result<EnumLayout>> {
    match ty {
        MonoType::Generic { name, args } if name.bare() == "Option" && args.len() == 1 => {
            Some((|| {
                let some = EnumPayload::from_mono(&args[0])?;
                EnumLayout::from_variants(&[some, EnumPayload::Void])
            })())
        }
        MonoType::Generic { name, args } if name.bare() == "Result" && args.len() == 2 => {
            Some((|| {
                let ok = EnumPayload::from_mono(&args[0])?;
                let err = EnumPayload::from_mono(&args[1])?;
                EnumLayout::from_variants(&[ok, err])
            })())
        }
        MonoType::Refined { base, .. }
        | MonoType::Literal {
            base_type: base, ..
        } => builtin_enum_layout_from_mono(base),
        _ => None,
    }
}

/// 解析带嵌套 Struct 字段（`TypeRef("Point")`）的类型声明：子结构布局已在
/// `layouts` 中，嵌套字段驻留为 `ContainerScalar::Struct(id)`；只支持一层以上
/// 的堆嵌套产品类型（父布局强制非扁平，子布局按自身是否可变/含 String 已定型）。
fn nested_struct_layout_from_decl(
    body: &crate::middle::ir::ir::TypeDeclBody,
    layouts: &HashMap<String, StructLayout>,
) -> Option<StructLayout> {
    let mut fields = [ContainerScalar::Int; 8];
    let mut len = 0usize;
    for field in &body.fields {
        if field.is_method || matches!(field.quantity, Some(crate::ast::Quantity::Zero)) {
            continue;
        }
        if len >= fields.len() {
            return None;
        }
        let slot = match &field.ty {
            MonoType::Int(64) => ContainerScalar::Int,
            MonoType::Bool => ContainerScalar::Bool,
            MonoType::Float(64) => ContainerScalar::Float,
            other if other.is_string() => ContainerScalar::String,
            MonoType::TypeRef(name) => {
                let (_, child) = native_struct_entry(layouts, name)?;
                ContainerScalar::Struct(intern_struct_field_layout(*child))
            }
            _ => return None,
        };
        fields[len] = slot;
        len += 1;
    }
    if len == 0 {
        return None;
    }
    Some(StructLayout {
        shape: TupleShape {
            fields,
            len: len as u8,
        },
        // 含嵌套句柄的父结构必须保持堆句柄（字段里是指针/拥有引用）。
        flat: false,
    })
}
/// Struct 第一片的字段形状（S4.5）：类型声明与 `StructBody` 都只是
/// `(name, ty, quantity)` 三个事实的不同载体，这里只写一份过滤与边界。
/// 失败返回人类可读原因；调用方按需要补源码位置或类型上下文。
fn struct_shape_from_data_fields<'a>(
    fields: impl Iterator<Item = (&'a str, &'a MonoType, Option<crate::ast::Quantity>)>
) -> std::result::Result<StructShape, String> {
    let mut shape = [ContainerScalar::Int; 8];
    let mut len = 0;
    for (name, ty, quantity) in fields {
        if matches!(quantity, Some(crate::ast::Quantity::Zero)) {
            continue;
        }
        if len == shape.len() {
            return Err("Struct has more than 8 data fields".to_string());
        }
        let scalar =
            ContainerScalar::from_mono(ty).map_err(|error| format!("field {name:?}: {error}"))?;
        shape[len] = scalar;
        len += 1;
    }
    // Phase 2 A4 的扁平 SSA 表示同样覆盖 0 字段 Struct（空结构体，零堆
    // 分配）；旧 S4.5 的 1–4 字段限制只约束当时仍有堆句柄的形态。
    Ok(TupleShape {
        fields: shape,
        len: len as u8,
    })
}

/// 从类型声明的字段表取 Struct 第一片形状，失败时返回人类可读原因
///（调用点用它补源码位置，避免只报一个无上下文的 unknown target）。
fn struct_shape_from_type_decl(
    body: &crate::middle::ir::ir::TypeDeclBody
) -> std::result::Result<StructShape, String> {
    struct_shape_from_data_fields(
        body.fields
            .iter()
            .map(|field| (field.name.as_str(), &field.ty, field.quantity)),
    )
}

/// 从 `MonoType::Struct` 取 Struct 第一片的字段形状。
///
/// 第一片只收 1–4 个数据字段，字段限 `Int`/`Bool`/`Float`；witness 字段
///（q=0）没有运行期槽，按 `StructBody.fields` 的 quantity 过滤。`String`
/// 字段、泛型实例、方法字段（函数类型字段）与超过 4 个数据字段的形态都
/// 带位置拒绝——位置由 `from_mono` 的调用方补。
fn struct_shape_from_mono(ty: &MonoType) -> Result<StructShape> {
    let MonoType::Struct(st) = ty else {
        bail!("Struct shape requires a struct type; got {ty:?}");
    };
    let fields = st.instantiated_fields();
    struct_shape_from_data_fields(
        fields
            .iter()
            .map(|field| (field.name.as_str(), &field.ty, field.quantity)),
    )
    .map_err(|reason| anyhow!("{reason}; got {ty:?}"))
}

/// 提取原始名义身份，不把跨模块记录当成同名的裸类型。
fn struct_nominal_of_mono(ty: &MonoType) -> Option<&Nominal> {
    match ty {
        MonoType::TypeRef(name) => Some(name),
        MonoType::Struct(st) => Some(&st.identity),
        MonoType::Ref { inner, .. } => struct_nominal_of_mono(inner),
        MonoType::Refined { base, .. }
        | MonoType::Literal {
            base_type: base, ..
        } => struct_nominal_of_mono(base),
        _ => None,
    }
}

fn native_struct_entry<'a, T>(
    types: &'a HashMap<String, T>,
    ty: &Nominal,
) -> Option<(&'a String, &'a T)> {
    if ty.module().is_empty() {
        types.get_key_value(ty.bare())
    } else {
        types
            .get_key_value(&ty.project())
            .or_else(|| types.get_key_value(ty.bare()))
    }
}

/// 扫描模块所有可达函数与 `init` 中的 `StoreField`，收集被原地写入过的结构体名。
/// 无法静态判定目标结构体名时保守将全部已知结构体标记为可变，确保绝不丢失 `&mut` 别名写回。
fn collect_mutated_struct_names(
    module: &ModuleIR,
    reachable: &HashSet<String>,
    known_structs: &HashMap<String, StructShape>,
) -> HashSet<String> {
    let mut mutated = HashSet::new();
    let mark_operand = |operand: &Operand,
                        values: &[ValueInfo],
                        locals: &[LocalSlot],
                        params: &[MonoType],
                        mutated: &mut HashSet<String>|
     -> bool {
        let ty = match operand {
            Operand::Value(id) => values.get(id.0 as usize).map(|v| &v.ty),
            Operand::Local(slot) => locals.get(*slot).map(|l| &l.ty),
            Operand::Arg(index) => params.get(*index),
            _ => None,
        };
        if let Some((name, _)) = ty
            .and_then(struct_nominal_of_mono)
            .and_then(|id| native_struct_entry(known_structs, id))
        {
            mutated.insert(name.clone());
            return true;
        }
        false
    };
    let mut scan_instructions = |instructions: &[Instruction],
                                 values: &[ValueInfo],
                                 locals: &[LocalSlot],
                                 params: &[MonoType]| {
        for instr in instructions {
            if let Instruction::StoreField { dst, .. } = instr {
                if !mark_operand(dst, values, locals, params, &mut mutated) {
                    mutated.extend(known_structs.keys().cloned());
                }
            }
        }
    };
    scan_instructions(&module.init, &[], &module.init_locals, &[]);
    for function in module
        .functions
        .iter()
        .filter(|f| reachable.contains(&f.name) && !f.name.starts_with("std."))
    {
        if let FunctionBody::Code {
            blocks,
            locals,
            values,
            ..
        } = &function.body
        {
            for block in blocks {
                scan_instructions(&block.instructions, values, locals, &function.params);
            }
        }
    }
    mutated
}

/// 带模块事实的标量转换：对 `TypeRef`、`Struct`、`Enum` 及内置 `Option`/`Result`
/// 统一查本模块的 `struct_shapes` 与 `enum_layouts`，确保同一聚合类型在全模块 ABI 一致。
/// 从模块类型声明收集单参数精化谓词表：`谓词名 -> (基类型, 约束表达式)`。
/// 仅收 `TypeDecl` 中 `fields.is_empty()`、`params.len() == 1` 且返回 `MetaType` 的声明，
/// 与结构体/和类型声明互不重叠。
fn collect_refinement_predicates(
    module: &ModuleIR
) -> HashMap<
    String,
    (
        MonoType,
        Option<crate::frontend::core::types::const_data::ConstExpr>,
    ),
> {
    let mut predicates = HashMap::new();
    for function in &module.functions {
        if let FunctionBody::TypeDecl { body } = &function.body {
            if body.fields.is_empty()
                && function.params.len() == 1
                && matches!(function.return_type, MonoType::MetaType { .. })
            {
                predicates.insert(
                    function.name.clone(),
                    (
                        function.params[0].clone(),
                        body.predicate_constraint.as_deref().cloned(),
                    ),
                );
            }
        }
    }
    predicates
}

/// 若类型是已知单参数精化谓词别名（`TypeRef(Pred)` 或 `Generic { name: Pred, .. }`），
/// 解包为对应的运行时基类型；否则原样返回。
fn unwrap_refinement_alias<'a>(
    ty: &'a MonoType,
    bases: &'a HashMap<String, MonoType>,
) -> &'a MonoType {
    match ty {
        MonoType::TypeRef(name) | MonoType::Generic { name, .. } => bases
            .get(name.as_str())
            .or_else(|| bases.get(name.bare()))
            .unwrap_or(ty),
        _ => ty,
    }
}

/// 收集模块所有 FFI 不透明句柄类型的精确声明名。
fn collect_opaque_types(module: &ModuleIR) -> HashSet<String> {
    let mut out = HashSet::new();
    for binding in &module.ffi_bindings {
        if let crate::middle::ir::ir::FfiBinding::TypeBinding { type_name, .. } = binding {
            out.insert(type_name.clone());
        }
    }
    out
}

/// 精确优先判断类型名是否为 FFI 不透明句柄，避免跨模块同裸名结构体被误判为句柄。
fn is_opaque_type_name(
    name: &str,
    opaque_types: &HashSet<String>,
    structs: &HashMap<String, StructLayout>,
) -> bool {
    if opaque_types.contains(name) {
        return true;
    }
    if structs.contains_key(name) {
        return false;
    }
    if !name.contains('.') {
        let suffix = format!(".{name}");
        let opaque_matches = opaque_types
            .iter()
            .filter(|candidate| candidate.ends_with(&suffix))
            .count();
        let struct_matches = structs
            .keys()
            .filter(|candidate| candidate.ends_with(&suffix))
            .count();
        return opaque_matches == 1 && struct_matches == 0;
    }
    false
}

/// 验证透明值传递结构体是否落在无需平台 `byval`/`sret` 改写即与 C ABI 严格等价的白名单内：
/// 仅限不可变扁平结构体，且为 1–2 个同质 64 位标量字段（全 `Int` 或全 `Float`，<= 16 字节）。
fn is_verified_c_byval_struct(layout: StructLayout) -> bool {
    if !layout.flat || !matches!(layout.len(), 1 | 2) {
        return false;
    }
    let all_i64 = layout.fields().all(|f| f == ContainerScalar::Int);
    let all_f64 = layout.fields().all(|f| f == ContainerScalar::Float);
    all_i64 || all_f64
}

/// 校验外部 C 函数的完整参数签名在跨平台（SysV x86_64: 6 GPR / 8 FPR；AAPCS64: 8 GPR / 8 FPR）
/// 下是否不会触发透明按值结构体因剩余寄存器不足而整块回退到栈传参的 ABI 分歧。
fn validate_extern_c_signature_registers(
    func_name: &str,
    symbol: &str,
    params: &[(ScalarType, CAbiType)],
) -> Result<()> {
    // 保守取 SysV x86_64 与 AAPCS64 的公共寄存器下界，避免不同平台静默分歧。
    const MAX_C_GPR: usize = 6;
    const MAX_C_FPR: usize = 8;
    let mut gpr_used = 0usize;
    let mut fpr_used = 0usize;
    for &(_, c_ty) in params {
        match c_ty {
            CAbiType::Bool
            | CAbiType::I8
            | CAbiType::I16
            | CAbiType::I32
            | CAbiType::I64
            | CAbiType::CStr
            | CAbiType::OpaquePtr => {
                gpr_used += 1;
            }
            CAbiType::F32 | CAbiType::F64 => {
                fpr_used += 1;
            }
            CAbiType::FlatStruct(layout) => {
                let need = layout.len();
                let all_i64 = layout.fields().all(|f| f == ContainerScalar::Int);
                if all_i64 {
                    if gpr_used + need > MAX_C_GPR {
                        bail!(
                            "native AOT FFI function {func_name:?} (C symbol {symbol:?}) passes a {need}-field integer transparent struct after {gpr_used} integer register arguments, exhausting the portable 6-GPR window where SysV x86_64 spills the whole struct to the stack"
                        );
                    }
                    gpr_used += need;
                } else {
                    if fpr_used + need > MAX_C_FPR {
                        bail!(
                            "native AOT FFI function {func_name:?} (C symbol {symbol:?}) passes a {need}-field float transparent struct after {fpr_used} float register arguments, exhausting the portable 8-FPR window"
                        );
                    }
                    fpr_used += need;
                }
            }
            CAbiType::Void => bail!("C FFI parameter cannot be Void"),
        }
    }
    Ok(())
}

/// 将外部 C 函数签名中的 `MonoType` 映射为 `(内部 ScalarType, C ABI 类型)`。
fn c_abi_type_from_mono(
    ty: &MonoType,
    structs: &HashMap<String, StructLayout>,
    opaque_types: &HashSet<String>,
    refinement_bases: &HashMap<String, MonoType>,
    allow_void: bool,
) -> Result<(ScalarType, CAbiType)> {
    let ty = unwrap_refinement_alias(ty, refinement_bases);
    match ty {
        MonoType::Void | MonoType::Never => {
            if allow_void {
                Ok((ScalarType::Void, CAbiType::Void))
            } else {
                bail!("C FFI parameter cannot be Void")
            }
        }
        MonoType::Bool => Ok((ScalarType::Bool, CAbiType::Bool)),
        MonoType::Int(8) => Ok((ScalarType::Int, CAbiType::I8)),
        MonoType::Int(16) => Ok((ScalarType::Int, CAbiType::I16)),
        MonoType::Int(32) => Ok((ScalarType::Int, CAbiType::I32)),
        MonoType::Int(64) => Ok((ScalarType::Int, CAbiType::I64)),
        MonoType::Float(32) => Ok((ScalarType::Float, CAbiType::F32)),
        MonoType::Float(64) => Ok((ScalarType::Float, CAbiType::F64)),
        other if other.is_string() => Ok((ScalarType::String, CAbiType::CStr)),
        MonoType::Refined { base, .. }
        | MonoType::Literal {
            base_type: base, ..
        } => c_abi_type_from_mono(base, structs, opaque_types, refinement_bases, allow_void),
        other => {
            if let Some(identity) = struct_nominal_of_mono(other) {
                let name = identity.bare();
                if is_opaque_type_name(name, opaque_types, structs) {
                    return Ok((ScalarType::OpaquePtr, CAbiType::OpaquePtr));
                }
                if let Some(layout) = structs.get(name).or_else(|| {
                    (!name.contains('.'))
                        .then(|| {
                            let suffix = format!(".{name}");
                            structs
                                .iter()
                                .find(|(k, _)| k.ends_with(&suffix))
                                .map(|(_, v)| v)
                        })
                        .flatten()
                }) {
                    if !is_verified_c_byval_struct(*layout) {
                        bail!(
                            "C FFI transparent struct {name:?} must be immutable with 1 or 2 homogeneous 64-bit scalar fields (Int or Float, <= 16 bytes) for verified C ABI passing"
                        );
                    }
                    return Ok((ScalarType::Struct(*layout), CAbiType::FlatStruct(*layout)));
                }
            }
            bail!(
                "unsupported C ABI FFI type {other:?}; supported types are Int8..64, Float32/64, Bool, Void, String, opaque handles and 1-2 field homogeneous 64-bit flat scalar structs"
            )
        }
    }
}

/// 泛型类型实例（S4.6）：structs 表里的零长模板哨兵表示该名字是泛型类型声明；
/// 调用点构造器与值类型都按实参类型合成同样的堆产品布局（每个实参一个标量字段）。
fn generic_struct_instance_scalar(
    ty: &MonoType,
    structs: &HashMap<String, StructLayout>,
) -> Option<Result<ScalarType>> {
    let MonoType::Generic { name, args } = ty else {
        return None;
    };
    let bare = name.bare();
    let known = structs.contains_key(bare)
        || bare
            .rsplit('.')
            .next()
            .is_some_and(|short| structs.contains_key(short));
    if !known {
        return None;
    }
    if args.is_empty() || args.len() > 8 {
        return Some(Err(anyhow!(
            "generic Struct instance must have 1 to 8 scalar type arguments; got {ty:?}"
        )));
    }
    let mut fields = [ContainerScalar::Int; 8];
    for (index, arg) in args.iter().enumerate() {
        match ContainerScalar::from_mono(arg) {
            Ok(field) => fields[index] = field,
            Err(error) => return Some(Err(anyhow!("{error}"))),
        }
    }
    Some(Ok(ScalarType::Struct(StructLayout {
        shape: TupleShape {
            fields,
            len: args.len() as u8,
        },
        flat: false,
    })))
}
fn scalar_type_with_types_and_opaque(
    ty: &MonoType,
    structs: &HashMap<String, StructLayout>,
    enums: &HashMap<String, EnumLayout>,
    opaque_types: &HashSet<String>,
) -> Result<ScalarType> {
    if let Some(identity) = struct_nominal_of_mono(ty) {
        if is_opaque_type_name(&identity.project(), opaque_types, structs) {
            return Ok(ScalarType::OpaquePtr);
        }
        if let Some((_, layout)) = native_struct_entry(structs, identity) {
            return Ok(ScalarType::Struct(*layout));
        }
    }
    if let Some(result) = generic_struct_instance_scalar(ty, structs) {
        return result;
    }

    if let Some(name) = enum_type_name_of_mono(ty) {
        if let Some(layout) = enums.get(name) {
            return Ok(ScalarType::Enum(*layout));
        }
    }
    if let Some(result) = builtin_enum_layout_from_mono(ty) {
        return result.map(ScalarType::Enum);
    }
    ScalarType::from_mono(ty)
}

fn scalar_type_with_types(
    ty: &MonoType,
    structs: &HashMap<String, StructLayout>,
    enums: &HashMap<String, EnumLayout>,
) -> Result<ScalarType> {
    let empty_opaque = HashSet::new();
    scalar_type_with_types_and_opaque(ty, structs, enums, &empty_opaque)
}

fn native_record_ref(
    ty: &MonoType,
    lowered: ScalarType,
) -> ScalarType {
    match (ty, lowered) {
        (MonoType::Ref { .. }, ScalarType::Struct(layout)) => ScalarType::RecordRef(layout),
        _ => lowered,
    }
}

fn lower_native_signature(
    params: &[MonoType],
    return_type: &MonoType,
    convert: impl Fn(&MonoType) -> Result<ScalarType>,
) -> Result<(Vec<ScalarType>, ScalarType)> {
    let returned = native_record_ref(return_type, convert(return_type)?);
    let nominal = struct_nominal_of_mono(return_type);
    let params = params
        .iter()
        .map(|param| {
            let lowered = convert(param)?;
            // Only the borrow-returning record ABI needs addresses in the frame prefix.
            // Non-returning borrow parameters keep their existing representation.
            if matches!(returned, ScalarType::RecordRef(_))
                && struct_nominal_of_mono(param) == nominal
            {
                Ok(native_record_ref(param, lowered))
            } else {
                Ok(lowered)
            }
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((params, returned))
}

impl ScalarType {
    pub(super) fn from_mono(ty: &MonoType) -> Result<Self> {
        match ty {
            MonoType::Never | MonoType::Void => Ok(Self::Void),
            MonoType::Bool => Ok(Self::Bool),
            MonoType::Int(8 | 16 | 32 | 64) => Ok(Self::Int),
            MonoType::Float(32 | 64) => Ok(Self::Float),
            // 函数值：签名里的每个参数与返回类型都必须落在支持集内，逐项校验后
            // 归一成 `Closure`（签名本身在调用点按 `MonoType::Fn` 取用）。
            MonoType::Fn {
                params,
                return_type,
                ..
            } => {
                for param in params {
                    Self::from_mono(param)?;
                }
                Self::from_mono(return_type)?;
                Ok(Self::Closure)
            }
            MonoType::Generic { name, .. } if name == "String" => Ok(Self::String),
            // 容器 S4.1：Vec(T)（源名 List 已由前端归一为 Vec，见
            // `MonoType::source_container_face`）。元素只收四个标量，嵌套
            // 容器/聚合/闭包元素在这里拒绝；位置由调用方（读/写/指令）补。
            MonoType::Generic { args, .. } if ty.is_vec() => {
                if args.len() != 1 {
                    bail!(
                        "Vec takes exactly one type argument; got {ty:?} \
                         (the AOT container slice covers Vec(Int), Vec(Bool), Vec(Float) and Vec(String))"
                    );
                }
                let Some(element) = ty.container_element_slot() else {
                    bail!("Vec without an element type argument; got {ty:?}");
                };
                Ok(Self::Vec(ContainerScalar::from_mono(element)?))
            }
            // 容器 S4.2：Dict(K, V)。键只收 Int/Bool/String（Float 键没有本片
            // 语义），值收四个标量；键/值位置的嵌套容器、聚合与闭包值都在
            // `ContainerScalar::from_mono` 处拒绝，位置由调用方补。
            MonoType::Generic { args, .. } if ty.is_dict() => {
                if args.len() != 2 {
                    bail!(
                        "Dict takes exactly two type arguments; got {ty:?} \
                         (the AOT Dict slice covers Dict(Int/Bool/String, Int/Bool/Float/String))"
                    );
                }
                let key = ContainerScalar::from_mono(&args[0])?;
                if key == ContainerScalar::Float {
                    bail!(
                        "Dict key type must be Int, Bool or String; got {ty:?} \
                         (Float keys are outside the S4.2 slice)"
                    );
                }
                let value = ContainerScalar::from_mono(&args[1])?;
                Ok(Self::Dict { key, value })
            }
            // 容器 S4.3：Tuple(...)。字段 1–4，字段只收四个标量/String；
            // 嵌套 Tuple、Struct/Set/Dict 与闭包字段在 `ContainerScalar` 处拒绝。
            MonoType::Generic { .. } if ty.is_tuple() => {
                Ok(Self::Tuple(TupleShape::from_mono(ty)?))
            }
            // C2：`std.ownership.LocalShared(T)` 与 `std.ownership.Weak(LocalShared(T))`。
            MonoType::Generic { name, args }
                if is_std_ownership_type(name, "LocalShared") && args.len() == 1 =>
            {
                Ok(Self::LocalShared(ContainerScalar::from_mono(&args[0])?))
            }
            MonoType::Generic { name, args }
                if is_std_ownership_type(name, "Weak") && args.len() == 1 =>
            {
                match Self::from_mono(&args[0])? {
                    Self::LocalShared(payload) => Ok(Self::LocalWeak(payload)),
                    _ => bail!(
                        "native AOT Weak slice supports only Weak(LocalShared(T)); got {ty:?}"
                    ),
                }
            }
            // 内置和类型（Phase 2 A5）：Option(T) / Result(T, E) 走扁平栈标签联合。
            MonoType::Generic { name, args }
                if (name.bare() == "Option" && args.len() == 1)
                    || (name.bare() == "Result" && args.len() == 2) =>
            {
                let layout =
                    builtin_enum_layout_from_mono(ty).expect("Option/Result guard matched")?;
                Ok(Self::Enum(layout))
            }
            // 结构体 S4.5 第一片：字段形状来自 StructBody，只收 1–4 个
            // Int/Bool/Float 数据字段（String/泛型/方法字段在
            // struct_shape_from_mono 处拒绝）；无模块上下文时保守按堆句柄表示。
            MonoType::Struct(_) => Ok(Self::Struct(StructLayout {
                shape: struct_shape_from_mono(ty)?,
                flat: false,
            })),
            // `&Vec` / `&String` / `&Struct` / `&Dict` / `&Tuple` 与句柄同 LLVM 形态；
            // 借用语义由帧前段借槽与调用 ABI 记账。标量只接受**不可变**
            // `&Int/Bool/Float`（按值读），`&mut Int` 需要真正的间接写回，仍拒绝。
            MonoType::Ref { mutable, inner } => match Self::from_mono(inner) {
                Ok(inner_ty)
                    if matches!(
                        inner_ty,
                        ScalarType::Struct(_)
                            | ScalarType::Vec(_)
                            | ScalarType::Dict { .. }
                            | ScalarType::Tuple(_)
                            | ScalarType::String
                            | ScalarType::LocalShared(_)
                            | ScalarType::LocalWeak(_)
                    ) || (!mutable
                        && matches!(
                            inner_ty,
                            ScalarType::Int | ScalarType::Bool | ScalarType::Float
                        )) =>
                {
                    Ok(inner_ty)
                }
                _ => bail!(
                    "native AOT supports only heap values or immutable scalar reads through a reference; got {ty:?}"
                ),
            },
            MonoType::Refined { base, .. }
            | MonoType::Literal {
                base_type: base, ..
            } => Self::from_mono(base),
            other => {
                bail!(
                    "native AOT supports only Int, Bool, Float, String, Void, \
                     Vec(Int/Bool/Float/String), Dict(Int/Bool/String, Int/Bool/Float/String), \
                     Tuple(1-4 scalar/String fields) and function values; got {other:?}"
                )
            }
        }
    }
}
/// 带对象头的值的所有权口径（S3.2 起两轴）：是否参与引用计数，以及**借用
/// 操作数被返回**时是复制还是拒绝。
///
/// 这条判定是「拷贝是否 retain / Drop 是否 release / 借用 Ret 是否拒绝」的
/// 唯一类型口径，分析层与发射层共用，不在两处各写一份。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OwnedValueRule {
    /// 无堆资源：拷贝与返回都是值复制，不记账。
    None,
    /// 引用计数 + **复制语义**（RFC-009 的 Dup 表：String 是 Arc<str>，clone 即
    /// 计数 +1）。借用操作数作 Ret 是复制：发射层先 retain 再交出。
    Shared,
    /// 引用计数 + **转移语义**（闭包值，S3.1 边界的既有口径）。借用操作数作
    /// Ret 拒绝——交出去的是 callee 不拥有的引用（R3）。
    TransferOnly,
}

pub(super) fn owned_value_rule(ty: ScalarType) -> OwnedValueRule {
    match ty {
        ScalarType::String => OwnedValueRule::Shared,
        // 容器句柄是共享的堆对象（S4.1/S4.2）：拷贝 retain、返回一份新引用是
        // **复制**（与 String 同一口径）；原地写对别名可见，但那个事实属于
        // 元素区/条目区，不是值形状的一部分。
        ScalarType::Vec(_) | ScalarType::Dict { .. } => OwnedValueRule::Shared,
        // 扁平 Tuple（Phase 2 A3）：无堆对象头；仅当含 String 字段时走字段级共享 RC。
        ScalarType::Tuple(shape) => {
            if shape.has_owned_fields() {
                OwnedValueRule::Shared
            } else {
                OwnedValueRule::None
            }
        }
        // Struct（Phase 2 A4）：只读扁平值零 RC；可变堆句柄走共享 RC。
        ScalarType::Struct(layout) => {
            if layout.flat {
                OwnedValueRule::None
            } else {
                OwnedValueRule::Shared
            }
        }
        // Enum（Phase 2 A5）：无堆对象头；仅当存在含 String 的变体载荷时按 tag 条件 RC。
        ScalarType::Enum(layout) => {
            if layout.has_owned_payloads() {
                OwnedValueRule::Shared
            } else {
                OwnedValueRule::None
            }
        }
        ScalarType::Closure => OwnedValueRule::TransferOnly,
        _ => OwnedValueRule::None,
    }
}

/// 该值是否带对象头（拷贝要 retain、Drop(Value) 要 release）。
///
/// 由 `owned_value_rule` 派生，不另写一份类型名单；S4.1 起容器句柄也在列
/// （String / Vec / Closure 三种）。
pub(super) fn owns_heap_object(ty: ScalarType) -> bool {
    owned_value_rule(ty) != OwnedValueRule::None
}

/// `Dict` 的键/值槽位类型（S4.2）；不是容器返回 `None`。
fn dict_slots_of(ty: ScalarType) -> Option<(ContainerScalar, ContainerScalar)> {
    match ty {
        ScalarType::Dict { key, value } => Some((key, value)),
        _ => None,
    }
}

/// `Dict` 键位置的标量约束：只收 `Int`/`Bool`/`String`。
///
/// 与值位置共用 `ContainerScalar` 的四个标量集合，`Float` 在这里单独拒绝——
/// 位置约束是容器自己的事实，不另立一份标量名单。
fn dict_key_slot(ty: ScalarType) -> Result<ContainerScalar> {
    let key = ContainerScalar::try_from(ty).map_err(|()| {
        anyhow!(
            "Dict key must be Int, Bool or String; got {ty:?} \
             (nested containers, aggregates and closure values are outside the S4.2 slice)"
        )
    })?;
    if key == ContainerScalar::Float {
        bail!("Dict key must be Int, Bool or String; got {ty:?} (Float keys are outside the S4.2 slice)");
    }
    Ok(key)
}

/// `Dict` 值位置的标量约束：收 `Int`/`Bool`/`Float`/`String`。
fn dict_value_slot(ty: ScalarType) -> Result<ContainerScalar> {
    ContainerScalar::try_from(ty).map_err(|()| {
        anyhow!(
            "Dict value must be Int, Bool, Float or String; got {ty:?} \
             (nested containers, aggregates and closure values are outside the S4.2 slice)"
        )
    })
}

/// lower 对字典字面量表达式类型的**占位形态** `Dict(Void, Void)`。
///
/// `get_expr_mono_type` 不推导字典键/值（见 `src/middle/lower/query.rs`），
/// 字面量的 `ValueInfo.ty` 因此可能是这个占位；键/值的真实标量类型由
/// `NewDict` 的键/值操作数给出。这是 IR 已有事实的投影，不是 L4 另推类型。
fn is_dict_placeholder(ty: &MonoType) -> bool {
    let MonoType::Generic { args, .. } = ty else {
        return false;
    };
    ty.is_dict() && args.len() == 2 && args.iter().all(|arg| matches!(arg, MonoType::Void))
}

/// 单个 `std` 内建在 L4 侧的原型：每个参数位置允许的标量集合 + 返回标量类型。
///
/// 批次 4.6 起 AOT 只打开「参数形状与返回类型都能由 `ValueInfo.ty` 证明」的
/// 最小通道；多参数（VM 用单个空格拼接）、`Float` 实参与 rest 参数都不在支持集内。
pub(super) struct StdBuiltin {
    pub(super) params: &'static [&'static [ScalarType]],
    pub(super) returns: ScalarType,
}

impl StdBuiltin {
    /// 按位置核对实参类型；返回可直接给诊断的说明（不含前缀）。
    pub(super) fn check(
        &self,
        name: &str,
        arg_types: &[ScalarType],
    ) -> Result<()> {
        if arg_types.len() != self.params.len() {
            bail!(
                "{name} expects {} argument(s), got {}; multi-argument console calls are outside the AOT support set",
                self.params.len(),
                arg_types.len()
            );
        }
        for (index, (allowed, actual)) in self.params.iter().zip(arg_types).enumerate() {
            if !allowed.contains(actual) {
                bail!("{name} argument {index} accepts {allowed:?}, got {actual:?}");
            }
        }
        Ok(())
    }
}

/// `std.list` 原生 FBIP 通道（Phase 2 B2）：只覆盖 `len`/`get`/`append`/`set`/`pop`。
/// `push`/`append` 自 lowering 起（b4635bfe0）已展开为 StoreIndex 末尾写入，源码 IR
/// 不再产生这两个协议 Call：`push` 在通道外（合成 IR 出现即拒绝，单测 std_list_push
/// 维持该边界），`append` 的通道实现成为防御纵深。支持集边界由账本第 16 条登记
/// （2026-12-16 裁决，原「push 带位置拒绝」条款废止）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StdListOp {
    Len,
    Get,
    Append,
    Set,
    Pop,
}

pub(super) fn std_list_op(resolved: &str) -> Option<StdListOp> {
    let base = resolved.split('(').next().unwrap_or(resolved);
    match base {
        "std.list.len" => Some(StdListOp::Len),
        "std.list.get" => Some(StdListOp::Get),
        "std.list.append" => Some(StdListOp::Append),
        "std.list.set" => Some(StdListOp::Set),
        "std.list.pop" => Some(StdListOp::Pop),
        _ => None,
    }
}

/// C2：`std.ownership` 本地共享/弱引用原生 ABI 通道。
///
/// 仅覆盖非原子 `LocalShared(T)` 与 `Weak(LocalShared(T))`；`AtomicShared` 继续在
/// 本切片外带位置拒绝。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StdOwnershipOp {
    LocalSharedNew,
    LocalSharedDup,
    LocalSharedGet,
    LocalSharedDrop,
    LocalSharedDowngrade,
    WeakDup,
    WeakUpgrade,
    WeakDrop,
}

pub(super) fn std_ownership_op(resolved: &str) -> Option<StdOwnershipOp> {
    let base = resolved.split('(').next().unwrap_or(resolved);
    match base {
        "std.ownership.LocalShared.new" => Some(StdOwnershipOp::LocalSharedNew),
        "std.ownership.LocalShared.dup" => Some(StdOwnershipOp::LocalSharedDup),
        "std.ownership.LocalShared.get" => Some(StdOwnershipOp::LocalSharedGet),
        "std.ownership.LocalShared.drop" => Some(StdOwnershipOp::LocalSharedDrop),
        "std.ownership.LocalShared.downgrade" => Some(StdOwnershipOp::LocalSharedDowngrade),
        "std.ownership.Weak.dup" => Some(StdOwnershipOp::WeakDup),
        "std.ownership.Weak.upgrade" => Some(StdOwnershipOp::WeakUpgrade),
        "std.ownership.Weak.drop" => Some(StdOwnershipOp::WeakDrop),
        _ => None,
    }
}

/// `std` 通道的白名单。返回 `None` 表示该名字不在支持集内（继续走用户函数解析）。
///
/// 参数与返回类型全部按 IR 事实判定：实参类型取 `ValueInfo.ty`（或槽位类型），
/// 返回类型写回时必须与值表类型一致，L4 不猜类型。
pub(super) fn std_builtin(name: &str) -> Option<StdBuiltin> {
    match name {
        // 单参数控制台输出：Int 十进制、Bool `true`/`false`、String 原始 UTF-8 字节，
        // 显示口径与 VM 的 `format_value_with_prefix`（`src/std/io.rs`）逐字节一致。
        "std.io.print" | "std.io.println" => Some(StdBuiltin {
            params: &[&[ScalarType::Int, ScalarType::Bool, ScalarType::String]],
            returns: ScalarType::Void,
        }),
        "std.convert.to_string" => Some(StdBuiltin {
            params: &[&[ScalarType::Int, ScalarType::Bool, ScalarType::String]],
            returns: ScalarType::String,
        }),
        "std.fs.temp_dir" => Some(StdBuiltin {
            params: &[],
            returns: ScalarType::String,
        }),
        "std.fs.mkdtemp" | "std.fs.tmpfile" => Some(StdBuiltin {
            params: &[&[ScalarType::String]],
            returns: ScalarType::String,
        }),
        "std.io.read_line" => Some(StdBuiltin {
            params: &[],
            returns: ScalarType::String,
        }),
        "std.fs.read_file" => Some(StdBuiltin {
            params: &[&[ScalarType::String]],
            returns: ScalarType::String,
        }),
        "std.fs.write_file" | "std.fs.append_file" => Some(StdBuiltin {
            params: &[&[ScalarType::String], &[ScalarType::String]],
            returns: ScalarType::Bool,
        }),
        "std.fs.exists" | "std.fs.is_file" | "std.fs.is_dir" => Some(StdBuiltin {
            params: &[&[ScalarType::String]],
            returns: ScalarType::Bool,
        }),
        "std.fs.read_dir" | "std.fs.walk" => Some(StdBuiltin {
            params: &[&[ScalarType::String]],
            returns: ScalarType::Vec(ContainerScalar::String),
        }),
        "std.fs.mkdir" | "std.fs.mkdir_all" | "std.fs.rmdir" | "std.fs.remove" => {
            Some(StdBuiltin {
                params: &[&[ScalarType::String]],
                returns: ScalarType::Bool,
            })
        }
        "std.fs.copy" | "std.fs.rename" => Some(StdBuiltin {
            params: &[&[ScalarType::String], &[ScalarType::String]],
            returns: ScalarType::Bool,
        }),
        "std.fs.path_join" => Some(StdBuiltin {
            params: &[&[ScalarType::String], &[ScalarType::String]],
            returns: ScalarType::String,
        }),
        "std.fs.path_basename" | "std.fs.path_dirname" | "std.fs.path_extension" => {
            Some(StdBuiltin {
                params: &[&[ScalarType::String]],
                returns: ScalarType::String,
            })
        }
        // std.math 标量入口：整数 abs/max/min 与浮点 fabs/fmax/fmin/sqrt/
        // floor/ceil/round。参数与返回类型都是 AOT 已有的 Int/Float 事实。
        "std.math.abs" => Some(StdBuiltin {
            params: &[&[ScalarType::Int]],
            returns: ScalarType::Int,
        }),
        "std.math.max" | "std.math.min" => Some(StdBuiltin {
            params: &[&[ScalarType::Int], &[ScalarType::Int]],
            returns: ScalarType::Int,
        }),
        "std.math.clamp" => Some(StdBuiltin {
            params: &[&[ScalarType::Int], &[ScalarType::Int], &[ScalarType::Int]],
            returns: ScalarType::Int,
        }),
        "std.math.fabs" | "std.math.sqrt" | "std.math.floor" | "std.math.ceil"
        | "std.math.round" | "std.math.sin" | "std.math.cos" | "std.math.tan" => Some(StdBuiltin {
            params: &[&[ScalarType::Float]],
            returns: ScalarType::Float,
        }),
        "std.math.fmax" | "std.math.fmin" | "std.math.pow" => Some(StdBuiltin {
            params: &[&[ScalarType::Float], &[ScalarType::Float]],
            returns: ScalarType::Float,
        }),
        "std.math.PI" | "std.math.E" | "std.math.TAU" => Some(StdBuiltin {
            params: &[],
            returns: ScalarType::Float,
        }),
        // 码点数（`src/std/string.rs` 的 `native_len`：#385 D1/D2 定案为 Unicode
        // 标量值口径，UTF-8 字节数不是它的语义）。
        "std.string.len" => Some(StdBuiltin {
            params: &[&[ScalarType::String]],
            returns: ScalarType::Int,
        }),
        // 字符串谓词：参数与返回值全部是 IR 已有的 String/Bool 事实，
        // 由运行时按显式长度做子串/前后缀比较。
        "std.string.contains" | "std.string.starts_with" | "std.string.ends_with" => {
            Some(StdBuiltin {
                params: &[&[ScalarType::String], &[ScalarType::String]],
                returns: ScalarType::Bool,
            })
        }
        "std.string.is_empty" => Some(StdBuiltin {
            params: &[&[ScalarType::String]],
            returns: ScalarType::Bool,
        }),
        "std.string.concat" => Some(StdBuiltin {
            params: &[&[ScalarType::String], &[ScalarType::String]],
            returns: ScalarType::String,
        }),
        "std.string.index_of" => Some(StdBuiltin {
            params: &[&[ScalarType::String], &[ScalarType::String]],
            returns: ScalarType::Int,
        }),
        "std.string.char_code" => Some(StdBuiltin {
            params: &[&[ScalarType::String], &[ScalarType::Int]],
            returns: ScalarType::Int,
        }),
        "std.string.repeat" => Some(StdBuiltin {
            params: &[&[ScalarType::String], &[ScalarType::Int]],
            returns: ScalarType::String,
        }),
        "std.string.substring" => Some(StdBuiltin {
            params: &[
                &[ScalarType::String],
                &[ScalarType::Int],
                &[ScalarType::Int],
            ],
            returns: ScalarType::String,
        }),
        "std.string.split" => Some(StdBuiltin {
            params: &[&[ScalarType::String], &[ScalarType::String]],
            returns: ScalarType::Vec(ContainerScalar::String),
        }),
        "std.string.chars" => Some(StdBuiltin {
            params: &[&[ScalarType::String]],
            returns: ScalarType::Vec(ContainerScalar::String),
        }),
        "std.string.replace" => Some(StdBuiltin {
            params: &[
                &[ScalarType::String],
                &[ScalarType::String],
                &[ScalarType::String],
            ],
            returns: ScalarType::String,
        }),
        "std.string.trim" => Some(StdBuiltin {
            params: &[&[ScalarType::String]],
            returns: ScalarType::String,
        }),
        _ => None,
    }
}
/// 从 `MonoType` 取函数签名（`(params, return)`）；不是函数值返回 `None`。
///
/// 只读 IR 已有的类型事实（`ValueInfo.ty` / `LocalSlot.ty`），不在 L4 重建推断。
#[cfg(test)]
pub(super) fn fn_signature(ty: &MonoType) -> Result<Option<(Vec<ScalarType>, ScalarType)>> {
    let empty_shapes = HashMap::new();
    let empty_enums = HashMap::new();
    fn_signature_with_types(ty, &empty_shapes, &empty_enums)
}

pub(super) fn fn_signature_with_types(
    ty: &MonoType,
    struct_shapes: &HashMap<String, StructLayout>,
    enum_layouts: &HashMap<String, EnumLayout>,
) -> Result<Option<(Vec<ScalarType>, ScalarType)>> {
    let MonoType::Fn {
        params,
        return_type,
        ..
    } = ty
    else {
        return Ok(None);
    };
    lower_native_signature(params, return_type, |ty| {
        scalar_type_with_types(ty, struct_shapes, enum_layouts)
    })
    .map(Some)
}

#[derive(Clone)]
pub(super) struct OwnedSignature {
    pub(super) params: Vec<ScalarType>,
    pub(super) return_type: ScalarType,
    /// 闭包函数的环境布局：`Some(env)` 表示 LLVM 形参表在第一位多一个隐藏的
    /// env 指针，且帧前段 `0..env.len()` 由 env 铺入、IR 形参位于 `env.len()..`。
    /// `params` 始终是 **IR 口径**的形参（不含 env）。
    ///
    /// 布局由创建点的 `MakeClosure.env` 逐位给出（见 `analyze_stream`）；非捕获
    /// 闭包的布局是空表（`Some(vec![])`）。`None` = 普通函数。
    pub(super) closure_env: Option<Vec<ScalarType>>,
}

impl OwnedSignature {
    /// 闭包 env 布局；普通函数是空表。
    pub(super) fn env(&self) -> &[ScalarType] {
        self.closure_env.as_deref().unwrap_or(&[])
    }

    /// 帧前段槽数：env 槽在前、IR 形参在后（与 `src/middle/ir/verify.rs` 的
    /// `FnView::env_len` 同一布局口径）。
    pub(super) fn frame_prefix_len(&self) -> usize {
        self.env().len() + self.params.len()
    }
}

#[derive(Clone, Default)]
pub(super) struct FunctionAnalysis {
    pub(super) locals: HashMap<usize, ScalarType>,
    /// 无类型临时槽：模块 init 序列里由 `next_temp_reg` 分配的 `Operand::Local`
    /// 临时寄存器，会在不同语句里被复用来承载不同类型的值。这里列出**观察到
    /// 类型变化**的槽——发射层据此按每次写入分配独立存储（见 `write_local`），
    /// 不再要求一个槽只有一种类型。具名槽（形参 / `LocalSlot` 声明的槽）不在
    /// 此列，仍按「一个槽一种类型」校验。
    pub(super) temp_locals: HashSet<usize>,
    pub(super) values: Vec<MonoType>,
    /// Phi 单用 incoming 的所有权转移事实（S3.5）：这些 `String` / `Vec` / `Dict`
    /// 型 SSA 值在函数内只有一个使用点，且就是某条 `Phi` 的 incoming。发射层跳过
    /// 该边的 R2 retain，把值持有的那一份引用直接交给 Phi；见 `phi_transfers`。
    pub(super) phi_transfers: HashSet<ValueId>,
    /// 指令形态自身的类型规则补出的值类型（S4.1）。
    ///
    /// `LoadIndex` 的结果类型由**指令形态**唯一确定（容器元素类型），但 lower
    /// 的前向类型推导不覆盖索引形态，`ValueInfo.ty` 常是显式未知。这里在分析层
    /// 的**副本**里补足这一事实，供 `value_type` 与发射层的写类型核对消费；
    /// 不回写 IR、不重建 SSA 或类型表。
    pub(super) instruction_typed_values: HashMap<u32, ScalarType>,
    /// 只借用的索引结果（S4.1）：值表类型显式未知、元素是堆类型（String）、且
    /// 全函数没有任何**转移位置**（`Ret` 的 SSA 操作数或 Phi 单用 incoming）
    /// 使用它的 `LoadIndex` 结果。
    ///
    /// 这类值在 IR 里没有 `Drop(Value)` 释放事实（lower 的前向类型推导不覆盖
    /// 索引形态，`needs_release` 对显式未知返回 false），因此 AOT 不替它另造
    /// 一个持有者：读取时不 retain，消费点按借用处理（比较 / 打印 / 长度 / 写入
    /// 别的持有者时由那个持有者 retain）。需要转移所有权的用法（`Ret`、Phi 单用
    /// 转移）则保留 retain——那些位置由调用方/Phi 收养并释放。
    pub(super) borrowed_index_results: HashSet<u32>,
    /// 在作用域出口由发射层补一次 release 的容器槽位（S4.1）。
    ///
    /// 容器值的绑定/传参/返回被所有权层记成 **Move** 时，源槽不再进入释放计划
    /// （本函数里没有它的 `Drop(Local)`）。AOT 的参数 ABI 是**借用**（callee 不
    /// 拥有实参，见 R2/R3），因此这份引用仍由调用方在作用域出口释放：发射层在
    /// 每条 `Ret` 路径上对这些槽做「读槽值 → release → 写零」。集合只收
    /// **非帧前段**、类型是 `Vec`/`Dict`、且没有 `Drop(Local)` 事实的槽位；帧前段槽是
    /// 调用方借入的引用，永不在这里释放。
    pub(super) implicit_local_releases: Vec<usize>,
    /// 本函数里带 `Drop(Local)` 释放事实的槽位（S4.1，隐式出口释放的判据）。
    ///
    /// 释放事实唯一来源仍是 L3：所有权层把容器值的绑定/传参记成 **Move** 时，
    /// 源槽不再进入释放计划（「源槽没有 Drop」就是「它的那部分所有权已经移交」
    /// 这一事实在 IR 里的投影）。发射层不据此改写拷贝语义——`Move`/`Load`/
    /// `Store` 仍按 R2 在**拷贝点 retain**；被移出槽位持有的那份引用由
    /// `implicit_local_releases` 在每条 `Ret` 出口补一次 release（见该字段）。
    pub(super) local_releases: HashSet<usize>,
    /// 本函数是 AOT 预生成的结构体构造器：返回的局部槽是**转移**给调用方的
    /// 新对象，不能在出口按「被移出的容器槽」再 release 一次，也不能在 Ret
    /// 时按借用返回 retain。发射层用这个标记跳过两处补账。
    pub(super) is_constructor: bool,
    /// 模块 init 的临时局部槽 → 全局声明类型（S4.7）：发射层在分析层槽位类型
    /// 仍是 Void/缺失时用这份事实给容器构造目标定型。
    pub(super) global_local_hints: HashMap<usize, ScalarType>,
    /// 帧前段里的借用参数槽（方法 `self: &Struct` / `&mut Struct`）：读这类
    /// 槽只借用调用方的引用，不 retain；若在返回位置交出去，由 Ret 补一次 retain。
    pub(super) borrowed_frame_slots: HashSet<usize>,
    /// 从借用参数槽读出的 SSA 值：发射层跳过这些值的拷贝 retain 与 Drop 释放。
    pub(super) borrowed_values: HashSet<u32>,
    /// 泛型类型构造调用点 → 按实参类型合成的堆 Struct 布局。
    /// 键是调用位置的 `(行, 列, 类型名)`，与 `Instruction::Call` 的 span 对齐。
    pub(super) generic_struct_calls: HashMap<(usize, usize, String), StructLayout>,
    /// 模块内 Struct 名字 → 形状。值表里的 `TypeRef("Point")` 只有模块上下文
    /// 能解析成 Struct，本表随函数分析一起带到发射层。
    pub(super) struct_shapes: HashMap<String, StructLayout>,
    /// 未进入第一片的 Struct 类型名 → 原因。Call 臂用它把
    /// `unknown direct call target` 变成带类型/字段边界的位置诊断。
    pub(super) struct_errors: HashMap<String, String>,
    /// 模块内用户定义和类型名字 → 扁平布局（Phase 2 A5）。
    pub(super) enum_layouts: HashMap<String, EnumLayout>,
    /// 单参数精化谓词的运行时基类型表（如 `Positive -> Int(64)`）：供值表类型解析透明解包。
    pub(super) refinement_bases: HashMap<String, MonoType>,
    /// 模块内 FFI 不透明句柄类型集合（同时含限定名与裸名）。
    pub(super) opaque_types: HashSet<String>,
    /// 按扁平指令序号记录的 `VariantPayload` 解析出的精确载荷形状。
    pub(super) variant_payloads: HashMap<usize, EnumPayload>,
    /// `VariantPayload` 产出的死值（如通配符 `_`），无任何使用点，跳过 retain。
    pub(super) dead_variant_payloads: HashSet<u32>,
    /// 0 次使用且无 `Drop(Value)` 的 owned SSA 结果集合，发射层在定义点立即释放。
    pub(super) dead_owned_results: HashSet<u32>,
    /// 只用作同块变更或标量字段读取基址、没有其他消费者或 Drop 的持有值。
    /// 键是最后一次基址访问的指令序号，值是该次访问后结算的 SSA。
    pub(super) dead_owned_after_access: HashMap<usize, u32>,
    /// Void 函数在尾 `Ret` 丢弃的 owned SSA：键是 Ret 的扁平指令序号。
    /// 每个运行路径在自己的出口结算，不能按全函数使用数在定义点提前释放。
    pub(super) discarded_owned_ret_values: HashMap<usize, u32>,
    /// 无 `Drop(Value)` 但有唯一消费点（如 `Move`/`Store`/`Ret`）的 `VariantPayload`
    /// SSA 值：在 `VariantPayload` 处 retain 一次，在唯一消费点直接转移所有权（不再额外 retain）。
    pub(super) transferred_variant_payloads: HashSet<u32>,
    /// `match` 表达式预置的 `Load v <- Const(Void)` 哨兵 SSA 值（`control.rs:269`）：
    /// 进入全臂同型的 `Phi` 时作为不可达容错边按 `const_zero` 物化，不视为 live unknown。
    pub(super) match_preinit_void_values: HashSet<u32>,
    /// Perceus 末次使用所有权转移集合（Phase 2 B1b）：同块内仅出现「唯一消费拷贝 + Drop(Value)」
    /// 两处的 owned SSA 值，消除成对 retain + release。
    pub(super) perceus_last_use_transfers: HashSet<u32>,
    /// FBIP 字符串拼接复用集合（Phase 2 B2）：同块内仅出现「String Add 的 lhs + Drop(Value)」
    /// 两处的 owned String SSA 值，转移给 `__yx_rt_str_concat_reuse` 并跳过 Drop。
    pub(super) fbip_str_concat_lhs: HashSet<u32>,
    /// FBIP Vec 列表调用复用集合（Phase 2 B2）：同块内仅出现「`std.list.{append,set,pop}`
    /// 的首个实参 + Drop(Value)」两处的 owned Vec SSA 值，转移给运行时并跳过 Drop。
    pub(super) fbip_vec_call_args: HashSet<u32>,
    /// Perceus 局部槽窃取集合（Phase 2 B1b/B2）：扁平指令序号对应的 `Load v <- %slot`
    /// 直接接管槽位所有权并清零 `%slot`（不额外 retain），使被消费容器/字符串在运行时保持 `rc == 1`。
    pub(super) perceus_local_steals: HashSet<usize>,
    /// 可能被多次覆写（或在非入口块如循环体内写入）的非帧前段 owned 局部槽集合：
    /// 入口块零初始化，发射层在每次 `write_local` 覆写前先释放槽内旧值，防止覆写泄漏。
    pub(super) owned_overwrite_release_locals: HashSet<usize>,
    /// `Dict` 指令用到的键/值标量类型（S4.2）。
    ///
    /// 运行时入口按指针收键/值：发射层在调用前把值落到**入口块预分配**的栈槽
    /// 里再传地址。类型集合在这里一次收齐，发射层不按每次索引动态 alloca——
    /// 循环里的动态 alloca 会逐迭代增长栈。集合只收 `ContainerScalar` 的四个
    /// 标量，与 `Dict` 键/值位置的受限集合同源。
    pub(super) dict_spill_types: Vec<ContainerScalar>,
    /// 证明驱动优化事实集合（Phase 3 Slice 3.2）：由 `pgo::analyze_function_pgo`
    /// 结合前端精化类型约束与 CFG 前驱交集区间/边界分析产出。
    pub(super) pgo: super::pgo::PgoFacts,
}

impl FunctionAnalysis {
    /// 值表里的原始类型（不做支持集判定）：Phi 的显式未知输入判定要用它。
    pub(super) fn value_mono(
        &self,
        id: ValueId,
    ) -> Result<&MonoType> {
        self.values
            .get(id.0 as usize)
            .ok_or_else(|| anyhow!("ValueId({}) has no ValueInfo", id.0))
    }

    /// 生产端的显式未知标记：`ssa::materialize_undef` 的 `Load Void`（全函数
    /// 0 定义与部分前驱未定义两类）与 `resolve_phi_type` 的未知收敛共用。
    pub(super) fn is_explicit_unknown_value(
        &self,
        id: ValueId,
    ) -> Result<bool> {
        Ok(is_explicit_unknown_type(self.value_mono(id)?))
    }

    /// Operand::Value 的类型证据：先看指令形态补出的类型事实（`LoadIndex` 的
    /// 元素类型），再取函数值表；显式未知/不支持类型在这里转成带 ValueId 与原始
    /// 类型的诊断——不在 AOT 侧猜类型。
    pub(super) fn value_type(
        &self,
        id: ValueId,
    ) -> Result<ScalarType> {
        if let Some(ty) = self.instruction_typed_values.get(&id.0) {
            return Ok(*ty);
        }
        let ty = self.value_mono(id)?;
        let ty = unwrap_refinement_alias(ty, &self.refinement_bases);
        scalar_type_with_types_and_opaque(
            ty,
            &self.struct_shapes,
            &self.enum_layouts,
            &self.opaque_types,
        )
        .map_err(|e| {
            anyhow!(
                "ValueId({}) has unsupported type {ty:?} for native AOT: {e}",
                id.0
            )
        })
    }

    /// 记下一次 `Dict` 键/值槽位的标量类型（S4.2）：发射层据此在入口块预分配
    /// spill 槽。重复类型只记一次。
    pub(super) fn note_dict_spill(
        &mut self,
        slot: ContainerScalar,
    ) {
        if !self.dict_spill_types.contains(&slot) {
            self.dict_spill_types.push(slot);
        }
    }
}

/// AOT 预生成的结构体构造器（S4.5）：签名来自 Struct 字段，函数体来自
/// `lower::constructor` 的共享合成，发射层把它当普通内部函数声明/发射。
#[derive(Clone)]
pub(super) struct ConstructorSpec {
    pub(super) signature: OwnedSignature,
    pub(super) blocks: Vec<BasicBlock>,
}

pub(super) struct ModuleAnalysis {
    /// 本模块用 `MakeClosure` 造出来的闭包函数名（发射层据此加隐藏 env 参数）。
    pub(super) closure_functions: HashSet<String>,
    /// 模块内可支持的结构体形状（S4.5），键是类型声明名。
    pub(super) struct_shapes: HashMap<String, StructLayout>,
    /// 模块内未支持的 Struct 类型名 → 原因。
    pub(super) struct_errors: HashMap<String, String>,
    /// 模块内可支持的和类型扁平布局（Phase 2 A5），键是类型声明名。
    pub(super) enum_layouts: HashMap<String, EnumLayout>,
    /// 模块内未支持的和类型名 → 原因。
    pub(super) enum_errors: HashMap<String, String>,
    /// 可达的类型声明对应的预生成构造器。
    pub(super) constructors: HashMap<String, ConstructorSpec>,
    pub(super) globals: HashMap<usize, ScalarType>,
    pub(super) functions: HashMap<String, FunctionAnalysis>,
    pub(super) signatures: HashMap<String, OwnedSignature>,
    pub(super) definitions: HashMap<u32, String>,
    pub(super) reachable: HashSet<String>,
    /// Phase 4 / RFC-026：经分析校验的 C ABI 外部函数规格（键为 YaoXiang 绑定名）。
    pub(super) extern_c_funcs: HashMap<String, ExternCFuncSpec>,
    /// Phase 4 / RFC-026：去重保序的待链接外部 C 库列表（`.a`/`.o`/库名）。
    pub(super) ffi_link_libs: Vec<String>,
}

pub(super) fn analyze_module(
    module: &ModuleIR,
    source_name: &str,
) -> Result<ModuleAnalysis> {
    verify_ssa(module).map_err(|e| anyhow!("native AOT IR verification failed: {e}"))?;
    let mut ffi_link_libs: Vec<String> = Vec::new();
    let mut ffi_libs_by_id: HashMap<usize, String> = HashMap::new();
    for lib in &module.ffi_libs {
        if lib.mechanism != "c" {
            bail!(
                "native AOT external FFI only supports mechanism \"c\"; got {:?}",
                lib.mechanism
            );
        }
        if lib.lib_name.trim().is_empty() {
            bail!("native AOT external FFI library name must not be empty");
        }
        if lib.lib_name.contains('\0') {
            bail!(
                "native AOT external FFI library name {:?} must not contain NUL bytes",
                lib.lib_name
            );
        }
        ffi_libs_by_id.insert(lib.id, lib.lib_name.clone());
        if !ffi_link_libs.contains(&lib.lib_name) {
            ffi_link_libs.push(lib.lib_name.clone());
        }
    }
    let opaque_types = collect_opaque_types(module);

    let mut definitions = HashMap::new();
    for function in &module.functions {
        if let Some(def) = function.def {
            definitions.insert(def.0, function.name.clone());
        }
    }
    let reachable = reachable_functions(module, &definitions);
    reject_unused_script_main(module, &reachable, source_name)?;

    // 闭包函数集合：`MakeClosure.func` 的目标（生成期保证是本模块的函数）。
    // 识别方式是「被 MakeClosure 指向」而不是名字前缀，避免误判用户函数。
    let mut closure_functions = HashSet::new();
    for instruction in module
        .init
        .iter()
        .chain(module.functions.iter().flat_map(|function| {
            match &function.body {
                FunctionBody::Code { blocks, .. } => blocks
                    .iter()
                    .flat_map(|block| block.instructions.iter())
                    .collect::<Vec<_>>(),
                FunctionBody::TypeDecl { .. } => Vec::new(),
            }
        }))
    {
        if let Instruction::MakeClosure { func, .. } = instruction {
            closure_functions.insert(func.clone());
        }
    }
    for name in &closure_functions {
        if !module.functions.iter().any(|f| &f.name == name) {
            bail!("native AOT found a MakeClosure target {name:?} that is not a module function");
        }
    }

    let mut signatures = HashMap::new();
    let mut deferred_structs: Vec<(String, &crate::middle::ir::ir::TypeDeclBody, String)> =
        Vec::new();
    let mut raw_struct_shapes: HashMap<String, StructShape> = HashMap::new();
    let mut struct_errors: HashMap<String, String> = HashMap::new();
    let mut enum_layouts: HashMap<String, EnumLayout> = HashMap::new();
    let mut enum_errors: HashMap<String, String> = HashMap::new();
    let mut constructors: HashMap<String, ConstructorSpec> = HashMap::new();
    // 先扫**全部**类型声明：形状/错误是模块事实，不因类型是否可达而消失。
    // 构造器仍只给可达的类型声明预生成（第二遍）。
    for function in &module.functions {
        let FunctionBody::TypeDecl { body } = &function.body else {
            continue;
        };
        if opaque_types.contains(&function.name) {
            continue;
        }
        if let Some(enum_result) = enum_layout_from_type_decl(&function.name, body) {
            if function.generic_params.as_deref().unwrap_or(&[]).is_empty() {
                match enum_result {
                    Ok(layout) => {
                        enum_layouts.insert(function.name.clone(), layout);
                    }
                    Err(reason) => {
                        enum_errors.insert(function.name.clone(), reason);
                    }
                }
            } else {
                enum_errors.insert(
                    function.name.clone(),
                    "generic user-defined Enum types are outside the Phase 2 AOT slice".to_string(),
                );
            }
            continue;
        }
        if function.generic_params.is_some() {
            // 泛型类型模板字段含未代入的 T；实例形状按调用点实参合成。
            // 在结构体表里登记一个模板哨兵，使上下文转换能识别它是泛型类型。
            raw_struct_shapes.insert(
                function.name.clone(),
                TupleShape {
                    fields: [ContainerScalar::Int; 8],
                    len: 0,
                },
            );
            continue;
        }
        match struct_shape_from_type_decl(body) {
            Ok(shape) => {
                raw_struct_shapes.insert(function.name.clone(), shape);
            }
            Err(reason) => {
                if body
                    .fields
                    .iter()
                    .any(|field| matches!(field.ty, MonoType::TypeRef(_)))
                {
                    deferred_structs.push((function.name.clone(), body, reason));
                } else {
                    struct_errors.insert(function.name.clone(), reason);
                }
            }
        }
    }
    // Phase 2 A4：统计全模块中被 `StoreField` 原地写入的结构体名。
    // 从未被写入的只读结构体晋级为扁平 LLVM SSA 值（零堆分配、零 RC）；
    // 被写入的可变结构体保留堆句柄以维持别名写回可见语义。
    let mutated_structs = collect_mutated_struct_names(module, &reachable, &raw_struct_shapes);
    let mut struct_shapes: HashMap<String, StructLayout> = raw_struct_shapes
        .into_iter()
        .map(|(name, shape)| {
            // S4.6：含 String 字段的 Struct 有引用计数资源，不进入零 RC 的
            // 只读扁平表示，走带析构的堆句柄（字段可原地替换）。
            let flat = !mutated_structs.contains(&name) && !shape.has_owned_fields();
            (name, StructLayout { shape, flat })
        })
        .collect();
    // S4.6 嵌套字段（一层以上递归）：先解析依赖已知布局的 Struct 字段到
    // `ContainerScalar::Struct(id)`，迭代到不动点；仍失败的保留原原因。
    loop {
        let mut progress = false;
        let mut remaining = Vec::new();
        for (name, body, reason) in deferred_structs.drain(..) {
            if let Some(layout) = nested_struct_layout_from_decl(body, &struct_shapes) {
                struct_shapes.insert(name.clone(), layout);
                struct_errors.remove(&name);
                progress = true;
            } else {
                remaining.push((name, body, reason));
            }
        }
        deferred_structs = remaining;
        if !progress {
            break;
        }
    }
    for (name, _, reason) in deferred_structs {
        struct_errors.insert(name, reason);
    }
    let refinement_predicates = collect_refinement_predicates(module);
    let refinement_bases: HashMap<String, MonoType> = refinement_predicates
        .iter()
        .map(|(k, (base, _))| (k.clone(), base.clone()))
        .collect();
    for function in module
        .functions
        .iter()
        .filter(|function| reachable.contains(&function.name))
    {
        // 未特化的 std 泛型函数不建签名；dev 的 std.list 原生 FBIP 通道
        // （len/get/append/set/pop）由用户调用点直接消费，其特化壳也不必分析。
        // 其余特化实例已经由 mono 换成具体类型，按普通函数进入 AOT 类型面。
        if function.name.starts_with("std.")
            && (function.generic_params.is_some() || function.name.starts_with("std.list.pop"))
        {
            continue;
        }
        if function.generic_params.is_some() {
            // 泛型类型模板本身没有固定字段形状，不注册为构造器/签名；
            // 其调用点在 Call 臂按实参类型合成实例形状。
            continue;
        }
        if let FunctionBody::TypeDecl { body } = &function.body {
            // S4.5：结构体类型声明不是普通函数；AOT 用共享 builder 预生成
            // 构造器，并把字段形状留在模块分析里。字段形状不支持的类型
            //（String/方法/泛型/超过 4 个）不注册——调用点用 struct_errors 补
            // 精确原因和位置，定义本身不因未被使用而让整个模块失败。
            let Some(layout) = struct_shapes.get(&function.name).copied() else {
                continue;
            };
            let Some(constructor) = crate::middle::lower::constructor_ir(
                &function.name,
                function.def,
                body,
                MonoType::Void,
            ) else {
                struct_errors.insert(
                    function.name.clone(),
                    "Struct constructor synthesis produced no body".to_string(),
                );
                continue;
            };
            let FunctionBody::Code { blocks, .. } = constructor.body else {
                struct_errors.insert(
                    function.name.clone(),
                    "Struct constructor synthesis produced a non-code body".to_string(),
                );
                continue;
            };
            let signature = OwnedSignature {
                params: layout.fields().map(|field| field.scalar()).collect(),
                return_type: ScalarType::Struct(layout),
                closure_env: None,
            };
            if signatures
                .insert(function.name.clone(), signature.clone())
                .is_some()
            {
                bail!(
                    "native AOT found duplicate function name {:?}",
                    function.name
                );
            }
            constructors.insert(function.name.clone(), ConstructorSpec { signature, blocks });
            continue;
        }
        if function.generic_params.is_some() {
            bail!(
                "native AOT does not support generic function {:?}",
                function.name
            );
        }
        let (params, return_type) =
            lower_native_signature(&function.params, &function.return_type, |ty| {
                scalar_type_with_types_and_opaque(
                    unwrap_refinement_alias(ty, &refinement_bases),
                    &struct_shapes,
                    &enum_layouts,
                    &opaque_types,
                )
            })?;
        let signature = OwnedSignature {
            params,
            return_type,
            // 闭包函数的 ABI 在第一位多一个隐藏 env 指针；env 布局由创建点的
            // `MakeClosure.env` 给出（见下文的创建者依赖序分析），这里先记空布局。
            closure_env: closure_functions.contains(&function.name).then(Vec::new),
        };
        if signature.params.contains(&ScalarType::Void) {
            bail!(
                "native AOT does not support Void parameters in {:?}",
                function.name
            );
        }
        if signatures
            .insert(function.name.clone(), signature)
            .is_some()
        {
            bail!(
                "native AOT found duplicate function name {:?}",
                function.name
            );
        }
    }

    // Phase 4 / RFC-026：解析并校验所有 C ABI 外部函数绑定，并将签名注册进 `signatures`
    // 供调用点统一走同一套类型与所有权校验。
    let mut extern_c_funcs: HashMap<String, ExternCFuncSpec> = HashMap::new();
    let mut seen_c_symbols: HashMap<String, (String, Vec<CAbiType>, CAbiType)> = HashMap::new();
    for binding in &module.ffi_bindings {
        if let crate::middle::ir::ir::FfiBinding::FuncBinding {
            func_name,
            lib_id,
            symbol,
            params,
            return_type,
        } = binding
        {
            let Some(lib_name) = ffi_libs_by_id.get(lib_id) else {
                bail!(
                    "native AOT FFI function {func_name:?} references unknown library id {lib_id}"
                );
            };
            if symbol.trim().is_empty() {
                bail!("native AOT FFI function {func_name:?} has an empty C symbol name");
            }
            if symbol.contains('\0') {
                bail!(
                    "native AOT FFI function {func_name:?} has a C symbol name containing NUL bytes"
                );
            }
            let c_params = params
                .iter()
                .map(|ty| {
                    c_abi_type_from_mono(
                        ty,
                        &struct_shapes,
                        &opaque_types,
                        &refinement_bases,
                        false,
                    )
                })
                .collect::<Result<Vec<_>>>()?;
            let c_ret = c_abi_type_from_mono(
                return_type,
                &struct_shapes,
                &opaque_types,
                &refinement_bases,
                true,
            )?;
            validate_extern_c_signature_registers(func_name, symbol, &c_params)?;
            let c_param_abi: Vec<CAbiType> = c_params.iter().map(|(_, c)| *c).collect();
            if let Some((prev_lib, prev_params, prev_ret)) = seen_c_symbols.get(symbol) {
                if prev_lib != lib_name {
                    bail!(
                        "native AOT FFI C symbol {symbol:?} is bound to multiple libraries ({prev_lib:?} and {lib_name:?}); flat C static linking cannot disambiguate colliding symbols"
                    );
                }
                if prev_params != &c_param_abi || *prev_ret != c_ret.1 {
                    bail!(
                        "native AOT FFI C symbol {symbol:?} in library {lib_name:?} is bound with conflicting C ABI signatures"
                    );
                }
            } else {
                seen_c_symbols.insert(symbol.clone(), (lib_name.clone(), c_param_abi, c_ret.1));
            }
            let owned_sig = OwnedSignature {
                params: c_params.iter().map(|(s, _)| *s).collect(),
                return_type: c_ret.0,
                closure_env: None,
            };
            if signatures.insert(func_name.clone(), owned_sig).is_some() {
                bail!(
                    "native AOT found duplicate function name {func_name:?} colliding with FFI binding"
                );
            }
            extern_c_funcs.insert(
                func_name.clone(),
                ExternCFuncSpec {
                    symbol: symbol.clone(),
                    lib_name: lib_name.clone(),
                    params: c_params,
                    return_type: c_ret,
                },
            );
        }
    }

    let mut analysis = ModuleAnalysis {
        closure_functions,
        struct_shapes,
        struct_errors,
        enum_layouts,
        enum_errors,
        constructors,
        globals: HashMap::new(),
        functions: HashMap::new(),
        signatures,
        definitions,
        reachable,
        extern_c_funcs,
        ffi_link_libs,
    };
    // 全局槽位类型在分析函数体之前登记（S4.7）：容器/Struct 全局的初始化写
    // 与读取都按声明类型定型，不能等所有函数分析完才补表。
    for global in &module.globals {
        let ty = scalar_type_with_types(
            unwrap_refinement_alias(&global.ty, &refinement_bases),
            &analysis.struct_shapes,
            &analysis.enum_layouts,
        )?;
        analysis.globals.insert(global.index, ty);
    }
    // 闭包 env 布局：由创建点的 `MakeClosure.env` 逐位给出。同一目标的多站点必须
    // 一致（隐藏 env ABI 只有一套布局）；空布局 = 非捕获闭包。
    let mut closure_envs: HashMap<String, Vec<ScalarType>> = HashMap::new();
    let init_instructions = module.init.iter().collect::<Vec<_>>();
    // 模块 init 的临时寄存器没有声明类型（`LocalSlot` 只登记具名槽）。只有
    // **直线** init 才能按写入顺序精确重定型；含控制流的 init 保持原有严格
    // 规则（类型一变就带位置拒绝），不静默按某一条路径的类型发射。
    let init_straight_line = !module.init.iter().any(|i| {
        matches!(
            i,
            Instruction::Jmp { .. }
                | Instruction::JmpIf { .. }
                | Instruction::JmpIfNot { .. }
                | Instruction::Phi { .. }
        )
    });
    let init = analyze_stream(
        module,
        &analysis.signatures,
        &analysis.definitions,
        &mut analysis.globals,
        "__yx_module_init",
        &[],
        &[],
        ScalarType::Void,
        &analysis.struct_shapes,
        &analysis.struct_errors,
        &analysis.enum_layouts,
        &analysis.enum_errors,
        &refinement_bases,
        &init_instructions,
        &[],
        &[],
        &module.init_locals,
        init_straight_line,
        &analysis.closure_functions,
        &mut closure_envs,
        // 模块 init 没有真实块图（单块直线序列），Phi 单用转移事实为空。
        &HashSet::new(),
        source_name,
        &module.source_files,
        &module.init_file_ids,
    )?;
    // 模块 init 没有分块入口：整条 init 序列就是一块。局部槽释放事实的本地断言
    // 与函数体同一份（含控制流的 init 在分析与发射层另有拒绝/直线规则，不在本
    // 断言里重做）。
    let init_block = BasicBlock {
        label: 0,
        instructions: module.init.clone(),
        successors: Vec::new(),
    };
    check_local_release_facts(
        std::slice::from_ref(&init_block),
        0,
        "__yx_module_init",
        source_name,
    )?;
    analysis
        .functions
        .insert("__yx_module_init".to_string(), init);

    // 闭包体的帧前段（env 槽）类型只有创建点知道，因此被创建的闭包函数必须在
    // **它的全部创建者都分析完之后**才分析。本节按创建者依赖序推进，并对创建环
    // 带位置拒绝——环上没有先后可言，也就没有可用的 env 布局。
    let creators = closure_creators(module, &analysis.reachable);
    let mut analyzed_names: HashSet<String> = HashSet::from(["__yx_module_init".to_string()]);
    let mut remaining: Vec<usize> = module
        .functions
        .iter()
        .enumerate()
        .filter(|(_, function)| {
            analysis.reachable.contains(&function.name)
                && !matches!(function.body, FunctionBody::TypeDecl { .. })
        })
        .map(|(index, _)| index)
        .collect();
    let mut deferred: Vec<(usize, String, Span)> = Vec::new();
    while !remaining.is_empty() {
        let mut progressed = false;
        deferred.clear();
        for index in std::mem::take(&mut remaining) {
            let function = &module.functions[index];
            // 未特化的 std 泛型函数体不分析（其值表仍带符号类型）；被 std.list
            // FBIP 通道直接消费的 5 个特化壳也不分析（用户调用点根本不进签名）。
            // 其余特化实例已由 mono 替换成具体类型，按普通函数分析。
            if function.name.starts_with("std.")
                && (function.generic_params.is_some() || function.name.starts_with("std.list.pop"))
            {
                analyzed_names.insert(function.name.clone());
                progressed = true;
                continue;
            }
            let blocker = creators.get(&function.name).and_then(|sites| {
                sites
                    .iter()
                    .find(|(creator, _)| !analyzed_names.contains(creator))
                    .cloned()
            });
            if let Some((creator, span)) = blocker {
                deferred.push((index, creator, span));
                continue;
            }
            // 创建点已经给出本闭包函数的 env 布局：帧前段槽的类型证据就从这里来。
            if let Some(layout) = closure_envs.get(&function.name).cloned() {
                if let Some(signature) = analysis.signatures.get_mut(&function.name) {
                    signature.closure_env = Some(layout);
                }
            }
            let FunctionBody::Code {
                blocks,
                values,
                locals,
                ..
            } = &function.body
            else {
                unreachable!("type declarations were rejected above")
            };
            let instructions = blocks
                .iter()
                .flat_map(|block| block.instructions.iter())
                .collect::<Vec<_>>();
            let value_types = values
                .iter()
                .map(|value| value.ty.clone())
                .collect::<Vec<_>>();
            let block_starts = block_starts(blocks);
            let function_source = function_source(module, &function.name, source_name);
            let signature = &analysis.signatures[&function.name];
            let frame_prefix_len = signature.frame_prefix_len();
            check_local_read_definitions(
                blocks,
                &function.name,
                function_source,
                frame_prefix_len,
            )?;
            // S3.5：Phi 单用 incoming 的所有权转移事实只由真实块图与值表计算；
            // 分析层（索引结果是否需要一个持有者）与发射层（跳过边 retain）
            // 消费同一份集合，不在两处各算一份。
            let transfers = phi_transfers_with_enums(blocks, values, &analysis.enum_layouts);
            let mut body = analyze_stream(
                module,
                &analysis.signatures,
                &analysis.definitions,
                &mut analysis.globals,
                &function.name,
                &signature.params,
                signature.env(),
                signature.return_type,
                &analysis.struct_shapes,
                &analysis.struct_errors,
                &analysis.enum_layouts,
                &analysis.enum_errors,
                &refinement_bases,
                &instructions,
                &value_types,
                &block_starts,
                locals,
                false,
                &analysis.closure_functions,
                &mut closure_envs,
                &transfers,
                function_source,
                &module.source_files,
                &[],
            )?;
            body.phi_transfers = transfers;
            body.pgo = super::pgo::analyze_function_pgo(
                function,
                &instructions,
                &block_starts,
                &refinement_predicates,
            );
            check_local_release_facts(blocks, frame_prefix_len, &function.name, function_source)?;
            analysis.functions.insert(function.name.clone(), body);
            analyzed_names.insert(function.name.clone());
            progressed = true;
        }
        if !progressed {
            let (index, creator, span) = deferred
                .first()
                .cloned()
                .expect("a stalled round always defers at least one function");
            let callee = &module.functions[index].name;
            let file = function_source(module, &creator, source_name);
            bail!(
                "native AOT unsupported input at {file}:{}:{} in {creator}: closure function {callee:?} is created here, but its environment layout depends on analyzing {creator} first; cyclic closure creation is outside the native AOT support set",
                span.start.line,
                span.start.column
            );
        }
        remaining = deferred.iter().map(|(index, _, _)| *index).collect();
    }
    // S4.5：构造器体来自共享 builder，不是 ModuleIR 里的普通函数。签名已在
    // 上面的类型声明扫描里登记；这里补 FunctionAnalysis，发射层再按同一份
    // blocks 发射。构造器返回的是新建对象：不做隐式容器出口释放，Ret 也不
    // 按借用返回 retain（见 FunctionAnalysis.is_constructor 的消费点）。
    let mut constructor_bodies: Vec<(String, ConstructorSpec)> = analysis
        .constructors
        .iter()
        .map(|(name, spec)| (name.clone(), spec.clone()))
        .collect();
    constructor_bodies.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    for (name, spec) in constructor_bodies {
        let instructions: Vec<&Instruction> = spec
            .blocks
            .iter()
            .flat_map(|block| block.instructions.iter())
            .collect();
        let starts = block_starts(&spec.blocks);
        let mut body = analyze_stream(
            module,
            &analysis.signatures,
            &analysis.definitions,
            &mut analysis.globals,
            &name,
            &spec.signature.params,
            &[],
            spec.signature.return_type,
            &analysis.struct_shapes,
            &analysis.struct_errors,
            &analysis.enum_layouts,
            &analysis.enum_errors,
            &refinement_bases,
            &instructions,
            &[],
            &starts,
            &[],
            false,
            &analysis.closure_functions,
            &mut closure_envs,
            &HashSet::new(),
            source_name,
            &module.source_files,
            &[],
        )?;
        body.is_constructor = true;
        body.implicit_local_releases.clear();
        analysis.functions.insert(name, body);
    }
    for global in &module.globals {
        if analysis.globals.get(&global.index) == Some(&ScalarType::Float) {
            bail!(
                "native AOT does not support Float module-level global {:?} (slot {}); the global boundary covers Int, Bool, String and container/Struct handles",
                global.name,
                global.index
            );
        }
    }
    Ok(analysis)
}

/// Script 形态（无 entry_function）定义了 main 却没有任何可达调用时，
/// 原生路径必须构建期拒绝：AOT 不隐式调用 main，静默 exit 0 会掩盖程序未执行。
fn reject_unused_script_main(
    module: &ModuleIR,
    reachable: &HashSet<String>,
    source_name: &str,
) -> Result<()> {
    if module.entry_function.is_some() || reachable.contains("main") {
        return Ok(());
    }
    let Some(main) = module
        .functions
        .iter()
        .find(|function| function.name == "main")
    else {
        return Ok(());
    };
    let span = match &main.body {
        FunctionBody::Code { blocks, .. } => blocks
            .iter()
            .flat_map(|block| block.instructions.iter())
            .next()
            .map(|instruction| instruction.span()),
        FunctionBody::TypeDecl { .. } => None,
    };
    let file = function_source(module, "main", source_name);
    let (line, column) = span
        .map(|span| (span.start.line, span.start.column))
        .unwrap_or((0, 0));
    bail!(
        "native AOT unsupported input at {file}:{line}:{column} in main: Script defines main but never calls it; AOT does not call main implicitly. Use a Bin project (yaoxiang.toml) or remove the unused main"
    );
}

/// `Local` 槽位的 must-defined 事实：自建可达块 CFG、前驱表与 must 不动点。
///
/// 「读点在所有可达路径上都已写」只有这一份实现——L4 的读定义判据
/// （`check_local_read_definitions`）消费它，不在两处各算一份 must-def。
/// 局部槽释放事实（`check_local_release_facts`）不重算 must-def：`Drop` 的 src
/// 就是使用点，读定义判据已经覆盖。
struct LocalDefinite {
    /// 从入口块可达的块。
    reachable: Vec<bool>,
    /// 进入块时在**所有**可达路径上都已经写过的槽位。
    must_in: Vec<HashSet<usize>>,
    /// 块出口处的 must-defined 集合（`must_in ∪ written_at`）。
    must_out: Vec<HashSet<usize>>,
    /// 块 label → 布局下标。
    index_by_label: HashMap<usize, usize>,
}

fn local_definite(
    blocks: &[BasicBlock],
    entry_slots: usize,
) -> LocalDefinite {
    let index_by_label: HashMap<usize, usize> = blocks
        .iter()
        .enumerate()
        .map(|(index, block)| (block.label, index))
        .collect();
    let mut predecessors: Vec<Vec<usize>> = vec![Vec::new(); blocks.len()];
    let mut reachable = vec![false; blocks.len()];
    let mut queue = vec![0usize];
    reachable[0] = true;
    while let Some(index) = queue.pop() {
        for successor in &blocks[index].successors {
            let Some(&next) = index_by_label.get(successor) else {
                continue;
            };
            if !reachable[next] {
                reachable[next] = true;
                queue.push(next);
            }
            if !predecessors[next].contains(&index) {
                predecessors[next].push(index);
            }
        }
    }

    let written_at: Vec<HashSet<usize>> = blocks
        .iter()
        .map(|block| {
            block
                .instructions
                .iter()
                .flat_map(|instruction| instruction.def_operands())
                .filter_map(|operand| match operand {
                    Operand::Local(slot) => Some(*slot),
                    _ => None,
                })
                .collect()
        })
        .collect();

    // must-in：进入块时在所有可达路径上都已经写过的 Local。帧前段槽（env 槽与
    // 形参槽）是入口块的隐式定义，必须计入块 0，否则参数读会被误判成“某条路径
    // 没有写”。
    //
    // 这是「必须定义」分析（前驱出口取交集），按标准方向从全集出发迭代收缩到
    // **最大**不动点。不能从空集出发做并集迭代：循环回边会把入口路径上已写过的
    // 槽位从循环头丢掉（入口写 v、循环体只写 i，循环后的 v 读就会被误判为
    // “某条路径没写”）。全集只取可达块里出现过的槽位，不可达块的写不参与。
    let all_slots: HashSet<usize> = written_at
        .iter()
        .enumerate()
        .filter(|(index, _)| reachable[*index])
        .flat_map(|(_, slots)| slots.iter().copied())
        .chain(0..entry_slots)
        .collect();
    let mut must_in: Vec<HashSet<usize>> = vec![HashSet::new(); blocks.len()];
    for index in 1..blocks.len() {
        if reachable[index] {
            must_in[index] = all_slots.clone();
        }
    }
    must_in[0] = (0..entry_slots).collect();
    let mut changed = true;
    while changed {
        changed = false;
        for index in 1..blocks.len() {
            if !reachable[index] {
                continue;
            }
            let reachable_preds: Vec<usize> = predecessors[index]
                .iter()
                .copied()
                .filter(|pred| reachable[*pred])
                .collect();
            let mut entry: HashSet<usize> = match reachable_preds.first() {
                Some(first) => must_in[*first]
                    .union(&written_at[*first])
                    .copied()
                    .collect(),
                None => HashSet::new(),
            };
            for pred in &reachable_preds[1..] {
                let out: HashSet<usize> =
                    must_in[*pred].union(&written_at[*pred]).copied().collect();
                entry.retain(|slot| out.contains(slot));
            }
            if entry != must_in[index] {
                must_in[index] = entry;
                changed = true;
            }
        }
    }
    let must_out: Vec<HashSet<usize>> = (0..blocks.len())
        .map(|index| must_in[index].union(&written_at[index]).copied().collect())
        .collect();

    LocalDefinite {
        reachable,
        must_in,
        must_out,
        index_by_label,
    }
}

/// 局部槽释放事实（S3.3 / #614）在 L4 的**本地断言**。
///
/// 释放事实的唯一来源是 L3（`src/middle/lower/release.rs` 与 ownership 的作用域
/// 退出记录）：每个局部槽恰好一条 `Drop(Local)`，边界是「变量声明作用域的出口」
/// （for 迭代变量归当次迭代末尾，SPEC syntax §3.9.1），且该 Drop 之后同槽在任何
/// 执行路径上都不再被读（重定义 = 新绑定，截断）。因此 L4 **不再过滤**：不再
/// 要求「出口块」「块内其后无同槽使用」「具名」这些曾经用来缩小可证集的条件——
/// 每条 `Drop(Local)` 都是释放点。发射层只按槽类型决定形态：带对象头的槽
/// （String / 闭包值）执行「读槽值 → `__yx_rt_release` → 槽写零」；标量槽没有
/// LLVM 释放形态，天然 no-op。
///
/// 这里只保留三条**上游契约的本地断言**，违反即带位置拒绝（不静默降级）：
///
/// - D1 **帧前段不释放**：形参槽与 env 槽是调用方借入的引用，L3 不为它们发
///   `Drop`；出现即拒绝——释放会与调用方的 `Drop` 构成双重释放；
/// - D2 **一次释放事实**：同一槽至多一条 `Drop`，第二条即重复释放；
/// - D3 **释放后不读**：Drop 之后同槽在重定义之前不得再被读。
///
/// 「drop 点在所有路径上都已写过该槽」不在这里判：`Drop` 的 src 是使用点，
/// `check_local_read_definitions` 的 must-def 判据已经覆盖它。
fn check_local_release_facts(
    blocks: &[BasicBlock],
    frame_prefix_len: usize,
    function_name: &str,
    source_name: &str,
) -> Result<()> {
    if blocks.is_empty() {
        return Ok(());
    }
    let reject = |span: Span, detail: String| -> Result<()> {
        Err(anyhow!(
            "native AOT unsupported input at {source_name}:{}:{} in {function_name}: {detail}",
            span.start.line,
            span.start.column
        ))
    };
    let index_by_label: HashMap<usize, usize> = blocks
        .iter()
        .enumerate()
        .map(|(index, block)| (block.label, index))
        .collect();
    let mut sites: Vec<(usize, usize, usize)> = Vec::new();
    let mut first_drop: HashMap<usize, Span> = HashMap::new();
    for (block_index, block) in blocks.iter().enumerate() {
        for (offset, instruction) in block.instructions.iter().enumerate() {
            let Instruction::Drop {
                src: Operand::Local(slot),
                span,
            } = instruction
            else {
                continue;
            };
            let slot = *slot;
            if slot < frame_prefix_len {
                return reject(
                    *span,
                    format!(
                        "Drop(Local({slot})) targets a frame-prefix slot (parameter or closure environment); the frame prefix holds references borrowed from the caller, and the local release fact never releases them"
                    ),
                );
            }
            if let Some(first) = first_drop.insert(slot, *span) {
                return reject(
                    *span,
                    format!(
                        "Local({slot}) is dropped more than once (the first Drop is at line {}); the local release fact allows exactly one Drop per slot, and a second release would double free",
                        first.start.line
                    ),
                );
            }
            sites.push((block_index, offset, slot));
        }
    }
    // D3：沿 CFG 找「释放之后读同槽」。重定义 = 新绑定，本路径从此与本条释放无关
    // （循环体逐迭代回收就靠这条：回边回到循环头时先重写槽位）。
    for (block_index, offset, slot) in sites {
        let mut seen: HashSet<(usize, usize)> = HashSet::new();
        let mut pending: Vec<(usize, usize)> = vec![(block_index, offset + 1)];
        while let Some((current, instruction_index)) = pending.pop() {
            if !seen.insert((current, instruction_index)) {
                continue;
            }
            let Some(block) = blocks.get(current) else {
                continue;
            };
            let Some(instruction) = block.instructions.get(instruction_index) else {
                for successor in &block.successors {
                    if let Some(&next) = index_by_label.get(successor) {
                        pending.push((next, 0));
                    }
                }
                continue;
            };
            if instruction
                .def_operands()
                .iter()
                .any(|operand| matches!(operand, Operand::Local(written) if *written == slot))
            {
                continue;
            }
            if instruction
                .use_operands()
                .iter()
                .any(|operand| matches!(operand, Operand::Local(read) if *read == slot))
            {
                return reject(
                    instruction.span(),
                    format!(
                        "Local({slot}) is read after its Drop; the local release fact guarantees that no execution path reads a released slot before its next definition (the emitter also zeroes the slot on release)"
                    ),
                );
            }
            pending.push((current, instruction_index + 1));
        }
    }
    Ok(())
}
/// 汇合读的 L4 自有判据（批次 3.5 收窄后的形态边界）。
///
/// 发射层把 `Local` 的 alloca 统一提升到入口块，因此「同一 `Local` 在多个前驱块
/// 写、汇合后读」不再需要每个 alloca 各占一个支配点，本判据不再以批次 3.5 拒绝
/// 这类程序。仍不支持的是**读点在某条可达路径上根本没有写**：VM 的帧槽默认值是
/// Void，带类型的 alloca 无法物化这个默认值，发射 `load` 会读到未初始化内存。
///
/// 判据保持 L4 自有（自建可达块 CFG、前驱表与 must-def 不动点），不提升到 L3、
/// 不重建 SSA——它只判支持集并给出带位置的拒绝。`Phi` 的 incoming 在前驱出口处
/// 读取，故按前驱的 must-out 逐条判。
fn check_local_read_definitions(
    blocks: &[BasicBlock],
    function_name: &str,
    source_name: &str,
    entry_slots: usize,
) -> Result<()> {
    if blocks.len() < 2 {
        return Ok(());
    }
    let LocalDefinite {
        reachable,
        must_in,
        must_out,
        index_by_label,
    } = local_definite(blocks, entry_slots);
    let reject = |slot: usize, span: Span| -> Result<()> {
        Err(anyhow!(
            "native AOT unsupported input at {source_name}:{}:{} in {function_name}: Local({slot}) is read on a path where it is never written; AOT does not materialize the VM frame-slot default (Void)",
            span.start.line,
            span.start.column
        ))
    };

    for (index, block) in blocks.iter().enumerate() {
        if !reachable[index] {
            continue;
        }
        let mut defined = must_in[index].clone();
        for instruction in &block.instructions {
            if let Instruction::Phi { incoming, .. } = instruction {
                for (label, operand) in incoming {
                    let Operand::Local(slot) = operand else {
                        continue;
                    };
                    let Some(&pred) = index_by_label.get(label) else {
                        continue;
                    };
                    if !reachable[pred] || !must_out[pred].contains(slot) {
                        return reject(*slot, instruction.span());
                    }
                }
                continue;
            }
            for operand in instruction.use_operands() {
                let Operand::Local(slot) = operand else {
                    continue;
                };
                if !defined.contains(slot) {
                    return reject(*slot, instruction.span());
                }
            }
            for operand in instruction.def_operands() {
                if let Operand::Local(slot) = operand {
                    defined.insert(*slot);
                }
            }
        }
    }
    Ok(())
}

/// 容器槽位的类型事实（S4.1 `Vec` / S4.2 `Dict`）。
///
/// 列表/字典字面量的 `AllocArray`/`NewDict` 可以直接写具名槽
/// （`Operand::Local`），而指令本身不携带完整的容器类型；类型由同一函数里
/// **带类型事实**的读写给出：
///
/// - `Load`/`Move` 把槽读到 SSA 值时，dst 的 `ValueInfo.ty` 就是槽的类型；
/// - `Store` 写具名槽时，src 的类型就是槽的类型；
/// - `StoreIndex` 写具名槽时，`Vec` 的 src 类型是元素类型；`Dict` 的
///   index/src 类型是键/值类型（两种形态由槽的容器种类区分）。
///
/// 这是 IR 已有事实的投影（不是推断）：取不到就保留「无事实」，冲突或落在
/// 容器边界之外则保留原因，由容器构造指令带自己的源码位置拒绝。
type ContainerSlotHint = std::result::Result<ScalarType, String>;

/// 具名槽装的是哪种容器（S4.1/S4.2）：决定 `StoreIndex` 的 index/src 是
/// 「元素」还是「键/值」。
#[derive(Clone, Copy, PartialEq, Eq)]
enum ContainerKind {
    Vec,
    Dict,
}

fn container_slot_hints(
    instructions: &[&Instruction],
    value_types: &[MonoType],
    module_globals: &[crate::middle::ir::ir::GlobalSlot],
    enum_layouts: &HashMap<String, EnumLayout>,
) -> (HashMap<usize, ContainerSlotHint>, HashSet<usize>) {
    let mut hints: HashMap<usize, ContainerSlotHint> = HashMap::new();
    let mut conflicts: HashSet<usize> = HashSet::new();
    let operand_mono = |operand: &Operand| -> Option<MonoType> {
        match operand {
            Operand::Const(value) => value.mono_type(),
            Operand::Value(id) => value_types.get(id.0 as usize).cloned(),
            _ => None,
        }
    };
    let resolve_enum = |mono: &MonoType| -> Option<std::result::Result<ScalarType, String>> {
        if let Some(name) = enum_type_name_of_mono(mono) {
            if let Some(layout) = enum_layouts.get(name) {
                return Some(Ok(ScalarType::Enum(*layout)));
            }
        }
        builtin_enum_layout_from_mono(mono)
            .map(|res| res.map(ScalarType::Enum).map_err(|e| e.to_string()))
    };
    // 第一遍：容器种类由分配指令的写目标给出。同一个槽既被当 Vec 又被当 Dict
    // 写 = 类型事实冲突，与下面的类型冲突同归 `conflicts`。
    let mut kinds: HashMap<usize, ContainerKind> = HashMap::new();
    {
        let mut note_kind = |slot: usize, kind: ContainerKind| match kinds.get(&slot) {
            None => {
                kinds.insert(slot, kind);
            }
            Some(existing) if *existing != kind => {
                conflicts.insert(slot);
            }
            Some(_) => {}
        };
        for instruction in instructions {
            match instruction {
                Instruction::AllocArray {
                    dst: Operand::Local(slot),
                    ..
                } => note_kind(*slot, ContainerKind::Vec),
                Instruction::NewDict {
                    dst: Operand::Local(slot),
                    ..
                } => note_kind(*slot, ContainerKind::Dict),
                _ => {}
            }
        }
    }
    let mut note = |slot: usize, hint: ContainerSlotHint| match hints.get(&slot) {
        None => {
            hints.insert(slot, hint);
        }
        Some(Ok(existing)) => {
            if !matches!(&hint, Ok(new) if new == existing) {
                conflicts.insert(slot);
            }
        }
        Some(Err(existing)) => {
            if !matches!(&hint, Err(new) if new == existing) {
                conflicts.insert(slot);
            }
        }
    };
    for instruction in instructions {
        match instruction {
            Instruction::Load {
                dst: Operand::Value(id),
                src: Operand::Local(slot),
                ..
            }
            | Instruction::Move {
                dst: Operand::Value(id),
                src: Operand::Local(slot),
                ..
            } => {
                if let Some(mono) = value_types.get(id.0 as usize) {
                    if mono.is_vec() || mono.is_dict() {
                        note(
                            *slot,
                            ScalarType::from_mono(mono).map_err(|e| e.to_string()),
                        );
                    } else if let Some(enum_hint) = resolve_enum(mono) {
                        note(*slot, enum_hint);
                    }
                }
            }
            Instruction::Store {
                dst: Operand::Local(slot),
                src,
                ..
            } => {
                if let Some(mono) = operand_mono(src) {
                    if mono.is_vec() || mono.is_dict() {
                        note(
                            *slot,
                            ScalarType::from_mono(&mono).map_err(|e| e.to_string()),
                        );
                    } else if let Some(enum_hint) = resolve_enum(&mono) {
                        note(*slot, enum_hint);
                    }
                }
            }
            Instruction::CreateVariant {
                dst: Operand::Local(slot),
                group,
                ..
            } => {
                if let Some(layout) = enum_layouts.get(group) {
                    note(*slot, Ok(ScalarType::Enum(*layout)));
                }
            }
            Instruction::StoreIndex {
                dst: Operand::Local(slot),
                index,
                src,
                ..
            } => {
                if kinds.get(slot) == Some(&ContainerKind::Dict) {
                    // Dict 槽：index 是键、src 是值；两侧都要有类型事实才能合成
                    // 容器类型，缺一侧就保留「无事实」，由 StoreIndex 自己拒绝。
                    if let (Some(key_mono), Some(value_mono)) =
                        (operand_mono(index), operand_mono(src))
                    {
                        let hint = (|| -> Result<ScalarType> {
                            let key = ScalarType::from_mono(&key_mono)?;
                            let value = ScalarType::from_mono(&value_mono)?;
                            Ok(ScalarType::Dict {
                                key: dict_key_slot(key)?,
                                value: dict_value_slot(value)?,
                            })
                        })()
                        .map_err(|e| e.to_string());
                        note(*slot, hint);
                    }
                } else if let Some(mono) = operand_mono(src) {
                    note(
                        *slot,
                        ContainerScalar::from_mono(&mono)
                            .map(ScalarType::Vec)
                            .map_err(|e| e.to_string()),
                    );
                }
            }
            // 模块级容器全局：init 里的列表字面量先写临时槽、再 Store 到全局槽。
            // 全局声明的类型给出该临时槽的元素类型，让分配/元素写先落到支持集判定，
            // 真正的拒绝落在带真实位置的全局写入指令上（容器全局没有静态存储形态）。
            Instruction::Store {
                dst: Operand::Global(index),
                src: Operand::Local(slot),
                ..
            } => {
                if let Some(global) = module_globals.iter().find(|global| global.index == *index) {
                    if global.ty.is_vec() || global.ty.is_dict() {
                        note(
                            *slot,
                            ScalarType::from_mono(&global.ty).map_err(|e| e.to_string()),
                        );
                    }
                }
            }
            _ => {}
        }
    }
    (hints, conflicts)
}

fn block_starts(blocks: &[BasicBlock]) -> Vec<usize> {
    let mut starts = Vec::with_capacity(blocks.len());
    let mut flat = 0;
    for block in blocks {
        starts.push(flat);
        flat += block.instructions.len();
    }
    starts
}

/// 闭包函数 → [(创建者函数名, `MakeClosure` 的位置)]。
///
/// 闭包体的帧前段由创建点的 `MakeClosure.env` 铺入（与 `src/middle/ir/verify.rs`
/// 的 `FnView::env_len` 同一布局口径），因此创建者必须先于闭包体被分析；本表是
/// 那个次序的判据。覆盖面与 `reachable_functions` 同口径：模块 init + 可达函数。
fn closure_creators(
    module: &ModuleIR,
    reachable: &HashSet<String>,
) -> HashMap<String, Vec<(String, Span)>> {
    let mut creators: HashMap<String, Vec<(String, Span)>> = HashMap::new();
    let mut record = |creator: &str, instruction: &Instruction| {
        if let Instruction::MakeClosure { func, span, .. } = instruction {
            creators
                .entry(func.clone())
                .or_default()
                .push((creator.to_string(), *span));
        }
    };
    for instruction in &module.init {
        record("__yx_module_init", instruction);
    }
    for function in module
        .functions
        .iter()
        .filter(|function| reachable.contains(&function.name))
    {
        for instruction in function.all_instructions() {
            record(&function.name, instruction);
        }
    }
    creators
}

/// 函数所在的来源文件：`function_files` 命中即用它，否则退回模块主文件。
///
/// 位置诊断的「文件」只有这一份取法（拒绝诊断与闭包创建序诊断共用）。
fn function_source<'a>(
    module: &'a ModuleIR,
    name: &str,
    fallback: &'a str,
) -> &'a str {
    module
        .function_files
        .get(name)
        .and_then(|file_id| module.source_files.get(*file_id))
        .map(String::as_str)
        .unwrap_or(fallback)
}

fn reachable_functions(
    module: &ModuleIR,
    definitions: &HashMap<u32, String>,
) -> HashSet<String> {
    fn direct_target(
        func: &Operand,
        def: Option<u32>,
        definitions: &HashMap<u32, String>,
    ) -> Option<String> {
        let Operand::Const(ConstValue::String(name)) = func else {
            return None;
        };
        Some(
            def.and_then(|id| definitions.get(&id).cloned())
                .unwrap_or_else(|| name.clone()),
        )
    }

    let mut pending = module
        .init
        .iter()
        .filter_map(|instruction| match instruction {
            Instruction::Call { func, def, .. } => {
                direct_target(func, def.map(|id| id.0), definitions)
            }
            Instruction::MakeClosure { func, .. } => Some(func.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    if let Some(entry) = &module.entry_function {
        pending.push(entry.clone());
    }
    let mut reachable = HashSet::new();
    while let Some(name) = pending.pop() {
        if !reachable.insert(name.clone()) {
            continue;
        }
        let Some(function) = module
            .functions
            .iter()
            .find(|function| function.name == name)
        else {
            continue;
        };
        for instruction in function.all_instructions() {
            match instruction {
                Instruction::Call { func, def, .. } => {
                    if let Some(target) = direct_target(func, def.map(|id| id.0), definitions) {
                        pending.push(target);
                    }
                }
                Instruction::MakeClosure { func, .. } => pending.push(func.clone()),
                _ => {}
            }
        }
    }
    reachable
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum VariantOperandKey {
    Value(u32),
    Local(usize),
    Arg(usize),
    Other,
}

fn variant_operand_key(operand: &Operand) -> VariantOperandKey {
    match operand {
        Operand::Value(id) => VariantOperandKey::Value(id.0),
        Operand::Local(slot) => VariantOperandKey::Local(*slot),
        Operand::Arg(index) => VariantOperandKey::Arg(*index),
        _ => VariantOperandKey::Other,
    }
}

/// 基于真实基本块 CFG 的变体 tag 精化（Phase 2 A5）：
/// 只有当某块的**全部前驱入边**都证明 `VariantTag(obj) == k`（通过 `JmpIfNot` 的
/// fallthrough 真边建立且中途未被改写）时，才在该块登记 `obj -> k`；存在任何旁路前驱
/// 时交集自动消去该事实，`VariantPayload` 将显式拒绝，绝不把错变体当指针解包。
/// 全程按块索引工作，支持任意跳转方向（含后向循环边），不会发生切片越界。
fn collect_known_variant_tags(
    instructions: &[&Instruction],
    block_starts: &[usize],
) -> HashMap<usize, HashMap<VariantOperandKey, u32>> {
    if instructions.is_empty() {
        return HashMap::new();
    }
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    if block_starts.is_empty() {
        ranges.push((0, instructions.len()));
    } else {
        for (idx, &start) in block_starts.iter().enumerate() {
            let end = block_starts
                .get(idx + 1)
                .copied()
                .unwrap_or(instructions.len());
            if start < end {
                ranges.push((start, end));
            }
        }
    }
    let block_count = ranges.len();
    let mut flat_to_block: HashMap<usize, usize> = HashMap::with_capacity(block_count);
    for (b_idx, &(start, _)) in ranges.iter().enumerate() {
        flat_to_block.insert(start, b_idx);
    }

    // 第一遍：计算每块改写的 Local 槽、块尾条件守卫产生的 fallthrough 边事实，以及 CFG 边表。
    type VariantIncomingEdge = (usize, Option<(VariantOperandKey, u32)>);
    let mut block_killed_locals: Vec<HashSet<usize>> = vec![HashSet::new(); block_count];
    let mut incoming: Vec<Vec<VariantIncomingEdge>> = vec![Vec::new(); block_count];
    for (b_idx, &(start, end)) in ranges.iter().enumerate() {
        let mut tag_defs: HashMap<u32, VariantOperandKey> = HashMap::new();
        let mut int_consts: HashMap<u32, i128> = HashMap::new();
        let mut eq_checks: HashMap<u32, (VariantOperandKey, u32)> = HashMap::new();

        for &instr in &instructions[start..end] {
            for op in instr.def_operands() {
                if let Operand::Local(slot) = op {
                    block_killed_locals[b_idx].insert(*slot);
                    // 若该 Local 在块内被重新写入，失效此前基于该槽的 tag/eq 事实。
                    let killed = VariantOperandKey::Local(*slot);
                    tag_defs.retain(|_, v| *v != killed);
                    eq_checks.retain(|_, (k, _)| *k != killed);
                }
            }
            match instr {
                Instruction::VariantTag {
                    dst: Operand::Value(id),
                    obj,
                    ..
                } => {
                    let key = variant_operand_key(obj);
                    if key != VariantOperandKey::Other {
                        tag_defs.insert(id.0, key);
                    }
                }
                Instruction::Load {
                    dst: Operand::Value(id),
                    src: Operand::Const(ConstValue::Int(val)),
                    ..
                } => {
                    int_consts.insert(id.0, *val);
                }
                Instruction::Eq {
                    dst: Operand::Value(id),
                    lhs,
                    rhs,
                    ..
                } => {
                    let const_of = |op: &Operand| -> Option<i128> {
                        match op {
                            Operand::Const(ConstValue::Int(v)) => Some(*v),
                            Operand::Value(vid) => int_consts.get(&vid.0).copied(),
                            _ => None,
                        }
                    };
                    let tag_of = |op: &Operand| -> Option<VariantOperandKey> {
                        match op {
                            Operand::Value(vid) => tag_defs.get(&vid.0).copied(),
                            _ => None,
                        }
                    };
                    if let (Some(obj_key), Some(k)) = (tag_of(lhs), const_of(rhs)) {
                        if let Ok(v) = u32::try_from(k) {
                            eq_checks.insert(id.0, (obj_key, v));
                        }
                    } else if let (Some(k), Some(obj_key)) = (const_of(lhs), tag_of(rhs)) {
                        if let Ok(v) = u32::try_from(k) {
                            eq_checks.insert(id.0, (obj_key, v));
                        }
                    }
                }
                _ => {}
            }
        }

        let last = instructions[end - 1];
        let fallthrough = (b_idx + 1 < block_count).then_some(b_idx + 1);
        match last {
            Instruction::Jmp { target, .. } => {
                if let Some(&dst_b) = flat_to_block.get(target) {
                    incoming[dst_b].push((b_idx, None));
                }
            }
            Instruction::JmpIf { target, .. } => {
                if let Some(&dst_b) = flat_to_block.get(target) {
                    incoming[dst_b].push((b_idx, None));
                }
                if let Some(ft_b) = fallthrough {
                    incoming[ft_b].push((b_idx, None));
                }
            }
            Instruction::JmpIfNot { cond, target, .. } => {
                let jump_block = flat_to_block.get(target).copied();
                if let Some(dst_b) = jump_block {
                    incoming[dst_b].push((b_idx, None));
                }
                if let Some(ft_b) = fallthrough {
                    let guard_fact = if jump_block == Some(ft_b) {
                        None
                    } else if let Operand::Value(cond_id) = cond {
                        eq_checks.get(&cond_id.0).copied()
                    } else {
                        None
                    };
                    incoming[ft_b].push((b_idx, guard_fact));
                }
            }
            Instruction::Ret { .. } => {}
            _ => {
                if let Some(ft_b) = fallthrough {
                    incoming[ft_b].push((b_idx, None));
                }
            }
        }
    }

    // 第二遍：从入口块 0 做不动点数据流交集（仅在所有可达前驱一致证明时保留变体事实）。
    let mut reachable = vec![false; block_count];
    let mut work = vec![0usize];
    reachable[0] = true;
    while let Some(b) = work.pop() {
        for (dst_b, edges) in incoming.iter().enumerate() {
            if !reachable[dst_b] && edges.iter().any(|(p, _)| *p == b) {
                reachable[dst_b] = true;
                work.push(dst_b);
            }
        }
    }

    let mut entry_facts: Vec<Option<HashMap<VariantOperandKey, u32>>> = vec![None; block_count];
    entry_facts[0] = Some(HashMap::new());
    let mut changed = true;
    while changed {
        changed = false;
        for b_idx in 1..block_count {
            if !reachable[b_idx] {
                continue;
            }
            let mut merged: Option<HashMap<VariantOperandKey, u32>> = None;
            let mut all_preds_ready = true;
            for &(pred, edge_fact) in &incoming[b_idx] {
                if !reachable[pred] {
                    continue;
                }
                let Some(pred_in) = entry_facts[pred].as_ref() else {
                    all_preds_ready = false;
                    break;
                };
                let mut pred_out = pred_in.clone();
                for &killed_slot in &block_killed_locals[pred] {
                    pred_out.remove(&VariantOperandKey::Local(killed_slot));
                }
                if let Some((k, v)) = edge_fact {
                    pred_out.insert(k, v);
                }
                match &mut merged {
                    None => merged = Some(pred_out),
                    Some(acc) => {
                        acc.retain(|k, v| pred_out.get(k) == Some(v));
                    }
                }
            }
            if !all_preds_ready {
                let empty = HashMap::new();
                if entry_facts[b_idx].as_ref() != Some(&empty) {
                    entry_facts[b_idx] = Some(empty);
                    changed = true;
                }
                continue;
            }
            let next = merged.unwrap_or_default();
            if entry_facts[b_idx].as_ref() != Some(&next) {
                entry_facts[b_idx] = Some(next);
                changed = true;
            }
        }
    }

    // 第三遍：按块内指令顺序展开事实，遇同槽新写入即时失效。
    let mut result: HashMap<usize, HashMap<VariantOperandKey, u32>> = HashMap::new();
    for (b_idx, &(start, end)) in ranges.iter().enumerate() {
        let mut cur = entry_facts[b_idx].clone().unwrap_or_default();
        if cur.is_empty() {
            continue;
        }
        for (offset, &instr) in instructions[start..end].iter().enumerate() {
            let pos = start + offset;
            if !cur.is_empty() {
                result.insert(pos, cur.clone());
            }
            for op in instr.def_operands() {
                if let Operand::Local(slot) = op {
                    cur.remove(&VariantOperandKey::Local(*slot));
                }
            }
        }
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn analyze_stream(
    module: &ModuleIR,
    signatures: &HashMap<String, OwnedSignature>,
    definitions: &HashMap<u32, String>,
    globals: &mut HashMap<usize, ScalarType>,
    function_name: &str,
    params: &[ScalarType],
    frame_env: &[ScalarType],
    return_type: ScalarType,
    struct_shapes: &HashMap<String, StructLayout>,
    struct_errors: &HashMap<String, String>,
    enum_layouts: &HashMap<String, EnumLayout>,
    enum_errors: &HashMap<String, String>,
    refinement_bases: &HashMap<String, MonoType>,
    instructions: &[&Instruction],
    value_types: &[MonoType],
    block_starts: &[usize],
    declared_locals: &[LocalSlot],
    allow_local_type_change: bool,
    closure_functions: &HashSet<String>,
    closure_envs: &mut HashMap<String, Vec<ScalarType>>,
    // Phi 单用 incoming 的转移事实（S3.5）：索引结果的「是否需要持有者」判据
    // 也消费它——命中转移的边要把值的那份引用交给 Phi。
    phi_transfers: &HashSet<ValueId>,
    source_name: &str,
    source_files: &[String],
    file_ids: &[usize],
) -> Result<FunctionAnalysis> {
    let opaque_types = collect_opaque_types(module);
    let mut result = FunctionAnalysis {
        values: value_types.to_vec(),
        struct_shapes: struct_shapes.clone(),
        struct_errors: struct_errors.clone(),
        enum_layouts: enum_layouts.clone(),
        refinement_bases: refinement_bases.clone(),
        opaque_types,
        ..FunctionAnalysis::default()
    };
    // 帧前段布局：env 槽在前（`0..frame_env.len()`）、IR 形参在后
    // （`frame_env.len()..`）。与 VM 的 `final_args = env + args` 及 `Frame::with_args`
    // 同口径，也与 `src/middle/ir/verify.rs` 的 `FnView::env_len` 同一判据。
    for (index, ty) in frame_env.iter().enumerate() {
        result.locals.insert(index, *ty);
    }
    for (index, ty) in params.iter().enumerate() {
        result.locals.insert(frame_env.len() + index, *ty);
    }
    // 方法接收者/显式 `&Struct` 形参是借用：IR 里的形参类型保留 `Ref`，
    // 帧前段槽只借调用方的引用。记录这些槽，读出的 SSA 值不 retain；
    // 若在 Ret 位置交出，由 Ret 按 R3 的复制口径补 retain。
    if let Some(function) = module
        .functions
        .iter()
        .find(|function| function.name == function_name)
    {
        for (index, ty) in function.params.iter().enumerate() {
            if matches!(ty, MonoType::Ref { .. }) {
                result.borrowed_frame_slots.insert(frame_env.len() + index);
            }
        }
    }
    // 「live」判据：Phi 的 dst 是否在本函数任一指令的操作数里出现（含其他
    // `Phi` 的 incoming）。这里取保守上界——不区分可达性，宁可拒绝也不把
    // 不可证明的 VM 帧槽默认值静默物化成 `undef`；生产端的死合流（while
    // 短路累加器）没有使用点，仍是支持集内的形态。
    let used_values: HashSet<u32> = instructions
        .iter()
        .flat_map(|instruction| instruction.use_operands())
        .filter_map(|operand| match operand {
            Operand::Value(id) => Some(id.0),
            _ => None,
        })
        .collect();
    // 容器槽位的元素类型事实（S4.1）：`AllocArray` 可以直接写具名槽，而指令
    // 本身不携带元素类型——元素类型从同一函数的带类型读写取（见
    // `container_slot_hints`）。冲突或元素超界保留原因，由 `AllocArray` 带
    // 自己的源码位置拒绝。
    // 全局 init 的临时局部槽：lower 把容器字面量先写进无类型临时槽，再
    // `Store(Global(slot), Local(temp))`。全局声明类型是唯一已证明的事实，
    // 这里把声明类型补进临时槽，供构造指令与发射层 `destination_scalar_type`
    // 消费；真实局部槽已有的类型不覆盖。
    let global_local_hints: HashMap<usize, ScalarType> = instructions
        .iter()
        .filter_map(|instruction| match instruction {
            Instruction::Store {
                dst: Operand::Global(slot),
                src: Operand::Local(local),
                ..
            } => globals.get(slot).copied().map(|ty| (*local, ty)),
            _ => None,
        })
        .collect();
    result.global_local_hints = global_local_hints.clone();
    for (slot, ty) in global_local_hints {
        match result.locals.get(&slot).copied() {
            None | Some(ScalarType::Void) => {
                result.locals.insert(slot, ty);
            }
            Some(_) => {}
        }
    }
    // 全局初始化值的类型提示：lower 把全局 init 表达式先写进无类型临时值，
    // 再 `Store(Global(slot))`；容器的 `NewDict`/`AllocArray`/`NewTuple` 目标
    // 是那个临时值，值表里常是 Void/显式未知。全局声明类型是唯一已证明的
    // 事实，这里按 Store 的源值补进分析层副本（不回写 IR）。
    let global_value_hints: HashMap<u32, ScalarType> = instructions
        .iter()
        .filter_map(|instruction| match instruction {
            Instruction::Store {
                dst: Operand::Global(slot),
                src: Operand::Value(id),
                ..
            } => globals.get(slot).copied().map(|ty| (id.0, ty)),
            _ => None,
        })
        .collect();
    for (id, ty) in &global_value_hints {
        result.instruction_typed_values.entry(*id).or_insert(*ty);
    }
    let (container_slots, container_conflicts) =
        container_slot_hints(instructions, value_types, &module.globals, enum_layouts);
    // 识别 `match` 结果槽的预初始化哨兵：`Load %slot <- Const(Void)` 后在各分支被非 Void
    // 值写入。此类槽位跳过 `Void` 占位写入（发射层零初始化），真正确立类型由分支写入给出；
    // 纯 `Void` 槽位不受影响，保留既有显式 Void 语义。
    let void_preinit_locals: HashSet<usize> = instructions
        .iter()
        .filter_map(|instruction| match instruction {
            Instruction::Load {
                dst: Operand::Local(slot),
                src: Operand::Const(ConstValue::Void),
                ..
            } => Some(*slot),
            _ => None,
        })
        .collect();
    let non_void_written_locals: HashSet<usize> = instructions
        .iter()
        .filter_map(|instruction| match instruction {
            Instruction::Load {
                dst: Operand::Local(_),
                src: Operand::Const(ConstValue::Void),
                ..
            } => None,
            other => other.def_operands().into_iter().find_map(|op| match op {
                Operand::Local(slot) => Some(*slot),
                _ => None,
            }),
        })
        .collect();
    let match_preinit_locals: HashSet<usize> = void_preinit_locals
        .intersection(&non_void_written_locals)
        .copied()
        .collect();
    // 识别 `match` 结果寄存器经 SSA 提升后的 `Load v <- Const(Void)` 哨兵 SSA 值
    // （`ValueInfo.ty == Void`，非 `TypeRef("?")`）。
    let const_void_values: HashSet<u32> = instructions
        .iter()
        .filter_map(|instruction| match instruction {
            Instruction::Load {
                dst: Operand::Value(id),
                src: Operand::Const(ConstValue::Void),
                ..
            } if matches!(value_types.get(id.0 as usize), Some(MonoType::Void)) => Some(id.0),
            _ => None,
        })
        .collect();
    result.match_preinit_void_values = const_void_values.clone();
    // 统计 SSA 值的使用次数与 Drop 集合（供 VariantPayload 所有权判定使用）。
    let mut value_use_counts: HashMap<u32, usize> = HashMap::new();
    let mut value_single_consuming_use: HashMap<u32, bool> = HashMap::new();
    let mut value_base_uses: HashMap<u32, Vec<(usize, Option<usize>)>> = HashMap::new();
    let mut value_other_uses: HashSet<u32> = HashSet::new();
    let mut dropped_values: HashSet<u32> = HashSet::new();
    for (index, instruction) in instructions.iter().copied().enumerate() {
        if let Instruction::Drop {
            src: Operand::Value(id),
            ..
        } = instruction
        {
            dropped_values.insert(id.0);
        }
        let is_consuming_copy = matches!(
            instruction,
            Instruction::Move { .. }
                | Instruction::Store { .. }
                | Instruction::Load { .. }
                | Instruction::Ret { .. }
                | Instruction::NewTuple { .. }
                | Instruction::CreateVariant { .. }
        );
        let base_access = match instruction {
            Instruction::StoreIndex {
                dst: dst @ Operand::Value(id),
                ..
            }
            | Instruction::StoreField {
                dst: dst @ Operand::Value(id),
                ..
            } => Some((id.0, dst, None)),
            Instruction::LoadField {
                src: src @ Operand::Value(id),
                field,
                ..
            } => Some((id.0, src, Some(*field))),
            _ => None,
        };
        for operand in instruction.use_operands() {
            if let Operand::Value(id) = operand {
                let count = value_use_counts.entry(id.0).or_insert(0);
                *count += 1;
                if *count == 1 {
                    value_single_consuming_use.insert(id.0, is_consuming_copy);
                } else {
                    value_single_consuming_use.insert(id.0, false);
                }
                if let Some((_, _, field)) = base_access
                    .filter(|(target, base, _)| *target == id.0 && std::ptr::eq(operand, *base))
                {
                    value_base_uses
                        .entry(id.0)
                        .or_default()
                        .push((index, field));
                } else {
                    // Void Ret has its own cleanup; an escaping or otherwise consumed
                    // value must not also be released as a temporary projection base.
                    value_other_uses.insert(id.0);
                }
            }
        }
    }
    // Phase 2 A5：基于真实 CFG 全前驱交集的 `VariantTag(obj) == Const(Int(k)) -> JmpIfNot`
    // 变体精化，为 `VariantPayload` 提供支配级变体证明。
    let known_variant_at_instr = collect_known_variant_tags(instructions, block_starts);
    // 转移位置（S4.1）：`Ret` 的 SSA 操作数是 R3 转移——值在那里交出的必须是它
    // 自己持有的那一份引用。索引结果的「借用 or 持有」判据消费这一集合。
    let transferred_values: HashSet<u32> = instructions
        .iter()
        .filter_map(|instruction| match instruction {
            Instruction::Ret {
                value: Some(Operand::Value(id)),
                ..
            } => Some(id.0),
            _ => None,
        })
        .collect();

    let mut terminated = false;
    let mut seen_non_phi = false;
    // S4.3：元组索引必须是编译期常量；lower 把字面量索引先落进 `Load` 的
    // 临时值，因此这里记录 `Load Const Int` 的定义，供 `LoadIndex` 解析。
    let mut int_constants: HashMap<u32, i128> = HashMap::new();
    // 追踪经 `VariantPayload` / 多参变体 `LoadField` 解包产出的值与绑定槽：
    // lower 对此类模式绑定槽不传播精确类型，此处沿已证明的变体载荷类型向下投影。
    let mut variant_derived_values: HashSet<u32> = HashSet::new();
    let mut variant_bound_locals: HashSet<usize> = HashSet::new();
    for (index, instruction) in instructions.iter().enumerate() {
        // 每块独立检查终止性：前一 Ret/Jmp 不吞掉下一块。
        if block_starts.contains(&index) {
            terminated = false;
            seen_non_phi = false;
        }
        // lower 会在显式返回后追加一个仅含 Ret(None) 的无前驱落空块；
        // 标量函数里它是不可达填充，不作为真实返回参与类型分析。
        if index > 0
            && index + 1 == instructions.len()
            && matches!(instruction, Instruction::Ret { value: None, .. })
            && return_type != ScalarType::Void
        {
            continue;
        }
        let span = instruction.span();
        let instruction_source = file_ids
            .get(index)
            .and_then(|file_id| source_files.get(*file_id))
            .map(String::as_str)
            .unwrap_or(source_name);
        let unsupported = |detail: String| {
            anyhow!(
                "native AOT unsupported input at {instruction_source}:{}:{} in {function_name}: {detail}",
                span.start.line,
                span.start.column
            )
        };
        if terminated {
            if index + 1 == instructions.len()
                && matches!(instruction, Instruction::Ret { value: None, .. })
            {
                continue;
            }
            return Err(unsupported(
                "only one trailing Ret(None) may follow a function's first return".to_string(),
            ));
        }
        if let Instruction::Load {
            dst: Operand::Value(id),
            src: Operand::Const(ConstValue::Int(value)),
            ..
        } = instruction
        {
            int_constants.insert(id.0, *value);
        }
        let read = |op: &Operand, result: &FunctionAnalysis| {
            operand_type(op, result, globals, params, module)
                .map_err(|e| unsupported(e.to_string()))
        };
        let frame_prefix = frame_env.len() + params.len();
        let instruction_uses_variant_derived =
            instruction.use_operands().into_iter().any(|op| match op {
                Operand::Value(id) => variant_derived_values.contains(&id.0),
                Operand::Local(slot) => variant_bound_locals.contains(slot),
                _ => false,
            });
        let write = |dst: &Operand,
                     ty: ScalarType,
                     result: &mut FunctionAnalysis,
                     globals: &mut HashMap<usize, ScalarType>|
         -> Result<()> {
            match dst {
                Operand::Local(slot) => {
                    // 帧前段（env 槽 + 形参槽）由运行时铺入，具名槽由 `LocalSlot` 声明：
                    // 两类都不许改型；只有模块 init 的无类型临时槽可按写入重定型。
                    let declared = *slot < frame_prefix || declared_locals.get(*slot).is_some();
                    if let Some(old) = result.locals.insert(*slot, ty) {
                        if old != ty {
                            // 模块 init 的临时寄存器由 `next_temp_reg` 分配，跨语句
                            // 复用且没有声明类型（`LocalSlot` 只登记具名槽）。直线
                            // init 里按写入顺序重定型是精确的；具名槽与非直线 init
                            // 仍按「一个槽一种类型」拒绝（不静默给错类型）。
                            if declared || !allow_local_type_change {
                                return Err(unsupported(format!(
                                    "slot {slot} changes type from {old:?} to {ty:?}"
                                )));
                            }
                            result.temp_locals.insert(*slot);
                        }
                    }
                    Ok(())
                }
                Operand::Value(id) => {
                    // 生产端把「部分前驱未定义」物化为入口块的一条 `Load Void`
                    // （`ssa::materialize_undef`，类型记显式未知）。该形态只允许
                    // 由 Void 源定义；其他写入仍要求值表类型与指令结果一致，显式
                    // 未知的读取照旧拒绝。
                    if ty == ScalarType::Void && result.is_explicit_unknown_value(*id)? {
                        return Ok(());
                    }
                    if let ScalarType::RecordRef(layout) = ty {
                        let mono = result.value_mono(*id)?;
                        if is_explicit_unknown_type(mono)
                            || (matches!(mono, MonoType::Ref { .. })
                                && result.value_type(*id)? == ScalarType::Struct(layout))
                        {
                            result.instruction_typed_values.insert(id.0, ty);
                            return Ok(());
                        }
                    }
                    // Phase 2 A5：若本指令消费了变体模式解构绑定值（lower 对其下游
                    // 算术/比较结果常记 `TypeRef("?")`），则沿已证明的操作数类型向下投影。
                    if instruction_uses_variant_derived
                        && ty != ScalarType::Void
                        && result.is_explicit_unknown_value(*id)?
                    {
                        result.instruction_typed_values.insert(id.0, ty);
                        return Ok(());
                    }
                    // S4.3 + Phase 2 A5：lower 给 NewTuple 的 ValueInfo 常是 `Tuple(Void, Void)`
                    // 占位，或由 `emit_variant_ctor` 为多参变体合成时记为 `TypeRef("?")`；
                    // 形状由 `NewTuple` 各操作数严格给出，补在分析层副本里。
                    if matches!(ty, ScalarType::Tuple(_))
                        && (result
                            .value_mono(*id)
                            .map(MonoType::is_tuple)
                            .unwrap_or(false)
                            || result.is_explicit_unknown_value(*id)?)
                    {
                        result.instruction_typed_values.insert(id.0, ty);
                        return Ok(());
                    }
                    let declared = result.value_type(*id)?;
                    if declared != ty {
                        return Err(unsupported(format!(
                            "ValueId({}) type {declared:?} disagrees with instruction result {ty:?}",
                            id.0
                        )));
                    }
                    Ok(())
                }
                Operand::Global(slot) => {
                    // Float 模块级全局不在本片支持集（批次 4.4 的全局边界只开到
                    // Int/Bool/String）：带位置拒绝，不静默按 f64 物化。
                    if ty == ScalarType::Float {
                        return Err(unsupported(format!(
                            "Float module-level global slot {slot} is outside the AOT support set"
                        )));
                    }
                    // 和类型全局仍是本片之外的边界；容器/Struct 句柄全局按声明类型放行。
                    if matches!(ty, ScalarType::Enum(_)) {
                        return Err(unsupported(format!(
                            "Enum module-level global slot {slot} is outside the AOT support set"
                        )));
                    }
                    if let Some(old) = globals.insert(*slot, ty) {
                        if old != ty {
                            return Err(unsupported(format!(
                                "global {slot} changes type from {old:?} to {ty:?}"
                            )));
                        }
                    }
                    Ok(())
                }
                other => Err(unsupported(format!("unsupported destination {other:?}"))),
            }
        };

        match instruction {
            Instruction::Borrow { dst, src, .. } => {
                if !matches!(src, Operand::Local(_)) {
                    return Err(unsupported(
                        "Borrow source must be an addressable frame slot".to_string(),
                    ));
                }
                let ty = match read(src, &result)? {
                    ScalarType::Struct(layout) | ScalarType::RecordRef(layout) => {
                        ScalarType::RecordRef(layout)
                    }
                    other => {
                        return Err(unsupported(format!(
                            "Borrow requires a record frame slot, got {other:?}"
                        )))
                    }
                };
                write(dst, ty, &mut result, globals)?;
            }
            Instruction::Load {
                dst: Operand::Local(slot),
                src: Operand::Const(ConstValue::Void),
                ..
            } if match_preinit_locals.contains(slot) => {
                // `match` 结果槽的 `Load %slot <- void` 预初始化哨兵：不锁死为 Void，
                // 真正的槽类型由后续分支的写入确立，发射层按最终槽类型零初始化。
            }
            Instruction::Move { dst, src, .. }
            | Instruction::Load { dst, src, .. }
            | Instruction::Store { dst, src, .. } => {
                let ty = read(src, &result)?;
                if let (Operand::Value(id), Operand::Local(slot)) = (dst, src) {
                    if result.borrowed_frame_slots.contains(slot) {
                        result.borrowed_values.insert(id.0);
                    }
                }
                if let (Operand::Local(slot), Operand::Value(src_id)) = (dst, src) {
                    if variant_derived_values.contains(&src_id.0) {
                        variant_bound_locals.insert(*slot);
                    }
                }
                if let Operand::Value(id) = dst {
                    if ty != ScalarType::Void {
                        let is_void_mono = matches!(result.value_mono(*id), Ok(MonoType::Void));
                        let is_match_or_variant_local = matches!(
                            src,
                            Operand::Local(slot)
                                if match_preinit_locals.contains(slot)
                                    || variant_bound_locals.contains(slot)
                        );
                        if is_void_mono
                            || (is_match_or_variant_local
                                && result.is_explicit_unknown_value(*id).unwrap_or(false))
                        {
                            result.instruction_typed_values.insert(id.0, ty);
                        }
                        // 无 `Drop(Value)` 的模式绑定回读（如 `match` 臂内 `Load v <- %s; Move %msg <- v`）：
                        // 仅有一处消费点时直接移交所有权，避免二次 retain 造成泄漏。
                        if is_match_or_variant_local
                            && owns_heap_object(ty)
                            && !dropped_values.contains(&id.0)
                            && value_single_consuming_use
                                .get(&id.0)
                                .copied()
                                .unwrap_or(false)
                        {
                            result.transferred_variant_payloads.insert(id.0);
                        }
                    }
                }
                write(dst, ty, &mut result, globals)?;
            }
            Instruction::Add { dst, lhs, rhs, .. } => {
                // `+` 有三条同型语义：Int 受检整数、Float IEEE 浮点、String 拼接。
                // String×String 是**新建字符串**（VM 的 `exec_binary_op` 的
                // `(String, String)` 分支先拷左再 push 右），发射层走运行时
                // `__yx_rt_str_concat`；不是原地追加，也不是指针复用。
                let left = read(lhs, &result)?;
                let right = read(rhs, &result)?;
                let ty = match (left, right) {
                    (ScalarType::Int, ScalarType::Int) => ScalarType::Int,
                    (ScalarType::Float, ScalarType::Float) => ScalarType::Float,
                    (ScalarType::String, ScalarType::String) => ScalarType::String,
                    _ => {
                        return Err(unsupported(format!(
                            "arithmetic requires two Int, two Float or two String operands, got {left:?} and {right:?}; mixed Int/Float carries no widening instruction in IR"
                        )));
                    }
                };
                write(dst, ty, &mut result, globals)?;
            }
            Instruction::Sub { dst, lhs, rhs, .. }
            | Instruction::Mul { dst, lhs, rhs, .. }
            | Instruction::Div { dst, lhs, rhs, .. }
            | Instruction::Mod { dst, lhs, rhs, .. } => {
                // 减法/乘法/除法/取模只有数值语义：同一对操作数必须同为 Int 或
                // 同为 Float（`%` 是 floor 取模，与 VM 同语义）。混型不猜——
                // typecheck 层把 Int 提升成 f64 但不落显式 widening 指令，AOT
                // 侧不能从 IR 判出提升点，因此带位置拒绝。String 不在此列。
                let left = read(lhs, &result)?;
                let right = read(rhs, &result)?;
                let ty = match (left, right) {
                    (ScalarType::Int, ScalarType::Int) => ScalarType::Int,
                    (ScalarType::Float, ScalarType::Float) => ScalarType::Float,
                    _ => {
                        return Err(unsupported(format!(
                            "arithmetic requires two Int or two Float operands, got {left:?} and {right:?}; mixed numeric operands carry no widening instruction in IR"
                        )));
                    }
                };
                write(dst, ty, &mut result, globals)?;
            }
            Instruction::Neg { dst, src, .. } => {
                let operand = read(src, &result)?;
                let ty = match operand {
                    ScalarType::Int | ScalarType::Float => operand,
                    other => {
                        return Err(unsupported(format!(
                            "negation requires an Int or Float operand, got {other:?}"
                        )));
                    }
                };
                write(dst, ty, &mut result, globals)?;
            }
            Instruction::Not { dst, src, .. } => {
                require_type(read(src, &result)?, ScalarType::Bool, "boolean operand")
                    .map_err(|e| unsupported(e.to_string()))?;
                write(dst, ScalarType::Bool, &mut result, globals)?;
            }
            Instruction::Eq { dst, lhs, rhs, .. } | Instruction::Ne { dst, lhs, rhs, .. } => {
                let left = read(lhs, &result)?;
                let right = read(rhs, &result)?;
                // 判等接受两同型标量（Int/Bool/Float/String），以及 S4.4 的
                // 同型 Vec(T)/Tuple(...)。String 与容器内 String 元素都按内容
                // 比较，不看句柄地址。字典判等不在支持集：VM 的 Dict==Dict 走
                // 运行期类型不匹配（E6007），AOT 不把它当成成功语义。
                let supported = match (left, right) {
                    (ScalarType::Int, ScalarType::Int)
                    | (ScalarType::Bool, ScalarType::Bool)
                    | (ScalarType::Float, ScalarType::Float)
                    | (ScalarType::String, ScalarType::String) => true,
                    (ScalarType::Vec(left_element), ScalarType::Vec(right_element)) => {
                        left_element == right_element
                    }
                    (ScalarType::Tuple(left_shape), ScalarType::Tuple(right_shape)) => {
                        left_shape == right_shape
                    }
                    (ScalarType::Enum(left_layout), ScalarType::Enum(right_layout)) => {
                        left_layout == right_layout
                    }
                    // S4.6：同形状 Struct 的 Eq/Ne（字段按 Tuple 的容器 deep_eq
                    // 口径比较：String 内容、Float 位模式）。
                    (ScalarType::Struct(left_layout), ScalarType::Struct(right_layout)) => {
                        left_layout == right_layout
                    }
                    _ => false,
                };
                if !supported {
                    return Err(unsupported(format!(
                        "equality requires two operands of the same supported type (Int, Bool, Float, String, Vec(T), Tuple(...) or Struct), got {left:?} and {right:?}; dictionary equality stays outside the AOT container slices"
                    )));
                }
                write(dst, ScalarType::Bool, &mut result, globals)?;
            }
            Instruction::Lt { dst, lhs, rhs, .. }
            | Instruction::Le { dst, lhs, rhs, .. }
            | Instruction::Gt { dst, lhs, rhs, .. }
            | Instruction::Ge { dst, lhs, rhs, .. } => {
                let left = read(lhs, &result)?;
                let right = read(rhs, &result)?;
                // 顺序比较接受 Int×Int 与 String×String（UTF-8 字节字典序，
                // 对合法 UTF-8 与码点序一致）；混型带位置拒绝。
                if left != right
                    || !matches!(
                        left,
                        ScalarType::Int | ScalarType::Float | ScalarType::String
                    )
                {
                    return Err(unsupported(format!(
                        "ordering requires two Int, two Float or two String operands, got {left:?} and {right:?}"
                    )));
                }
                write(dst, ScalarType::Bool, &mut result, globals)?;
            }
            Instruction::And { dst, lhs, rhs, .. }
            | Instruction::Or { dst, lhs, rhs, .. }
            | Instruction::Xor { dst, lhs, rhs, .. } => {
                // 位运算只接受 Int×Int（批次 4.2）：按位语义、不做值范围检查；
                // 混型/未知类型带位置拒绝，不静默按 Void 或 Bool 处理。
                require_type(read(lhs, &result)?, ScalarType::Int, "bitwise lhs")
                    .map_err(|e| unsupported(e.to_string()))?;
                require_type(read(rhs, &result)?, ScalarType::Int, "bitwise rhs")
                    .map_err(|e| unsupported(e.to_string()))?;
                write(dst, ScalarType::Int, &mut result, globals)?;
            }
            Instruction::Shl { dst, lhs, rhs, .. }
            | Instruction::Shr { dst, lhs, rhs, .. }
            | Instruction::Sar { dst, lhs, rhs, .. } => {
                // 移位只接受 Int×Int：位移量的有效范围由发射层的受检路径判定
                // （越界报 E6007 并带位置），分析层不做常量范围猜测。
                require_type(read(lhs, &result)?, ScalarType::Int, "shift lhs")
                    .map_err(|e| unsupported(e.to_string()))?;
                require_type(read(rhs, &result)?, ScalarType::Int, "shift rhs")
                    .map_err(|e| unsupported(e.to_string()))?;
                write(dst, ScalarType::Int, &mut result, globals)?;
            }
            Instruction::Call {
                dst,
                func,
                args,
                def,
                span,
            } => {
                let Operand::Const(ConstValue::String(name)) = func else {
                    return Err(unsupported(format!("indirect call target {func:?}")));
                };
                let arg_types = args
                    .iter()
                    .map(|arg| read(arg, &result))
                    .collect::<Result<Vec<_>>>()?;
                // 泛型类型构造（S4.6）：单态化不生成类型构造器函数，AOT 在调用点
                // 按实参的运行期标量类型合成堆 Struct 布局（字段只收四个标量）。
                let generic_target = def
                    .and_then(|id| definitions.get(&id.0))
                    .map_or(name.as_str(), String::as_str);
                let generic_field_count = module.functions.iter().find_map(|function| {
                    if function.name != generic_target || function.generic_params.is_none() {
                        return None;
                    }
                    match &function.body {
                        FunctionBody::TypeDecl { body } => Some(
                            body.fields
                                .iter()
                                .filter(|field| {
                                    !field.is_method
                                        && !matches!(
                                            field.quantity,
                                            Some(crate::ast::Quantity::Zero)
                                        )
                                })
                                .count(),
                        ),
                        _ => None,
                    }
                });
                let returned = if let Some(field_count) = generic_field_count {
                    if arg_types.len() != field_count || field_count > 8 {
                        return Err(unsupported(format!(
                            "generic Struct {generic_target:?} expects {field_count} scalar data field(s), got {}; methods, witness fields and more than 8 fields are outside the S4.6 slice",
                            arg_types.len()
                        )));
                    }
                    let mut fields = [ContainerScalar::Int; 8];
                    for (index, ty) in arg_types.iter().enumerate() {
                        fields[index] = ContainerScalar::try_from(*ty).map_err(|_| {
                            unsupported(format!(
                                "generic Struct {generic_target:?} field type {ty:?} is outside the S4.6 slice; call-site instances need Int, Bool, Float or String fields"
                            ))
                        })?;
                    }
                    let layout = StructLayout {
                        shape: TupleShape {
                            fields,
                            len: field_count as u8,
                        },
                        flat: false,
                    };
                    result.generic_struct_calls.insert(
                        (
                            span.start.line,
                            span.start.column,
                            generic_target.to_string(),
                        ),
                        layout,
                    );
                    ScalarType::Struct(layout)
                } else if name == "std.assert.assert" {
                    if !(arg_types.len() == 1 && arg_types[0] == ScalarType::Bool
                        || arg_types.len() == 2
                            && arg_types[0] == ScalarType::Bool
                            && arg_types[1] == ScalarType::String)
                    {
                        return Err(unsupported(format!(
                            "std.assert.assert expects Bool or (Bool, String), got {arg_types:?}"
                        )));
                    }
                    // lower 对函数体内 std 调用结果没有值表类型证据；该内建
                    // 的返回类型由分析器直接拥有（Void），不是对未知类型的
                    // 静默猜测。其他 std 调用仍走显式未知拒绝。
                    if let Some(Operand::Value(id)) = dst {
                        if matches!(
                            result.values.get(id.0 as usize),
                            Some(MonoType::TypeRef(name)) if name == "?"
                        ) {
                            result.values[id.0 as usize] = MonoType::Void;
                        }
                    }
                    ScalarType::Void
                } else if matches!(name.as_str(), "std.io.print" | "std.io.println") {
                    // 多参数控制台：VM 用单个空格拼接，参数逐个限制在
                    // Int/Bool/String；至少一个参数（与既有单参数通道同形）。
                    if arg_types.is_empty() {
                        return Err(unsupported(format!("{name} expects at least one argument")));
                    }
                    for (index, ty) in arg_types.iter().enumerate() {
                        if !matches!(ty, ScalarType::Int | ScalarType::Bool | ScalarType::String) {
                            return Err(unsupported(format!(
                                "{name} argument {index} accepts Int/Bool/String, got {ty:?}"
                            )));
                        }
                    }
                    ScalarType::Void
                } else if let Some(builtin) = std_builtin(name) {
                    // std 通道：参数形状按 IR 事实核对，返回类型写回时由 `write`
                    // 与值表类型核对（`Operand::Value` 分支），两处都不猜。
                    builtin
                        .check(name, &arg_types)
                        .map_err(|e| unsupported(e.to_string()))?;
                    // 零参数常量调用在 lower 里没有值表类型证据；这里由内建
                    // 的返回类型直接补 Float 事实，与下面 write 的核对同源。
                    if matches!(name.as_str(), "std.math.PI" | "std.math.E" | "std.math.TAU") {
                        if let Some(Operand::Value(id)) = dst {
                            result.values[id.0 as usize] = MonoType::Float(64);
                        }
                    }
                    if matches!(name.as_str(), "std.fs.read_dir" | "std.fs.walk") {
                        if let Some(Operand::Value(id)) = dst {
                            result.values[id.0 as usize] =
                                MonoType::make_list(MonoType::make_string());
                        }
                    }
                    if matches!(
                        name.as_str(),
                        "std.convert.to_string"
                            | "std.fs.temp_dir"
                            | "std.fs.mkdtemp"
                            | "std.fs.tmpfile"
                            | "std.io.read_line"
                            | "std.fs.read_file"
                            | "std.fs.path_join"
                            | "std.fs.path_basename"
                            | "std.fs.path_dirname"
                            | "std.fs.path_extension"
                    ) {
                        if let Some(Operand::Value(id)) = dst {
                            result.values[id.0 as usize] = MonoType::make_string();
                        }
                    }
                    builtin.returns
                } else {
                    let resolved = def.and_then(|id| definitions.get(&id.0)).unwrap_or(name);
                    if let Some(op) = std_ownership_op(resolved) {
                        let ret_ty = match op {
                            StdOwnershipOp::LocalSharedNew => {
                                if arg_types.len() != 1 {
                                    return Err(unsupported(format!(
                                        "{resolved} expects 1 argument, got {arg_types:?}"
                                    )));
                                }
                                let payload =
                                    ContainerScalar::try_from(arg_types[0]).map_err(|()| {
                                        unsupported(format!(
                                            "{resolved} payload {:?} is outside the C2 LocalShared slice",
                                            arg_types[0]
                                        ))
                                    })?;
                                ScalarType::LocalShared(payload)
                            }
                            StdOwnershipOp::LocalSharedDup => {
                                if arg_types.len() != 1 {
                                    return Err(unsupported(format!(
                                        "{resolved} expects (&LocalShared(T)), got {arg_types:?}"
                                    )));
                                }
                                let ScalarType::LocalShared(payload) = arg_types[0] else {
                                    return Err(unsupported(format!(
                                        "{resolved} expects LocalShared(T), got {:?}",
                                        arg_types[0]
                                    )));
                                };
                                ScalarType::LocalShared(payload)
                            }
                            StdOwnershipOp::LocalSharedGet => {
                                if arg_types.len() != 1 {
                                    return Err(unsupported(format!(
                                        "{resolved} expects (&LocalShared(T)), got {arg_types:?}"
                                    )));
                                }
                                let ScalarType::LocalShared(payload) = arg_types[0] else {
                                    return Err(unsupported(format!(
                                        "{resolved} expects LocalShared(T), got {:?}",
                                        arg_types[0]
                                    )));
                                };
                                payload.scalar()
                            }
                            StdOwnershipOp::LocalSharedDrop => {
                                if arg_types.len() != 1
                                    || !matches!(arg_types[0], ScalarType::LocalShared(_))
                                {
                                    return Err(unsupported(format!(
                                        "{resolved} expects (LocalShared(T)), got {arg_types:?}"
                                    )));
                                }
                                ScalarType::Void
                            }
                            StdOwnershipOp::LocalSharedDowngrade => {
                                if arg_types.len() != 1 {
                                    return Err(unsupported(format!(
                                        "{resolved} expects (&LocalShared(T)), got {arg_types:?}"
                                    )));
                                }
                                let ScalarType::LocalShared(payload) = arg_types[0] else {
                                    return Err(unsupported(format!(
                                        "{resolved} expects LocalShared(T), got {:?}",
                                        arg_types[0]
                                    )));
                                };
                                ScalarType::LocalWeak(payload)
                            }
                            StdOwnershipOp::WeakDup => {
                                if arg_types.len() != 1 {
                                    return Err(unsupported(format!(
                                        "{resolved} expects (&Weak(LocalShared(T))), got {arg_types:?}"
                                    )));
                                }
                                let ScalarType::LocalWeak(payload) = arg_types[0] else {
                                    return Err(unsupported(format!(
                                        "{resolved} expects Weak(LocalShared(T)), got {:?}",
                                        arg_types[0]
                                    )));
                                };
                                ScalarType::LocalWeak(payload)
                            }
                            StdOwnershipOp::WeakUpgrade => {
                                if arg_types.len() != 1 {
                                    return Err(unsupported(format!(
                                        "{resolved} expects (&Weak(LocalShared(T))), got {arg_types:?}"
                                    )));
                                }
                                let ScalarType::LocalWeak(payload) = arg_types[0] else {
                                    return Err(unsupported(format!(
                                        "{resolved} expects Weak(LocalShared(T)), got {:?}",
                                        arg_types[0]
                                    )));
                                };
                                let layout = EnumLayout::from_variants(&[
                                    EnumPayload::LocalShared(payload),
                                    EnumPayload::Void,
                                ])
                                .map_err(|e| unsupported(e.to_string()))?;
                                ScalarType::Enum(layout)
                            }
                            StdOwnershipOp::WeakDrop => {
                                if arg_types.len() != 1
                                    || !matches!(arg_types[0], ScalarType::LocalWeak(_))
                                {
                                    return Err(unsupported(format!(
                                        "{resolved} expects (Weak(LocalShared(T))), got {arg_types:?}"
                                    )));
                                }
                                ScalarType::Void
                            }
                        };
                        if let Some(Operand::Value(id)) = dst {
                            if result.is_explicit_unknown_value(*id)? {
                                result.instruction_typed_values.insert(id.0, ret_ty);
                            }
                        }
                        ret_ty
                    } else if let Some(list_op) = std_list_op(resolved) {
                        match list_op {
                            StdListOp::Len => {
                                if arg_types.len() != 1
                                    || !matches!(arg_types[0], ScalarType::Vec(_))
                                {
                                    return Err(unsupported(format!(
                                        "{resolved} expects (Vec(T)), got {arg_types:?}"
                                    )));
                                }
                                ScalarType::Int
                            }
                            StdListOp::Get => {
                                if arg_types.len() != 2 {
                                    return Err(unsupported(format!(
                                        "{resolved} expects (Vec(T), Int), got {arg_types:?}"
                                    )));
                                }
                                let ScalarType::Vec(elem) = arg_types[0] else {
                                    return Err(unsupported(format!(
                                        "{resolved} expects Vec(T) as first argument, got {:?}",
                                        arg_types[0]
                                    )));
                                };
                                require_type(arg_types[1], ScalarType::Int, "std.list.get index")
                                    .map_err(|e| unsupported(e.to_string()))?;
                                let elem_ty = elem.scalar();
                                if let Some(Operand::Value(id)) = dst {
                                    if result.is_explicit_unknown_value(*id)? {
                                        result.instruction_typed_values.insert(id.0, elem_ty);
                                    }
                                }
                                elem_ty
                            }
                            StdListOp::Append => {
                                if arg_types.len() != 2 {
                                    return Err(unsupported(format!(
                                        "{resolved} expects (Vec(T), T), got {arg_types:?}"
                                    )));
                                }
                                let ScalarType::Vec(elem) = arg_types[0] else {
                                    return Err(unsupported(format!(
                                        "{resolved} expects Vec(T) as first argument, got {:?}",
                                        arg_types[0]
                                    )));
                                };
                                require_type(arg_types[1], elem.scalar(), "std.list.append item")
                                    .map_err(|e| unsupported(e.to_string()))?;
                                if let Some(Operand::Value(id)) = dst {
                                    if result.is_explicit_unknown_value(*id)? {
                                        result.instruction_typed_values.insert(id.0, arg_types[0]);
                                    }
                                }
                                arg_types[0]
                            }
                            StdListOp::Set => {
                                if arg_types.len() != 3 {
                                    return Err(unsupported(format!(
                                        "{resolved} expects (Vec(T), Int, T), got {arg_types:?}"
                                    )));
                                }
                                let ScalarType::Vec(elem) = arg_types[0] else {
                                    return Err(unsupported(format!(
                                        "{resolved} expects Vec(T) as first argument, got {:?}",
                                        arg_types[0]
                                    )));
                                };
                                require_type(arg_types[1], ScalarType::Int, "std.list.set index")
                                    .map_err(|e| unsupported(e.to_string()))?;
                                require_type(arg_types[2], elem.scalar(), "std.list.set value")
                                    .map_err(|e| unsupported(e.to_string()))?;
                                if let Some(Operand::Value(id)) = dst {
                                    if result.is_explicit_unknown_value(*id)? {
                                        result.instruction_typed_values.insert(id.0, arg_types[0]);
                                    }
                                }
                                arg_types[0]
                            }
                            StdListOp::Pop => {
                                if arg_types.len() != 1
                                    || !matches!(arg_types[0], ScalarType::Vec(_))
                                {
                                    return Err(unsupported(format!(
                                        "{resolved} expects (Vec(T)), got {arg_types:?}"
                                    )));
                                }
                                if let Some(Operand::Value(id)) = dst {
                                    if result.is_explicit_unknown_value(*id)? {
                                        result.instruction_typed_values.insert(id.0, arg_types[0]);
                                    }
                                }
                                arg_types[0]
                            }
                        }
                    } else {
                        let signature = match signatures.get(resolved) {
                            Some(signature) => signature,
                            None => {
                                if let Some(reason) = result.struct_errors.get(resolved) {
                                    return Err(unsupported(format!(
                                        "Struct type {resolved:?} is outside the S4.5 slice: {reason}"
                                    )));
                                }
                                if resolved.starts_with("std.") {
                                    return Err(unsupported(format!(
                                        "std library function {resolved:?} has no specialized AOT signature; only monomorphized std functions whose body is in the support set are callable"
                                    )));
                                }
                                return Err(unsupported(format!(
                                    "unknown direct call target {resolved:?}"
                                )));
                            }
                        };
                        if signature.params != arg_types {
                            return Err(unsupported(format!(
                                "call {resolved:?} expects {:?}, got {arg_types:?}",
                                signature.params
                            )));
                        }
                        // 直接调用无法提供闭包环境：捕获闭包只能经 `CallDyn` 调用
                        // （`envptr` 来自函数值本身）。
                        if !signature.env().is_empty() {
                            return Err(unsupported(format!(
                                "direct call to closure function {resolved:?}, which captures {} value(s); only an indirect call (CallDyn) can supply the environment",
                                signature.env().len()
                            )));
                        }
                        signature.return_type
                    }
                };
                if matches!(returned, ScalarType::Struct(_)) {
                    if let Some(Operand::Value(id)) = dst {
                        if result.is_explicit_unknown_value(*id)? {
                            result.instruction_typed_values.insert(id.0, returned);
                        }
                    }
                }
                if let Some(dst) = dst {
                    write(dst, returned, &mut result, globals)?;
                }
            }
            Instruction::Ret { value, .. } => {
                if return_type == ScalarType::Void {
                    if let Some(value) = value {
                        let actual = read(value, &result)?;
                        // Void 函数块尾表达式的结果被丢弃（例如 main 最后一条
                        // `list.pop([...])`）：owned 结果没有 Drop 也没有返回值收养，
                        // 每个丢弃 Ret 在自己的运行路径出口释放，不能按全函数使用数
                        // 在定义点释放（互斥分支可能有多个这样的 Ret）。
                        if let Operand::Value(id) = value {
                            if owns_heap_object(actual)
                                && !result.borrowed_values.contains(&id.0)
                                && !result.borrowed_index_results.contains(&id.0)
                                && !dropped_values.contains(&id.0)
                            {
                                result.discarded_owned_ret_values.insert(index, id.0);
                            }
                        }
                    }
                } else {
                    let value = value
                        .as_ref()
                        .ok_or_else(|| unsupported("missing scalar return value".to_string()))?;
                    let actual = read(value, &result)?;
                    if actual != return_type {
                        return Err(unsupported(format!(
                            "return type {actual:?} does not match {return_type:?}"
                        )));
                    }
                    // R3：带对象头的值分两种口径（见 `OwnedValueRule`）：
                    //
                    // - Shared（String，RFC-009 Dup）：借用操作数作返回是**复制**，
                    //   发射层先 retain 再交出——调用方收养的是它自己的那份引用；
                    // - TransferOnly（闭包值）：借用操作数交出去会让调用方收养一个
                    //   callee 不拥有的引用，随后 caller 的 Drop 提前释放（D 类），
                    //   带位置拒绝。
                    //
                    // 标量借用（如 `Ret %0` 的 Int）不在所有权面内，保持既有语义。
                    if owned_value_rule(actual) == OwnedValueRule::TransferOnly
                        && !matches!(value, Operand::Value(_))
                    {
                        return Err(unsupported(format!(
                            "returning the borrowed operand {value:?} of type {actual:?} would transfer a reference the callee does not own; only an owning SSA value can be returned (R3)"
                        )));
                    }
                }
            }
            Instruction::NewTuple { dst, items, .. } => {
                // S4.3：字段数 1–4，字段类型取各操作数的已定类型；字段位置只收
                // 四个标量/String。形状值直接由指令形态给出，不依赖 lower 回写。
                if items.is_empty() || items.len() > 4 {
                    return Err(unsupported(format!(
                        "NewTuple must have 1 to 4 fields; got {} fields (arbitrary-arity tuples are outside the S4.3 slice)",
                        items.len()
                    )));
                }
                let mut fields = [ContainerScalar::Int; 8];
                for (position, item) in items.iter().enumerate() {
                    let ty = read(item, &result)?;
                    fields[position] = ContainerScalar::try_from(ty).map_err(|()| {
                        unsupported(format!(
                            "NewTuple field {position} is {ty:?}; tuple fields cover Int, Bool, Float and String only"
                        ))
                    })?;
                }
                let shape = TupleShape {
                    fields,
                    len: items.len() as u8,
                };
                write(dst, ScalarType::Tuple(shape), &mut result, globals)?;
            }
            Instruction::NewDict {
                dst, keys, values, ..
            } => {
                // S4.2：字典字面量。键只收 Int/Bool/String、值收四个标量，同一
                // 字面量的键/值各自同型。键/值的标量类型是 IR 已有事实（键/值
                // 操作数的值与值表类型）；目标位是值表占位 `Dict(Void, Void)`
                // 时以操作数事实为准——lower 的表达式类型推导不覆盖字典键值。
                if keys.len() != values.len() {
                    return Err(unsupported(format!(
                        "NewDict has {} key(s) but {} value(s); a dictionary literal is built from key/value pairs",
                        keys.len(),
                        values.len()
                    )));
                }
                let mut derived: Option<(ContainerScalar, ContainerScalar)> = None;
                for (position, (key, value)) in keys.iter().zip(values).enumerate() {
                    let key_slot = dict_key_slot(read(key, &result)?)
                        .map_err(|e| unsupported(e.to_string()))?;
                    let value_slot = dict_value_slot(read(value, &result)?)
                        .map_err(|e| unsupported(e.to_string()))?;
                    match derived {
                        None => derived = Some((key_slot, value_slot)),
                        Some((expected_key, expected_value))
                            if expected_key == key_slot && expected_value == value_slot => {}
                        Some((expected_key, expected_value)) => {
                            return Err(unsupported(format!(
                                "NewDict pair {position} is ({key_slot:?}, {value_slot:?}) but an earlier pair is ({expected_key:?}, {expected_value:?}); a Dict literal is homogeneous in its key and value types"
                            )));
                        }
                    }
                }
                let destination = match dst {
                    Operand::Value(id) => {
                        let mono = result.value_mono(*id)?.clone();
                        if is_dict_placeholder(&mono) {
                            // 占位类型没有键/值事实：用指令形态补齐，并把补出的
                            // 类型记进分析层副本（`write` 的下一条核对读它，不回写
                            // IR）。空字面量仍然没有事实，交给下面的统一拒绝。
                            if let Some((key, value)) = derived {
                                result
                                    .instruction_typed_values
                                    .insert(id.0, ScalarType::Dict { key, value });
                            }
                            derived
                        } else {
                            let declared = ScalarType::from_mono(&mono)
                                .map_err(|e| unsupported(e.to_string()))?;
                            let Some(declared) = dict_slots_of(declared) else {
                                return Err(unsupported(format!(
                                    "NewDict destination ValueId({}) is {mono:?}, not a Dict container",
                                    id.0
                                )));
                            };
                            if let Some(derived) = derived {
                                if derived != declared {
                                    return Err(unsupported(format!(
                                        "NewDict writes ValueId({}) whose declared type says {declared:?} but its key/value operands say {derived:?}",
                                        id.0
                                    )));
                                }
                            }
                            Some(declared)
                        }
                    }
                    Operand::Local(slot) => {
                        let declared = match result.locals.get(slot).copied() {
                            Some(ty) => match dict_slots_of(ty) {
                                Some(declared) => Some(declared),
                                None => {
                                    return Err(unsupported(format!(
                                        "NewDict writes Local({slot}), whose established type {ty:?} is not a Dict container"
                                    )));
                                }
                            },
                            None => None,
                        };
                        match (derived, declared) {
                            (Some(derived), Some(declared)) if derived != declared => {
                                return Err(unsupported(format!(
                                    "NewDict writes Local({slot}) whose established type says {declared:?} but its key/value operands say {derived:?}"
                                )));
                            }
                            (Some(_), Some(declared)) => Some(declared),
                            (Some(derived), None) => Some(derived),
                            (None, Some(declared)) => Some(declared),
                            (None, None) => {
                                if container_conflicts.contains(slot) {
                                    return Err(unsupported(format!(
                                        "NewDict writes Local({slot}), whose container type facts conflict (the same slot is written as more than one container type)"
                                    )));
                                }
                                match container_slots.get(slot).cloned() {
                                    Some(Ok(ty)) => dict_slots_of(ty),
                                    Some(Err(reason)) => return Err(unsupported(reason)),
                                    None => None,
                                }
                            }
                        }
                    }
                    Operand::Global(slot) => globals.get(slot).copied().map_or_else(
                        || {
                            Err(unsupported(format!(
                                "NewDict writes global slot {slot}, which has no declared Dict type"
                            )))
                        },
                        |declared| match dict_slots_of(declared) {
                            Some(slots) => Ok(Some(slots)),
                            None => Err(unsupported(format!(
                                "NewDict writes global slot {slot} of type {declared:?}; the destination is not a Dict container"
                            ))),
                        },
                    )?,
                    other => {
                        return Err(unsupported(format!(
                            "NewDict destination {other:?} is outside the AOT support set"
                        )));
                    }
                };
                let Some((key, value)) = destination else {
                    return Err(unsupported(
                        "NewDict has no IR type fact for its key/value types (an empty literal without a typed read/write of its destination); an empty dictionary without a provable key/value type is outside the AOT Dict slice"
                            .to_string(),
                    ));
                };
                let ty = ScalarType::Dict { key, value };
                result.note_dict_spill(key);
                result.note_dict_spill(value);
                write(dst, ty, &mut result, globals)?;
            }

            Instruction::AllocArray { dst, size, .. } => {
                // S4.1 只收**列表字面量**：长度必须是常量。运行期长度的构造
                // （`Vec(T)()` 的空缓冲 + `len = n` 的 StoreField 路径）依赖可
                // 增长/字段写入语义，不在本片。
                let _length = match size {
                    Operand::Const(ConstValue::Int(value))
                        if *value >= 0 && *value <= i64::MAX as i128 =>
                    {
                        *value
                    }
                    other => {
                        return Err(unsupported(format!(
                            "AllocArray length operand {other:?} is not a non-negative Int constant; the AOT container slice covers list literals only (runtime-length construction and push/grow are outside it)"
                        )));
                    }
                };
                let ty = match dst {
                    Operand::Value(id) => {
                        if result.is_explicit_unknown_value(*id)? {
                            return Err(unsupported(format!(
                                "AllocArray writes ValueId({}), whose element type is explicitly unknown; a homogeneous list literal is the only container construction in the AOT support set (heterogeneous literals and literals without a provable element type are outside it)",
                                id.0
                            )));
                        }
                        result
                            .value_type(*id)
                            .map_err(|e| unsupported(e.to_string()))?
                    }
                    Operand::Local(slot) => {
                        if let Some(ty) = result.locals.get(slot).copied() {
                            ty
                        } else if let Some(ty) = declared_locals
                            .get(*slot)
                            .filter(|info| info.name.is_some())
                            .and_then(|info| ScalarType::from_mono(&info.ty).ok())
                            .filter(|ty| matches!(ty, ScalarType::Vec(_)))
                        {
                            ty
                        } else if container_conflicts.contains(slot) {
                            return Err(unsupported(format!(
                                "AllocArray writes Local({slot}), whose container element type facts conflict (the same slot is read/written as more than one Vec element type)"
                            )));
                        } else {
                            match container_slots.get(slot).cloned() {
                                Some(Ok(ty)) => ty,
                                Some(Err(reason)) => return Err(unsupported(reason)),
                                None => {
                                    return Err(unsupported(format!(
                                        "AllocArray writes Local({slot}), but no IR type fact establishes its element type; empty or heterogeneous list literals without a provable element type are outside the AOT container slice"
                                    )));
                                }
                            }
                        }
                    }
                    Operand::Global(slot) => globals.get(slot).copied().ok_or_else(|| {
                        unsupported(format!(
                            "AllocArray writes global slot {slot}, which has no declared Vec type"
                        ))
                    })?,
                    other => {
                        return Err(unsupported(format!(
                            "AllocArray destination {other:?} is outside the AOT support set"
                        )));
                    }
                };
                if !matches!(ty, ScalarType::Vec(_)) {
                    return Err(unsupported(format!(
                        "AllocArray destination type {ty:?} is not a Vec container; the instruction allocates Vec(T) (S4.1)"
                    )));
                }
                write(dst, ty, &mut result, globals)?;
            }
            Instruction::CreateStruct {
                dst,
                type_name,
                fields,
                ..
            } => {
                // S4.5：结构体字面量只由构造器体产生；形状必须来自本模块的
                // 类型声明扫描（struct_shapes）。字段数与逐字段类型都在这里
                // 按形状核对，位置用 CreateStruct 自己的 span。
                let Some(shape) = struct_shapes.get(type_name) else {
                    return Err(unsupported(format!(
                        "CreateStruct type {type_name:?} has no supported Struct shape in this module (the S4.5 slice covers 1-4 Int/Bool/Float data fields)"
                    )));
                };
                if fields.len() != shape.len() {
                    return Err(unsupported(format!(
                        "CreateStruct {type_name:?} has {} field operand(s) but the shape has {} data field(s)",
                        fields.len(),
                        shape.len()
                    )));
                }
                for (position, operand) in fields.iter().enumerate() {
                    let actual = read(operand, &result)?;
                    let expected = shape
                        .field(position)
                        .expect("field count checked against shape arity")
                        .scalar();
                    if actual != expected {
                        return Err(unsupported(format!(
                            "CreateStruct {type_name:?} field {position} is {actual:?} but the shape expects {expected:?}"
                        )));
                    }
                }
                write(dst, ScalarType::Struct(*shape), &mut result, globals)?;
            }
            Instruction::LoadField {
                dst, src, field, ..
            } => {
                // S4.5 + Phase 2 A5：支持 Struct 与扁平 Tuple（多参和类型变体解构经
                // LoadField 按序号拆出 Tuple 字段）。字段类型由形状给出；显式未知结果
                // 在分析层副本里补足类型。
                let container = read(src, &result)?;
                let field_ty = match container {
                    ScalarType::Struct(shape) | ScalarType::RecordRef(shape) => shape
                        .field(*field)
                        .ok_or_else(|| {
                            unsupported(format!(
                                "LoadField index {field} is out of range for a {}-field Struct",
                                shape.len()
                            ))
                        })?
                        .scalar(),
                    ScalarType::Tuple(shape) => shape
                        .field(*field)
                        .ok_or_else(|| {
                            unsupported(format!(
                                "LoadField index {field} is out of range for a {}-field Tuple",
                                shape.len()
                            ))
                        })?
                        .scalar(),
                    other => {
                        return Err(unsupported(format!(
                            "LoadField requires a Struct or Tuple operand; got {other:?} (Vec/Dict fields are outside this slice)"
                        )));
                    }
                };
                if let Operand::Value(id) = dst {
                    if result.is_explicit_unknown_value(*id)? {
                        result.instruction_typed_values.insert(id.0, field_ty);
                        // 字段读取在 lower 中常无前向值表类型（`TypeRef("?")`），
                        // 将其记入已推导值集，使 `p.x + p.y` 等下游表达式可沿精确字段类型传播。
                        variant_derived_values.insert(id.0);
                        // 与 `LoadIndex` 同源：无类型证据的 String 字段在 lower 侧无 `Drop(Value)`，
                        // 非转移位置记作借用（不 retain），转移位置（Ret / Phi 单用）保留独立引用。
                        if field_ty == ScalarType::String
                            && !transferred_values.contains(&id.0)
                            && !phi_transfers.contains(id)
                        {
                            result.borrowed_index_results.insert(id.0);
                        }
                    }
                    if matches!(src, Operand::Value(src_id) if variant_derived_values.contains(&src_id.0))
                    {
                        variant_derived_values.insert(id.0);
                    }
                }
                write(dst, field_ty, &mut result, globals)?;
            }
            Instruction::StoreField {
                dst, field, src, ..
            } => {
                // 字段写的基址可以是拥有型记录或非拥有记录地址。
                let container = read(dst, &result)?;
                let (ScalarType::Struct(shape) | ScalarType::RecordRef(shape)) = container else {
                    return Err(unsupported(format!(
                        "StoreField requires a Struct destination in the S4.5 slice; got {container:?}"
                    )));
                };
                let Some(expected) = shape.field(*field) else {
                    return Err(unsupported(format!(
                        "StoreField index {field} is out of range for a {}-field Struct",
                        shape.len()
                    )));
                };
                let expected = expected.scalar();
                let actual = read(src, &result)?;
                if actual != expected {
                    return Err(unsupported(format!(
                        "StoreField writes {actual:?} but the Struct field type is {expected:?}"
                    )));
                }
            }
            Instruction::LoadIndex {
                dst, src, index, ..
            } => {
                // S4.1/S4.2：容器只收 Vec(T) / Dict(K, V)。Vec 的索引必须是有
                // 符号 Int（范围检查在运行时，越界报 E6003 并带本条指令的位置）；
                // Dict 的索引是键，必须是键类型（缺键在运行时 E6008，带本条指令
                // 的位置）。
                let container = read(src, &result)?;
                let element_ty = match container {
                    ScalarType::Vec(element) => {
                        require_type(read(index, &result)?, ScalarType::Int, "index")
                            .map_err(|e| unsupported(e.to_string()))?;
                        element.scalar()
                    }
                    ScalarType::Tuple(shape) => {
                        // 元组索引必须是编译期常量：字段类型异构，运行期索引无法在
                        // 分析层确定结果类型。lower 把字面量索引落进 `Load` 临时值，
                        // 因此同时接受直接常量与已记录的常量定义。
                        let constant = match index {
                            Operand::Const(ConstValue::Int(value)) => *value,
                            Operand::Value(id) => int_constants.get(&id.0).copied().ok_or_else(|| {
                                unsupported(format!(
                                    "Tuple index ValueId({}) is not a compile-time constant; tuple indexing requires a constant field index",
                                    id.0
                                ))
                            })?,
                            other => {
                                return Err(unsupported(format!(
                                    "Tuple index {other:?} is not a compile-time constant; tuple indexing requires a constant field index"
                                )));
                            }
                        };
                        if constant < 0 || constant as usize >= shape.len() {
                            return Err(unsupported(format!(
                                "Tuple index {constant} is out of range for a {}-field tuple; tuple indexing is checked at compile time",
                                shape.len()
                            )));
                        }
                        shape
                            .field(constant as usize)
                            .expect("index checked against tuple arity")
                            .scalar()
                    }
                    ScalarType::Dict { key, value } => {
                        let key_ty = key.scalar();
                        let index_ty = read(index, &result)?;
                        if index_ty != key_ty {
                            return Err(unsupported(format!(
                                "LoadIndex key is {index_ty:?} but the Dict's key type is {key_ty:?}; a Dict's key type is fixed at construction"
                            )));
                        }
                        result.note_dict_spill(key);
                        value.scalar()
                    }
                    other => {
                        return Err(unsupported(format!(
                            "LoadIndex requires a Vec or Dict container operand; got {other:?} (Set/Tuple/Struct/Range indexing is outside the AOT container slices)"
                        )));
                    }
                };
                // 值表对索引结果没有类型证据（lower 的前向推导不覆盖索引形态）：
                // 元素/值类型由指令形态给出，补在分析层副本里（不回写 IR）。
                if let Operand::Value(id) = dst {
                    if result.is_explicit_unknown_value(*id)? {
                        result.instruction_typed_values.insert(id.0, element_ty);
                        variant_derived_values.insert(id.0);
                        // String 元素/值是堆类型：值表没有类型证据 → lower 不会为它
                        // 发 `Drop(Value)`。因此 AOT 只在**转移位置**（Ret / Phi 单用
                        // incoming）替它持有一份引用；其余消费点按借用处理（比较 /
                        // 打印 / 长度只读；写入别的持有者时由那个持有者 retain）。
                        if element_ty == ScalarType::String
                            && !transferred_values.contains(&id.0)
                            && !phi_transfers.contains(id)
                        {
                            result.borrowed_index_results.insert(id.0);
                        }
                    }
                }
                write(dst, element_ty, &mut result, globals)?;
            }
            Instruction::StoreIndex {
                dst, index, src, ..
            } => {
                let container = read(dst, &result)?;
                match container {
                    ScalarType::Vec(element) => {
                        require_type(read(index, &result)?, ScalarType::Int, "index")
                            .map_err(|e| unsupported(e.to_string()))?;
                        let value = read(src, &result)?;
                        let element_ty = element.scalar();
                        if value != element_ty {
                            return Err(unsupported(format!(
                                "StoreIndex element is {element_ty:?} but the stored value is {value:?}; a Vec's element type is fixed at allocation"
                            )));
                        }
                    }
                    ScalarType::Dict { key, value } => {
                        let key_ty = key.scalar();
                        let index_ty = read(index, &result)?;
                        if index_ty != key_ty {
                            return Err(unsupported(format!(
                                "StoreIndex key is {index_ty:?} but the Dict's key type is {key_ty:?}; a Dict's key type is fixed at construction"
                            )));
                        }
                        let expected = value.scalar();
                        let value_ty = read(src, &result)?;
                        if value_ty != expected {
                            return Err(unsupported(format!(
                                "StoreIndex value is {value_ty:?} but the Dict's value type is {expected:?}; a Dict's value type is fixed at construction"
                            )));
                        }
                        result.note_dict_spill(key);
                        result.note_dict_spill(value);
                    }
                    other => {
                        return Err(unsupported(format!(
                            "StoreIndex requires a Vec or Dict container destination; got {other:?} (Set/Tuple/Struct field writes are outside the AOT container slices)"
                        )));
                    }
                }
            }
            Instruction::Contains {
                dst,
                elem,
                container,
                ..
            } => {
                // S4.2：只打开 Dict 的键成员判定（`k in d`）；Vec 的元素成员
                // 判定不在本片（S4.1 未登记 contains）。
                let container_ty = read(container, &result)?;
                let ScalarType::Dict { key, .. } = container_ty else {
                    return Err(unsupported(format!(
                        "Contains in native AOT checks Dict key membership; got {container_ty:?} (Vec/String membership is outside the S4.2 slice)"
                    )));
                };
                let key_ty = key.scalar();
                let element_ty = read(elem, &result)?;
                if element_ty != key_ty {
                    return Err(unsupported(format!(
                        "Contains element is {element_ty:?} but the Dict's key type is {key_ty:?}; `in` on a Dict checks key membership"
                    )));
                }
                result.note_dict_spill(key);
                // `Contains` 的结果类型同样是**指令形态**唯一确定的（谓词恒为
                // Bool）：lower 不给它记值表类型，与 `std.assert` 的返回类型、
                // `LoadIndex` 的元素类型同一形态规则，补在分析层副本里。
                if let Operand::Value(id) = dst {
                    if result.is_explicit_unknown_value(*id)? {
                        result
                            .instruction_typed_values
                            .insert(id.0, ScalarType::Bool);
                    }
                }
                write(dst, ScalarType::Bool, &mut result, globals)?;
            }
            Instruction::StringLength { dst, src, .. } => {
                // `StringLength` 在 IR 里已泛化为「长度读取」：AOT 只打开容器
                // 的元素数/条目数口径（S4.1 Vec、S4.2 Dict）；String 的字节数
                // 口径没有本片生产端。
                let container = read(src, &result)?;
                match container {
                    ScalarType::Vec(_) | ScalarType::Dict { .. } => {
                        write(dst, ScalarType::Int, &mut result, globals)?;
                    }
                    other => {
                        return Err(unsupported(format!(
                            "StringLength in native AOT reads the element/entry count of a Vec or Dict container; got {other:?} (String length is outside the AOT container slices)"
                        )));
                    }
                }
            }
            Instruction::Drop { src, .. } => {
                // Drop 消费一个拥有堆资源的定义：`Drop(Value)` 一律 release（R4）；
                // `Drop(Local)` 由 #614 的唯一释放事实保证每槽一条、之后不再读，
                // 发射层对带对象头的槽 release + 写零。`Drop(Global)` 与局部槽
                // 同一形态——读槽值 → release → 写零，标量全局 no-op；本模块只按
                // 全局的类型事实（`module.globals`）放行，不另立全局释放事实：
                // lower 今天没有 `Drop(Global)` 生产者，这条消费面由合成 IR 判据
                // 钉住，不靠生产端。`Arg`/`Const` 是借用操作数，
                // 没有生产者；把它们当拥有值释放会释放一个不存在的引用——带位置
                // 拒绝，不静默。
                match src {
                    Operand::Arg(_) | Operand::Const(_) => {
                        return Err(unsupported(format!(
                            "Drop of a borrowed operand {src:?}; Drop consumes an owning definition (an SSA value or a local slot), and Arg/Const are borrows with no producer in the AOT support set"
                        )));
                    }
                    Operand::Value(id) if result.borrowed_index_results.contains(&id.0) => {
                        return Err(unsupported(format!(
                            "Drop of ValueId({}) would release a borrowed index result; the value table has no type evidence for this LoadIndex result, so the IR carries no release fact for it and the read never took its own reference",
                            id.0
                        )));
                    }
                    _ => {
                        read(src, &result)?;
                    }
                }
                // 释放事实的槽位集合：隐式出口释放判据用它排除已有 Drop(Local)
                // 的槽位。
                if let Operand::Local(slot) = src {
                    result.local_releases.insert(*slot);
                }
            }
            Instruction::Phi { dst, incoming, .. } => {
                if seen_non_phi {
                    return Err(unsupported(
                        "Phi must be grouped at the start of its basic block".to_string(),
                    ));
                }
                let Operand::Value(id) = dst else {
                    return Err(unsupported(format!(
                        "Phi destination must be an SSA value, got {dst:?}"
                    )));
                };
                if incoming.is_empty() {
                    return Err(unsupported(format!(
                        "Phi destination ValueId({}) has no incoming edge; a block without predecessors has no LLVM phi form",
                        id.0
                    )));
                }
                // 类型证据取 `ValueInfo.ty`：显式未知/不支持类型在这里带 id 拒绝。
                // S4.3：lower 对元组 Phi 常写 `Tuple(Void, Void)` 占位；形状由
                // incoming 的 `NewTuple` 值反推，要求所有已知 incoming 同形。
                let raw_phi_type = result
                    .value_mono(*id)
                    .map_err(|e| unsupported(e.to_string()))?;
                let phi_type = match scalar_type_with_types_and_opaque(
                    raw_phi_type,
                    struct_shapes,
                    enum_layouts,
                    &result.opaque_types,
                ) {
                    Ok(ScalarType::Void) => {
                        // `match` 表达式经 SSA 提升后的汇合 Phi：因预置 `Load v <- Const(Void)`
                        // 哨兵，`raw_phi_type` 可能被染成 `Void`。若存在非 Void 的已知 incoming
                        // 且其余 Void incoming 全为 `const_void_values` 哨兵，以已知臂类型确立。
                        let mut inferred: Option<ScalarType> = None;
                        let mut has_match_preinit = false;
                        let mut conflict = false;
                        for (_, operand) in incoming {
                            if let Operand::Value(source) = operand {
                                if const_void_values.contains(&source.0) {
                                    has_match_preinit = true;
                                    continue;
                                }
                                if result.is_explicit_unknown_value(*source).unwrap_or(false) {
                                    continue;
                                }
                            }
                            if let Ok(ty) = read(operand, &result) {
                                if ty != ScalarType::Void {
                                    match inferred {
                                        None => inferred = Some(ty),
                                        Some(prev) if prev == ty => {}
                                        Some(_) => conflict = true,
                                    }
                                }
                            }
                        }
                        if has_match_preinit && !conflict {
                            if let Some(ty) = inferred {
                                result.instruction_typed_values.insert(id.0, ty);
                                ty
                            } else {
                                ScalarType::Void
                            }
                        } else {
                            ScalarType::Void
                        }
                    }
                    Ok(ty) => {
                        let referenced = native_record_ref(raw_phi_type, ty);
                        if let ScalarType::RecordRef(_) = referenced {
                            if incoming.iter().any(|(_, operand)| {
                                read(operand, &result).is_ok_and(|input| input == referenced)
                            }) {
                                result.instruction_typed_values.insert(id.0, referenced);
                                referenced
                            } else {
                                ty
                            }
                        } else {
                            ty
                        }
                    }
                    Err(_error) if raw_phi_type.is_tuple() => {
                        let mut inferred: Option<TupleShape> = None;
                        for (label, operand) in incoming {
                            let Operand::Value(source) = operand else {
                                continue;
                            };
                            if result
                                .is_explicit_unknown_value(*source)
                                .map_err(|e| unsupported(e.to_string()))?
                            {
                                continue;
                            }
                            if let Ok(ScalarType::Tuple(shape)) = result.value_type(*source) {
                                match inferred {
                                    None => inferred = Some(shape),
                                    Some(previous) if previous == shape => {}
                                    Some(previous) => {
                                        return Err(unsupported(format!(
                                            "Phi ValueId({}) merges tuple shapes {previous:?} and {shape:?} from predecessor {label}; a Tuple Phi needs one shape",
                                            id.0
                                        )));
                                    }
                                }
                            }
                        }
                        let Some(shape) = inferred else {
                            return Err(unsupported(format!(
                                "Phi ValueId({}) has an unknown tuple type {raw_phi_type:?} and no typed incoming; AOT cannot infer the tuple shape",
                                id.0
                            )));
                        };
                        result
                            .instruction_typed_values
                            .insert(id.0, ScalarType::Tuple(shape));
                        ScalarType::Tuple(shape)
                    }
                    Err(error) => {
                        return Err(unsupported(format!(
                            "ValueId({}) has unsupported type {raw_phi_type:?} for native AOT: {error}",
                            id.0
                        )));
                    }
                };
                let mut unknown_incoming: Option<usize> = None;
                for (label, operand) in incoming {
                    // 生产端的 Phi 输入只有 SSA 值与常量（`materialize_undef` 的
                    // `Load Void` 也产出 Value）。`Local` 输入要在前驱出口插入
                    // load 才能物化，不在批次 3.5 的映射面内；显式拒绝，不发射
                    // 终结指令之后的 load 让 LLVM verifier 兜底。
                    if !matches!(operand, Operand::Value(_) | Operand::Const(_)) {
                        return Err(unsupported(format!(
                            "Phi incoming from predecessor {label} must be an SSA value or constant, got {operand:?}"
                        )));
                    }
                    // 与生产端 `resolve_phi_type` 同一契约：显式未知输入不参与
                    // 已知类型比较；其余已知输入必须同型。显式未知输入是否可
                    // 放行由下面的 live 判据决定。
                    if matches!(operand, Operand::Value(source) if result.is_explicit_unknown_value(*source)?)
                    {
                        unknown_incoming.get_or_insert(*label);
                        continue;
                    }
                    if phi_type != ScalarType::Void
                        && matches!(operand, Operand::Value(source) if const_void_values.contains(&source.0))
                    {
                        // `match` 末臂容错落点的预置 `Const(Void)` 哨兵边，发射层按 `const_zero` 物化。
                        continue;
                    }
                    let incoming_type = read(operand, &result)?;
                    if incoming_type != phi_type {
                        return Err(unsupported(format!(
                            "Phi destination ValueId({}) is {phi_type:?} but the incoming value from predecessor {label} is {incoming_type:?}",
                            id.0
                        )));
                    }
                }
                // 可观察性边界：VM 的帧槽默认值是 Void，而 AOT 只能按 Phi 的 dst
                // 类型物化 undef。合并值被使用（live）时，undef 会变成可观察的
                // 未定义值，与 Local「读点在某条路径上没有写」的拒绝口径一致；
                // 死合流的标量 undef 不可观察，保留在支持集内；owning 死合流会在
                // 发射层释放整个 Phi，unknown 边的 undef 不能伪造成持有者。Void
                // 合并值没有 LLVM phi 形态、不物化 undef，不在此判据内。
                if let Some(label) = unknown_incoming {
                    if phi_type != ScalarType::Void && used_values.contains(&id.0) {
                        return Err(unsupported(format!(
                            "Phi ValueId({}) merges an explicitly unknown value from predecessor {label} into a live result; AOT does not materialize the VM frame-slot default (Void) as undef for observable merge values",
                            id.0
                        )));
                    }
                    if owns_heap_object(phi_type) {
                        return Err(unsupported(format!(
                            "Phi ValueId({}) merges an explicitly unknown value from predecessor {label} into a dead owning result; releasing the merge would release an undef on the unknown path",
                            id.0
                        )));
                    }
                }
            }
            Instruction::Jmp { .. } => {}
            Instruction::JmpIf { cond, .. } | Instruction::JmpIfNot { cond, .. } => {
                require_type(read(cond, &result)?, ScalarType::Bool, "branch condition")
                    .map_err(|e| unsupported(e.to_string()))?;
            }
            Instruction::MakeClosure { dst, func, env, .. } => {
                if !closure_functions.contains(func) {
                    return Err(unsupported(format!(
                        "MakeClosure target {func:?} is not a closure function generated by this module (std/native function values are outside the AOT support set)"
                    )));
                }
                // 签名证据：闭包函数已在 `signatures` 里按 `FunctionIR.params/return_type`
                // 登记（不可支持的类型在登记处就带位置拒绝过）。
                signatures.get(func).ok_or_else(|| {
                    unsupported(format!("MakeClosure target {func:?} has no signature"))
                })?;
                // env 布局逐位取创建点的既有类型事实（值表 / 已定型槽位 / 常量）：
                // 闭包体按同一布局铺帧前段并读 `LoadUpvalue`，所以这里不猜类型——
                // 取不到、或落在本片支持集（Int/Bool/Float/String）之外，都带位置拒绝。
                let mut layout = Vec::with_capacity(env.len());
                for (position, operand) in env.iter().enumerate() {
                    let ty = read(operand, &result).map_err(|e| {
                        unsupported(format!(
                            "MakeClosure env field {position} has no established type: {e}"
                        ))
                    })?;
                    match ty {
                        ScalarType::Int
                        | ScalarType::Bool
                        | ScalarType::Float
                        | ScalarType::String => layout.push(ty),
                        // 容器/Struct 句柄按 Shared 所有权进环境；环境析构逐字段
                        // release。Closure 是 TransferOnly，捕获它需要另一套转移
                        // 规则，仍不在支持集。
                        other
                            if (owns_heap_object(other) && other != ScalarType::Closure)
                                || matches!(
                                    other,
                                    ScalarType::Tuple(_) | ScalarType::Struct(_)
                                ) =>
                        {
                            layout.push(other);
                        }
                        other => {
                            return Err(unsupported(format!(
                                "MakeClosure env field {position} is {other:?}; the closure environment boundary covers Int, Bool, Float, String, Vec, Dict, Tuple and Struct"
                            )));
                        }
                    }
                }
                // 隐藏 env ABI 只有一套布局：同一闭包目标的所有创建点必须逐位一致。
                if let Some(recorded) = closure_envs.get(func) {
                    if recorded != &layout {
                        return Err(unsupported(format!(
                            "MakeClosure target {func:?} has env layout {layout:?} here but {recorded:?} at an earlier creation site; a closure function has exactly one environment layout"
                        )));
                    }
                } else {
                    closure_envs.insert(func.clone(), layout);
                }
                write(dst, ScalarType::Closure, &mut result, globals)?;
            }
            Instruction::CallDyn {
                dst, func, args, ..
            } => {
                // 被调值必须是函数值；签名从它的 `MonoType::Fn` 取（IR 类型事实）。
                let Operand::Value(id) = func else {
                    return Err(unsupported(format!(
                        "CallDyn on a non-value function operand {func:?}"
                    )));
                };
                let mono = result.value_mono(*id)?.clone();
                let Some((params, returns)) =
                    fn_signature_with_types(&mono, struct_shapes, enum_layouts)
                        .map_err(|e| unsupported(e.to_string()))?
                else {
                    return Err(unsupported(format!(
                        "CallDyn callee ValueId({}) has non-function type {mono:?}",
                        id.0
                    )));
                };
                let arg_types = args
                    .iter()
                    .map(|arg| read(arg, &result))
                    .collect::<Result<Vec<_>>>()?;
                if arg_types != params {
                    return Err(unsupported(format!(
                        "CallDyn ValueId({}) expects {params:?}, got {arg_types:?}",
                        id.0
                    )));
                }
                if let Some(dst) = dst {
                    write(dst, returns, &mut result, globals)?;
                }
            }
            Instruction::LoadUpvalue {
                dst, upvalue_idx, ..
            } => {
                // 只读取值：env 布局由创建点给出，越界即没有类型证据，带位置拒绝。
                let ty = frame_env.get(*upvalue_idx).copied().ok_or_else(|| {
                    unsupported(format!(
                        "LoadUpvalue({upvalue_idx}) is outside this closure's environment ({} field(s))",
                        frame_env.len()
                    ))
                })?;
                // 值表里 `LoadUpvalue` 的结果类型落在 lower 前向推导的覆盖面之外（显式未知）。
                // 「用 env 布局把它补进值表」等于替生产端猜类型，本片不这么做：带位置拒绝。
                if let Operand::Value(id) = dst {
                    if result.is_explicit_unknown_value(*id)? {
                        return Err(unsupported(format!(
                            "LoadUpvalue({upvalue_idx}) writes ValueId({}), whose ValueInfo type is explicitly unknown; rewriting value-table types from the environment layout is outside the AOT support set",
                            id.0
                        )));
                    }
                }
                write(dst, ty, &mut result, globals)?;
            }
            Instruction::StoreUpvalue { .. } => {
                // curry 的环境是**只读**的：写入需要可变捕获语义，本片不猜。
                return Err(unsupported(
                    "StoreUpvalue is outside the native AOT support set: the closure environment is read-only (curry captures values)"
                        .to_string(),
                ));
            }
            Instruction::CloseUpvalue { .. } => {
                // AOT 的 env 是堆上的值拷贝，没有要关闭的栈槽。
                return Err(unsupported(
                    "CloseUpvalue is outside the native AOT support set: the closure environment is a heap copy and is never closed"
                        .to_string(),
                ));
            }
            Instruction::CreateVariant {
                dst,
                group,
                variant,
                payload,
                ..
            } => {
                let payload_ty = read(payload, &result)?;
                // 优先从目标值表 / 槽位提示 / 模块和类型表解析完整 EnumLayout（泛型内置
                // Option(T)/Result(T, E) 的类型实参只能从目标或槽位提示获知）。
                let layout = match dst {
                    Operand::Value(id) => match result.value_type(*id) {
                        Ok(ScalarType::Enum(layout)) => layout,
                        Ok(other) => {
                            return Err(unsupported(format!(
                                "CreateVariant {group}::{variant} writes ValueId({}) of non-Enum type {other:?}",
                                id.0
                            )));
                        }
                        Err(err) => {
                            if let Some(reason) = enum_errors.get(group) {
                                return Err(unsupported(format!(
                                    "Enum type {group:?} is outside the Phase 2 AOT slice: {reason}"
                                )));
                            }
                            if let Some(layout) = enum_layouts.get(group) {
                                *layout
                            } else {
                                return Err(unsupported(format!(
                                    "CreateVariant {group}::{variant} target ValueId({}) has unsupported Enum type: {err}",
                                    id.0
                                )));
                            }
                        }
                    },
                    Operand::Local(slot) => {
                        if let Some(ScalarType::Enum(layout)) = result.locals.get(slot).copied() {
                            layout
                        } else if let Some(hint) = container_slots.get(slot) {
                            if container_conflicts.contains(slot) {
                                return Err(unsupported(format!(
                                    "Enum local slot {slot} has conflicting type facts"
                                )));
                            }
                            match hint {
                                Ok(ScalarType::Enum(layout)) => *layout,
                                Ok(other) => {
                                    return Err(unsupported(format!(
                                        "CreateVariant {group}::{variant} targets slot {slot} typed as {other:?}, not Enum"
                                    )));
                                }
                                Err(reason) => {
                                    return Err(unsupported(format!(
                                        "Enum local slot {slot} is outside the Phase 2 AOT slice: {reason}"
                                    )));
                                }
                            }
                        } else if let Some(layout) = enum_layouts.get(group) {
                            *layout
                        } else if group == "Option" && *variant == 0 {
                            let some_payload = match payload_ty {
                                ScalarType::Void => EnumPayload::Void,
                                ScalarType::Tuple(shape) => EnumPayload::Tuple(shape),
                                ScalarType::LocalShared(payload) => {
                                    EnumPayload::LocalShared(payload)
                                }
                                other => EnumPayload::Scalar(
                                    ContainerScalar::try_from(other).map_err(|()| {
                                        unsupported(format!(
                                            "Option.some payload {other:?} is outside the Phase 2 Enum slice"
                                        ))
                                    })?,
                                ),
                            };
                            EnumLayout::from_variants(&[some_payload, EnumPayload::Void])
                                .map_err(|e| unsupported(e.to_string()))?
                        } else if let Some(reason) = enum_errors.get(group) {
                            return Err(unsupported(format!(
                                "Enum type {group:?} is outside the Phase 2 AOT slice: {reason}"
                            )));
                        } else {
                            return Err(unsupported(format!(
                                "CreateVariant {group}::{variant} targeting slot {slot} has no Enum type fact"
                            )));
                        }
                    }
                    other => {
                        return Err(unsupported(format!(
                            "CreateVariant destination must be Value or Local, got {other:?}"
                        )));
                    }
                };
                let Some(expected_payload) = layout.variant(*variant as usize) else {
                    return Err(unsupported(format!(
                        "CreateVariant {group}::{variant} is out of range for Enum with {} variant(s)",
                        layout.len()
                    )));
                };
                let expected_scalar = expected_payload.as_scalar_type();
                if payload_ty != expected_scalar {
                    return Err(unsupported(format!(
                        "CreateVariant {group}::{variant} expects payload {expected_scalar:?}, got {payload_ty:?}"
                    )));
                }
                write(dst, ScalarType::Enum(layout), &mut result, globals)?;
            }
            Instruction::VariantTag {
                dst, obj, group, ..
            } => {
                let obj_ty = read(obj, &result)?;
                if !matches!(obj_ty, ScalarType::Enum(_)) {
                    return Err(unsupported(format!(
                        "VariantTag for {group:?} requires an Enum operand, got {obj_ty:?}"
                    )));
                }
                if let Operand::Value(id) = dst {
                    if result.is_explicit_unknown_value(*id)? {
                        result
                            .instruction_typed_values
                            .insert(id.0, ScalarType::Int);
                    }
                }
                write(dst, ScalarType::Int, &mut result, globals)?;
            }
            Instruction::VariantPayload {
                dst, obj, group, ..
            } => {
                let obj_ty = read(obj, &result)?;
                let ScalarType::Enum(layout) = obj_ty else {
                    return Err(unsupported(format!(
                        "VariantPayload for {group:?} requires an Enum operand, got {obj_ty:?}"
                    )));
                };
                let known_variant = known_variant_at_instr
                    .get(&index)
                    .and_then(|map| map.get(&variant_operand_key(obj)).copied());
                let (variant_index, payload_shape) = if let Some(v) = known_variant {
                    let Some(shape) = layout.variant(v as usize) else {
                        return Err(unsupported(format!(
                            "VariantPayload for {group:?} refined to out-of-range variant {v}"
                        )));
                    };
                    (v, shape)
                } else if let Some(unique) = layout.unique_non_void_variant() {
                    unique
                } else {
                    return Err(unsupported(format!(
                        "VariantPayload for {group:?} has no dominating VariantTag guard to prove active variant"
                    )));
                };
                let payload_ty = payload_shape.as_scalar_type();
                if let Operand::Value(id) = dst {
                    variant_derived_values.insert(id.0);
                    if result.is_explicit_unknown_value(*id)? {
                        result.instruction_typed_values.insert(id.0, payload_ty);
                    }
                    let use_count = value_use_counts.get(&id.0).copied().unwrap_or(0);
                    if use_count == 0 {
                        result.dead_variant_payloads.insert(id.0);
                    } else if owns_heap_object(payload_ty) && !dropped_values.contains(&id.0) {
                        if value_single_consuming_use
                            .get(&id.0)
                            .copied()
                            .unwrap_or(false)
                        {
                            result.transferred_variant_payloads.insert(id.0);
                        } else {
                            return Err(unsupported(format!(
                                "VariantPayload ValueId({}) for {group}::{variant_index} extracts owned payload {payload_ty:?} with {use_count} uses and no Drop; multi-use owned variant payloads without Drop are outside the Phase 2 slice",
                                id.0
                            )));
                        }
                    }
                }
                result.variant_payloads.insert(index, payload_shape);
                write(dst, payload_ty, &mut result, globals)?;
            }
            other => {
                return Err(unsupported(format!(
                    "instruction outside the straight-line AOT-1 subset: {other:?}"
                )))
            }
        }
        // 所有 owned SSA 定义共用同一死结果判据。借用参数/索引结果没有自己的
        // 引用；dead VariantPayload 只物化零值，三类都不得进入释放集合。
        for operand in instruction.def_operands() {
            let Operand::Value(id) = operand else {
                continue;
            };
            if result.borrowed_values.contains(&id.0)
                || result.borrowed_index_results.contains(&id.0)
                || result.dead_variant_payloads.contains(&id.0)
            {
                continue;
            }
            // 这是辅助释放登记，不是新的类型门：原指令臂允许的无 ScalarType
            // 事实值（如显式未知的死 Phi）保持原有接受/拒绝行为。
            let Ok(ty) = result.value_type(*id) else {
                continue;
            };
            if !owns_heap_object(ty) || dropped_values.contains(&id.0) {
                continue;
            }
            let use_count = value_use_counts.get(&id.0).copied().unwrap_or(0);
            if use_count == 0 {
                result.dead_owned_results.insert(id.0);
            } else if !value_other_uses.contains(&id.0) {
                let block_end = block_starts
                    .iter()
                    .copied()
                    .find(|start| *start > index)
                    .unwrap_or(instructions.len());
                if let Some(uses) = value_base_uses.get(&id.0) {
                    let scalar_field = |field| {
                        matches!(ty, ScalarType::Struct(layout)
                        if matches!(layout.field(field), Some(ContainerScalar::Int | ContainerScalar::Bool | ContainerScalar::Float)))
                    };
                    if uses.iter().all(|(at, field)| {
                        *at > index && *at < block_end && field.is_none_or(scalar_field)
                    }) {
                        if let Some((release_at, _)) = uses.last() {
                            result.dead_owned_after_access.insert(*release_at, id.0);
                        }
                    }
                }
            }
        }
        if instruction_uses_variant_derived {
            for op in instruction.def_operands() {
                if let Operand::Value(id) = op {
                    variant_derived_values.insert(id.0);
                }
            }
        }
        if matches!(
            instruction,
            Instruction::Ret { .. }
                | Instruction::Jmp { .. }
                | Instruction::JmpIf { .. }
                | Instruction::JmpIfNot { .. }
        ) {
            terminated = true;
        }
        if !matches!(instruction, Instruction::Phi { .. }) {
            seen_non_phi = true;
        }
    }
    // S4.1：被移出的容器局部槽没有 Drop(Local) 事实（所有权层把 Move 记成
    // 「源槽已移交」）。AOT 的调用 ABI 是借用，所以这份引用仍由调用方在作用域
    // 出口释放——发射层在每条 Ret 路径上补一次 release。帧前段槽是借入的引用，
    // 不在集合里。
    let frame_prefix = frame_env.len() + params.len();
    let mut implicit: Vec<usize> = result
        .locals
        .iter()
        .filter(|(slot, ty)| {
            **slot >= frame_prefix
                && owns_heap_object(**ty)
                && !result.temp_locals.contains(slot)
                && !result.local_releases.contains(slot)
        })
        .map(|(slot, _)| *slot)
        .collect();
    implicit.sort_unstable();
    result.implicit_local_releases = implicit;
    // Phase 2 B1b/B2：Perceus 末次使用所有权转移、局部槽窃取与 FBIP 独占复用分析。
    compute_perceus_optimizations(
        instructions,
        block_starts,
        frame_prefix,
        definitions,
        phi_transfers,
        &match_preinit_locals,
        &mut result,
    );
    Ok(result)
}

/// Phase 2 B1b / B2：Perceus 末次使用 RC 对消除与 FBIP 所有权转移分析。
///
/// 全部判定仅依赖当前函数已验证的 SSA 指令流、槽位类型与释放事实，绝不改变任何
/// 外部可观测语义；仅消除同块内数学上严格等价的 `retain + Drop` 对，以及可证明
/// 后续无读写的局部槽窃取，使运行期 `header->refcount == 1` 命中原地复用。
fn compute_perceus_optimizations(
    instructions: &[&Instruction],
    block_starts: &[usize],
    frame_prefix: usize,
    definitions: &HashMap<u32, String>,
    phi_transfers: &HashSet<ValueId>,
    match_preinit_locals: &HashSet<usize>,
    result: &mut FunctionAnalysis,
) {
    if instructions.is_empty() {
        return;
    }
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    if block_starts.is_empty() {
        ranges.push((0, instructions.len()));
    } else {
        for (idx, &start) in block_starts.iter().enumerate() {
            let end = block_starts
                .get(idx + 1)
                .copied()
                .unwrap_or(instructions.len());
            if start < end {
                ranges.push((start, end));
            }
        }
    }
    let mut instr_block: Vec<usize> = vec![0; instructions.len()];
    for (b_idx, &(start, end)) in ranges.iter().enumerate() {
        for slot in instr_block.iter_mut().take(end).skip(start) {
            *slot = b_idx;
        }
    }

    // 1. 收集每个 SSA 值在全函数的所有使用点 `(block_idx, flat_idx)`。
    let mut value_uses: HashMap<u32, Vec<(usize, usize)>> = HashMap::new();
    for (flat_idx, instr) in instructions.iter().enumerate() {
        let b_idx = instr_block[flat_idx];
        for op in instr.use_operands() {
            if let Operand::Value(id) = op {
                value_uses.entry(id.0).or_default().push((b_idx, flat_idx));
            }
        }
    }

    for (id, sites) in &value_uses {
        if sites.len() != 2 || sites[0].0 != sites[1].0 || sites[0].1 >= sites[1].1 {
            continue;
        }
        let Ok(ty) = result.value_type(ValueId(*id)) else {
            continue;
        };
        if !owns_heap_object(ty) {
            continue;
        }
        if result.borrowed_index_results.contains(id)
            || phi_transfers.contains(&ValueId(*id))
            || result.transferred_variant_payloads.contains(id)
            || result.dead_variant_payloads.contains(id)
        {
            continue;
        }
        let use_idx = sites[0].1;
        let drop_idx = sites[1].1;
        let Instruction::Drop {
            src: Operand::Value(drop_id),
            ..
        } = instructions[drop_idx]
        else {
            continue;
        };
        if drop_id.0 != *id {
            continue;
        }
        match instructions[use_idx] {
            Instruction::Move { dst, src, .. }
            | Instruction::Store { dst, src, .. }
            | Instruction::Load { dst, src, .. }
                if matches!(dst, Operand::Local(_) | Operand::Value(_))
                    && matches!(src, Operand::Value(v) if v.0 == *id) =>
            {
                result.perceus_last_use_transfers.insert(*id);
            }
            Instruction::NewTuple { items, .. }
                if ty == ScalarType::String
                    && items
                        .iter()
                        .filter(|item| matches!(item, Operand::Value(v) if v.0 == *id))
                        .count()
                        == 1 =>
            {
                result.perceus_last_use_transfers.insert(*id);
            }
            Instruction::CreateVariant {
                payload: Operand::Value(v),
                ..
            } if v.0 == *id => {
                result.perceus_last_use_transfers.insert(*id);
            }
            Instruction::StoreIndex {
                dst, index, src, ..
            } if ty == ScalarType::String
                && matches!(src, Operand::Value(v) if v.0 == *id)
                && !matches!(dst, Operand::Value(v) if v.0 == *id)
                && !matches!(index, Operand::Value(v) if v.0 == *id)
                && matches!(
                    match dst {
                        Operand::Local(s) => result.locals.get(s).copied(),
                        Operand::Value(v) => result.value_type(*v).ok(),
                        _ => None,
                    },
                    Some(ScalarType::Vec(ContainerScalar::String))
                ) =>
            {
                result.perceus_last_use_transfers.insert(*id);
            }
            Instruction::Add { lhs, rhs, .. }
                if ty == ScalarType::String
                    && matches!(lhs, Operand::Value(v) if v.0 == *id)
                    && !matches!(rhs, Operand::Value(v) if v.0 == *id) =>
            {
                result.fbip_str_concat_lhs.insert(*id);
            }
            Instruction::Call {
                func: Operand::Const(ConstValue::String(name)),
                def,
                args,
                ..
            } if matches!(ty, ScalarType::Vec(_)) => {
                let resolved = def.and_then(|d| definitions.get(&d.0)).unwrap_or(name);
                if matches!(
                    std_list_op(resolved),
                    Some(StdListOp::Append | StdListOp::Set | StdListOp::Pop)
                ) && matches!(args.first(), Some(Operand::Value(v)) if v.0 == *id)
                    && !args[1..]
                        .iter()
                        .any(|arg| matches!(arg, Operand::Value(v) if v.0 == *id))
                {
                    result.fbip_vec_call_args.insert(*id);
                }
            }
            _ => {}
        }
    }

    // 2. 局部槽 Perceus 窃取：
    //    (A) 非帧前段、无 Drop(Local)（位于 implicit_local_releases）、全函数仅 1 读 1 写且同块先写后读；
    //    (B) 同块内 `Load v <- %slot` 之后紧邻下一次对该槽的覆写，中间既不读该槽也不 Drop 该槽。
    let mut local_reads: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    let mut local_writes: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    let mut arg_written_locals: HashSet<usize> = HashSet::new();
    for (flat_idx, instr) in instructions.iter().enumerate() {
        let b_idx = instr_block[flat_idx];
        if let Instruction::Load {
            dst: Operand::Local(slot),
            src: Operand::Arg(_),
            ..
        }
        | Instruction::Move {
            dst: Operand::Local(slot),
            src: Operand::Arg(_),
            ..
        }
        | Instruction::Store {
            dst: Operand::Local(slot),
            src: Operand::Arg(_),
            ..
        } = instr
        {
            arg_written_locals.insert(*slot);
        }
        for op in instr.use_operands() {
            if let Operand::Local(slot) = op {
                local_reads
                    .entry(*slot)
                    .or_default()
                    .push((b_idx, flat_idx));
            }
        }
        // `Load %slot <- void` 是 match 预初始化哨兵，不计入正式写。
        let is_void_preinit = matches!(
            instr,
            Instruction::Load {
                dst: Operand::Local(s),
                src: Operand::Const(ConstValue::Void),
                ..
            } if match_preinit_locals.contains(s)
        );
        if !is_void_preinit {
            for op in instr.def_operands() {
                if let Operand::Local(slot) = op {
                    local_writes
                        .entry(*slot)
                        .or_default()
                        .push((b_idx, flat_idx));
                }
            }
        }
    }

    for &(start, end) in &ranges {
        for i in start..end {
            let Instruction::Load {
                dst: Operand::Value(loaded_id),
                src: Operand::Local(slot),
                ..
            } = instructions[i]
            else {
                continue;
            };
            if *slot < frame_prefix
                || result.temp_locals.contains(slot)
                || arg_written_locals.contains(slot)
            {
                continue;
            }
            let Some(slot_ty) = result.locals.get(slot).copied() else {
                continue;
            };
            if !owns_heap_object(slot_ty) || matches!(slot_ty, ScalarType::Closure) {
                continue;
            }
            // Case A：单读单写同块且无 Drop(Local) 的被移出槽（如 `xs = [1,2]; ys = list.append(xs, 3)`）。
            let case_a = !result.local_releases.contains(slot)
                && local_reads.get(slot).is_some_and(|r| r.len() == 1)
                && local_writes
                    .get(slot)
                    .is_some_and(|w| w.len() == 1 && w[0].0 == instr_block[i] && w[0].1 < i);
            if case_a {
                result.perceus_local_steals.insert(i);
                continue;
            }
            // Case B：同块读后覆写（如循环体 `xs = list.append(xs, i)` 或 `s = s + "x"`）。
            let mut case_b = false;
            for instr in instructions.iter().take(end).skip(i + 1) {
                // 装载出来的句柄若在下一次槽覆写前自己已经被 Drop（如 `d["k"]`
                // 读取用的临时接收者），它不承接槽的旧引用，不能窃取清零。
                if matches!(
                    instr,
                    Instruction::Drop { src: Operand::Value(id), .. } if *id == *loaded_id
                ) {
                    break;
                }
                let reads_slot = instr
                    .use_operands()
                    .iter()
                    .any(|op| matches!(op, Operand::Local(s) if s == slot));
                if reads_slot {
                    break;
                }
                let writes_slot = instr
                    .def_operands()
                    .iter()
                    .any(|op| matches!(op, Operand::Local(s) if s == slot));
                if writes_slot {
                    case_b = true;
                    break;
                }
            }
            if case_b {
                result.perceus_local_steals.insert(i);
            }
        }
    }

    // 3. 收集可能发生覆写的非帧前段 owned 局部槽：入口块零初始化，每次覆写前先释放旧值，
    //    防止循环/分支内重赋 `mut` String/Vec/Dict/Tuple/Enum/堆 Struct/Closure 造成堆泄漏。
    for (slot, writes) in &local_writes {
        if *slot < frame_prefix
            || result.temp_locals.contains(slot)
            || arg_written_locals.contains(slot)
        {
            continue;
        }
        let Some(slot_ty) = result.locals.get(slot).copied() else {
            continue;
        };
        if !owns_heap_object(slot_ty) {
            continue;
        }
        let may_overwrite = writes.len() > 1 || writes.iter().any(|(b_idx, _)| *b_idx != 0);
        if may_overwrite {
            result.owned_overwrite_release_locals.insert(*slot);
        }
    }
}

/// Phi 单用 incoming 的所有权转移事实（S3.5）。
///
/// 集合里是满足全部守卫的 `String` / `Vec` / `Dict` 型 SSA 值。发射层对命中的 Phi 边
/// 跳过 R2 的边 retain：该值持有的那一份引用直接转移给 Phi，而不是「边再
/// retain 一次、源值在函数内却没有任何释放点」。
///
/// 守卫（任一不满足都不入集合）：
///
/// 1. 值类型是带对象头的 `String`、`Vec` 或 `Dict`（`Closure` 与其它类型不纳入；
///    S4.1/S4.2 把容器句柄纳入同一转移规则）；
/// 2. 全函数对该值恰好一次使用（`Instruction::use_operands` 的全部出现，含
///    `Drop`、`Ret`、调用实参与 Phi incoming）；
/// 3. 这次使用是某条 `Phi` 的 incoming，且 incoming 的前驱块就是值的定义块
///    （`ValueInfo.defining_block` 与实际定义指令所在块一致）；
/// 4. 定义块只有唯一后继，且后继就是 Phi 所在块；这条边是无条件边——定义块
///    以 `Jmp` 指向后继块首，或按布局落入布局上的下一块（lower 的 else 臂
///    就是后者：块尾没有 `Jmp` 指令）；
/// 5. Phi 位于该后继块内。
///
/// 未命中时发射层保持 R2 原语义（边 retain），源值的引用仍有释放点。
#[cfg(test)]
pub(super) fn phi_transfers(
    blocks: &[BasicBlock],
    values: &[ValueInfo],
) -> HashSet<ValueId> {
    let empty = HashMap::new();
    phi_transfers_with_enums(blocks, values, &empty)
}

fn phi_transfers_with_enums(
    blocks: &[BasicBlock],
    values: &[ValueInfo],
    enum_layouts: &HashMap<String, EnumLayout>,
) -> HashSet<ValueId> {
    let mut block_index: HashMap<usize, usize> = HashMap::with_capacity(blocks.len());
    let mut flat_start: Vec<usize> = Vec::with_capacity(blocks.len());
    let mut next_start = 0usize;
    for (index, block) in blocks.iter().enumerate() {
        block_index.insert(block.label, index);
        flat_start.push(next_start);
        next_start += block.instructions.len();
    }

    // 定义点与使用点都从真实指令流取：与 `verify_ssa` 的 def/use 面同源。
    // 一个值有多个定义点（非 SSA 形态）时记成 `None`，保守地不转移。
    let mut definition: HashMap<u32, Option<usize>> = HashMap::new();
    let mut uses: HashMap<u32, Vec<(usize, usize)>> = HashMap::new();
    for (block_index, block) in blocks.iter().enumerate() {
        for (instruction_index, instruction) in block.instructions.iter().enumerate() {
            for operand in instruction.def_operands() {
                if let Operand::Value(id) = operand {
                    definition
                        .entry(id.0)
                        .and_modify(|entry| *entry = None)
                        .or_insert(Some(block_index));
                }
            }
            for operand in instruction.use_operands() {
                if let Operand::Value(id) = operand {
                    uses.entry(id.0)
                        .or_default()
                        .push((block_index, instruction_index));
                }
            }
        }
    }

    let mut transfers = HashSet::new();
    for (id, value) in values.iter().enumerate() {
        // 守卫 1：只有带堆所有权的 String / Vec / Dict / 含 String 元组 / 堆 Struct / 含 owned 载荷 Enum 参与本转移。
        let empty_structs = HashMap::new();
        if !scalar_type_with_types(&value.ty, &empty_structs, enum_layouts)
            .is_ok_and(|ty| owns_heap_object(ty) && !matches!(ty, ScalarType::Closure))
        {
            continue;
        }
        // 守卫 2：全函数恰好一次使用。
        let Some(unique_use) = uses.get(&(id as u32)) else {
            continue;
        };
        if unique_use.len() != 1 {
            continue;
        }
        let (phi_block, phi_instruction) = unique_use[0];
        // 守卫 3：唯一使用是这条 Phi 的 incoming，且前驱块就是定义块。
        let Instruction::Phi { incoming, .. } = &blocks[phi_block].instructions[phi_instruction]
        else {
            continue;
        };
        let Some(pred_label) = incoming.iter().find_map(|(label, operand)| {
            matches!(operand, Operand::Value(source) if source.0 == id as u32).then_some(*label)
        }) else {
            continue;
        };
        if value.defining_block != pred_label {
            continue;
        }
        let Some(&pred_block) = block_index.get(&pred_label) else {
            continue;
        };
        if definition.get(&(id as u32)) != Some(&Some(pred_block)) {
            continue;
        }
        // 守卫 4：定义块只有唯一后继，后继就是 Phi 块，且这条边是无条件边。
        if blocks[pred_block].successors.len() != 1
            || blocks[pred_block].successors[0] != blocks[phi_block].label
        {
            continue;
        }
        let unconditional_edge = match blocks[pred_block].instructions.last() {
            Some(Instruction::Jmp { target, .. }) => *target == flat_start[phi_block],
            Some(
                Instruction::JmpIf { .. } | Instruction::JmpIfNot { .. } | Instruction::Ret { .. },
            ) => false,
            // 无终结指令：按布局落入布局上的下一块。发射层为这类块补一条到
            // 布局下一块的无条件分支（见 codegen 的块尾发射），因此要求 Phi
            // 块就是布局上的下一块。
            _ => pred_block + 1 == phi_block,
        };
        if !unconditional_edge {
            continue;
        }
        transfers.insert(ValueId(id as u32));
    }
    transfers
}

fn operand_type(
    operand: &Operand,
    function: &FunctionAnalysis,
    globals: &HashMap<usize, ScalarType>,
    params: &[ScalarType],
    module: &ModuleIR,
) -> Result<ScalarType> {
    match operand {
        Operand::Const(ConstValue::Void) => Ok(ScalarType::Void),
        Operand::Const(ConstValue::Bool(_)) => Ok(ScalarType::Bool),
        Operand::Const(ConstValue::Int(_)) => Ok(ScalarType::Int),
        Operand::Const(ConstValue::Float(_)) => Ok(ScalarType::Float),
        Operand::Const(ConstValue::String(_)) => Ok(ScalarType::String),
        Operand::Local(slot) => function
            .locals
            .get(slot)
            .copied()
            .ok_or_else(|| anyhow!("local slot {slot} has no established type")),
        Operand::Value(id) => function.value_type(*id),
        Operand::Arg(index) => params
            .get(*index)
            .copied()
            .ok_or_else(|| anyhow!("argument {index} is out of bounds")),
        Operand::Global(slot) => globals.get(slot).copied().map_or_else(
            || {
                module
                    .globals
                    .iter()
                    .find(|global| global.index == *slot)
                    .ok_or_else(|| anyhow!("global slot {slot} is not declared"))
                    .and_then(|global| ScalarType::from_mono(&global.ty))
            },
            Ok,
        ),
        other => anyhow::bail!("unsupported operand {other:?}"),
    }
}

fn require_type(
    actual: ScalarType,
    expected: ScalarType,
    role: &str,
) -> Result<()> {
    if actual != expected {
        bail!("{role} must be {expected:?}, got {actual:?}");
    }
    Ok(())
}
