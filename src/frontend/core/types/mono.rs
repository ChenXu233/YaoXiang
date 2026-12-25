//! 单态类型定义
//!
//! 实现具体类型：
//! - MonoType: 单态类型（具体类型）
//! - StructType: 结构体类型
//! - EnumType: 枚举类型
//! - UniverseLevel: RFC-010 类型宇宙层级

use crate::ast;
use crate::frontend::core::types::const_data::{ConstExpr, ConstValue, ConstVarDef};
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::var::TypeVar;
use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// RFC-010: 类型宇宙层级
///
/// 使用字符串存储层级，以表示层级可以无穷无尽。
/// 编译器内部维护宇宙层级：
/// - "0" = Type0: 日常类型（Int, Float, Point 等）
/// - "1" = Type1: 类型构造器（List, Maybe 等）
/// - "2"+ = Type2+: 高阶构造器
///
/// 用户永远不会看到这些数字，只看见 `: Type`。
/// 编译器自动处理 Type0、Type1、Type2... 的区分，对用户透明。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UniverseLevel {
    /// 层级值，使用字符串存储以支持理论上无穷的层级
    pub level: String,
}

impl UniverseLevel {
    /// 创建 Type0 层级（日常类型）
    pub fn type0() -> Self {
        Self {
            level: "0".to_string(),
        }
    }

    /// 创建 Type1 层级（类型构造器）
    pub fn type1() -> Self {
        Self {
            level: "1".to_string(),
        }
    }

    /// 创建指定层级
    pub fn new(level: impl Into<String>) -> Self {
        Self {
            level: level.into(),
        }
    }

    /// 获取下一个层级（level + 1）
    pub fn succ(&self) -> Self {
        // 将字符串解析为大整数并加一
        // 使用字符串算术以支持任意大层级
        let level_str = &self.level;
        let next = increment_level_string(level_str);
        Self { level: next }
    }

    /// 检查是否是 Type0
    pub fn is_type0(&self) -> bool {
        self.level == "0"
    }

    /// 检查是否是 Type1
    pub fn is_type1(&self) -> bool {
        self.level == "1"
    }

    /// 比较两个层级的大小
    pub fn cmp_level(
        &self,
        other: &Self,
    ) -> std::cmp::Ordering {
        let a = &self.level;
        let b = &other.level;
        // 先比较长度（位数多的更大），再字典序比较
        match a.len().cmp(&b.len()) {
            std::cmp::Ordering::Equal => a.cmp(b),
            ord => ord,
        }
    }
    /// 层级转为 usize（用于比较）
    pub fn as_usize(&self) -> usize {
        self.level.parse::<usize>().unwrap_or(0)
    }

    /// 是否小于等于另一个层级
    /// Typeₙ <: Typeₘ 当且仅当 n ≤ m
    pub fn le(
        &self,
        other: &UniverseLevel,
    ) -> bool {
        self.as_usize() <= other.as_usize()
    }

    /// 取两个层级的最大值
    pub fn max<'a>(
        a: &'a UniverseLevel,
        b: &'a UniverseLevel,
    ) -> &'a UniverseLevel {
        if a.as_usize() >= b.as_usize() {
            a
        } else {
            b
        }
    }
}

impl fmt::Display for UniverseLevel {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        write!(f, "Type{}", self.level)
    }
}

/// 字符串形式的大整数加一
fn increment_level_string(s: &str) -> String {
    let mut digits: Vec<u8> = s.bytes().map(|b| b - b'0').collect();
    let mut carry = 1u8;
    for d in digits.iter_mut().rev() {
        let sum = *d + carry;
        *d = sum % 10;
        carry = sum / 10;
        if carry == 0 {
            break;
        }
    }
    if carry > 0 {
        digits.insert(0, carry);
    }
    digits.into_iter().map(|d| (d + b'0') as char).collect()
}

/// 类型绑定的状态（union-find 结构）
///
/// 使用 union-find 模式实现类型变量的绑定和查找
#[derive(Debug, Clone)]
pub enum TypeBinding {
    /// 未绑定，可接受任何类型
    Unbound,
    /// 已绑定到具体类型
    Bound(MonoType),
    /// 链接到另一个类型变量（用于路径压缩）
    Link(TypeVar),
}

/// 依赖函数参数：名字 + 类型标注
///
/// 类型标注可引用前面已声明的参数名。例：
/// `(a: Int, b: Refined { base: Int, constraint: BinOp { op: Gt, left: NamedVar("b"), right: Lit(Int(0)) } })`
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DepParam {
    pub name: String,
    pub ty: MonoType,
}

/// 单态类型（具体类型）
///
/// 不包含类型变量的具体类型，用于类型检查的最终结果
///
/// 注：`Clone` 为手写实现（栈安全，见 `impl Clone for MonoType`）——不再派生。
#[derive(Debug, PartialEq, Eq, Hash)]
pub enum MonoType {
    /// 空类型
    /// 底部类型（爆炸原理：Never <: T 对所有 T 成立）
    Never,
    Void,
    /// 布尔类型
    Bool,
    /// 整数类型（宽度）
    Int(usize),
    /// 浮点类型（宽度）
    Float(usize),
    /// 字符类型
    Char,
    /// 结构体类型
    Struct(StructType),
    /// 枚举类型
    Enum(EnumType),
    /// 函数类型
    Fn {
        /// 参数类型列表
        params: Vec<MonoType>,
        /// 返回类型
        return_type: Box<MonoType>,
    },
    /// 类型变量（推断中）
    TypeVar(TypeVar),
    /// 类型引用（如自定义类型名）
    TypeRef(Nominal),
    /// 泛型实例化类型，如 Option(Int), List(String)
    /// 与 TypeRef 的区别：TypeRef 是未解析的名称，Generic 携带结构化的类型参数
    Generic {
        /// 泛型类型名（如 "Option", "List"）
        name: Nominal,
        /// 类型参数（如 [Int(64)] 对应 Option(Int)）
        args: Vec<MonoType>,
    },
    /// 联合类型 `T1 | T2`
    Union(Vec<MonoType>),
    /// 交集类型 `T1 & T2`
    Intersection(Vec<MonoType>),
    /// 借用引用类型：`&T`（不可变）或 `&mut T`（可变）
    /// 编译期零大小类型 — 无运行时表示
    Ref {
        /// 是否可变引用
        mutable: bool,
        /// 被引用的内部类型
        inner: Box<MonoType>,
    },
    /// 关联类型访问（如 T::Item）
    AssocType {
        /// 宿主类型
        host_type: Box<MonoType>,
        /// 关联类型名称
        assoc_name: String,
        /// 关联类型参数（如果有关联类型也是泛型的）
        assoc_args: Vec<MonoType>,
    },
    /// RFC-010: 元类型 `Type`
    /// 表示一个值是类型本身
    /// universe_level 表示类型宇宙层级（用户不可见，编译器自动管理）
    /// 支持无限层级：`Type[Type[T]]` → Type2, `Type[Type[Type[T]]]` → Type3, etc.
    MetaType {
        /// 类型宇宙层级
        universe_level: UniverseLevel,
        /// 泛型参数（`Type[T]` 中的 T，可以是嵌套的 MetaType）
        /// e.g., `Type[Type[T]]` 的 type_params = `MetaType { type_params: T }`
        type_params: Vec<MonoType>,
    },
    /// 字面量类型（编译期常量值作为类型）
    /// 用于 Const 泛型，如 "5" 表示值 5 的字面量类型
    Literal {
        /// 字面量名称（标识符）
        name: String,
        /// 基础类型（如 Int）
        base_type: Box<MonoType>,
        /// 对应的 ConstValue
        value: ConstValue,
    },

    /// 精化类型：基类型 + 编译期谓词约束
    ///
    /// 例：Positive(b) 正格化后 → Refined { base: Int, constraint: b > 0 }
    /// 运行时擦除为 base，编译期由证明管道验证 constraint
    Refined {
        base: Box<MonoType>,
        constraint: ConstExpr,
    },

    /// 依赖函数类型：参数的类型标注可引用之前声明的参数名
    ///
    /// 与 Fn 的区别：DepFn 的参数类型可形成依赖链（后面的参数类型可引用前面的参数名）
    DepFn {
        params: Vec<DepParam>,
        return_type: Box<MonoType>,
    },

    /// LibraryRef 是 Native.c("lib") 返回值的编译期类型。
    /// 运行时不存在——仅用于类型推断和编译期求值触发。
    /// 编译器知道它可调用：(sym: String) -> ExternRef
    LibraryRef {
        mechanism: String,
        lib: String,
    },

    /// ExternRef 是 lib("sym") 求值后得到的 FFI 绑定描述类型。
    /// 当它出现在绑定 RHS 时，代码生成器按 LHS 类型决定语义：
    ///   LHS: Type        → 不透明句柄类型
    ///   LHS: 函数签名    → FFI 函数绑定
    ExternRef {
        mechanism: String,
        lib: String,
        symbol: String,
    },
}

impl Clone for MonoType {
    /// **栈安全克隆**—— / issue #447。
    ///
    /// 派生 `Clone` 的原生栈用量随类型嵌套深度线性增长（实测 `Generic`
    /// （`Vec(T)`）链约 400 字节/层）。病态泛型递归 `f(x) = f([x])` 的实参类型
    /// 每层加一层嵌套，且每层特化都要深拷贝若干次——单态化深度闸抬到 5000 后
    /// 这条路径先于闸门耗尽 1 MiB 主线程栈（0xC00000FD），使闸门诊断 E3005
    /// 不可达。
    ///
    /// 实现：浅层（< `DEEP_CLONE_SWITCH`）走与原派生等价的逐层递归（热路径
    /// 零额外分配），超过阈值切 `clone_deep` 工作列表——原生栈用量与嵌套深度
    /// 无关。阈值内的递归结构（`Struct`/`Enum` 载荷等）仍由各字段的 `Clone`
    /// 处理。
    fn clone(&self) -> Self {
        clone_at_depth(self, 0)
    }
}

/// 深度阈值：到此切换工作列表（32 层 × 约 400 字节 ≈ 13 KiB，远小于栈预算）
const DEEP_CLONE_SWITCH: usize = 32;

/// 深度感知克隆：`depth` 为当前 `MonoType` 嵌套层数。
fn clone_at_depth(
    ty: &MonoType,
    depth: usize,
) -> MonoType {
    if depth >= DEEP_CLONE_SWITCH {
        return ty.clone_deep();
    }
    let d = depth + 1;
    match ty {
        MonoType::Never => MonoType::Never,
        MonoType::Void => MonoType::Void,
        MonoType::Bool => MonoType::Bool,
        MonoType::Int(n) => MonoType::Int(*n),
        MonoType::Float(n) => MonoType::Float(*n),
        MonoType::Char => MonoType::Char,
        MonoType::Struct(s) => MonoType::Struct(s.clone()),
        MonoType::Enum(e) => MonoType::Enum(e.clone()),
        MonoType::Fn {
            params,
            return_type,
        } => MonoType::Fn {
            params: params.iter().map(|t| clone_at_depth(t, d)).collect(),
            return_type: Box::new(clone_at_depth(return_type, d)),
        },
        MonoType::TypeVar(v) => MonoType::TypeVar(*v),
        MonoType::TypeRef(name) => MonoType::TypeRef(name.clone()),
        MonoType::Generic { name, args } => MonoType::Generic {
            name: name.clone(),
            args: args.iter().map(|t| clone_at_depth(t, d)).collect(),
        },
        MonoType::Union(types) => {
            MonoType::Union(types.iter().map(|t| clone_at_depth(t, d)).collect())
        }
        MonoType::Intersection(types) => {
            MonoType::Intersection(types.iter().map(|t| clone_at_depth(t, d)).collect())
        }
        MonoType::Ref { mutable, inner } => MonoType::Ref {
            mutable: *mutable,
            inner: Box::new(clone_at_depth(inner, d)),
        },
        MonoType::AssocType {
            host_type,
            assoc_name,
            assoc_args,
        } => MonoType::AssocType {
            host_type: Box::new(clone_at_depth(host_type, d)),
            assoc_name: assoc_name.clone(),
            assoc_args: assoc_args.iter().map(|t| clone_at_depth(t, d)).collect(),
        },
        MonoType::MetaType {
            universe_level,
            type_params,
        } => MonoType::MetaType {
            universe_level: universe_level.clone(),
            type_params: type_params.iter().map(|t| clone_at_depth(t, d)).collect(),
        },
        MonoType::Literal {
            name,
            base_type,
            value,
        } => MonoType::Literal {
            name: name.clone(),
            base_type: Box::new(clone_at_depth(base_type, d)),
            value: value.clone(),
        },
        MonoType::Refined { base, constraint } => MonoType::Refined {
            base: Box::new(clone_at_depth(base, d)),
            constraint: constraint.clone(),
        },
        MonoType::DepFn {
            params,
            return_type,
        } => MonoType::DepFn {
            params: params
                .iter()
                .map(|p| DepParam {
                    name: p.name.clone(),
                    ty: clone_at_depth(&p.ty, d),
                })
                .collect(),
            return_type: Box::new(clone_at_depth(return_type, d)),
        },
        MonoType::LibraryRef { mechanism, lib } => MonoType::LibraryRef {
            mechanism: mechanism.clone(),
            lib: lib.clone(),
        },
        MonoType::ExternRef {
            mechanism,
            lib,
            symbol,
        } => MonoType::ExternRef {
            mechanism: mechanism.clone(),
            lib: lib.clone(),
            symbol: symbol.clone(),
        },
    }
}

