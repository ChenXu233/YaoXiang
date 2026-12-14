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

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use anyhow::{anyhow, bail, Result};

use crate::frontend::core::sema::MonoType;
use crate::middle::ir::ir::{
    is_explicit_unknown_type, BasicBlock, ConstValue, FunctionBody, Instruction, LocalSlot,
    ModuleIR, Operand, ValueId, ValueInfo,
};
use crate::middle::ir::verify::verify_ssa;
use crate::util::span::Span;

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
    /// `Tuple(...)` 的指针句柄（S4.3）：LLVM 形态是 `ptr`，所有权走对象头
    /// 引用计数（`owns_heap_object` 为真），拷贝共享同一份字段区。字段数
    /// 1–4，字段只收 `Int`/`Bool`/`Float`/`String`（`TupleShape` 处判定）。
    Tuple(TupleShape),
    /// `Struct` 的指针句柄（S4.5 起）：LLVM 形态是 `ptr`，所有权走对象头
    /// 引用计数（`owns_heap_object` 为真），拷贝共享同一份字段区。形状由
    /// 模块级 `StructShapeTable` 按 `StructShapeId` 驻留，字段可递归嵌套。
    Struct(StructShapeId),
    /// 函数值（批次 5.1 的非捕获闭包）：LLVM 形态是 `{ fnptr, envptr }`，
    /// 非捕获时 `envptr` 为 null。签名不在这里——调用点的参数/返回类型从
    /// `ValueInfo.ty` 的 `MonoType::Fn` 逐项核对（见 `fn_signature`）。
    Closure,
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
        }
    }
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
    fields: [ContainerScalar; 4],
    len: u8,
}

/// 结构体形状在模块表里的稳定编号（S4.6）。字段可递归引用其他形状，
/// 因此表是模块级的事实，不把字段表塞进每个 `ScalarType` 值里。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct StructShapeId(pub(super) u32);

/// 一个结构体字段的运行期形状：标量，或嵌套结构体的共享句柄。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum StructFieldShape {
    Scalar(ContainerScalar),
    Struct(StructShapeId),
}

impl StructFieldShape {
    pub(super) fn scalar(self) -> ScalarType {
        match self {
            Self::Scalar(slot) => slot.scalar(),
            Self::Struct(id) => ScalarType::Struct(id),
        }
    }
}

/// 结构体形状：任意数量的数据字段（0..N），字段可嵌套其他结构体。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct StructShape {
    fields: Vec<StructFieldShape>,
}

impl StructShape {
    pub(super) fn len(&self) -> usize {
        self.fields.len()
    }

    pub(super) fn field(
        &self,
        index: usize,
    ) -> Option<StructFieldShape> {
        self.fields.get(index).copied()
    }

    pub(super) fn fields(&self) -> impl Iterator<Item = StructFieldShape> + '_ {
        self.fields.iter().copied()
    }
}

/// 模块级形状驻留表：相同字段序列得到同一 `StructShapeId`。内部用
/// `RefCell`，因为泛型实例/嵌套字段在分析过程中按需登记，而读取方只拿
/// `Copy` 的 id 或按值克隆形状。
#[derive(Default)]
pub(super) struct StructShapeTable {
    shapes: RefCell<Vec<StructShape>>,
    interned: RefCell<HashMap<StructShape, StructShapeId>>,
}

impl StructShapeTable {
    pub(super) fn intern(
        &self,
        shape: StructShape,
    ) -> StructShapeId {
        if let Some(id) = self.interned.borrow().get(&shape) {
            return *id;
        }
        let id = StructShapeId(self.shapes.borrow().len() as u32);
        self.shapes.borrow_mut().push(shape.clone());
        self.interned.borrow_mut().insert(shape, id);
        id
    }

    pub(super) fn get(
        &self,
        id: StructShapeId,
    ) -> StructShape {
        self.shapes.borrow()[id.0 as usize].clone()
    }
}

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
        let mut fields = [ContainerScalar::Int; 4];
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

    pub(super) fn fields(self) -> std::iter::Take<std::array::IntoIter<ContainerScalar, 4>> {
        self.fields.into_iter().take(self.len())
    }
}

/// 解析类型声明字段时使用的模块事实：类型声明表、形状表与已解析的形状。
struct StructDeclResolver<'a> {
    decls: &'a HashMap<String, &'a crate::middle::ir::ir::TypeDeclBody>,
    generic_decls: &'a HashMap<String, crate::middle::ir::ir::TypeDeclBody>,
    generic_params: &'a HashMap<String, Vec<String>>,
    table: &'a StructShapeTable,
    shapes: &'a mut HashMap<String, StructShapeId>,
}

impl<'a> StructDeclResolver<'a> {
    fn decl_shape(
        &mut self,
        name: &str,
        visiting: &mut HashSet<String>,
        depth: usize,
    ) -> std::result::Result<StructShapeId, String> {
        if let Some(id) = self.shapes.get(name) {
            return Ok(*id);
        }
        if depth > 64 {
            return Err(format!(
                "Struct {name:?} exceeds the nested shape depth limit"
            ));
        }
        let body = self
            .decls
            .get(name)
            .ok_or_else(|| format!("unknown Struct field type {name:?}"))?;
        if !visiting.insert(name.to_string()) {
            return Err(format!(
                "recursive Struct {name:?} has no finite runtime layout"
            ));
        }
        let result = self.fields_shape(
            body.fields.iter().map(|field| {
                (
                    field.name.as_str(),
                    &field.ty,
                    field.quantity,
                    field.is_method,
                )
            }),
            visiting,
            depth + 1,
        );
        visiting.remove(name);
        let id = result?;
        self.shapes.insert(name.to_string(), id);
        Ok(id)
    }