impl MonoType {
    /// 常量值 → 字面量类型（**类型位的唯一派生**：项归一化成功后据此落类型）。
    ///
    /// `name` 口径 = `ConstValue` 的 `Display`（`42` / `true` / `1.5`），与 6.8.5-1
    /// 以来的特化名与快照逐字一致；非标量值（库引用 / 外部引用）没有字面量类型，
    /// 返回 `None`（不得用基类型顶替）。
    pub fn literal_of_value(
        value: &crate::frontend::core::types::const_data::ConstValue
    ) -> Option<MonoType> {
        let base_type = match value {
            crate::frontend::core::types::const_data::ConstValue::Int(_) => MonoType::Int(64),
            crate::frontend::core::types::const_data::ConstValue::Bool(_) => MonoType::Bool,
            crate::frontend::core::types::const_data::ConstValue::Float(_) => MonoType::Float(64),
            _ => return None,
        };
        Some(MonoType::Literal {
            name: format!("{value}"),
            base_type: Box::new(base_type),
            value: value.clone(),
        })
    }
    /// 判断是否为指定名称的泛型类型
    pub fn is_generic_named(
        &self,
        name: &str,
    ) -> bool {
        matches!(self, MonoType::Generic { name: n, .. } if n == name)
    }
    /// 内建**运行时长度缓冲**：`Vec(T)`。D8-B 之前这个角色叫 `List`。
    ///
    /// 名字分层：内置层的可增长列表只有 `Vec(T)`（运行时长度的原始缓冲），
    /// 定长形态是 `Array(T, N)`。`std/list.yx` 自 22a67d93 起整体以
    /// `Vec(T)` 为底座（"Vec(T) 即列表"），不再定义 `List` 记录。
    /// 因此 `[1,2,3]` 字面量的类型是 `Vec(Int)`，可直接传给库函数。
    pub fn is_list(&self) -> bool {
        self.is_generic_named("Vec")
    }

    /// 源面容器名的**落点归一**（#403）：源名 `List` 进类型域即落 `Vec` 面。
    ///
    /// SPEC syntax.md §1.6.4 与 type-system.md §4.1.1 关键规则同口径：
    /// 「裸字面量与 `List(T)` 注解落可增长列表」——当前架构里可增长列表就是
    /// `Vec(T)`（见 [`Self::is_list`]）。若放行 `Generic{"List"}` 进类型域，
    /// 它没有任何 unify 对象：字面量、构造器、std.list 全部产 `Vec` 面，
    /// `v: List(Int) = [1,2]`、`v: List(Int) = []` 与对 List 标注值做 for
    /// 迭代都被 E1002 假拒绝（修前合法程序假拒绝 = 旧行为非成功，语义修正分流 C 类，
    /// #556/#538 同族判据）。
    ///
    /// 判据单源：源名进类型域的门共四处——AST 注解（[`From<ast::Type>`]）、
    /// 调用点显式类型实参（`type_arg_of_expr`，typecheck 侧）、native 签名串
    /// 解析（`parse_type_str_with_generics`）、L3 IR 视图提取（`lower/query.rs`
    /// 的 `type_arg_of_expr_ir`）——穷尽扫描动态名 `MonoType::Generic` 构造
    /// 以这四处为全口径，四处都调本函数，不各写一份映射。
    ///
    /// 注意：这是**源名**归一，不是类型域内的名字重写——替换/传播走
    /// `Substituter` 等既有通道，`Generic{"List"}` 在**幽灵面口径**（经上述
    /// 各门进类型域的源名）下不再新生，既有按名特判的 List 臂在该口径下
    /// 不可达，保持原样不动。user-List 遮挡形态下值面仍可达：用户自定义
    /// `List` 和类型时，`call` 侧 sum_types 守卫链按和类型名直造值面
    /// `Generic{"List"}`（`inference/expressions/call` 的类型实参应用臂，
    /// 不经本归一），按名特判臂会把用户容器误判为内建 List 臂——修前既有
    /// 歧义，非 #403 引入，备案不修。
    pub(crate) fn source_container_face(name: &str) -> String {
        if name == "List" {
            "Vec".to_string()
        } else {
            name.to_string()
        }
    }
    pub fn is_dict(&self) -> bool {
        self.is_generic_named("Dict")
    }
    pub fn is_set(&self) -> bool {
        self.is_generic_named("Set")
    }
    pub fn is_option(&self) -> bool {
        self.is_generic_named("Option")
    }
    pub fn is_result(&self) -> bool {
        self.is_generic_named("Result")
    }
    pub fn is_tuple(&self) -> bool {
        self.is_generic_named("Tuple")
    }
    pub fn is_string(&self) -> bool {
        self.is_generic_named("String")
    }
    pub fn is_bytes(&self) -> bool {
        self.is_generic_named("Bytes")
    }
    pub fn is_array(&self) -> bool {
        self.is_generic_named("Array")
    }
    /// RFC-011 容器命名分层：`Vec(T)` 是运行时长度的原始缓冲原语，
    /// 与 `List(T)`（标准库类型）、`Array(T, N)`（定长）区分。
    pub fn is_vec(&self) -> bool {
        self.is_generic_named("Vec")
    }
    pub fn is_arc(&self) -> bool {
        self.is_generic_named("Arc")
    }
    pub fn is_weak(&self) -> bool {
        self.is_generic_named("Weak")
    }
    pub fn is_range(&self) -> bool {
        self.is_generic_named("Range")
    }

    /// 容器注解的**长度槽**：依赖类型里「元素个数」那一颗，不是元素类型。
    ///
    /// `Vec(3)` / `Array(Int, 3)` 里的字面量实参是**长度**。它与值槽
    /// （`n: N` 这类单值类型位，由 `sema::inference` 的期望传播消费）是两套判据：
    /// 长度槽只回答「元素个数必须是 3」，不参与元素定型——`[1, 2, 3]` 与
    /// `[1, 2, 4]` 都合法，`[1, 2]` 报长度不符。
    ///
    /// 「字面量实参即长度」的判据单点在这里：字面量类型 `int64::3` 在**元素位**
    /// 不可构造（元素按 `int64` 定型），把它当元素期望会把每个元素都按 `int64::3`
    /// 拒绝。
    ///
    /// 返回长度槽的类型（`Literal{...}`），由调用方取 `value` 与元素个数比对；
    /// 以下情形返回 `None`（不做长度校验，保持既有行为）：非容器、长度位不是
    /// 字面量（`Vec(Int)` 只有元素槽；`Array(Int, N)` 的 `N` 是符号常量，推迟）。
    pub fn container_length_slot(&self) -> Option<&MonoType> {
        let MonoType::Generic { name, args } = self else {
            return None;
        };
        // 只回答**列表字面量种子**会落到的那两个内建容器：`Vec(T)`（运行时长度缓冲）
        // 与 `Array(T, N)`（定长）。`List(T)` 是标准库类型，长度承载在它的
        // `length: Int` 字段上，不由这条判据校验。
        if !matches!(name.as_str(), "Vec" | "Array") {
            return None;
        }
        let last = args.last()?;
        matches!(last, MonoType::Literal { .. }).then_some(last)
    }

    /// 容器注解的**元素槽**：元素按什么定型。
    ///
    /// 与 [`MonoType::container_length_slot`] 是同一件事的两半：容器注解里的
    /// 字面量实参是长度槽，故元素槽取它的**基类型**（`Vec(3)` 的元素是
    /// `Int(64)`）；其余情形就是第一个实参（`Vec(Int)`、`Array(T, N)`、`List(T)`）。
    ///
    /// 非容器返回 `None`——`Dict(K, V)` 的第一位是键类型，不是元素类型，
    /// 不得从这里误取。
    pub fn container_element_slot(&self) -> Option<&MonoType> {
        let MonoType::Generic { name, args } = self else {
            return None;
        };
        if !matches!(name.as_str(), "Vec" | "Array" | "List") {
            return None;
        }
        match args.first()? {
            MonoType::Literal { base_type, .. } => Some(base_type.as_ref()),
            first => Some(first),
        }
    }

    /// 取泛型参数（List→`[T]`, Dict→`[K,V]`），非泛型类型返回 None
    pub fn generic_args(&self) -> Option<&[MonoType]> {
        match self {
            MonoType::Generic { args, .. } => Some(args),
            _ => None,
        }
    }

    /// 剥离**全部**顶层借用（递归）：`&&mut T` → `T`，非借用类型原样返回。
    ///
    /// 借用是编译期零大小类型（见 [`MonoType::Ref`]），`&T` 与 `T` 在值位是
    /// 同一个值——调用点的实参对照（`sema::inference::expressions` 的先 unify、
    /// 失败再剥一层补 unify）用本方法，因为那里是**推断**（要求出类型参数）。
    ///
    /// **不是**出口对照的判据：判定「形态是否相符」时无条件剥会把 `&Int` 与 `Int`
    /// 判成同形（真实不符被放行）。出口对照用 [`MonoType::borrow_value_forms_match`]。
    pub fn strip_ref(&self) -> MonoType {
        match self {
            MonoType::Ref { inner, .. } => inner.strip_ref(),
            other => other.clone(),
        }
    }

    /// 借用形 ↔ 值形的**同形态判据**（出口对照的判定单点，纯函数、无求解器）。
    ///
    /// 相容**当且仅当**：一侧是借用、另一侧恰是它的内层，且被剥的内层是**泛型位**
    /// （类型变量 `TypeVar` / 类型参数名 `TypeRef`）。即 `&T` 与 `T` 同形态。
    ///
    /// 为什么只对泛型位：借用是编译期零大小令牌，在泛型位上「声明写 `&T`、体拿到
    /// `T`」与「声明写 `T`、体拿到 `&T`」是同一件事（同一个值、同一个类型变量）——
    /// 6.8.3 之前 `pick: (T: Type) -> (x: &T) -> T = (x) => x` 因此在出口被误判 E1012。
    /// 而 `&Int` 与 `Int` 是**两种形态**：具体类型上的借用不是令牌的另一种写法。
    ///
    /// **「内层是泛型位」这一条是防回归，不是新语义**：6.8.3 之前的树上
    /// `f: (x: &Int) -> Int = (x) => x` 本就报 E1012（`expected 'int64', found '&int64'`）。
    /// 无条件剥借用是「声明来源」改造过程中出现过的**中间态**（出口一律剥一层），
    /// 它会把这条已拒绝的形态放行成静默错答——真值表第三格（`&Int` 与 `Int` 不等）
    /// 钉的就是「别把上一版已拒绝的形态放行」。故不得退回无条件剥借用。
    ///
    /// 判据承重在单元级：`tests::mono` 直接钉这张真值表（`&T`/`T` 相等；
    /// `&Int`/`String`、`&Int`/`Int` 不等），端到端形态区分不了这两条边界。
    pub fn borrow_value_forms_match(
        found: &MonoType,
        expected: &MonoType,
    ) -> bool {
        /// 借用包装且内层是泛型位时，返回它的值形。
        fn value_form_of(ty: &MonoType) -> Option<&MonoType> {
            match ty {
                MonoType::Ref { inner, .. }
                    if matches!(inner.as_ref(), MonoType::TypeVar(_) | MonoType::TypeRef(_)) =>
                {
                    Some(inner.as_ref())
                }
                _ => None,
            }
        }
        if let Some(inner) = value_form_of(found) {
            if inner == expected {
                return true;
            }
        }
        if let Some(inner) = value_form_of(expected) {
            if inner == found {
                return true;
            }
        }
        false
    }

    /// 构造内建缓冲类型 `Vec(T)`（见 `is_list` 的名字分层说明）。
    ///
    /// 保留 `make_list` 这个名字作为**调用方语义**的锚点：语义是
    /// 「一串同型元素」，落在内置层就是 `Vec(T)`。
    pub fn make_list(elem: MonoType) -> Self {
        MonoType::Generic {
            name: Nominal::flat(AsRef::<str>::as_ref(&("Vec")))
                .expect("type name must be bare and non-empty"),
            args: vec![elem],
        }
    }
    /// 构造 Vec(T)
    pub fn make_vec(elem: MonoType) -> Self {
        MonoType::Generic {
            name: Nominal::flat(AsRef::<str>::as_ref(&("Vec")))
                .expect("type name must be bare and non-empty"),
            args: vec![elem],
        }
    }
    /// 构造 Dict(K,V)
    pub fn make_dict(
        k: MonoType,
        v: MonoType,
    ) -> Self {
        MonoType::Generic {
            name: Nominal::flat(AsRef::<str>::as_ref(&("Dict")))
                .expect("type name must be bare and non-empty"),
            args: vec![k, v],
        }
    }
    /// 构造 Option(T)
    pub fn make_option(elem: MonoType) -> Self {
        MonoType::Generic {
            name: Nominal::flat(AsRef::<str>::as_ref(&("Option")))
                .expect("type name must be bare and non-empty"),
            args: vec![elem],
        }
    }
    /// 构造 Result(T,E)
    pub fn make_result(
        t: MonoType,
        e: MonoType,
    ) -> Self {
        MonoType::Generic {
            name: Nominal::flat(AsRef::<str>::as_ref(&("Result")))
                .expect("type name must be bare and non-empty"),
            args: vec![t, e],
        }
    }
    /// 构造 Tuple(...)
    pub fn make_tuple(args: Vec<MonoType>) -> Self {
        MonoType::Generic {
            name: Nominal::flat(AsRef::<str>::as_ref(&("Tuple")))
                .expect("type name must be bare and non-empty"),
            args,
        }
    }
    /// 构造 String
    pub fn make_string() -> Self {
        MonoType::Generic {
            name: Nominal::flat(AsRef::<str>::as_ref(&("String")))
                .expect("type name must be bare and non-empty"),
            args: vec![],
        }
    }

    /// 检查是否是数值类型
    pub fn is_numeric(&self) -> bool {
        match self {
            MonoType::Int(_) | MonoType::Float(_) => true,
            MonoType::Refined { base, .. } => base.is_numeric(),
            _ => false,
        }
    }

    /// 检查是否是可索引类型。
    ///
    /// `is_list()` 现已指向内建缓冲 `Vec(T)`（D8-B 名字分层），
    /// 故 `Vec` 自动包含在内——字面量 `[1,2,3]` 可直接下标。
    pub fn is_indexable(&self) -> bool {
        self.is_list()
            || self.is_dict()
            || self.is_string()
            || self.is_tuple()
            || matches!(self, MonoType::Refined { base, .. } if base.is_indexable())
    }

    /// 判断是否是约束类型（所有字段都是函数类型）
    ///
    /// 约束类型 = 接口，定义为所有字段都是函数类型的记录类型
    pub fn is_constraint(&self) -> bool {
        match self {
            // 结构体类型：判据单源在 `StructType::is_constraint`（与 `constraint_fields` 同源）。
            MonoType::Struct(s) => s.is_constraint(),
            // TypeRef 指向的可能是约束类型（需要结合类型环境判断）
            // 这里返回 false，具体判断在类型检查时结合环境确定
            MonoType::TypeRef(_) => false,
            // Generic 携带类型参数，不是约束类型
            MonoType::Generic { .. } => false,
            _ => false,
        }
    }