    fn fields_shape<'b>(
        &mut self,
        fields: impl Iterator<Item = (&'b str, &'b MonoType, Option<crate::ast::Quantity>, bool)>,
        visiting: &mut HashSet<String>,
        depth: usize,
    ) -> std::result::Result<StructShapeId, String> {
        let mut shape = Vec::new();
        for (name, ty, quantity, is_method) in fields {
            if is_method {
                return Err(format!(
                    "field {name:?} is a method field; methods are outside the S4.6 Struct slice"
                ));
            }
            if matches!(quantity, Some(crate::ast::Quantity::Zero)) {
                continue;
            }
            shape.push(self.field_shape(name, ty, visiting, depth)?);
        }
        Ok(self.table.intern(StructShape { fields: shape }))
    }

    fn field_shape(
        &mut self,
        name: &str,
        ty: &MonoType,
        visiting: &mut HashSet<String>,
        depth: usize,
    ) -> std::result::Result<StructFieldShape, String> {
        match ty {
            MonoType::Int(64) | MonoType::Bool | MonoType::Float(64) => {
                Ok(StructFieldShape::Scalar(
                    ContainerScalar::from_mono(ty)
                        .map_err(|error| format!("field {name:?}: {error}"))?,
                ))
            }
            other if other.is_string() => Ok(StructFieldShape::Scalar(ContainerScalar::String)),
            MonoType::TypeRef(target) => Ok(StructFieldShape::Struct(
                self.decl_shape(target.bare(), visiting, depth)?,
            )),
            MonoType::Generic { name, args }
                if self.generic_decls.contains_key(name.bare()) =>
            {
                let bare = name.bare();
                let body = self
                    .generic_decls
                    .get(bare)
                    .cloned()
                    .ok_or_else(|| format!("unknown generic type {bare:?}"))?;
                let params = self
                    .generic_params
                    .get(bare)
                    .cloned()
                    .ok_or_else(|| format!("generic type {bare:?} has no type parameter names"))?;
                if params.len() != args.len() {
                    return Err(format!(
                        "generic type {bare:?} expects {} type argument(s), got {}",
                        params.len(),
                        args.len()
                    ));
                }
                let substitutions: HashMap<String, MonoType> = params
                    .iter()
                    .cloned()
                    .zip(args.iter().cloned())
                    .collect();
                let mut substituted = Vec::new();
                for field in &body.fields {
                    if field.is_method
                        || matches!(field.quantity, Some(crate::ast::Quantity::Zero))
                    {
                        continue;
                    }
                    substituted.push((
                        field.name.clone(),
                        field.ty.substitute(&substitutions),
                        field.quantity,
                        field.is_method,
                    ));
                }
                let shape = self.fields_shape(
                    substituted.iter().map(|(name, ty, quantity, is_method)| {
                        (name.as_str(), ty, *quantity, *is_method)
                    }),
                    visiting,
                    depth,
                )?;
                Ok(StructFieldShape::Struct(shape))
            }
            MonoType::Struct(st) => Ok(StructFieldShape::Struct(self.instance_shape(
                st.instantiated_fields()
                    .iter()
                    .map(|field| (field.name.as_str(), &field.ty, field.quantity, false)),
                visiting,
                depth,
            )?)),
            MonoType::Ref { inner, .. } if matches!(inner.as_ref(), MonoType::Struct(_)) => {
                self.field_shape(name, inner, visiting, depth)
            }
            other => Err(format!(
                "field {name:?} has type {other:?}; the S4.6 Struct slice covers Int, Bool, Float, String and nested Struct"
            )),
        }
    }

    fn instance_shape<'b>(
        &mut self,
        fields: impl Iterator<Item = (&'b str, &'b MonoType, Option<crate::ast::Quantity>, bool)>,
        visiting: &mut HashSet<String>,
        depth: usize,
    ) -> std::result::Result<StructShapeId, String> {
        self.fields_shape(fields, visiting, depth)
    }
}