    /// 获取约束的所有要求字段
    /// 返回字段名和类型的列表
    pub fn constraint_fields(&self) -> Vec<(String, MonoType)> {
        match self {
            MonoType::Struct(s) => {
                // 只返回函数字段。字段表按 args 现算 ⇒ 必须交出 owned 值，
                // 否则借用的是本次调用的临时 Vec。
                s.instantiated_fields()
                    .into_iter()
                    .filter(|field| matches!(field.ty, MonoType::Fn { .. }))
                    .map(|field| (field.name, field.ty))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// 获取类型的字符串描述
    ///
    /// **显式栈驱动（工作列表）—— / issue #447**：
    /// 此前实现按类型结构递归（`self` 的每个子节点各一次 `type_name` 调用），
    /// 原生栈用量随**类型嵌套深度**线性增长（实测 `Vec(Vec(…))` 每层约 328 字节，
    /// 含 format 机器）。病态泛型递归 `f(x) = f([x])` 的实参类型逐层加一层嵌套，
    /// 单态化深度闸抬到 5000 后，编译到约第 2500 层就耗尽 1 MiB 主线程栈
    /// （0xC00000FD）——闸门（E3005）永远不可达。
    ///
    /// 改为工作列表后原生栈用量与类型嵌套深度**无关**，输出逐字节不变
    /// （渲染语义见下方各分支，与递归版一一对应）。
    pub fn type_name(&self) -> String {
        self.render_with(&NamePolicy::Bare)
    }

    /// [`Self::type_name`] 的**唯一实现**：同一渲染 walk，名义头按 `policy` 取显示串。
    ///
    /// `Bare` 与历史输出逐字节相同（`type_name` / `Display` / IR 键 / 快照全走它）；
    /// `Qualify` 只服务诊断渲染集合（类型身份显示口径补条款：同名不同身份改用限定名），
    /// 返回值只用于消息文案，不参与任何语义判定。
    fn render_with(
        &self,
        policy: &NamePolicy<'_>,
    ) -> String {
        /// 渲染任务：节点 / 常量片段 / 已渲染片段
        enum Task<'a> {
            Node(&'a MonoType),
            Lit(&'static str),
            Text(String),
        }

        /// 逆序压入「子节点 + 分隔符」，使弹出顺序 = 书写顺序。
        /// `children` 来自 [`MonoType::nominal_children`]（书写序；显示面不展开结构体实参）。
        fn push_joined<'a>(
            stack: &mut Vec<Task<'a>>,
            sep: &'static str,
            children: &[&'a MonoType],
        ) {
            for (i, child) in children.iter().enumerate().rev() {
                stack.push(Task::Node(child));
                if i > 0 {
                    stack.push(Task::Lit(sep));
                }
            }
        }

        let mut out = String::new();
        let mut stack: Vec<Task<'_>> = vec![Task::Node(self)];
        while let Some(task) = stack.pop() {
            let ty = match task {
                Task::Lit(s) => {
                    out.push_str(s);
                    continue;
                }
                Task::Text(s) => {
                    out.push_str(&s);
                    continue;
                }
                Task::Node(ty) => ty,
            };
            match ty {
                MonoType::Never => out.push_str("never"),
                MonoType::Void => out.push_str("void"),
                MonoType::Bool => out.push_str("bool"),
                MonoType::Int(n) => out.push_str(&format!("int{}", n)),
                MonoType::Float(n) => out.push_str(&format!("float{}", n)),
                MonoType::Char => out.push_str("char"),
                MonoType::Generic { name, .. } if name == "String" => out.push_str("string"),
                MonoType::Generic { name, .. } if name == "Bytes" => out.push_str("bytes"),
                MonoType::Struct(s) => push_nominal(&mut out, &s.identity, policy),
                MonoType::Enum(e) => push_nominal(&mut out, &e.name, policy),
                MonoType::Generic { name, args } if name == "Tuple" && !args.is_empty() => {
                    out.push('(');
                    stack.push(Task::Lit(")"));
                    push_joined(&mut stack, ", ", &ty.nominal_children());
                }
                MonoType::Generic { name, args } if name == "Tuple" && args.is_empty() => {
                    out.push_str("()");
                }
                MonoType::Generic { name, args } if name == "Option" && !args.is_empty() => {
                    // 渲染只消费 walker 序列的首实参（其余实参不参与渲染）
                    let children = ty.nominal_children();
                    stack.push(Task::Lit("?"));
                    stack.push(Task::Node(children[0]));
                }
                MonoType::Generic { name, args } if name == "Result" && args.len() == 2 => {
                    // 渲染消费 walker 序列前缀 2（恰为全集）
                    let children = ty.nominal_children();
                    out.push_str("Result(");
                    stack.push(Task::Lit(")"));
                    stack.push(Task::Node(children[1]));
                    stack.push(Task::Lit(", "));
                    stack.push(Task::Node(children[0]));
                }
                MonoType::Fn { .. } => {
                    out.push_str("fn(");
                    // walker 序列 = 参数类型在前、return_type 恒最后
                    let mut children = ty.nominal_children();
                    let return_type = children
                        .pop()
                        .expect("Fn 的 walker 序列恒以 return_type 收尾");
                    stack.push(Task::Node(return_type));
                    stack.push(Task::Lit(") -> "));
                    push_joined(&mut stack, ", ", &children);
                }
                MonoType::TypeVar(v) => out.push_str(&format!("{}", v)),
                MonoType::TypeRef(name) => push_nominal(&mut out, name, policy),
                MonoType::Generic { name, args } if name == "Range" && !args.is_empty() => {
                    // 渲染只消费 walker 序列的首实参
                    let children = ty.nominal_children();
                    out.push_str("Range(");
                    stack.push(Task::Lit(")"));
                    stack.push(Task::Node(children[0]));
                }
                MonoType::Union(_) => {
                    out.push('(');
                    stack.push(Task::Lit(")"));
                    push_joined(&mut stack, " | ", &ty.nominal_children());
                }
                MonoType::Intersection(_) => {
                    out.push('(');
                    stack.push(Task::Lit(")"));
                    push_joined(&mut stack, " & ", &ty.nominal_children());
                }
                MonoType::Generic { name, args } if name == "Arc" && !args.is_empty() => {
                    // 渲染只消费 walker 序列的首实参
                    let children = ty.nominal_children();
                    out.push_str("Arc(");
                    stack.push(Task::Lit(")"));
                    stack.push(Task::Node(children[0]));
                }
                MonoType::Generic { name, args } if name == "Weak" && !args.is_empty() => {
                    // 渲染只消费 walker 序列的首实参
                    let children = ty.nominal_children();
                    out.push_str("Weak(");
                    stack.push(Task::Lit(")"));
                    stack.push(Task::Node(children[0]));
                }
                MonoType::Generic { name, .. } => {
                    push_nominal(&mut out, name, policy);
                    out.push('(');
                    stack.push(Task::Lit(")"));
                    push_joined(&mut stack, ", ", &ty.nominal_children());
                }
                MonoType::Ref { mutable, .. } => {
                    out.push_str(if *mutable { "&mut " } else { "&" });
                    // walker 序列 = [inner]
                    let children = ty.nominal_children();
                    stack.push(Task::Node(children[0]));
                }
                MonoType::AssocType { assoc_name, .. } => {
                    // walker 序列 = host_type 恒首、assoc_args 随后
                    let children = ty.nominal_children();
                    let (host_type, assoc_args) = children
                        .split_first()
                        .expect("AssocType 的 walker 序列恒以 host_type 开头");
                    // 书写顺序：host::name(args)；逆序压入 ⇒ 弹出即书写顺序
                    if !assoc_args.is_empty() {
                        stack.push(Task::Lit(")"));
                        push_joined(&mut stack, ", ", assoc_args);
                        stack.push(Task::Lit("("));
                    }
                    stack.push(Task::Text(format!("::{assoc_name}")));
                    stack.push(Task::Node(host_type));
                }
                MonoType::Literal { value, .. } => {
                    // walker 序列 = [base_type]
                    let children = ty.nominal_children();
                    // 书写顺序：base::value；逆序压入 ⇒ 弹出即书写顺序
                    stack.push(Task::Text(format!("::{}", value)));
                    stack.push(Task::Node(children[0]));
                }
                MonoType::MetaType {
                    universe_level: _,
                    type_params: _,
                } => {
                    // RFC-010: Type is always just "Type", no [] syntax
                    // 渲染不消费任何类型子节点（type_params 不参与渲染）
                    out.push_str("Type");
                }
                MonoType::Refined { constraint, .. } => {
                    // walker 序列 = [base]
                    let children = ty.nominal_children();
                    stack.push(Task::Lit("}"));
                    stack.push(Task::Text(format!("{}", constraint)));
                    stack.push(Task::Lit(" {"));
                    stack.push(Task::Node(children[0]));
                }
                MonoType::DepFn { params, .. } => {
                    out.push('(');
                    // walker 序列 = 参数类型在前、return_type 恒最后
                    let mut children = ty.nominal_children();
                    let return_type = children
                        .pop()
                        .expect("DepFn 的 walker 序列恒以 return_type 收尾");
                    stack.push(Task::Node(return_type));
                    stack.push(Task::Lit(") -> "));
                    for (i, p) in params.iter().enumerate().rev() {
                        // children[i] 与 params[i].ty 对齐（walker 序列约定）
                        stack.push(Task::Node(children[i]));
                        stack.push(Task::Text(format!("{}: ", p.name)));
                        if i > 0 {
                            stack.push(Task::Lit(", "));
                        }
                    }
                }
                MonoType::LibraryRef { mechanism, lib } => {
                    out.push_str(&format!("LibraryRef({mechanism}, \"{lib}\")"));
                }
                MonoType::ExternRef {
                    mechanism,
                    lib,
                    symbol,
                } => {
                    out.push_str(&format!("ExternRef({mechanism}, \"{lib}\", \"{symbol}\")"));
                }
            }
        }
        out
    }

    /// 栈安全深拷贝（显式栈 / 工作列表）—— / issue #447。
    ///
    /// 背景：派生 `Clone` 的原生栈用量随**类型嵌套深度**线性增长（实测
    /// `Generic`（`Vec(T)`）链约 400 字节/层）。病态泛型递归 `f(x) = f([x])`
    /// 每层特化都要深拷贝一次实参类型，深度闸抬到 5000 后这条路径先于闸门
    /// 耗尽 1 MiB 主线程栈（0xC00000FD），使闸门诊断 E3005 不可达。
    ///
    /// 覆盖 `MonoType` 自身的**类型子树**（`Generic`/`Fn`/`Ref`/`Union`/…，
    /// 即“类型逐层增长”这一增长向量的载体）：原生栈用量与嵌套深度无关。
    ///
    /// 与 `type_children` / `rebuild_with_children` 三者是**同一份契约**：
    /// `type_children` 交出子节点、`rebuild_with_children` 按同样的顺序装回去、
    /// 本函数就是「后序：递归子节点 → 重建本节点」的显式栈版本。因此：
    /// - `Struct` 的类型子节点**只有 `args`**（实例化实参）——字段表已不在 `StructType`
    ///   上（`4.9.11` 起字段表在共享的 `Arc<StructBody>` 里，结构内联只剩身份+实参），
    ///   所以它既不是深度增长源，也不该出现在本路径里；`rebuild_with_children` 的 Struct 臂
    ///   重建 args 并 `Arc::clone` body；
    /// - `Enum` 仍**没有**类型子节点（变体只有名字，载荷类型不在 `EnumType` 上），
    ///   与 `type_children` 的 `Vec::new()` 一致；
    /// - 其余无类型子节点的变体同样走派生克隆——它们不是本路径的深度增长源。
    pub fn clone_deep(&self) -> MonoType {
        /// 后序重建帧：节点 + 其类型子节点 + 进度 + 已完成的子克隆
        struct Frame<'a> {
            node: &'a MonoType,
            children: Vec<&'a MonoType>,
            next: usize,
            done: Vec<MonoType>,
        }

        let mut stack: Vec<Frame<'_>> = vec![Frame {
            node: self,
            children: self.type_children(),
            next: 0,
            done: Vec::new(),
        }];
        loop {
            let idx = match stack.len() {
                0 => break,
                n => n - 1,
            };
            let child = {
                let frame = &mut stack[idx];
                if frame.next < frame.children.len() {
                    let c = frame.children[frame.next];
                    frame.next += 1;
                    Some(c)
                } else {
                    None
                }
            };
            if let Some(child) = child {
                stack.push(Frame {
                    node: child,
                    children: child.type_children(),
                    next: 0,
                    done: Vec::new(),
                });
                continue;
            }
            let frame = stack.pop().expect("工作列表非空（上方 idx 已保证）");
            let rebuilt = rebuild_with_children(frame.node, frame.done);
            match stack.last_mut() {
                Some(parent) => parent.done.push(rebuilt),
                None => return rebuilt,
            }
        }
        unreachable!("根节点必然在工作列表排空时重建")
    }

    /// `MonoType` 的**类型子节点枚举**——单一定义（issue #474）。
    ///
    /// 按字段声明顺序枚举本变体直接持有的全部 `MonoType` 子节点。三个消费者共用
    /// 这一份定义：
    ///
    /// - `type_name`（渲染）：消费该序列的全集或前缀（如 `Option` 只消费首实参、
    ///   `MetaType` 不消费），标签 / 分隔符 / 常量文本帧留在渲染侧；
    /// - `type_name_hash`（mono/instance.rs）：把该序列逆序压入哈希工作列表——
    ///   `ConstValue` / `Name` / `DerivedHash` 三帧是哈希面特有，不经此枚举；
    ///   `Fn` 在哈希面不消费任何子节点（只写 `"fn"` 标签）；
    /// - `clone_deep`（栈安全深拷贝）：按序克隆后由 `rebuild_with_children` 重建。
    ///
    /// **本 match 禁止兜底臂**：新增 `MonoType` 变体时编译器在此指路——新变体的
    /// 类型子节点面必须先在此登记，再由各消费者补臂（渲染与哈希的 match 同样穷尽）。
    ///
    /// 序列约定（位置即语义，消费者依赖）：
    /// - `Fn` / `DepFn`：参数类型在前，`return_type` 恒最后；
    /// - `AssocType`：`host_type` 恒首，`assoc_args` 随后；
    /// - `Literal`：`base_type`；`Refined`：`base`；`Ref`：`inner`；
    /// - `Generic` / `Union` / `Intersection` / `MetaType`：全部实参按序。
    ///
    /// # 两份遍历契约（不要混用）
    ///
    /// 1. **结构遍历**（本函数）：把类型当成树来看，`Struct` 贡献它的**实例化实参**
    ///    （`args`）——那是这一次出现自己的东西，字段表属于共享定义体（`Arc` 共享、
    ///    不可变），不在这里。消费者：`clone_deep` / `rebuild_with_children` / 哈希面。
    /// 2. **名义遍历**（`Self::nominal_children`）：只收「名义头」这一层事实，
    ///    `Struct` / `Enum` **不贡献任何子节点**（身份即全部；实参不是名义头）。
    ///    消费者：`for_each_nominal`（诊断冲突集）、`render_with`（显示）。
    ///
    /// 为什么必须分开：`Struct` 一旦贡献 args，同名的内层类型就会挤进诊断冲突集，
    /// 让「两个同名不同身份」的判定随实例化实参变化——而冲突集的成员只应取决于身份。
    pub fn type_children(&self) -> Vec<&MonoType> {
        match self {
            // 结构遍历：`Struct` 的子节点是 `args`（见上方两份契约）。
            MonoType::Struct(s) => s.args.iter().collect(),
            MonoType::Never
            | MonoType::Void
            | MonoType::Bool
            | MonoType::Int(_)
            | MonoType::Float(_)
            | MonoType::Char
            | MonoType::Enum(_)
            | MonoType::TypeVar(_)
            | MonoType::TypeRef(_)
            | MonoType::LibraryRef { .. }
            | MonoType::ExternRef { .. } => Vec::new(),
            MonoType::Fn {
                params,
                return_type,
            } => {
                let mut children: Vec<&MonoType> = params.iter().collect();
                children.push(return_type);
                children
            }
            MonoType::Generic { args, .. } => args.iter().collect(),
            MonoType::Union(types) | MonoType::Intersection(types) => types.iter().collect(),
            MonoType::Ref { inner, .. } => vec![inner],
            MonoType::AssocType {
                host_type,
                assoc_args,
                ..
            } => {
                let mut children: Vec<&MonoType> = vec![host_type];
                children.extend(assoc_args.iter());
                children
            }
            MonoType::Literal { base_type, .. } => vec![base_type],
            MonoType::MetaType { type_params, .. } => type_params.iter().collect(),
            MonoType::Refined { base, .. } => vec![base],
            MonoType::DepFn {
                params,
                return_type,
            } => {
                let mut children: Vec<&MonoType> = params.iter().map(|p| &p.ty).collect();
                children.push(return_type);
                children
            }
        }
    }

    /// 本节点直接承载的名义头（渲染面「有名头部」的唯一枚举）。
    ///
    /// 无兜底臂：新增 `MonoType` 变体时编译器在此指路——承载新名义头的变体必须
    /// 先登记，`render_with` 的显示臂与 [`Self::for_each_nominal`] 才会一致。
    fn nominal_head(&self) -> Option<&Nominal> {
        match self {
            MonoType::Struct(s) => Some(&s.identity),
            MonoType::Enum(e) => Some(&e.name),
            MonoType::TypeRef(name) => Some(name),
            MonoType::Generic { name, .. } => Some(name),
            MonoType::Never
            | MonoType::Void
            | MonoType::Bool
            | MonoType::Int(_)
            | MonoType::Float(_)
            | MonoType::Char
            | MonoType::Fn { .. }
            | MonoType::TypeVar(_)
            | MonoType::Union(_)
            | MonoType::Intersection(_)
            | MonoType::Ref { .. }
            | MonoType::AssocType { .. }
            | MonoType::MetaType { .. }
            | MonoType::Literal { .. }
            | MonoType::Refined { .. }
            | MonoType::DepFn { .. }
            | MonoType::LibraryRef { .. }
            | MonoType::ExternRef { .. } => None,
        }
    }

    /// 名义遍历的子节点：`Struct` / `Enum` **不贡献子节点**（身份即全部），
    /// 其余变体与结构遍历同序（见 [`Self::type_children`] 顶部的「两份遍历契约」）。
    ///
    /// 与 `type_children` 的差别只有一条：结构体的 `args` 不进名义面。
    fn nominal_children(&self) -> Vec<&MonoType> {
        match self {
            MonoType::Struct(_) | MonoType::Enum(_) => Vec::new(),
            other => other.type_children(),
        }
    }

    /// 递归遍历类型树里的**全部名义头**（诊断冲突判定用）。
    ///
    /// 子节点枚举走 [`Self::nominal_children`]（**名义遍历**契约）：结构体/枚举
    /// 不展开，因此同名冲突集的成员只取决于身份，不随实例化实参变化。
    /// 「哪些变体直接承载名义头」这一份事实见 [`Self::nominal_head`]。显式栈
    /// 驱动，原生栈用量与类型嵌套深度无关（issue #447）。
    fn for_each_nominal<'a>(
        &'a self,
        f: &mut dyn FnMut(&'a Nominal),
    ) {
        let mut stack: Vec<&'a MonoType> = vec![self];
        while let Some(ty) = stack.pop() {
            if let Some(name) = ty.nominal_head() {
                f(name);
            }
            stack.extend(ty.nominal_children());
        }
    }

    /// 如果是 TypeVar 变体，返回内部 TypeVar
    pub fn type_var(&self) -> Option<TypeVar> {
        match self {
            MonoType::TypeVar(v) => Some(*v),
            _ => None,
        }
    }
    /// 将内置类型名解析为具体 MonoType。
    ///
    /// **「哪些名字是内置类型名」的唯一真相源**。
    /// 接受面 = 定稿的 15 个名字（`Never` / `Void` / `()` / `Bool` / `Int` /
    /// `Int8` / `Int16` / `Int32` / `Int64` / `Float` / `Float32` / `Float64` /
    /// `Char` / `String` / `Bytes`）；`DateTime` 的临时兼容别名已随 P10 S11
    /// （issue #513）迁出，接受面不再含它。
    ///
    /// `()` 是 `Void` 的**类型写法**（标准库签名串里形如 `() -> Void`），与 `Void`
    /// 同臂；它不是另一个类型。
    ///
    /// 返回 None 表示非内置名（用户自定义类型）。
    ///
    /// **实现内拼写一律不再接受**——2026-10-27 定稿删除的 22 个拼写：`int` /
    /// `int64` / `i64` / `datetime` / `int32` / `i32` / `int16` / `i16` /
    /// `int8` / `i8` / `float` / `float64` / `f64` / `float32` / `f32` /
    /// `bool` / `char` / `string` / `str` / `bytes` / `void` / `never`。它们在
    /// 类型位置落成用户类型 `TypeRef`，由 `TypeEnvironment::resolves_type_name`
    /// 报未知类型（不静默放行）。把其中任何一个加回本表，`types/tests/mono.rs`
    /// 的负向用例立即变红。
    ///
    /// `DateTime` **不属内置名**：它曾是 std 层的临时兼容别名（运行时就是
    /// `RuntimeValue::Int`，#338 连带修复），已由 P10 S11（issue #513）迁出——
    /// `std.time` 的 `now` / `parse_time` 签名串直接写 `Int`，本表不再接受
    /// `DateTime`（裸 `DateTime` 注解落 `TypeRef`，由
    /// `TypeEnvironment::resolves_type_name` 报未知类型）。把它加回本表，
    /// `types/tests/mono.rs` 的负向用例与 `tools/type-tables` 的 T2.5 哨兵
    /// 立即变红。
    pub fn from_builtin_name(name: &str) -> Option<MonoType> {
        match name {
            "Never" => Some(MonoType::Never),
            "Void" | "()" => Some(MonoType::Void),
            "Bool" => Some(MonoType::Bool),
            "Int" => Some(MonoType::Int(64)),
            "Int8" => Some(MonoType::Int(8)),
            "Int16" => Some(MonoType::Int(16)),
            "Int32" => Some(MonoType::Int(32)),
            "Int64" => Some(MonoType::Int(64)),
            "Float" => Some(MonoType::Float(64)),
            "Float32" => Some(MonoType::Float(32)),
            "Float64" => Some(MonoType::Float(64)),
            "Char" => Some(MonoType::Char),
            "String" => Some(MonoType::make_string()),
            "Bytes" => Some(MonoType::Generic {
                name: Nominal::flat(AsRef::<str>::as_ref(&("Bytes")))
                    .expect("type name must be bare and non-empty"),
                args: vec![],
            }),
            _ => None,
        }
    }

    /// `from_builtin_name` 的**严格逆向**：内置单态类型 → 规范名拼写。
    ///
    /// 只覆盖 `from_builtin_name` 的像：15 个规范名对应的 `MonoType`。其中
    /// `Int` / `Float` / `()` 是**入参别名**（同一 `MonoType` 的另一种写法），
    /// 回写恒取宽度显式形式（`Int64` / `Float64`）与 `Void`，保证产物唯一；
    /// 三条别名的往返性由 `types/tests/mono.rs` 的逐名用例守住。
    ///
    /// 返回 `None` 表示该类型没有规范名（容器泛型、Tuple、Ref、Fn、Struct、
    /// TypeVar 等）——调用方必须按**结构**回写（`Generic{..}` / `Tuple` / `Ref` /
    /// `Fn`），或走既有的有损兜底。`DateTime` **永不在此出现**：它不属内置名
    /// （P10 S11 / issue #513 已迁出，解析表不接受它）。
    pub fn canonical_name(&self) -> Option<&'static str> {
        match self {
            MonoType::Never => Some("Never"),
            MonoType::Void => Some("Void"),
            MonoType::Bool => Some("Bool"),
            MonoType::Int(8) => Some("Int8"),
            MonoType::Int(16) => Some("Int16"),
            MonoType::Int(32) => Some("Int32"),
            MonoType::Int(64) => Some("Int64"),
            MonoType::Float(32) => Some("Float32"),
            MonoType::Float(64) => Some("Float64"),
            MonoType::Char => Some("Char"),
            MonoType::Generic { name, args } if args.is_empty() && name == "String" => {
                Some("String")
            }
            MonoType::Generic { name, args } if args.is_empty() && name == "Bytes" => Some("Bytes"),
            _ => None,
        }
    }

    /// 替换 MonoType 中的 TypeRef 名称为对应的类型变量
    ///
    /// 用于泛型函数类型推断：将 TypeRef("T") 替换为 solver 中的新类型变量。
    pub fn substitute(
        &self,
        subst: &std::collections::HashMap<String, MonoType>,
    ) -> MonoType {
        match self {
            MonoType::TypeRef(name) => subst
                .get(name.bare())
                .cloned()
                .unwrap_or_else(|| self.clone()),
            MonoType::Fn {
                params,
                return_type,
            } => MonoType::Fn {
                params: params.iter().map(|p| p.substitute(subst)).collect(),
                return_type: Box::new(return_type.substitute(subst)),
            },
            MonoType::Generic { name, args } => MonoType::Generic {
                name: name.clone(),
                args: args.iter().map(|t| t.substitute(subst)).collect(),
            },
            // 引用是结构透明层：`&Result(T, E)` 里的 T/E 同样要替换。
            // 此前 Ref 落入 other 分支整块克隆，泛型方法签名的 `self: &T`
            // 参数永远替换不动（悬空 TypeRef 的来源之一）。
            MonoType::Ref { mutable, inner } => MonoType::Ref {
                mutable: *mutable,
                inner: Box::new(inner.substitute(subst)),
            },
            other => other.clone(),
        }
    }
}

/// 名义头的显示策略：类型渲染唯一实现 [`MonoType::type_name`] 的参数化点。
///
/// `Bare` 是默认口径（IR 键 / 快照 / `Display` / `Debug` 全部走它）；`Qualify`
/// 只在诊断渲染集合里按「裸名冲突」判定把参与冲突的身份改成
/// [`Nominal::project`] 的点号限定形态。
enum NamePolicy<'a> {
    Bare,
    Qualify(&'a dyn Fn(&Nominal) -> bool),
}

/// 单个名义头的显示：`Bare` 与不冲突的身份输出裸名（逐字节同历史）；
/// 冲突身份用 `DefPath::project` 的**唯一**限定投影。
fn push_nominal(
    out: &mut String,
    name: &Nominal,
    policy: &NamePolicy<'_>,
) {
    match policy {
        NamePolicy::Bare => out.push_str(name.bare()),
        NamePolicy::Qualify(conflict) => {
            if (*conflict)(name) {
                out.push_str(&name.project());
            } else {
                out.push_str(name.bare());
            }
        }
    }
}

/// 一条诊断所提及的类型集合的显示名（类型身份显示口径补条款 / 方案 B）。
///
/// 默认裸名；**同一条诊断**所提及的类型树（递归含嵌套）里，同一裸名对应两个
/// 及以上不同身份（`Nominal` 的 module + bare，投影口径见 `DefPath::project`）
/// 时，该裸名的全部出现一律改用限定名。内建 / 幻名 / 未声明名字的 `module` 为
/// 空串，其投影等于裸名，因此保持裸名；单文件形态若类型带单元模块键（CLI
/// check 的单元键 = 文件 stem），与其他身份同名时同样按本口径限定——判据只看
/// 身份集合，不看编译形态。
///
/// 只产出显示串，不参与任何语义判定；`Display` / `Debug` / `type_name()` 的
/// 默认口径不变。
pub fn render_type_names(types: &[&MonoType]) -> Vec<String> {
    let mut heads: Vec<&Nominal> = Vec::new();
    for ty in types {
        ty.for_each_nominal(&mut |name| heads.push(name));
    }
    let conflict = conflict_bare_names(heads.into_iter());
    let policy = NamePolicy::Qualify(&|name: &Nominal| conflict.contains(name.bare()));
    types.iter().map(|ty| ty.render_with(&policy)).collect()
}

/// 只有名义头的诊断槽位（如 E1101 的 type / interface 两槽）的同口径渲染。
pub fn render_nominal_names(nominals: &[&Nominal]) -> Vec<String> {
    let conflict = conflict_bare_names(nominals.iter().copied());
    nominals
        .iter()
        .map(|name| {
            if conflict.contains(name.bare()) {
                name.project()
            } else {
                name.bare().to_string()
            }
        })
        .collect()
}

/// 「裸名 → 身份投影集合」：投影数 ≥ 2 的裸名即同名不同身份（冲突名集）。
///
/// 用 `BTreeMap` / `BTreeSet` 保证输出只依赖输入集合（同输入同结果）。
fn conflict_bare_names<'a>(
    nominals: impl Iterator<Item = &'a Nominal>
) -> std::collections::BTreeSet<String> {
    let mut groups: std::collections::BTreeMap<&str, std::collections::BTreeSet<String>> =
        std::collections::BTreeMap::new();
    for name in nominals {
        groups
            .entry(name.bare())
            .or_default()
            .insert(name.project());
    }
    groups
        .into_iter()
        .filter(|(_, identities)| identities.len() >= 2)
        .map(|(bare, _)| bare.to_string())
        .collect()
}

impl fmt::Display for MonoType {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        write!(f, "{}", self.type_name())
    }
}