/// 泛型类型实例的形状：声明字段按 `generic_params` → 实参的替换表代入后
/// 逐字段解析。字段类型仍只收四个标量或嵌套 Struct/泛型实例。
fn generic_instance_shape(
    name: &crate::frontend::core::types::identity::Nominal,
    args: &[MonoType],
    ctx: StructShapeContext<'_>,
    depth: usize,
) -> std::result::Result<StructShapeId, String> {
    if depth > 64 {
        return Err("generic Struct exceeds the nested shape depth limit".to_string());
    }
    let bare = name.bare();
    let body = ctx
        .generic_type_decls
        .get(bare)
        .ok_or_else(|| format!("unknown generic type {bare:?}"))?;
    let params = ctx
        .generic_type_params
        .get(bare)
        .ok_or_else(|| format!("generic type {bare:?} has no type parameter names"))?;
    if params.len() != args.len() {
        return Err(format!(
            "generic type {bare:?} expects {} type argument(s), got {}",
            params.len(),
            args.len()
        ));
    }
    let substitutions: HashMap<String, MonoType> =
        params.iter().cloned().zip(args.iter().cloned()).collect();
    let mut shape = Vec::new();
    for field in &body.fields {
        if field.is_method || matches!(field.quantity, Some(crate::ast::Quantity::Zero)) {
            continue;
        }
        let ty = field.ty.substitute(&substitutions);
        shape.push(instance_field_shape(&field.name, &ty, ctx, depth + 1)?);
    }
    Ok(ctx.table.intern(StructShape { fields: shape }))
}
/// 带模块事实的标量转换上下文：值表里的 `TypeRef` 与 `MonoType::Struct`
/// 需要模块形状表才能变成 `ScalarType::Struct`。
#[derive(Clone, Copy)]
pub(super) struct StructShapeContext<'a> {
    pub(super) table: &'a StructShapeTable,
    pub(super) shapes: &'a HashMap<String, StructShapeId>,
    pub(super) generic_type_decls: &'a HashMap<String, crate::middle::ir::ir::TypeDeclBody>,
    pub(super) generic_type_params: &'a HashMap<String, Vec<String>>,
}

/// 从 `MonoType::Struct` 取形状：字段表用 `StructType::instantiated_fields`
/// 代入泛型实参，嵌套 Struct 递归登记；同一形状由表规范化。
fn struct_shape_from_mono(
    st: &crate::frontend::core::types::mono::StructType,
    ctx: StructShapeContext<'_>,
) -> Result<StructShapeId> {
    struct_instance_shape(st, ctx, 0).map_err(|reason| anyhow!("{reason}; got {st:?}"))
}

fn struct_instance_shape(
    st: &crate::frontend::core::types::mono::StructType,
    ctx: StructShapeContext<'_>,
    depth: usize,
) -> std::result::Result<StructShapeId, String> {
    if depth > 64 {
        return Err("Struct exceeds the nested shape depth limit".to_string());
    }
    let mut shape = Vec::new();
    for field in st.instantiated_fields() {
        if field.quantity == Some(crate::ast::Quantity::Zero) {
            continue;
        }
        shape.push(instance_field_shape(
            &field.name,
            &field.ty,
            ctx,
            depth + 1,
        )?);
    }
    Ok(ctx.table.intern(StructShape { fields: shape }))
}

fn instance_field_shape(
    name: &str,
    ty: &MonoType,
    ctx: StructShapeContext<'_>,
    depth: usize,
) -> std::result::Result<StructFieldShape, String> {
    match ty {
        MonoType::Int(64) | MonoType::Bool | MonoType::Float(64) => Ok(StructFieldShape::Scalar(
            ContainerScalar::from_mono(ty).map_err(|error| format!("field {name:?}: {error}"))?,
        )),
        other if other.is_string() => Ok(StructFieldShape::Scalar(ContainerScalar::String)),
        MonoType::TypeRef(target) => ctx
            .shapes
            .get(target.bare())
            .copied()
            .map(StructFieldShape::Struct)
            .ok_or_else(|| {
                format!(
                    "field {name:?} names Struct {target:?} without a resolved shape; generic declarations need an instantiated shape context"
                )
            }),
        MonoType::Generic { name, args }
            if ctx.generic_type_decls.contains_key(name.bare()) =>
        {
            Ok(StructFieldShape::Struct(generic_instance_shape(
                name,
                args,
                ctx,
                depth + 1,
            )?))
        }
        MonoType::Struct(inner) => Ok(StructFieldShape::Struct(struct_instance_shape(
            inner,
            ctx,
            depth + 1,
        )?)),
        MonoType::Ref { inner, .. } if matches!(inner.as_ref(), MonoType::Struct(_)) => {
            instance_field_shape(name, inner, ctx, depth)
        }
        other => Err(format!(
            "field {name:?} has type {other:?}; the S4.6 Struct slice covers Int, Bool, Float, String and nested Struct"
        )),
    }
}

/// 带模块事实的标量转换：函数签名里的 `TypeRef("Point")` 不是内建标量，
/// 但模块内的类型声明已经给出 `StructShape`。只在签名/返回类型这类有模块
/// 上下文的入口使用；值表里的 TypeRef 仍按未知类型拒绝，避免静默把任意
/// 类型名当成结构体。
fn scalar_type_with_structs(
    ty: &MonoType,
    ctx: StructShapeContext<'_>,
) -> Result<ScalarType> {
    ScalarType::from_mono_with(ty, Some(ctx))
}

impl ScalarType {
    pub(super) fn from_mono(ty: &MonoType) -> Result<Self> {
        Self::from_mono_with(ty, None)
    }