impl MonoType {
    /// AST 类型 → MonoType 的**唯一结构转换**（带上下文钩子）。
    ///
    /// `resolve` 把写出类型名升格为规范名义身份（None 保持平路径）；
    /// `qualified_const_expr` 供持有导入上下文的调用方解析类型位限定类型调用
    /// （None 回落既有常量表达式求值）。`From<ast::Type>` 传入恒返回 None 的两个钩子，
    /// 无上下文转换因此与既有行为逐字一致；`ImportFace::mono_from_annotation`
    /// 借此让记录/结构体字段与任意嵌套类型共用同一递归转换与身份归一。
    pub(crate) fn from_ast_with(
        ast_type: ast::Type,
        resolve: &impl Fn(&str) -> Option<Nominal>,
        qualified_const_expr: &impl Fn(&ast::Expr) -> Option<MonoType>,
    ) -> Self {
        let from_child = |child: ast::Type| -> MonoType {
            Self::from_ast_with(child, resolve, qualified_const_expr)
        };
        match ast_type {
            // RFC-004 括号语义：`Paren` 在类型检查/单态化/解释器层视为**透明**，
            // 只递归内层（唯一“看见”它的是 split_curry 与 formatter）。
            ast::Type::Paren(inner) => from_child(*inner),
            // RFC-027 §3：具名括号 `(r: P(...))` 的 binder 是**编译期**概念
            //（返回值形式参数名，只被谓词引用），运行时类型就是内层——同样透明。
            ast::Type::NamedParen { inner, .. } => from_child(*inner),
            ast::Type::Name { name, .. } => match Self::from_builtin_name(&name) {
                Some(MonoType::Generic { name: head, args }) => MonoType::Generic {
                    name: resolve_face_nominal(&head, resolve),
                    args,
                },
                Some(other) => other,
                None => MonoType::TypeRef(resolve_flat_nominal(&name, resolve)),
            },
            ast::Type::Struct { body } => {
                let mut fields: Vec<StructFieldInfo> = Vec::new();
                let mut interfaces = Vec::new();
                for item in body {
                    match item {
                        ast::TypeBodyItem::Field(f) => {
                            let ast::StructField {
                                name,
                                is_mut,
                                ty,
                                default,
                                quantity,
                            } = f;
                            fields.push(StructFieldInfo {
                                name,
                                ty: from_child(ty),
                                quantity,
                                is_mut,
                                has_default: default.is_some(),
                            });
                        }
                        ast::TypeBodyItem::Interface(s) => {
                            interfaces.push(resolve_flat_nominal(&s, resolve));
                        }
                        ast::TypeBodyItem::Expr(_) => {
                            // 类型族表达式（如 Assert(N > 0)）不在此处提取——
                            // 约束走 const_binders 路径（见 inference/statements.rs
                            // process_body_expr_item），StructType 不再承载约束。
                        }
                        ast::TypeBodyItem::Binding(_) => {}
                    }
                }
                MonoType::Struct(StructType::new(
                    Nominal::anonymous(),
                    Vec::new(),
                    Arc::new(StructBody::new(
                        Vec::new(),
                        fields,
                        HashMap::new(),
                        interfaces,
                    )),
                    Shape::Synthetic,
                ))
            }
            ast::Type::Tuple(types) => {
                // 零元素元组就是**单位类型**，与 `Void` 同义。
                //
                // `-> ()` 与 `-> Void` 是同一件事；此前分别落成
                // `Generic{"Tuple",[]}` 与 `Void`，导致函数体尾表达式
                // （值 `Void`）与返回注解（`()`）判为不等 → 误报 E1002。
                if types.is_empty() {
                    MonoType::Void
                } else {
                    MonoType::Generic {
                        name: resolve_flat_nominal("Tuple", resolve),
                        args: types.into_iter().map(&from_child).collect(),
                    }
                }
            }
            ast::Type::Fn {
                params,
                return_type,
            } => MonoType::Fn {
                params: params
                    .into_iter()
                    .filter_map(|p| p.ty)
                    .map(&from_child)
                    .collect(),
                return_type: Box::new(from_child(*return_type)),
            },
            ast::Type::Generic { name, args, .. } => {
                // #299：不再对 Option/Result/List/Dict/Set/Arc/Weak lower 成原生变体，统一走 Generic
                // #403：源名落点归一——`List` 进类型域即落 `Vec` 面（判据见
                // [`MonoType::source_container_face`]）。用户自定义 `List` 类型
                // 不经此臂定格：注解消费侧的 `try_instantiate_generic_type`
                // 先查 `generic_type_defs`，命中用户定义按记录展开，本归一只
                // 兜住无定义时的落点。
                // 裸名走容器落点归一；限定写名经上下文钩子还原模块别名，
                // 无上下文/未命中时保持既有切分规则。
                let identity = resolve_generic_head(&name, resolve);
                MonoType::Generic {
                    name: identity,
                    args: args.into_iter().map(&from_child).collect(),
                }
            }
            // NamedStruct and Sum types (placeholder implementations)
            //
            // R8（6.9.5-B.1a）：此前这里把「有无默认值」建成**空向量**（与字段表
            // 等长契约不符：字段 N 个、默认值标记 0 个）。探针钉住的旧行为是：
            // 该注解类型的 arity 判定从不被查询（构造调用的签名取自**定义**侧），
            // 起作用的是按字段的可变性。收敛成单列后按字段写真实标记；该语法
            // 不产生默认值本身，故每个字段的默认值标记与旧空向量在可达面等价
            //（证据见提交信息的报告）。
            ast::Type::NamedStruct { name, fields, .. } => {
                let field_infos: Vec<StructFieldInfo> = fields
                    .into_iter()
                    .map(|field| {
                        let ast::StructField {
                            name,
                            is_mut,
                            ty,
                            default,
                            quantity,
                        } = field;
                        StructFieldInfo {
                            name,
                            ty: from_child(ty),
                            quantity,
                            is_mut,
                            has_default: default.is_some(),
                        }
                    })
                    .collect();
                MonoType::Struct(StructType::new(
                    resolve_flat_nominal(&name, resolve),
                    Vec::new(),
                    Arc::new(StructBody::new(
                        Vec::new(),
                        field_infos,
                        HashMap::new(),
                        vec![],
                    )),
                    // 注解物化：每次出现就地造一份字段表快照，不指向注册表里的声明体。
                    Shape::Synthetic,
                ))
            }
            ast::Type::Literal {
                name, base_type, ..
            } => {
                // 保留字面量值 — const 泛型参数需要 ConstValue
                let value = name.parse::<i128>().map(ConstValue::Int).ok().or_else(|| {
                    if name == "true" {
                        Some(ConstValue::Bool(true))
                    } else if name == "false" {
                        Some(ConstValue::Bool(false))
                    } else {
                        name.parse::<f32>().ok().map(ConstValue::Float)
                    }
                });
                match value {
                    Some(v) => MonoType::Literal {
                        name,
                        base_type: Box::new(from_child(*base_type)),
                        value: v,
                    },
                    None => MonoType::TypeRef(resolve_flat_nominal(&name, resolve)),
                }
            }
            ast::Type::Ptr(inner) => {
                // Raw pointer type: *T
                let printed = format!("*{}", from_child(*inner).type_name());
                MonoType::TypeRef(resolve_flat_nominal(&printed, resolve))
            }
            ast::Type::Ref { mutable, inner, .. } => MonoType::Ref {
                mutable,
                inner: Box::new(from_child(*inner)),
            },
            ast::Type::MetaType { args, .. } => {
                // RFC-010: Meta-type `Type` or `Type[T]` or `Type[Type[T]]`
                // Determine universe level recursively:
                // - plain Type = Type0
                // - Type[T] = Type1 (if T is Type0)
                // - Type[Type[T]] = Type2 (if T is Type1)
                // - etc.
                let universe_level = calculate_meta_type_level(&args);
                MonoType::MetaType {
                    universe_level,
                    type_params: args.into_iter().map(&from_child).collect(),
                }
            }
            ast::Type::ConstExpr(expr) => {
                if let Some(mono) = qualified_const_expr(expr.as_ref()) {
                    return mono;
                }
                // RFC-027: 尝试求值为字面量类型（如 IsPositive(5) 中的 5）
                if let Some(const_expr) =
                    crate::frontend::core::types::eval::const_eval::convert_expr_to_const_expr(
                        expr.as_ref(),
                    )
                {
                    let evaluator =
                        crate::frontend::core::types::eval::const_eval::ConstGenericEval::new();
                    if let Ok(value) = evaluator.eval(&const_expr) {
                        let base = match &value {
                            ConstValue::Int(_) => MonoType::Int(64),
                            ConstValue::Bool(_) => MonoType::Bool,
                            ConstValue::Float(_) => MonoType::Float(64),
                            _ => MonoType::Int(64),
                        };
                        return MonoType::Literal {
                            name: format!("{}", value),
                            value,
                            base_type: Box::new(base),
                        };
                    }
                }
                MonoType::TypeRef(resolve_flat_nominal("<const-expr>", resolve))
            }
        }
    }

    /// 类型位实参表达式（限定类型调用的括号内，由表达式解析器产出）→ MonoType：
    /// 与 `from_ast_with` 共用同一名字/容器归一规则，处理 `LocalShared(List(Int))`
    /// 这类嵌套实参，不重造 AST `Type` 节点。
    pub(crate) fn from_type_expr_with(
        expr: &ast::Expr,
        resolve: &impl Fn(&str) -> Option<Nominal>,
    ) -> Option<Self> {
        use crate::ast::Expr as E;
        match expr {
            E::Var(name, _) => Some(match Self::from_builtin_name(name) {
                Some(MonoType::Generic { name: head, args }) => MonoType::Generic {
                    name: resolve_face_nominal(&head, resolve),
                    args,
                },
                Some(other) => other,
                None => MonoType::TypeRef(resolve_flat_nominal(name, resolve)),
            }),
            E::FieldAccess { .. } => {
                let written = Self::written_type_path(expr)?;
                resolve(&written).map(MonoType::TypeRef)
            }
            E::Call {
                func,
                args,
                named_args,
                ..
            } => {
                if !named_args.is_empty() {
                    return None;
                }
                let written = Self::written_type_path(func)?;
                // 限定名必须是可解析的声明/原生类型头，幻名/类型族不获模块身份。
                if written.contains('.') && resolve(&written).is_none() {
                    return None;
                }
                let args = args
                    .iter()
                    .map(|arg| Self::from_type_expr_with(arg, resolve))
                    .collect::<Option<Vec<_>>>()?;
                Some(MonoType::Generic {
                    name: resolve_generic_head(&written, resolve),
                    args,
                })
            }
            E::Tuple(items, _) => {
                let args = items
                    .iter()
                    .map(|item| Self::from_type_expr_with(item, resolve))
                    .collect::<Option<Vec<_>>>()?;
                Some(MonoType::Generic {
                    name: resolve_flat_nominal("Tuple", resolve),
                    args,
                })
            }
            _ => None,
        }
    }

    /// 纯名字/字段访问路径的写名（类型位限定路径提取的唯一实现）。
    pub(crate) fn written_type_path(expr: &ast::Expr) -> Option<String> {
        use crate::ast::Expr as E;
        match expr {
            E::Var(name, _) => Some(name.clone()),
            E::FieldAccess { expr, field, .. } => {
                let mut path = Self::written_type_path(expr)?;
                path.push('.');
                path.push_str(field);
                Some(path)
            }
            _ => None,
        }
    }
}

impl From<ast::Type> for MonoType {
    fn from(ast_type: ast::Type) -> Self {
        Self::from_ast_with(ast_type, &no_nominal_identity, &no_qualified_const_expr)
    }
}

fn no_nominal_identity(_: &str) -> Option<Nominal> {
    None
}

fn no_qualified_const_expr(_: &ast::Expr) -> Option<MonoType> {
    None
}

fn resolve_face_nominal(
    name: &Nominal,
    resolve: &impl Fn(&str) -> Option<Nominal>,
) -> Nominal {
    if !name.module().is_empty() || name.bare().is_empty() {
        return name.clone();
    }
    resolve(name.bare()).unwrap_or_else(|| name.clone())
}

fn resolve_flat_nominal(
    written: &str,
    resolve: &impl Fn(&str) -> Option<Nominal>,
) -> Nominal {
    let flat = Nominal::flat(written).expect("type name must be bare and non-empty");
    resolve_face_nominal(&flat, resolve)
}

fn resolve_generic_head(
    written: &str,
    resolve: &impl Fn(&str) -> Option<Nominal>,
) -> Nominal {
    if written.contains('.') {
        resolve(written).unwrap_or_else(|| match written.rsplit_once('.') {
            Some((module, bare)) if !module.is_empty() && !bare.is_empty() => {
                Nominal::item(module, bare)
                    .expect("qualified type annotation must have a valid module and bare name")
            }
            _ => Nominal::flat(written).expect("type name must be barely named and non-empty"),
        })
    } else {
        let canonical = MonoType::source_container_face(written);
        resolve_flat_nominal(&canonical, resolve)
    }
}

/// 泛型实参（6.9.2-C1 / 量词读数）：**类型位**实参与**编译期项位**实参同列。
///
/// 为什么需要它（t27 设计 §1）：q=0 形参位的实参首先是一个**项**（`k - 1` 这类只有
/// 代入后才可求值的表达式），`MonoType::Literal` 只表达「此刻已知值」那一时刻。
/// 用类型位当唯一表示会逼出「可特化 / 仅证据」两条平行账本——项是「是什么」，
/// 归一化是否成功是「此刻能否算值」，两者分开表达，账本随之消失。
///
/// 四个投影（`type_name` / `as_type` / `as_term` / `substitute`）**都在同一个
/// impl 块的穷尽 match 里**：新增变体时编译器会逼着每处补臂（散落各文件 = D3 第 1 条）。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum GenericArg {
    /// 类型位实参（类型泛型 `Int` / `List(Int)`）
    Type(MonoType),
    /// 编译期项位实参（q=0 形参的实参）。C1 只放**闭项**：构造点已归一化。
    Const(crate::frontend::core::types::const_data::ConstExpr),
}

impl GenericArg {
    /// 名字（特化名 / 缓存键口径）：与 `MonoType::type_name` 同一渲染。
    pub fn type_name(&self) -> String {
        match self {
            GenericArg::Type(ty) => ty.type_name(),
            // 闭项 ⇒ 其类型位形态的名字（与 6.8.5-1 以来 `f(int64::42)` 逐字一致）；
            // 开项没有类型位形态（C2 由 mono 代入后归一化再取名）。
            GenericArg::Const(_) => match self.as_type() {
                Some(ty) => ty.type_name(),
                None => String::from("<open-term>"),
            },
        }
    }

    /// 类型位投影（**单向**：项 ⇒ 类型；不做类型 ⇒ 项的反向）。
    ///
    /// 闭项 ⇒ `Literal{name, base_type, value}`（`name` 口径 = `Display`，与既有
    /// 特化名/快照逐字一致）；开项或非标量值 ⇒ `None`——**不得**用占位类型顶替
    /// （C2 在 mono 代入后归一化再投影）。
    pub fn as_type(&self) -> Option<MonoType> {
        match self {
            GenericArg::Type(ty) => Some(ty.clone()),
            GenericArg::Const(term) => {
                use crate::frontend::core::sema::proof::budget::BudgetTracker;
                use crate::frontend::core::types::eval::const_eval::{normalize, TermEnv};
                // 一次投影 = 一次判定：预算就地新建（与类型层同一「每次判定」口径）
                match normalize(term, &TermEnv::default(), &BudgetTracker::for_judgment()) {
                    Ok(value) => MonoType::literal_of_value(&value),
                    // 开项（Unproven）或闭项失败（Disproved）：此刻**都**没有类型位形态。
                    // 这里不做两臂合并的语义判断——两者都不投影，但绝不由 Unproven 推出 Disproved。
                    Err(_) => None,
                }
            }
        }
    }

    /// 项位投影：只有 `Const` 有项（类型位实参不是项）。
    pub fn as_term(&self) -> Option<&crate::frontend::core::types::const_data::ConstExpr> {
        match self {
            GenericArg::Type(_) => None,
            GenericArg::Const(term) => Some(term),
        }
    }

    /// 名字替换（mono 的 name_map）：类型位交给 `MonoType::substitute`；项位交给
    /// `const_eval::substitute_term_names`（C3 P5：`N-1` 在 `N→Literal{5}` 的
    /// name_map 下变成 `5-1`，再由调用方归一化成 `4`——代入不是求值）。
    pub fn substitute(
        &self,
        subst: &std::collections::HashMap<String, MonoType>,
    ) -> GenericArg {
        match self {
            GenericArg::Type(ty) => GenericArg::Type(ty.substitute(subst)),
            GenericArg::Const(term) => GenericArg::Const(
                crate::frontend::core::types::eval::const_eval::substitute_term_names(term, subst),
            ),
        }
    }
}
/// 将 AST 类型注解转换为 PolyType
///
/// 复用 `From<ast::Type> for MonoType` 实现，包装为 PolyType。
/// 用于跨文件检查时注册模块导出的类型信息。
pub fn ast_type_to_poly_type(ast_type: &crate::ast::Type) -> super::PolyType {
    super::PolyType::mono(MonoType::from(ast_type.clone()))
}

/// Calculate the universe level for a meta-type
/// Returns max(arg_level) + 1, or Type0 if args is empty
pub fn calculate_meta_type_level(args: &[ast::Type]) -> UniverseLevel {
    if args.is_empty() {
        return UniverseLevel::type0();
    }

    // Find the maximum universe level among all arguments
    let max_arg_level = args.iter().fold(0, |max, arg| {
        let arg_level = get_ast_type_universe_level(arg);
        max.max(arg_level)
    });

    // Result level is max_arg_level + 1
    UniverseLevel::new((max_arg_level + 1).to_string())
}

/// Get the universe level of an AST type (before conversion to MonoType)
pub fn get_ast_type_universe_level(ast_type: &ast::Type) -> usize {
    match ast_type {
        ast::Type::MetaType { args, .. } => {
            // Recursively calculate level
            if args.is_empty() {
                0 // Type itself is Type0
            } else {
                let max_arg_level = args
                    .iter()
                    .fold(0, |max, arg| max.max(get_ast_type_universe_level(arg)));
                max_arg_level + 1
            }
        }
        _ => 0, // Non-meta types are at Type0
    }
}

/// 记录的一个字段（6.9.5-B.1a：表示收敛，H1 + H10）。
///
/// 此前「字段名 + 字段类型」在 `fields`，而「可变性」「有无默认值」在同长的并行
/// 向量里——三份事实两套下标，任何一处漏步进就静默错位。收敛成一列后，
/// 字段的身份与它的全部事实同生同灭。
///
/// `quantity`：`Some(Quantity::Zero)` = witness 字段（编译期，运行期无数据槽）；
/// `None` = data 字段。B.1a 只落**表示**，不产出 witness（构造点全部是 `None`）。
#[derive(Debug, Clone)]
pub struct StructFieldInfo {
    /// 字段名（记录内的名字；不参与跨记录的名义身份）
    pub name: String,
    /// 字段类型
    pub ty: MonoType,
    /// 量词读数：`Some(Zero)` = witness，`None` = data（B.1a 恒为 `None`）
    pub quantity: Option<crate::ast::Quantity>,
    /// 是否可变（`mut` 字段）
    pub is_mut: bool,
    /// 该字段是否声明了默认值
    pub has_default: bool,
}

/// 结构体类型的**形状**：名义体（有声明、可被实例化）还是合成体（就地拼出来的记录）。
///
/// 形状是构造点决定的**显式事实**，不从 identity 的平坦性反推：use m 的命名空间记录
/// 与同名声明体可以有相同的 identity，但前者是字段集快照、后者有定义体。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shape {
    /// 有声明体的名义类型（identity 指向注册表里的那一份）
    Nominal,
    /// 就地合成的记录：接口骨架、命名空间导出集、模式体、类型族等
    Synthetic,
}

/// 形参槽：type 段在前、const 段在后（与实参同序，段界由 params 决定）。
#[derive(Debug, Clone)]
pub enum ParamSlot {
    Type(String),
    Const(String),
}

/// 结构体的**定义体**：每个身份一份、不可变共享（类型身份：`Arc<StructBody>`）。
///
/// 字段表、方法表、接口表都挂在这里——它们属于身份，不属于某一次出现。
#[derive(Clone)]
pub struct StructBody {
    /// 形参表：type 段 + const 段同序（无参记录为空）
    pub params: Vec<ParamSlot>,
    pub fields: Vec<StructFieldInfo>,
    pub methods: HashMap<String, PolyType>,
    pub interfaces: Vec<Nominal>,
    /// 约束类型标志（全部字段都是函数类型）——构造时按当天口径算好，读侧不重算
    pub is_constraint: bool,
}

impl StructBody {
    /// 唯一装配入口：is_constraint 与字段表同生（口径 = 旧 MonoType::is_constraint）。
    pub fn new(
        params: Vec<ParamSlot>,
        fields: Vec<StructFieldInfo>,
        methods: HashMap<String, PolyType>,
        interfaces: Vec<Nominal>,
    ) -> Self {
        let is_constraint = fields
            .iter()
            .all(|field| matches!(field.ty, MonoType::Fn { .. }));
        Self {
            params,
            fields,
            methods,
            interfaces,
            is_constraint,
        }
    }
}

#[derive(Clone)]
pub struct StructType {
    /// 类型身份（类型身份：规范路径的唯一编码；module 为空串表示内建/平路径/合成名）。
    pub identity: Nominal,
    /// 实例化实参：type 段 + const 段同序（定义体/零参实例为空）
    pub args: Vec<MonoType>,
    /// 定义体（每身份一份、不可变共享）
    pub body: Arc<StructBody>,
    /// 名义体 / 合成体（显式，不从 identity 反推）
    pub shape: Shape,
}

impl StructType {
    /// **唯一构造入口**。禁止直接写字面量：args / body / shape 三者必须同时给对，
    /// 散落的字面量正是 4.9.11 要消灭的「每处出现带一份字段表」。
    pub fn new(
        identity: Nominal,
        args: Vec<MonoType>,
        body: Arc<StructBody>,
        shape: Shape,
    ) -> Self {
        Self {
            identity,
            args,
            body,
            shape,
        }
    }

    /// **字段表读数**：按这次的 `args` 从定义体现算。
    ///
    /// 字段表只在定义体里存**一份**；实例与定义体共享同一个 `Arc<StructBody>`，
    /// 「这一处长什么样」由 `apply_params(body, args)` 决定。返回 owned Vec 是
    /// 有意的：调用方拿到的是**这一次出现**的字段表，拿不到定义体本身（也就无法
    /// 就地改写它）。零参/定义体走 `apply_params` 的恒等臂，不复制语义。
    pub fn instantiated_fields(&self) -> Vec<StructFieldInfo> {
        apply_params(&self.body, &self.args)
    }

    /// 是不是「实例」（身份 + 实参的一次出现）。
    ///
    /// v4 r1 的三形态判据之一：统一 / 子类型分派时，**两侧都是实例**才按 args 逐位比；
    /// 任一侧是匿名记录或定义体（模板）就退回 identity + 字段逐字段。
    pub fn is_instance(&self) -> bool {
        self.shape == Shape::Nominal && !self.args.is_empty()
    }

    /// 是否约束类型（接口）：**代入后**字段全是函数类型。
    ///
    /// 判据与 `MonoType::constraint_fields` 同源（都看 `instantiated_fields()`），
    /// 这样实例（`args` 非空）才会按**代入后的**字段判断——只看定义体会把
    /// `Pair(T) = { f: T }` 实例成 `Pair((Int) -> Int)` 的接口判成非接口。
    /// 零参/定义体走 `body.is_constraint`（构造时按同一规则算好的缓存值，省一次代入）。
    pub fn is_constraint(&self) -> bool {
        if self.args.is_empty() {
            self.body.is_constraint
        } else {
            self.instantiated_fields()
                .iter()
                .all(|field| matches!(field.ty, MonoType::Fn { .. }))
        }
    }

    /// 方法表（属于身份，实例共享）。
    pub fn methods(&self) -> &HashMap<String, PolyType> {
        &self.body.methods
    }

    /// 接口约束表（属于身份，实例共享）。
    pub fn interfaces(&self) -> &Vec<Nominal> {
        &self.body.interfaces
    }

    /// 接口约束表的可变入口（装配期用：内部 `Arc::make_mut`，共享时自动分叉）。
    pub fn interfaces_mut(&mut self) -> &mut Vec<Nominal> {
        &mut Arc::make_mut(&mut self.body).interfaces
    }
}

/// 按定义体与实参装配一次出现（类型身份的 `apply_params`）。
///
/// **四步全部在本函数内**（第 4 步 ctor-head 已落地），顺序即实现顺序：
/// 1. 定义体（`params` 非空、`args` 空）⇒ **恒等臂**，原样返回 fields（未实例化的声明）；
/// 2. type 段：`params` 的 `Type` 槽按位绑定到对应实参，再按名替换字段类型里的 `TypeRef`；
/// 3. const 段：`Const` 槽**同样**进绑定表并参与按名替换（不另设分支）——const 实参通常不出现在
///    字段类型里，故字符面上多为恒等；但它与 type 段同列同序，段界由 `params` 决定，替换口径必须一致；
/// 4. **ctor-head 重绑**：`F(A)` 的 F 按 `ctor_head_map` 换成实参的构造器名（`Vec`/`Box`）。
///    判据全部在类型层：`ctor_head_map` + `substitute_ctor_heads`，本函数只负责按序调用。
pub fn apply_params(
    body: &StructBody,
    args: &[MonoType],
) -> Vec<StructFieldInfo> {
    if body.params.is_empty() || args.is_empty() {
        return body.fields.clone();
    }
    let mut bindings: HashMap<String, MonoType> = HashMap::new();
    for (slot, arg) in body.params.iter().zip(args.iter()) {
        match slot {
            ParamSlot::Type(name) | ParamSlot::Const(name) => {
                bindings.insert(name.clone(), arg.clone());
            }
        }
    }
    // 第 4 步：构造器变量在**应用头部**的重绑（从 `sema/environment.rs` 下沉）。
    // `F(A)` 的 F 绑到对应位实参的构造器名（`Vec`/`Box`），不是同位类型替换。
    let type_names: Vec<String> = body
        .params
        .iter()
        .filter_map(|slot| match slot {
            ParamSlot::Type(name) => Some(name.clone()),
            ParamSlot::Const(_) => None,
        })
        .collect();
    let head_map = crate::frontend::core::types::substitute::ctor_head_map(&type_names, args);
    body.fields
        .iter()
        .map(|field| StructFieldInfo {
            ty: crate::frontend::core::types::substitute::substitute_ctor_heads(
                &substitute_param_names(&field.ty, &bindings),
                &head_map,
            ),
            name: field.name.clone(),
            quantity: field.quantity,
            is_mut: field.is_mut,
            has_default: field.has_default,
        })
        .collect()
}

/// 把一次实例化落成 `StructType`：`args` 记在出现处，**定义体共享**（`Arc::clone`）。
///
/// 字段表**不再**随实例落一份：`instantiated_fields()` 用 `apply_params(body, args)` 现算，
/// 所以实例与声明体指向同一个 `Arc<StructBody>`（可 `Arc::ptr_eq` 核）。这样「每处出现带一份
/// 字段表」才真正消失；代价是每次读字段表要算一次（`Eq`/`Hash`/`Debug` 因此各多一次分配，
pub fn instantiate_struct(
    s: &StructType,
    args: &[MonoType],
) -> StructType {
    StructType::new(
        s.identity.clone(),
        args.to_vec(),
        Arc::clone(&s.body),
        s.shape,
    )
}

/// 形参名 → 实参的逐层替换（只替换表里登记的名字，其余原样）。
fn substitute_param_names(
    ty: &MonoType,
    bindings: &HashMap<String, MonoType>,
) -> MonoType {
    match ty {
        MonoType::TypeRef(name) => bindings
            .get(name.bare())
            .cloned()
            .unwrap_or_else(|| ty.clone()),
        MonoType::Ref { mutable, inner } => MonoType::Ref {
            mutable: *mutable,
            inner: Box::new(substitute_param_names(inner, bindings)),
        },
        MonoType::Generic { name, args } => MonoType::Generic {
            name: name.clone(),
            args: args
                .iter()
                .map(|a| substitute_param_names(a, bindings))
                .collect(),
        },
        MonoType::Fn {
            params,
            return_type,
        } => MonoType::Fn {
            params: params
                .iter()
                .map(|p| substitute_param_names(p, bindings))
                .collect(),
            return_type: Box::new(substitute_param_names(return_type, bindings)),
        },
        MonoType::Struct(s) => MonoType::Struct(StructType::new(
            s.identity.clone(),
            s.args.clone(),
            Arc::new(StructBody::new(
                s.body.params.clone(),
                s.body
                    .fields
                    .iter()
                    .map(|f| StructFieldInfo {
                        ty: substitute_param_names(&f.ty, bindings),
                        ..f.clone()
                    })
                    .collect(),
                s.body.methods.clone(),
                s.body.interfaces.clone(),
            )),
            s.shape,
        )),
        _ => ty.clone(),
    }
}