    pub(super) fn from_mono_with(
        ty: &MonoType,
        ctx: Option<StructShapeContext<'_>>,
    ) -> Result<Self> {
        if let Some(ctx) = ctx {
            if let MonoType::TypeRef(name) = ty {
                if let Some(id) = ctx.shapes.get(name.bare()) {
                    return Ok(Self::Struct(*id));
                }
            }
        }
        match ty {
            MonoType::Never | MonoType::Void => Ok(Self::Void),
            MonoType::Bool => Ok(Self::Bool),
            MonoType::Int(64) => Ok(Self::Int),
            MonoType::Float(64) => Ok(Self::Float),
            // 函数值：签名里的每个参数与返回类型都必须落在支持集内，逐项校验后
            // 归一成 `Closure`（签名本身在调用点按 `MonoType::Fn` 取用）。
            MonoType::Fn {
                params,
                return_type,
                ..
            } => {
                for param in params {
                    Self::from_mono_with(param, ctx)?;
                }
                Self::from_mono_with(return_type, ctx)?;
                Ok(Self::Closure)
            }
            MonoType::Generic { name, .. } if name == "String" => Ok(Self::String),
            // 泛型类型实例（S4.6）：调用点/值表里的 `Box(Int)` 由类型声明
            // 字段表按实参代入后登记形状。
            MonoType::Generic { name, args }
                if ctx.is_some_and(|ctx| ctx.generic_type_decls.contains_key(name.bare())) =>
            {
                let ctx = ctx.expect("guard checked the context");
                Ok(Self::Struct(
                    generic_instance_shape(name, args, ctx, 0).map_err(|e| anyhow!(e))?,
                ))
            }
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
            // 结构体 S4.5/S4.6：字段形状来自 StructBody 的实例化字段，
            // 支持 Int/Bool/Float/String、嵌套 Struct 与 0 数据字段；方法字段
            // 在形状解析处拒绝。
            MonoType::Struct(st) => {
                let ctx = ctx.ok_or_else(|| {
                    anyhow!("Struct {ty:?} needs a module shape context; pass through scalar_type_with_structs")
                })?;
                Ok(Self::Struct(struct_shape_from_mono(st, ctx)?))
            }
            // 自动借用把接收者/只读参数包成 Ref：堆句柄本身是共享指针，
            // `&Vec` / `&String` / `&Struct` 与句柄同 LLVM 形态；借用语义由
            // 帧前段借槽与调用 ABI 记账。标量只接受**不可变** `&Int/Bool/Float`
            // （按值读），`&mut Int` 需要真正的间接写回，仍拒绝。
            MonoType::Ref { mutable, inner } => {
                if let Some(ctx) = ctx {
                    if let Ok(inner_ty) = Self::from_mono_with(inner, Some(ctx)) {
                        if matches!(
                            inner_ty,
                            ScalarType::Struct(_)
                                | ScalarType::Vec(_)
                                | ScalarType::Dict { .. }
                                | ScalarType::Tuple(_)
                                | ScalarType::String
                        ) || (!mutable
                            && matches!(
                                inner_ty,
                                ScalarType::Int | ScalarType::Bool | ScalarType::Float
                            ))
                        {
                            return Ok(inner_ty);
                        }
                    }
                }
                bail!(
                    "native AOT supports only heap values or immutable scalar reads through a reference; got {ty:?}"
                )
            }
            MonoType::Refined { base, .. }
            | MonoType::Literal {
                base_type: base, ..
            } => Self::from_mono_with(base, ctx),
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
        ScalarType::Vec(_)
        | ScalarType::Dict { .. }
        | ScalarType::Tuple(_)
        | ScalarType::Struct(_) => OwnedValueRule::Shared,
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

/// 实参标量到 Struct 字段形状：泛型实例构造只收四个标量或嵌套 Struct。
fn struct_field_from_scalar(ty: ScalarType) -> Option<StructFieldShape> {
    match ty {
        ScalarType::Int => Some(StructFieldShape::Scalar(ContainerScalar::Int)),
        ScalarType::Bool => Some(StructFieldShape::Scalar(ContainerScalar::Bool)),
        ScalarType::Float => Some(StructFieldShape::Scalar(ContainerScalar::Float)),
        ScalarType::String => Some(StructFieldShape::Scalar(ContainerScalar::String)),
        ScalarType::Struct(id) => Some(StructFieldShape::Struct(id)),
        _ => None,
    }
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
pub(super) fn fn_signature(ty: &MonoType) -> Result<Option<(Vec<ScalarType>, ScalarType)>> {
    let MonoType::Fn {
        params,
        return_type,
        ..
    } = ty
    else {
        return Ok(None);
    };
    let params = params
        .iter()
        .map(ScalarType::from_mono)
        .collect::<Result<Vec<_>>>()?;
    Ok(Some((params, ScalarType::from_mono(return_type)?)))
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
    /// 当前函数名：只用于把值类型错误定位到函数。
    pub(super) function_name: String,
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
    /// 只借用的字段读结果（S4.6）：值表类型显式未知、字段是堆类型（String）且
    /// 没有转移位置的 `LoadField` 结果。判据与 `borrowed_index_results` 同口径：
    /// lower 不给这类值发 `Drop(Value)`，因此读取时不 retain，消费点按借用处理。
    pub(super) borrowed_field_results: HashSet<u32>,
    /// 帧前段里的**借用参数**槽（方法 `self: &Struct` / `&mut Struct`）：读这类
    /// 槽只借用调用方的引用，不 retain；值若在返回位置交出去，由 `Ret` 补一次
    /// retain（R3 的复制口径）。
    pub(super) borrowed_frame_slots: HashSet<usize>,
    /// 从借用参数槽读出的 SSA 值：发射层跳过这些值的拷贝 retain 与 Drop 释放。
    pub(super) borrowed_values: HashSet<u32>,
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
    /// 模块内 Struct 名字 → 形状 id。值表里的 `TypeRef("Point")` 只有模块上下文
    /// 能解析成 Struct，本表随函数分析一起带到发射层。
    pub(super) struct_shapes: HashMap<String, StructShapeId>,
    /// 模块形状驻留表；`StructShapeId` 只有配上它才能还原字段。
    pub(super) struct_shape_table: Rc<StructShapeTable>,
    /// 泛型类型声明：调用点按实参类型合成实例构造。
    pub(super) generic_type_decls: HashMap<String, crate::middle::ir::ir::TypeDeclBody>,
    /// 泛型类型声明的类型参数名（与 `generic_type_decls` 同键）。
    pub(super) generic_type_params: HashMap<String, Vec<String>>,
    /// 泛型类型构造调用点 → 由实参类型合成的形状。键是调用位置与目标名。
    pub(super) generic_struct_calls: HashMap<(usize, usize, String), StructShapeId>,
    /// 未进入第一片的 Struct 类型名 → 原因。Call 臂用它把
    /// `unknown direct call target` 变成带类型/字段边界的位置诊断。
    pub(super) struct_errors: HashMap<String, String>,
    /// `Dict` 指令用到的键/值标量类型（S4.2）。
    ///
    /// 运行时入口按指针收键/值：发射层在调用前把值落到**入口块预分配**的栈槽
    /// 里再传地址。类型集合在这里一次收齐，发射层不按每次索引动态 alloca——
    /// 循环里的动态 alloca 会逐迭代增长栈。集合只收 `ContainerScalar` 的四个
    /// 标量，与 `Dict` 键/值位置的受限集合同源。
    pub(super) dict_spill_types: Vec<ContainerScalar>,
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
        let ctx = StructShapeContext {
            table: self.struct_shape_table.as_ref(),
            shapes: &self.struct_shapes,
            generic_type_decls: &self.generic_type_decls,
            generic_type_params: &self.generic_type_params,
        };
        if let MonoType::TypeRef(name) = ty {
            if let Some(shape) = self.struct_shapes.get(name.as_str()) {
                return Ok(ScalarType::Struct(*shape));
            }
        }
        ScalarType::from_mono_with(ty, Some(ctx)).map_err(|e| {
            anyhow!(
                "ValueId({}) has unsupported type {ty:?} for native AOT in {}: {e}",
                id.0,
                self.function_name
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
    /// 模块内可支持的结构体形状（S4.5 起），键是类型声明名。
    pub(super) struct_shapes: HashMap<String, StructShapeId>,
    /// 模块形状驻留表：形状 id 的唯一解码处。
    pub(super) struct_shape_table: Rc<StructShapeTable>,
    /// 泛型类型声明的字段表：调用点按实参类型合成实例构造。
    pub(super) generic_type_decls: HashMap<String, crate::middle::ir::ir::TypeDeclBody>,
    /// 泛型类型声明的类型参数名（与 `generic_type_decls` 同键）。
    pub(super) generic_type_params: HashMap<String, Vec<String>>,
    /// 模块内未支持的 Struct 类型名 → 原因。
    pub(super) struct_errors: HashMap<String, String>,
    /// 可达的类型声明对应的预生成构造器。
    pub(super) constructors: HashMap<String, ConstructorSpec>,
    pub(super) globals: HashMap<usize, ScalarType>,
    pub(super) functions: HashMap<String, FunctionAnalysis>,
    pub(super) signatures: HashMap<String, OwnedSignature>,
    pub(super) definitions: HashMap<u32, String>,
    pub(super) reachable: HashSet<String>,
}

pub(super) fn analyze_module(
    module: &ModuleIR,
    source_name: &str,
) -> Result<ModuleAnalysis> {
    verify_ssa(module).map_err(|e| anyhow!("native AOT IR verification failed: {e}"))?;
    if !module.ffi_libs.is_empty() || !module.ffi_bindings.is_empty() {
        bail!("native AOT external FFI is outside the AOT-1 capability boundary");
    }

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
    let struct_shape_table = StructShapeTable::default();
    let mut struct_shapes: HashMap<String, StructShapeId> = HashMap::new();
    let mut struct_errors: HashMap<String, String> = HashMap::new();
    let mut constructors: HashMap<String, ConstructorSpec> = HashMap::new();
    // 先扫**全部**类型声明：形状/错误是模块事实，不因类型是否可达而消失。
    // 构造器仍只给可达的类型声明预生成（第二遍）。形状在模块级驻留表里
    // 互相引用，解析失败的类型仍保留精确原因供调用点补位置。
    let decls: HashMap<String, &crate::middle::ir::ir::TypeDeclBody> = module
        .functions
        .iter()
        .filter_map(|function| match &function.body {
            FunctionBody::TypeDecl { body } => Some((function.name.clone(), body)),
            FunctionBody::Code { .. } => None,
        })
        .collect();
    let generic_type_decls: HashMap<String, crate::middle::ir::ir::TypeDeclBody> = module
        .functions
        .iter()
        .filter(|function| function.generic_params.is_some())
        .filter_map(|function| match &function.body {
            FunctionBody::TypeDecl { body } => Some((function.name.clone(), body.clone())),
            FunctionBody::Code { .. } => None,
        })
        .collect();
    let generic_type_params: HashMap<String, Vec<String>> = module
        .functions
        .iter()
        .filter_map(
            |function| match (&function.body, &function.generic_params) {
                (FunctionBody::TypeDecl { .. }, Some(params)) => {
                    Some((function.name.clone(), params.clone()))
                }
                _ => None,
            },
        )
        .collect();
    {
        let mut resolver = StructDeclResolver {
            decls: &decls,
            generic_decls: &generic_type_decls,
            generic_params: &generic_type_params,
            table: &struct_shape_table,
            shapes: &mut struct_shapes,
        };
        for name in decls.keys() {
            let mut visiting = HashSet::new();
            match resolver.decl_shape(name, &mut visiting, 0) {
                Ok(_) => {}
                Err(reason) => {
                    struct_errors.insert(name.clone(), reason);
                }
            }
        }
    }
    let struct_shape_table = Rc::new(struct_shape_table);
    for function in module
        .functions
        .iter()
        .filter(|function| reachable.contains(&function.name))
    {
        // 未特化的 std 泛型函数不建签名：调用点在 Call 臂按白名单/签名缺失
        // 带位置拒绝。特化实例（名字带实参、generic_params 已清空）已经是
        // 具体函数，签名与体都可进入 AOT 类型面。
        if function.name.starts_with("std.") && function.generic_params.is_some() {
            continue;
        }
        if let FunctionBody::TypeDecl { body } = &function.body {
            // S4.5：结构体类型声明不是普通函数；AOT 用共享 builder 预生成
            // 构造器，并把字段形状留在模块分析里。字段形状不支持的类型
            //（String/方法/泛型/超过 4 个）不注册——调用点用 struct_errors 补
            // 精确原因和位置，定义本身不因未被使用而让整个模块失败。
            let Some(shape_id) = struct_shapes.get(&function.name).copied() else {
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
            let shape = struct_shape_table.get(shape_id);
            let signature = OwnedSignature {
                params: shape.fields().map(|field| field.scalar()).collect(),
                return_type: ScalarType::Struct(shape_id),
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
        let signature = OwnedSignature {
            params: function
                .params
                .iter()
                .map(|ty| {
                    scalar_type_with_structs(
                        ty,
                        StructShapeContext {
                            table: &struct_shape_table,
                            shapes: &struct_shapes,
                            generic_type_decls: &generic_type_decls,
                            generic_type_params: &generic_type_params,
                        },
                    )
                })
                .collect::<Result<Vec<_>>>()?,
            return_type: scalar_type_with_structs(
                &function.return_type,
                StructShapeContext {
                    table: &struct_shape_table,
                    shapes: &struct_shapes,
                    generic_type_decls: &generic_type_decls,
                    generic_type_params: &generic_type_params,
                },
            )?,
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

    let mut analysis = ModuleAnalysis {
        closure_functions,
        struct_shapes: struct_shapes.clone(),
        struct_shape_table: Rc::clone(&struct_shape_table),
        generic_type_decls,
        generic_type_params,
        struct_errors,
        constructors,
        globals: HashMap::new(),
        functions: HashMap::new(),
        signatures,
        definitions,
        reachable,
    };
    for global in &module.globals {
        let ty = scalar_type_with_structs(
            &global.ty,
            StructShapeContext {
                table: &analysis.struct_shape_table,
                shapes: &analysis.struct_shapes,
                generic_type_decls: &analysis.generic_type_decls,
                generic_type_params: &analysis.generic_type_params,
            },
        )?;
        // Float 全局的类型先登记；初始化写入点由 `analyze_stream` 的
        // `Operand::Global` 分支带位置拒绝，声明但未写入的 Float 全局在
        // 模块收尾时拒绝（见下方 `module.globals` 检查）。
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
        &analysis.struct_shape_table,
        &analysis.struct_errors,
        &analysis.generic_type_decls,
        &analysis.generic_type_params,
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
            // 未特化的 std 泛型函数体不分析（其值表仍带符号类型）；特化实例
            // 已由 mono 替换成具体类型，按普通函数分析。
            if function.name.starts_with("std.") && function.generic_params.is_some() {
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
            let transfers = phi_transfers(blocks, values);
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
                &analysis.struct_shape_table,
                &analysis.struct_errors,
                &analysis.generic_type_decls,
                &analysis.generic_type_params,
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
            &analysis.struct_shape_table,
            &analysis.struct_errors,
            &analysis.generic_type_decls,
            &analysis.generic_type_params,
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
                    }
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
    struct_shapes: &HashMap<String, StructShapeId>,
    struct_shape_table: &Rc<StructShapeTable>,
    struct_errors: &HashMap<String, String>,
    generic_type_decls: &HashMap<String, crate::middle::ir::ir::TypeDeclBody>,
    generic_type_params: &HashMap<String, Vec<String>>,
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
    let mut result = FunctionAnalysis {
        function_name: function_name.to_string(),
        values: value_types.to_vec(),
        struct_shapes: struct_shapes.clone(),
        struct_shape_table: Rc::clone(struct_shape_table),
        generic_type_decls: generic_type_decls.clone(),
        generic_type_params: generic_type_params.clone(),
        struct_errors: struct_errors.clone(),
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
    // 容器槽位的元素类型事实（S4.1）：`AllocArray` 可以直接写具名槽，而指令
    // 本身不携带元素类型——元素类型从同一函数的带类型读写取（见
    // `container_slot_hints`）。冲突或元素超界保留原因，由 `AllocArray` 带
    // 自己的源码位置拒绝。
    let (container_slots, container_conflicts) =
        container_slot_hints(instructions, value_types, &module.globals);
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
    // 被显式 Drop 的 SSA 值：lower 已经承认这份值持有引用。字段读只有落在
    // 这个集合里才在读取时 retain；否则按借用读（不替它另造持有者）。
    let dropped_values: HashSet<u32> = instructions
        .iter()
        .filter_map(|instruction| match instruction {
            Instruction::Drop {
                src: Operand::Value(id),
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
        for (id, ty) in &global_value_hints {
            result.instruction_typed_values.entry(*id).or_insert(*ty);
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
                    // S4.3：lower 给 NewTuple 的 ValueInfo 常是 `Tuple(Void, Void)`
                    // 占位；形状由 `NewTuple` 指令形态给出，补在分析层副本里。
                    if matches!(ty, ScalarType::Tuple(_))
                        && result
                            .value_mono(*id)
                            .map(MonoType::is_tuple)
                            .unwrap_or(false)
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
                    // Int/Bool/String 与容器/Struct 堆句柄）：带位置拒绝，不静默按 f64 物化。
                    if ty == ScalarType::Float {
                        return Err(unsupported(format!(
                            "Float module-level global slot {slot} is outside the AOT support set"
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
        // 指令形态给出的结果类型也是类型证据：lower 对方法体等场景常把
        // SSA 结果留成显式未知，但算术/比较/字段读的结果类型由操作数决定。
        // 只在写入显式未知值时补分析层副本，不把未知类型当 Void 或默认类型。
        let write_derived = |dst: &Operand,
                             ty: ScalarType,
                             result: &mut FunctionAnalysis,
                             globals: &mut HashMap<usize, ScalarType>|
         -> Result<()> {
            if let Operand::Value(id) = dst {
                if result.is_explicit_unknown_value(*id)? {
                    result.instruction_typed_values.insert(id.0, ty);
                }
            }
            write(dst, ty, result, globals)
        };

        match instruction {
            Instruction::Move { dst, src, .. }
            | Instruction::Load { dst, src, .. }
            | Instruction::Store { dst, src, .. } => {
                let ty = read(src, &result)?;
                if let (Operand::Value(id), Operand::Local(slot)) = (dst, src) {
                    if result.borrowed_frame_slots.contains(slot) {
                        result.borrowed_values.insert(id.0);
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
                write_derived(dst, ty, &mut result, globals)?;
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
                write_derived(dst, ty, &mut result, globals)?;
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
                write_derived(dst, ty, &mut result, globals)?;
            }
            Instruction::Not { dst, src, .. } => {
                require_type(read(src, &result)?, ScalarType::Bool, "boolean operand")
                    .map_err(|e| unsupported(e.to_string()))?;
                write_derived(dst, ScalarType::Bool, &mut result, globals)?;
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
                    (ScalarType::Struct(left_shape), ScalarType::Struct(right_shape)) => {
                        left_shape == right_shape
                    }
                    _ => false,
                };
                if !supported {
                    return Err(unsupported(format!(
                        "equality requires two operands of the same supported type (Int, Bool, Float, String, Vec(T) or Tuple(...)), got {left:?} and {right:?}; dictionary equality stays outside the AOT container slices"
                    )));
                }
                write_derived(dst, ScalarType::Bool, &mut result, globals)?;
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
                write_derived(dst, ScalarType::Bool, &mut result, globals)?;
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
                write_derived(dst, ScalarType::Int, &mut result, globals)?;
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
                write_derived(dst, ScalarType::Int, &mut result, globals)?;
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
                // 泛型类型构造：monomorphizer 不特化类型声明函数，AOT 在调用点
                // 按实参类型合成实例形状（只对字段类型可被实参类型直接确定的
                // 记录/产品类型成立；函数字段、方法字段不在支持集）。
                let generic_target = def
                    .and_then(|id| definitions.get(&id.0))
                    .map_or(name.as_str(), String::as_str);
                let returned = if let Some(body) = result.generic_type_decls.get(generic_target) {
                    let field_count = body
                        .fields
                        .iter()
                        .filter(|field| {
                            !field.is_method
                                && !matches!(field.quantity, Some(crate::ast::Quantity::Zero))
                        })
                        .count();
                    if field_count != arg_types.len() {
                        return Err(unsupported(format!(
                            "generic Struct {generic_target:?} expects {field_count} data field(s), got {}; methods and witness fields are outside the S4.6 slice",
                            arg_types.len()
                        )));
                    }
                    let mut shape_fields = Vec::with_capacity(arg_types.len());
                    for ty in &arg_types {
                        let field = struct_field_from_scalar(*ty).ok_or_else(|| {
                            unsupported(format!(
                                "generic Struct {generic_target:?} field type {ty:?} is outside the S4.6 slice; the call-site instance needs Int, Bool, Float, String or nested Struct fields"
                            ))
                        })?;
                        shape_fields.push(field);
                    }
                    let shape_id = result.struct_shape_table.intern(StructShape {
                        fields: shape_fields,
                    });
                    result.generic_struct_calls.insert(
                        (
                            span.start.line,
                            span.start.column,
                            generic_target.to_string(),
                        ),
                        shape_id,
                    );
                    ScalarType::Struct(shape_id)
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
                };
                if let Some(dst) = dst {
                    write(dst, returned, &mut result, globals)?;
                }
            }
            Instruction::Ret { value, .. } => {
                if return_type == ScalarType::Void {
                    if let Some(value) = value {
                        read(value, &result)?;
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
                let mut fields = [ContainerScalar::Int; 4];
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
                        |declared| {
                            dict_slots_of(declared).map_or_else(
                                || {
                                    Err(unsupported(format!(
                                        "NewDict writes global slot {slot} of type {declared:?}; the destination is not a Dict container"
                                    )))
                                },
                                |slots| Ok(Some(slots)),
                            )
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
                let Some(shape_id) = struct_shapes.get(type_name).copied() else {
                    return Err(unsupported(format!(
                        "CreateStruct type {type_name:?} has no supported Struct shape in this module"
                    )));
                };
                let shape = result.struct_shape_table.get(shape_id);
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
                write(dst, ScalarType::Struct(shape_id), &mut result, globals)?;
            }
            Instruction::LoadField {
                dst, src, field, ..
            } => {
                // S4.5：字段索引是运行期数据索引（lower 的 resolve_field_index
                // 已按 runtime_field_index 换算）。字段类型由形状给出；lower
                // 给字段读结果的值表类型常是显式未知，补在分析层副本里。
                let container = read(src, &result)?;
                let ScalarType::Struct(shape_id) = container else {
                    return Err(unsupported(format!(
                        "LoadField requires a Struct operand; got {container:?} (Tuple/Vec/Dict fields are outside the AOT container slices)"
                    )));
                };
                let shape = result.struct_shape_table.get(shape_id);
                let Some(field_ty) = shape.field(*field) else {
                    return Err(unsupported(format!(
                        "LoadField index {field} is out of range for a {}-field Struct",
                        shape.len()
                    )));
                };
                let field_ty = field_ty.scalar();
                if let Operand::Value(id) = dst {
                    if result.is_explicit_unknown_value(*id)? {
                        result.instruction_typed_values.insert(id.0, field_ty);
                    }
                    if owns_heap_object(field_ty)
                        && !dropped_values.contains(&id.0)
                        && !transferred_values.contains(&id.0)
                        && !phi_transfers.contains(id)
                    {
                        result.borrowed_field_results.insert(id.0);
                    }
                }
                write(dst, field_ty, &mut result, globals)?;
            }
            Instruction::StoreField {
                dst, field, src, ..
            } => {
                // S4.5：字段写是原地写共享结构体；写路径的接收者允许是
                // Ref<Struct>（lower 的自动借用），from_mono 把该 Ref 透明
                // 映射成 Struct。
                let container = read(dst, &result)?;
                let ScalarType::Struct(shape_id) = container else {
                    return Err(unsupported(format!(
                        "StoreField requires a Struct destination; got {container:?}"
                    )));
                };
                let shape = result.struct_shape_table.get(shape_id);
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
                    Operand::Value(id) if result.borrowed_field_results.contains(&id.0) => {
                        return Err(unsupported(format!(
                            "Drop of ValueId({}) would release a borrowed field result; the value table has no type evidence for this LoadField result, so the IR carries no release fact for it and the read never took its own reference",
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
                let phi_type = match ScalarType::from_mono_with(
                    raw_phi_type,
                    Some(StructShapeContext {
                        table: struct_shape_table.as_ref(),
                        shapes: struct_shapes,
                        generic_type_decls,
                        generic_type_params,
                    }),
                ) {
                    Ok(ty) => ty,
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
                // 死合流（无使用点）不可观察，保留在支持集内。Void 合并值没有
                // LLVM phi 形态、不物化 undef，不在此判据内。
                if let Some(label) = unknown_incoming {
                    if phi_type != ScalarType::Void && used_values.contains(&id.0) {
                        return Err(unsupported(format!(
                            "Phi ValueId({}) merges an explicitly unknown value from predecessor {label} into a live result; AOT does not materialize the VM frame-slot default (Void) as undef for observable merge values",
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
                        // S6.2b：容器/Struct 句柄按 Shared 所有权进环境；环境析构
                        // 逐字段 release。Closure 是 TransferOnly，捕获它需要
                        // 另一套转移规则，仍不在支持集。
                        other if owns_heap_object(other) && other != ScalarType::Closure => {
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
                    fn_signature(&mono).map_err(|e| unsupported(e.to_string()))?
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
            other => {
                return Err(unsupported(format!(
                    "instruction outside the straight-line AOT-1 subset: {other:?}"
                )))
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
                && matches!(
                    ty,
                    ScalarType::Vec(_)
                        | ScalarType::Dict { .. }
                        | ScalarType::Tuple(_)
                        | ScalarType::Struct(_)
                )
                && !result.local_releases.contains(slot)
        })
        .map(|(slot, _)| *slot)
        .collect();
    implicit.sort_unstable();
    result.implicit_local_releases = implicit;
    Ok(result)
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
pub(super) fn phi_transfers(
    blocks: &[BasicBlock],
    values: &[ValueInfo],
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
        // 守卫 1：只有 String / Vec 参与本转移（闭包值沿用 R2 边 retain）。
        if !matches!(
            ScalarType::from_mono(&value.ty),
            Ok(ScalarType::String)
                | Ok(ScalarType::Vec(_))
                | Ok(ScalarType::Dict { .. })
                | Ok(ScalarType::Tuple(_))
                | Ok(ScalarType::Struct(_))
        ) {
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