/// 相等口径（R9 + 6.9.5-B.1a 的零行为约束）。
///
/// * `has_default` **不参与**：旧 `StructType` 的 Eq 只比 `name` + `fields`，
///   默认值标记不在其中——零行为要求保持。
/// * `is_mut` **也不参与**：同上（可变性由 `TypeConstraintSolver::unify` 的
///   Struct 臂**单独**逐字段比较，与旧实现比较可变性向量的口径相同）。
/// * `quantity` **参与**：`Some(Zero)`（witness-bearing 记录）与 `None`（data
///   记录）是不同类型，缓存的键必须区分。
impl PartialEq for StructFieldInfo {
    fn eq(
        &self,
        other: &Self,
    ) -> bool {
        self.name == other.name && self.ty == other.ty && self.quantity == other.quantity
    }
}

impl Eq for StructFieldInfo {}

impl Hash for StructFieldInfo {
    fn hash<H: Hasher>(
        &self,
        state: &mut H,
    ) {
        // 与 Eq 同口径（Eq 忽略的字段不得进 Hash）
        self.name.hash(state);
        self.ty.hash(state);
        self.quantity.hash(state);
    }
}

/// 打印边界：`StructType` 的 Debug 保持**旧形态**（6.9.5-B.1a / R7）。
///
/// 字段表从 `Vec<(String, MonoType)>` 收敛成 `Vec<StructFieldInfo>` 后，派生 Debug
/// 会把每项打印成 `StructFieldInfo { .. }`，任何以 `{:?}` 渲染类型的快照、诊断、
/// `dump` 都会跟着漂移。故在这里把一致性收在**打印边界**（同 `Param` 的先例）：
/// `fields` 仍按 `[(名字, 类型)]` 打印，其余段与派生形态一致。
///
/// 被删掉的两个并行向量（旧的字段可变性/默认值标记）不再打印：它们已不是
/// `StructType` 的事实，其信息在同一条记录里（`is_mut`/`has_default`）。
impl fmt::Debug for StructType {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        f.debug_struct("StructType")
            .field("name", &self.identity)
            .field("fields", &LegacyFieldList(&self.instantiated_fields()))
            .field("methods", self.methods())
            .field("interfaces", self.interfaces())
            .finish()
    }
}

/// `StructType.fields` 的旧打印形态：`[(名字, 类型)]`。
struct LegacyFieldList<'a>(&'a [StructFieldInfo]);

impl fmt::Debug for LegacyFieldList<'_> {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|field| (&field.name, &field.ty)))
            .finish()
    }
}

impl StructType {
    /// 检查指定字段是否可变
    pub fn field_is_mut(
        &self,
        field_name: &str,
    ) -> Option<bool> {
        self.instantiated_fields()
            .iter()
            .find(|field| field.name == field_name)
            .map(|field| field.is_mut)
    }
}

/// 字段量词事实的唯一读数：`Some(Quantity::Zero)` = witness 字段。
///
/// **这是全仓唯一把「量词读数」翻译成「witness 布尔」的地方**（6.9.5-B.1b /
/// H2）。AST 的 `crate::ast::StructField::quantity`、IR 的
/// `crate::middle::ir::ir::TypeDeclField::quantity` 与本文件的
/// `StructFieldInfo::quantity` 是同一事实的三个投影；任何「跳过 witness」
/// 的映射都必须从本函数派生，不得各写一份 `== Some(Zero)`。
pub fn quantity_is_witness(quantity: Option<crate::ast::Quantity>) -> bool {
    quantity == Some(crate::ast::Quantity::Zero)
}

/// 声明序字段索引 → 运行期数据索引（6.9.5-B.1b / H2 的唯一映射点）。
///
/// witness 字段不占运行期槽：命中 witness ⇒ `None`（值级访问必须被拒绝，
/// 不是「字段不存在」）；数据字段返回它前面有多少个数据字段。
/// 越界同样返回 `None`。
///
/// 接受 `Option<Quantity>` 的迭代器而不是具体字段类型：AST / IR / Mono 三侧
/// 的字段表结构不同，但映射只有这一份实现（调用方传
/// `fields.iter().map(|f| f.quantity)`）。
pub fn runtime_field_index<I>(
    quantities: I,
    declared_index: usize,
) -> Option<usize>
where
    I: IntoIterator<Item = Option<crate::ast::Quantity>>,
{
    let mut runtime_index = 0usize;
    for (index, quantity) in quantities.into_iter().enumerate() {
        if index == declared_index {
            return if quantity_is_witness(quantity) {
                None
            } else {
                Some(runtime_index)
            };
        }
        if !quantity_is_witness(quantity) {
            runtime_index += 1;
        }
    }
    None
}

/// 运行期数据槽个数 = 非 witness 字段数（构造参数个数、局部槽布局的唯一来源）。
pub fn runtime_field_count<I>(quantities: I) -> usize
where
    I: IntoIterator<Item = Option<crate::ast::Quantity>>,
{
    quantities
        .into_iter()
        .filter(|quantity| !quantity_is_witness(*quantity))
        .count()
}

/// 量词序列中是否存在 witness 字段（记录是否 witness-bearing）。
pub fn quantities_are_witness_bearing<I>(quantities: I) -> bool
where
    I: IntoIterator<Item = Option<crate::ast::Quantity>>,
{
    quantities.into_iter().any(quantity_is_witness)
}

impl StructFieldInfo {
    /// 本字段是否 witness（编译期证据，运行期无数据槽）。
    pub fn is_witness(&self) -> bool {
        quantity_is_witness(self.quantity)
    }
}

/// 记录是否 witness-bearing：任一字段是 witness。
pub fn is_witness_bearing(fields: &[StructFieldInfo]) -> bool {
    quantities_are_witness_bearing(fields.iter().map(|field| field.quantity))
}
// 4.9.11 P3：`StructType` 的相等 / 哈希切到「shape ∧ identity ∧ 实参」。
//
// 判据（v4 已批）：
// - shape 不等 ⇒ **直接不等**（`Nominal` 与 `Synthetic` 是两种东西，不互相比较）；
// - identity 不等 ⇒ 不等；
// - `Nominal`：比**实例化实参**（不再 materialize 字段表——这就是本项的目的：
//   字段表只在定义体里有一份，名义相等不再看它）；
// - `Synthetic`（匿名记录 / 注解物化）：仍按**字段**比较——它是结构内联的，没有身份可依。
//
// 幽灵实参因此翻转（语义修正分流 A 类）：`Phantom(T) = { x: Int }` 的 `Phantom(Int)` 与
// `Phantom(String)` 改后**不等**——形参虽未被字段使用，实参仍是这次出现的一部分。
impl PartialEq for StructType {
    fn eq(
        &self,
        other: &Self,
    ) -> bool {
        if self.shape != other.shape || self.identity != other.identity {
            return false;
        }
        match self.shape {
            Shape::Nominal => self.args == other.args,
            Shape::Synthetic => self.instantiated_fields() == other.instantiated_fields(),
        }
    }
}

impl Eq for StructType {}

impl Hash for StructType {
    fn hash<H: std::hash::Hasher>(
        &self,
        state: &mut H,
    ) {
        // 与 `PartialEq` 同口径：先 shape、再 identity，再按同一分支写 args 或 fields。
        self.shape.hash(state);
        self.identity.hash(state);
        match self.shape {
            Shape::Nominal => self.args.hash(state),
            Shape::Synthetic => self.instantiated_fields().hash(state),
        }
    }
}

/// 枚举类型
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EnumType {
    pub name: Nominal,
    pub variants: Vec<String>,
}

/// 多态类型（带泛型参数和Const泛型参数）
///
/// 包含泛型变量列表、Const泛型变量列表和类型体，用于表示泛型函数或泛型类型的签名
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolyType {
    /// 类型泛型变量列表（按顺序）
    pub type_binders: Vec<TypeVar>,
    /// Const泛型变量列表（按顺序）
    pub const_binders: Vec<ConstVarDef>,
    /// 类型体
    pub body: MonoType,
}

impl PolyType {
    /// 创建新的多态类型（仅类型泛型）
    pub fn new(
        type_binders: Vec<TypeVar>,
        body: MonoType,
    ) -> Self {
        PolyType {
            type_binders,
            const_binders: Vec::new(),
            body,
        }
    }

    /// 创建新的多态类型（包含Const泛型）
    pub fn new_with_const(
        type_binders: Vec<TypeVar>,
        const_binders: Vec<ConstVarDef>,
        body: MonoType,
    ) -> Self {
        PolyType {
            type_binders,
            const_binders,
            body,
        }
    }

    /// 创建单态类型（无泛型）
    pub fn mono(body: MonoType) -> Self {
        PolyType {
            type_binders: Vec::new(),
            const_binders: Vec::new(),
            body,
        }
    }

    /// 获取类型的字符串表示
    pub fn type_name(&self) -> String {
        self.body.type_name()
    }

    /// 检查是否为空泛型（无类型参数）
    pub fn is_mono(&self) -> bool {
        self.type_binders.is_empty() && self.const_binders.is_empty()
    }
}

impl fmt::Display for PolyType {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        write!(f, "{}", self.type_name())
    }
}

// ==================== 栈安全深拷贝的辅助（issue #447） ====================

/// 用按序克隆好的子节点重建节点（`children` 数量必须等于
/// [`MonoType::type_children`] 的枚举）。
fn rebuild_with_children(
    node: &MonoType,
    children: Vec<MonoType>,
) -> MonoType {
    let mut it = children.into_iter();
    match node {
        MonoType::Generic { name, .. } => MonoType::Generic {
            name: name.clone(),
            args: it.collect(),
        },
        // 与 `type_children` 对称：Struct 的子节点只有 args，body 走 `Arc` 共享。
        MonoType::Struct(s) => MonoType::Struct(StructType::new(
            s.identity.clone(),
            it.collect(),
            Arc::clone(&s.body),
            s.shape,
        )),
        MonoType::Fn { params, .. } => {
            let n = params.len();
            let params = it.by_ref().take(n).collect();
            let return_type = Box::new(it.next().unwrap_or(MonoType::Void));
            MonoType::Fn {
                params,
                return_type,
            }
        }
        MonoType::Ref { mutable, .. } => MonoType::Ref {
            mutable: *mutable,
            inner: Box::new(it.next().unwrap_or(MonoType::Void)),
        },
        MonoType::Union(_) => MonoType::Union(it.collect()),
        MonoType::Intersection(_) => MonoType::Intersection(it.collect()),
        MonoType::AssocType { assoc_name, .. } => MonoType::AssocType {
            host_type: Box::new(it.next().unwrap_or(MonoType::Void)),
            assoc_name: assoc_name.clone(),
            assoc_args: it.collect(),
        },
        MonoType::Literal { name, value, .. } => MonoType::Literal {
            name: name.clone(),
            base_type: Box::new(it.next().unwrap_or(MonoType::Void)),
            value: value.clone(),
        },
        MonoType::MetaType { universe_level, .. } => MonoType::MetaType {
            universe_level: universe_level.clone(),
            type_params: it.collect(),
        },
        MonoType::Refined { constraint, .. } => MonoType::Refined {
            base: Box::new(it.next().unwrap_or(MonoType::Void)),
            constraint: constraint.clone(),
        },
        MonoType::DepFn { params, .. } => {
            let n = params.len();
            let tys: Vec<MonoType> = it.by_ref().take(n).collect();
            let return_type = Box::new(it.next().unwrap_or(MonoType::Void));
            let rebuilt_params = params
                .iter()
                .zip(tys)
                .map(|(p, ty)| DepParam {
                    name: p.name.clone(),
                    ty,
                })
                .collect();
            MonoType::DepFn {
                params: rebuilt_params,
                return_type,
            }
        }
        // 无类型子节点：派生克隆（浅）
        other => other.clone(),
    }
}
