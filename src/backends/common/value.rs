//! Runtime value type system for YaoXiang
//!
//! This module implements `RuntimeValue`, the unified representation of all values
//! in YaoXiang programs at runtime.

use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Wrapper for `*mut c_void` that implements Send + Sync.
///
/// # Safety
/// OpaqueHandle pointers are never dereferenced by YaoXiang — they are only
/// passed to C functions or stored as tokens. This makes them safe to send
/// between threads, as no data race on the pointed-to memory is possible
/// through YaoXiang's use of the pointer.
#[derive(Clone, Copy)]
pub struct OpaquePtr(pub *mut std::ffi::c_void);
unsafe impl Send for OpaquePtr {}
unsafe impl Sync for OpaquePtr {}

impl std::fmt::Debug for OpaquePtr {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.debug_tuple("OpaquePtr").field(&self.0).finish()
    }
}

impl PartialEq for OpaquePtr {
    fn eq(
        &self,
        other: &Self,
    ) -> bool {
        self.0 == other.0
    }
}
impl Eq for OpaquePtr {}

impl Hash for OpaquePtr {
    fn hash<H: Hasher>(
        &self,
        state: &mut H,
    ) {
        self.0.hash(state);
    }
}

/// Integer width variants
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntWidth {
    I8,
    I16,
    I32,
    I64,
    I128,
    ISize,
    U8,
    U16,
    U32,
    U64,
    U128,
    USize,
}

/// Float width variants
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FloatWidth {
    F32,
    F64,
}

/// Pointer kind for unsafe operations
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PtrKind {
    Const, // *const T
    Mut,   // *mut T
}

/// Value type enumeration for type queries and assertions
///
/// Represents the type of a runtime value, used for type checking and reflection.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ValueType {
    /// Void value (empty)
    Void,
    /// Boolean
    Bool,
    /// Integer with specific width
    Int(IntWidth),
    /// Float with specific width
    Float(FloatWidth),
    /// Character (Unicode code point)
    Char,
    /// String (reference, `Arc<str>`)
    String,
    /// Byte array
    Bytes,
    /// Tuple with element types
    Tuple(Vec<ValueType>),
    /// Range 值类型（#302）
    Range,
    /// Fixed-size array
    Array {
        /// Element type
        element: Box<ValueType>,
    },
    /// Dynamic list/array
    List,
    /// Dictionary/map
    Dict,
    /// User-defined struct type
    Struct(TypeId),
    /// Enum/union type
    Enum(TypeId),
    /// Function type
    Function(FunctionId),
    /// 原生函数值（#492）：按限定名引用的原生导出（std 内建）
    NativeFunction,
    /// Reference type (ref T) - thread-safe Arc
    Ref(Box<ValueType>),
    /// Arc reference (same as Ref in runtime)
    Arc(Box<ValueType>),
    /// Weak reference (does not increase ref count)
    Weak(Box<ValueType>),
    /// Async value for concurrent model
    Async(Box<ValueType>),
    /// Raw pointer (only in unsafe blocks)
    Ptr(PtrKind),
    /// FFI opaque handle type
    OpaqueHandle,
}

/// Type ID for runtime type identification
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TypeId(pub u32);

impl TypeId {
    /// RFC-010: std 预置和类型的固定身份（`Result` / `Option` 的构造器路径
    /// 与 Rust 侧 native 构造共用）。
    pub const RESULT: TypeId = TypeId(100);
    pub const OPTION: TypeId = TypeId(101);

    /// 和类型名的**确定性身份**：同一名字全进程必得同一 ID，与解释器实例、
    /// 线程、构造顺序无关。
    ///
    /// 为何不用「每解释器实例首次构造递增」：那使身份绑定在实例与顺序上——
    /// 主线程先构造 `Color`、任务体先构造 `Other` 时，同名和类型在两边会拿到
    /// 不同 ID，而 Enum 相等比 ID，跨解释器比较就静默判不等。
    /// （当前两个运行时都把任务跑在同一线程，故实测未复现；但这是机制缺陷，
    ///   任何把任务分到别处执行的改动都会让它变成用户可见的错值。）
    ///
    /// 用**进程级注册表**而非名字哈希：哈希有碰撞（两个不同和类型偶然判等），
    /// 注册表既无碰撞又稳定。读多写少（只在首次构造某名字时写），锁开销可忽略。
    pub fn for_sum_name(name: &str) -> TypeId {
        if let Some(v) = sum_type_ids().read().unwrap().get(name) {
            return TypeId(*v);
        }
        let mut w = sum_type_ids().write().unwrap();
        // 双检：拿写锁期间可能已被另一线程登记
        if let Some(v) = w.get(name) {
            return TypeId(*v);
        }
        let id = NEXT_SUM_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        w.insert(name.to_string(), id);
        TypeId(id)
    }
}

/// 和类型名 → 身份（进程级，预置 `Result`/`Option` 与 native 侧常量同值）。
fn sum_type_ids() -> &'static std::sync::RwLock<std::collections::HashMap<String, u32>> {
    use std::sync::{LazyLock, RwLock};
    static IDS: LazyLock<RwLock<std::collections::HashMap<String, u32>>> = LazyLock::new(|| {
        RwLock::new(std::collections::HashMap::from([
            ("Result".to_string(), 100),
            ("Option".to_string(), 101),
        ]))
    });
    &IDS
}

/// 用户和类型身份起点（预置段之后）。
static NEXT_SUM_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(102);

impl TypeId {
    /// Enum/sum type (includes Result, Option). Matches MonoTypeExt::to_type_id().
    pub const ENUM: TypeId = TypeId(21);
    /// Struct/record type (includes Error). Matches MonoTypeExt::to_type_id().
    pub const STRUCT: TypeId = TypeId(20);
}

/// Function ID for runtime function identification
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FunctionId(pub u32);

/// Task ID for async scheduling
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TaskId(pub usize);

/// Async state for lazy evaluation
#[derive(Debug, Clone, PartialEq, Hash)]
pub enum AsyncState {
    /// Synchronously ready value
    Ready(Box<RuntimeValue>),
    /// Pending computation task (lazy evaluation)
    Pending(TaskId),
    /// Computation error
    Error(Box<RuntimeValue>),
}

/// Async value for the concurrent model
#[derive(Debug, Clone, PartialEq, Hash)]
pub struct AsyncValue {
    /// Actual value or computation task
    pub state: Box<AsyncState>,
    /// Value type for type checking
    pub value_type: ValueType,
}

/// Function value (closure with captured environment)
#[derive(Debug, Clone, PartialEq, Hash)]
pub struct FunctionValue {
    /// Function ID
    pub func_id: FunctionId,
    /// Captured environment variables (closure)
    pub env: Vec<RuntimeValue>,
}

/// Runtime value - unified representation of all YaoXiang values
///
/// # Design Principles
/// - Uses `enum` for easy pattern matching
/// - `Arc` for shared ownership
/// - Handle-based storage for collections
#[derive(Debug, Clone, Default)]
pub enum RuntimeValue {
    /// Void value (empty)
    #[default]
    Void,

    /// Boolean (small object, stored directly)
    Bool(bool),

    /// Integer (small object, stored directly)
    Int(i64),

    /// Float (small object, stored directly)
    Float(f64),

    /// Character (Unicode code point)
    Char(u32),

    /// String (shared string, `Arc<str>`)
    String(Arc<str>),

    /// Byte array
    Bytes(Arc<[u8]>),

    /// Tuple (stored on heap via handle for efficient cloning)
    Tuple(super::heap::Handle),

    /// Range 值（#302）：三标量不可变记录，内联不进堆——
    /// 正式运行时身份（打印/相等/类型查询不再是 Tuple 外壳）
    Range { start: i64, end: i64, step: i64 },

    /// Fixed-size array (stored on heap via handle)
    Array(super::heap::Handle),

    /// Dynamic list (stored on heap via handle for efficient modification)
    List(super::heap::Handle),

    /// Dictionary (stored on heap via handle)
    Dict(super::heap::Handle),

    /// Struct instance (fields stored on heap via handle)
    Struct {
        /// Type ID for type queries and field access
        type_id: TypeId,
        /// Field values handle (stored on heap for efficient cloning)
        fields: super::heap::Handle,
        /// Virtual method table (method name -> function)
        vtable: Vec<(String, FunctionValue)>,
    },

    /// Enum variant
    Enum {
        /// Type ID
        type_id: TypeId,
        /// Variant index
        variant_id: u32,
        /// Variant payload (Void if no payload)
        payload: Box<RuntimeValue>,
    },

    /// Function closure (captures environment)
    Function(FunctionValue),

    /// 原生函数值（#492）：按限定名引用的原生导出（std 内建）。
    ///
    /// 与 [`RuntimeValue::Function`] 并列而不是复用它——原生函数没有 IR 函数体，
    /// `FunctionId`（函数表索引）对它无意义；**名字**（FFI 注册表里的限定名）就是
    /// 它的运行时身份，`CallDyn` 据此按名分发。IR/字节码侧由
    /// [`crate::middle::ir::ir::ConstValue::NativeFn`] 承载同一个名字，
    /// 「某个导出是不是原生函数」只由
    /// `ModuleRegistry::is_native_fn_export` 判一次。
    NativeFunction(Arc<str>),

    /// Thread-safe reference count (ref T keyword runtime representation)
    Arc(Arc<RuntimeValue>),

    /// Weak reference (does not increase ref count)
    Weak(std::sync::Weak<RuntimeValue>),

    /// Async value for concurrent model
    Async(Box<AsyncValue>),

    /// Raw pointer (only for unsafe blocks)
    Ptr {
        /// Pointer kind
        kind: PtrKind,
        /// Memory address
        address: usize,
        /// Pointed type ID
        type_id: TypeId,
    },

    /// FFI opaque handle — pointer-sized value owned by external library
    /// YaoXiang only holds the pointer without dereferencing
    OpaqueHandle { type_name: String, ptr: OpaquePtr },
}

// Type Query Methods

impl RuntimeValue {
    /// Get the static type of this value
    pub fn value_type(
        &self,
        _heap: Option<&super::heap::Heap>,
    ) -> ValueType {
        match self {
            RuntimeValue::Void => ValueType::Void,
            RuntimeValue::Bool(_) => ValueType::Bool,
            RuntimeValue::Int(_) => ValueType::Int(IntWidth::I64),
            RuntimeValue::Float(_) => ValueType::Float(FloatWidth::F64),
            RuntimeValue::Char(_) => ValueType::Char,
            RuntimeValue::String(_) => ValueType::String,
            RuntimeValue::Bytes(_) => ValueType::Bytes,
            RuntimeValue::Tuple(handle) => {
                if let super::heap::HeapValue::Tuple(items) = &*handle.lock() {
                    return ValueType::Tuple(items.iter().map(|v| v.value_type(None)).collect());
                }
                ValueType::Tuple(vec![])
            }
            RuntimeValue::Array(handle) => {
                if let super::heap::HeapValue::Array(items) = &*handle.lock() {
                    return ValueType::Array {
                        element: Box::new(
                            items
                                .first()
                                .map(|v| v.value_type(None))
                                .unwrap_or(ValueType::Void),
                        ),
                    };
                }
                ValueType::Array {
                    element: Box::new(ValueType::Void),
                }
            }
            RuntimeValue::List(_) => ValueType::List,
            RuntimeValue::Range { .. } => ValueType::Range,
            RuntimeValue::Dict(_) => ValueType::Dict,
            RuntimeValue::Struct { type_id, .. } => ValueType::Struct(*type_id),
            RuntimeValue::Enum { type_id, .. } => ValueType::Enum(*type_id),
            RuntimeValue::Function(f) => ValueType::Function(f.func_id),
            RuntimeValue::NativeFunction(_) => ValueType::NativeFunction,
            RuntimeValue::Arc(inner) => ValueType::Arc(Box::new(inner.value_type(_heap))),
            RuntimeValue::Weak(_) => ValueType::Weak(Box::new(ValueType::Void)),
            RuntimeValue::Async(v) => ValueType::Async(Box::new(v.value_type.clone())),
            RuntimeValue::Ptr { kind, .. } => ValueType::Ptr(*kind),
            RuntimeValue::OpaqueHandle { .. } => ValueType::OpaqueHandle,
        }
    }

    /// Get the static type of this value (convenience method without heap)
    pub fn value_type_simple(&self) -> ValueType {
        self.value_type(None)
    }

    /// 转为 `bool`；仅接受 `Bool` 值。
    ///
    /// 此前 `Int` 会被当作真值（`i != 0`）。该宽松行为无处依赖：
    /// - 条件位置（`if` / `while` / `JmpIf`）的条件由类型检查器强制为
    ///   `Bool`——写 `if x`（x 为 Int）报 E1002，编译期即拦截
    /// - `list.filter` / `range.filter` 的签名是 `(T) -> Bool`
    ///   （`stdlib.md §filter`），谓词必为 Bool
    ///
    /// 故保留 Int 分支属静默接受（#271 族）：它会让「非 Bool 值意外进入
    /// 条件位置」这类编译缺陷在运行时表现为「非零即真」，掩盖问题。
    pub fn to_bool(&self) -> Option<bool> {
        match self {
            RuntimeValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Convert to i64
    pub fn to_int(&self) -> Option<i64> {
        match self {
            RuntimeValue::Int(i) => Some(*i),
            _ => None,
        }
    }

    /// Convert to f64
    pub fn to_float(&self) -> Option<f64> {
        match self {
            RuntimeValue::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// Check if this is an Arc (ref keyword)
    pub fn is_arc(&self) -> bool {
        matches!(self, RuntimeValue::Arc(_))
    }

    /// Get method from vtable by name
    pub fn get_method(
        &self,
        name: &str,
    ) -> Option<&FunctionValue> {
        match self {
            RuntimeValue::Struct { vtable, .. } => {
                vtable.iter().find(|(n, _)| n == name).map(|(_, f)| f)
            }
            RuntimeValue::Function(f) => Some(f),
            _ => None,
        }
    }
}

// Ownership Operations

impl RuntimeValue {
    /// Clone: explicit copy
    pub fn explicit_clone(&self) -> Self {
        match self {
            RuntimeValue::Void => RuntimeValue::Void,
            RuntimeValue::Bool(b) => RuntimeValue::Bool(*b),
            RuntimeValue::Int(i) => RuntimeValue::Int(*i),
            RuntimeValue::Float(f) => RuntimeValue::Float(*f),
            RuntimeValue::Char(c) => RuntimeValue::Char(*c),
            RuntimeValue::String(s) => RuntimeValue::String(s.clone()),
            RuntimeValue::Bytes(b) => RuntimeValue::Bytes(b.clone()),
            // #492：原生函数值是不可变身份（名字共享），克隆即复制名字
            RuntimeValue::NativeFunction(name) => RuntimeValue::NativeFunction(name.clone()),
            RuntimeValue::Tuple(_)
            | RuntimeValue::Array(_)
            | RuntimeValue::List(_)
            | RuntimeValue::Dict(_) => RuntimeValue::Void,
            RuntimeValue::Range { start, end, step } => RuntimeValue::Range {
                start: *start,
                end: *end,
                step: *step,
            },
            RuntimeValue::Struct {
                type_id,
                fields,
                vtable,
            } => RuntimeValue::Struct {
                type_id: *type_id,
                fields: fields.clone(),
                vtable: vtable.clone(),
            },
            RuntimeValue::Enum {
                type_id,
                variant_id,
                payload,
            } => RuntimeValue::Enum {
                type_id: *type_id,
                variant_id: *variant_id,
                payload: Box::new((**payload).clone()),
            },
            RuntimeValue::Function(f) => RuntimeValue::Function(f.clone()),
            RuntimeValue::Arc(arc) => RuntimeValue::Arc(arc.clone()),
            RuntimeValue::Weak(weak) => RuntimeValue::Weak(weak.clone()),
            RuntimeValue::Async(a) => RuntimeValue::Async(a.clone()),
            RuntimeValue::Ptr {
                kind,
                address,
                type_id,
            } => RuntimeValue::Ptr {
                kind: *kind,
                address: *address,
                type_id: *type_id,
            },
            RuntimeValue::OpaqueHandle { type_name, ptr } => RuntimeValue::OpaqueHandle {
                type_name: type_name.clone(),
                ptr: *ptr,
            },
        }
    }

    /// Clone with heap access (properly handles handle types)
    pub fn explicit_clone_with_heap(
        &self,
        heap: &mut super::heap::Heap,
    ) -> Self {
        match self {
            RuntimeValue::Void => RuntimeValue::Void,
            RuntimeValue::Bool(b) => RuntimeValue::Bool(*b),
            RuntimeValue::Int(i) => RuntimeValue::Int(*i),
            RuntimeValue::Float(f) => RuntimeValue::Float(*f),
            RuntimeValue::Char(c) => RuntimeValue::Char(*c),
            RuntimeValue::String(s) => RuntimeValue::String(s.clone()),
            RuntimeValue::Bytes(b) => RuntimeValue::Bytes(b.clone()),
            // #492：原生函数值是不可变身份（名字共享），克隆即复制名字
            RuntimeValue::NativeFunction(name) => RuntimeValue::NativeFunction(name.clone()),
            RuntimeValue::Range { start, end, step } => RuntimeValue::Range {
                start: *start,
                end: *end,
                step: *step,
            },
            RuntimeValue::Tuple(handle) => {
                let items_copy: Vec<RuntimeValue> =
                    if let super::heap::HeapValue::Tuple(items) = &*handle.lock() {
                        items.clone()
                    } else {
                        vec![]
                    };
                let cloned = items_copy
                    .into_iter()
                    .map(|v| v.explicit_clone_with_heap(heap))
                    .collect();
                RuntimeValue::Tuple(heap.allocate(super::heap::HeapValue::Tuple(cloned)))
            }
            RuntimeValue::Array(handle) => {
                let items_copy: Vec<RuntimeValue> =
                    if let super::heap::HeapValue::Array(items) = &*handle.lock() {
                        items.clone()
                    } else {
                        vec![]
                    };
                let cloned = items_copy
                    .into_iter()
                    .map(|v| v.explicit_clone_with_heap(heap))
                    .collect();
                RuntimeValue::Array(heap.allocate(super::heap::HeapValue::Array(cloned)))
            }
            RuntimeValue::List(handle) => {
                let items_copy: Vec<RuntimeValue> =
                    if let super::heap::HeapValue::List(items) = &*handle.lock() {
                        items.clone()
                    } else {
                        vec![]
                    };
                let cloned = items_copy
                    .into_iter()
                    .map(|v| v.explicit_clone_with_heap(heap))
                    .collect();
                RuntimeValue::List(heap.allocate(super::heap::HeapValue::List(cloned)))
            }
            RuntimeValue::Dict(handle) => {
                let map_copy: HashMap<RuntimeValue, RuntimeValue> =
                    if let super::heap::HeapValue::Dict(map) = &*handle.lock() {
                        map.clone()
                    } else {
                        HashMap::new()
                    };
                let cloned = map_copy
                    .into_iter()
                    .map(|(k, v)| {
                        (
                            k.explicit_clone_with_heap(heap),
                            v.explicit_clone_with_heap(heap),
                        )
                    })
                    .collect();
                RuntimeValue::Dict(heap.allocate(super::heap::HeapValue::Dict(cloned)))
            }
            RuntimeValue::Struct {
                type_id,
                fields,
                vtable,
            } => {
                let items_copy: Vec<RuntimeValue> =
                    if let super::heap::HeapValue::Tuple(items) = &*fields.lock() {
                        items.clone()
                    } else {
                        vec![]
                    };
                let cloned = items_copy
                    .into_iter()
                    .map(|v| v.explicit_clone_with_heap(heap))
                    .collect();
                RuntimeValue::Struct {
                    type_id: *type_id,
                    fields: heap.allocate(super::heap::HeapValue::Tuple(cloned)),
                    vtable: vtable.clone(),
                }
            }
            RuntimeValue::Enum {
                type_id,
                variant_id,
                payload,
            } => RuntimeValue::Enum {
                type_id: *type_id,
                variant_id: *variant_id,
                payload: Box::new((**payload).explicit_clone_with_heap(heap)),
            },
            RuntimeValue::Function(f) => RuntimeValue::Function(f.clone()),
            RuntimeValue::Arc(arc) => RuntimeValue::Arc(arc.clone()),
            RuntimeValue::Weak(weak) => RuntimeValue::Weak(weak.clone()),
            RuntimeValue::Async(a) => RuntimeValue::Async(a.clone()),
            RuntimeValue::Ptr {
                kind,
                address,
                type_id,
            } => RuntimeValue::Ptr {
                kind: *kind,
                address: *address,
                type_id: *type_id,
            },
            RuntimeValue::OpaqueHandle { type_name, ptr } => RuntimeValue::OpaqueHandle {
                type_name: type_name.clone(),
                ptr: *ptr,
            },
        }
    }

    /// Upgrade Weak to Arc (returns Option)
    pub fn upgrade(&self) -> Option<RuntimeValue> {
        match self {
            RuntimeValue::Weak(weak) => weak.upgrade().map(RuntimeValue::Arc),
            _ => None,
        }
    }

    /// Create Weak from Arc
    pub fn from_arc_into_weak(arc: RuntimeValue) -> Self {
        if let RuntimeValue::Arc(inner) = arc {
            RuntimeValue::Weak(std::sync::Arc::downgrade(&inner))
        } else {
            RuntimeValue::Void
        }
    }

    /// Convert to Arc (ref keyword runtime representation)
    pub fn into_arc(self) -> Self {
        RuntimeValue::Arc(Arc::new(self))
    }
}

// Display Implementation

impl fmt::Display for RuntimeValue {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        match self {
            RuntimeValue::Void => write!(f, "void"),
            RuntimeValue::Bool(b) => write!(f, "{}", b),
            RuntimeValue::Int(i) => write!(f, "{}", i),
            RuntimeValue::Float(fl) => write!(f, "{}", fl),
            RuntimeValue::Char(c) => {
                if let Some(ch) = char::from_u32(*c) {
                    write!(f, "{}", ch)
                } else {
                    write!(f, "U+{:04X}", c)
                }
            }
            RuntimeValue::String(s) => write!(f, "{}", s),
            RuntimeValue::Bytes(b) => write!(f, "bytes[{}]", b.len()),
            RuntimeValue::Tuple(handle) => {
                write!(f, "tuple@{}", handle.raw())
            }
            RuntimeValue::Range { start, end, step } => {
                // #302：与源码字面量同构（同 io.rs 格式化）
                if *step == 1 {
                    write!(f, "{}..{}", start, end)
                } else {
                    write!(f, "{}..{}..{}", start, end, step)
                }
            }
            RuntimeValue::Array(handle) => {
                write!(f, "array@{}", handle.raw())
            }
            RuntimeValue::List(handle) => {
                write!(f, "list@{}", handle.raw())
            }
            RuntimeValue::Dict(handle) => {
                write!(f, "dict@{}", handle.raw())
            }
            RuntimeValue::Struct {
                type_id: _,
                fields,
                vtable: _,
            } => {
                write!(f, "struct@{}", fields.raw())
            }
            RuntimeValue::Enum {
                type_id: _,
                variant_id,
                payload: _,
            } => {
                write!(f, "enum::v{}", variant_id)
            }
            RuntimeValue::Function(_) => write!(f, "function"),
            RuntimeValue::NativeFunction(name) => write!(f, "nativefn<{}>", name),
            RuntimeValue::Arc(inner) => write!(f, "arc({})", inner),
            RuntimeValue::Weak(_) => write!(f, "weak(...)"),
            RuntimeValue::Async(_) => write!(f, "async"),
            RuntimeValue::Ptr { kind, address, .. } => write!(f, "ptr({:?}, {:#x})", kind, address),
            RuntimeValue::OpaqueHandle { type_name, .. } => write!(f, "opaque<{}>", type_name),
        }
    }
}

// PartialEq Implementation

impl PartialEq for RuntimeValue {
    fn eq(
        &self,
        other: &Self,
    ) -> bool {
        match (self, other) {
            (RuntimeValue::Void, RuntimeValue::Void) => true,
            (RuntimeValue::Bool(a), RuntimeValue::Bool(b)) => a == b,
            (RuntimeValue::Int(a), RuntimeValue::Int(b)) => a == b,
            (RuntimeValue::Float(a), RuntimeValue::Float(b)) => a.to_bits() == b.to_bits(),
            (RuntimeValue::Char(a), RuntimeValue::Char(b)) => a == b,
            (RuntimeValue::String(a), RuntimeValue::String(b)) => a.as_ref() == b.as_ref(),
            (RuntimeValue::Bytes(a), RuntimeValue::Bytes(b)) => a.as_ref() == b.as_ref(),
            (RuntimeValue::Tuple(a), RuntimeValue::Tuple(b)) => a == b,
            (
                RuntimeValue::Range {
                    start: s1,
                    end: e1,
                    step: p1,
                },
                RuntimeValue::Range {
                    start: s2,
                    end: e2,
                    step: p2,
                },
            ) => s1 == s2 && e1 == e2 && p1 == p2,
            (RuntimeValue::Array(a), RuntimeValue::Array(b)) => a == b,
            (RuntimeValue::List(a), RuntimeValue::List(b)) => a == b,
            (RuntimeValue::Dict(a), RuntimeValue::Dict(b)) => a == b,
            (
                RuntimeValue::Struct {
                    type_id: t1,
                    fields: f1,
                    vtable: _,
                },
                RuntimeValue::Struct {
                    type_id: t2,
                    fields: f2,
                    vtable: _,
                },
            ) => t1 == t2 && f1 == f2,
            (
                RuntimeValue::Enum {
                    type_id: t1,
                    variant_id: v1,
                    payload: p1,
                },
                RuntimeValue::Enum {
                    type_id: t2,
                    variant_id: v2,
                    payload: p2,
                },
            ) => t1 == t2 && v1 == v2 && p1 == p2,
            (RuntimeValue::Function(f1), RuntimeValue::Function(f2)) => f1 == f2,
            (RuntimeValue::NativeFunction(n1), RuntimeValue::NativeFunction(n2)) => n1 == n2,
            (RuntimeValue::Arc(a), RuntimeValue::Arc(b)) => a == b,
            // Weak equality is based on pointer identity
            (RuntimeValue::Weak(a), RuntimeValue::Weak(b)) => a.ptr_eq(b),
            (RuntimeValue::Async(a), RuntimeValue::Async(b)) => a == b,
            (
                RuntimeValue::Ptr {
                    kind: k1,
                    address: a1,
                    type_id: t1,
                },
                RuntimeValue::Ptr {
                    kind: k2,
                    address: a2,
                    type_id: t2,
                },
            ) => k1 == k2 && a1 == a2 && t1 == t2,
            (
                RuntimeValue::OpaqueHandle { ptr: p1, .. },
                RuntimeValue::OpaqueHandle { ptr: p2, .. },
            ) => p1 == p2,
            _ => false,
        }
    }
}

impl Eq for RuntimeValue {}

// ConstValue → RuntimeValue 转换

use crate::backends::ExecutorError;
use crate::frontend::core::types::const_data::ConstValue;

/// 「编译期 FFI 描述值到达运行期值转换点」的统一错误。
///
/// RFC-026 §1.1/1.2：Native.c("lib") 得到 LibraryRef（符号解析器），解析器应用
/// 符号名得到 ExternRef（外部引用）——二者都是编译期描述值：库在编译期 link、
/// 符号在编译期解析，最终绑定由 codegen 落为 FfiBinding；描述值本身没有运行时
/// 数据表示。它们出现在常量池装载或证明实参转换点，说明上游未在 codegen 前
/// 消解，此处以可定位错误拒绝而非 panic。
///
/// 病史：[`from_const_value`] 与解释器 `load_constant` 曾对这两个变体 `todo!()`
/// 直接 panic；.42 写侧已有同类拒绝（`src/middle/bytecode/file.rs`）。错误文案
/// 单一来源在此——消费点不得各写一份。
pub fn compile_time_ffi_error(description: &str) -> ExecutorError {
    ExecutorError::runtime_only(format!(
        "编译期 FFI 描述值 {description}：运行期没有数据表示，应在 codegen 前消解（FfiBinding）"
    ))
}

/// 将 ConstValue（编译期字面量）转为 RuntimeValue（解释器值）。
///
/// Phase 2.5: 证明函数的实参是 ConstValue，
/// 用此函数转为解释器可消费的 RuntimeValue。
/// 编译期 FFI 描述值（LibraryRef / ExternRef，RFC-026 §1.1/1.2）没有运行时
/// 表示，返回可定位错误——见 [`compile_time_ffi_error`]。
pub fn from_const_value(cv: &ConstValue) -> Result<RuntimeValue, ExecutorError> {
    match cv {
        ConstValue::Int(n) => Ok(RuntimeValue::Int(*n as i64)),
        ConstValue::Float(f) => Ok(RuntimeValue::Float(*f as f64)),
        ConstValue::Bool(b) => Ok(RuntimeValue::Bool(*b)),
        ConstValue::LibraryRef { mechanism, lib } => Err(compile_time_ffi_error(&format!(
            "LibraryRef(mechanism={mechanism}, lib={lib})"
        ))),
        ConstValue::ExternRef {
            mechanism,
            lib,
            symbol,
        } => Err(compile_time_ffi_error(&format!(
            "ExternRef(mechanism={mechanism}, lib={lib}, symbol={symbol})"
        ))),
    }
}

// Hash Implementation

impl Hash for RuntimeValue {
    fn hash<H: Hasher>(
        &self,
        state: &mut H,
    ) {
        core::mem::discriminant(self).hash(state);
        match self {
            RuntimeValue::Void => {}
            RuntimeValue::Bool(b) => b.hash(state),
            RuntimeValue::Int(i) => i.hash(state),
            RuntimeValue::Float(f) => f.to_bits().hash(state),
            RuntimeValue::Char(c) => c.hash(state),
            RuntimeValue::String(s) => s.as_ref().hash(state),
            RuntimeValue::Bytes(b) => b.as_ref().hash(state),
            RuntimeValue::Tuple(handle) => handle.hash(state),
            RuntimeValue::Range { start, end, step } => {
                start.hash(state);
                end.hash(state);
                step.hash(state);
            }
            RuntimeValue::Array(handle) => handle.hash(state),
            RuntimeValue::List(handle) => handle.hash(state),
            RuntimeValue::Dict(handle) => handle.hash(state),
            RuntimeValue::Struct {
                type_id,
                fields,
                vtable: _,
            } => {
                type_id.hash(state);
                fields.hash(state);
            }
            RuntimeValue::Enum {
                type_id,
                variant_id,
                payload: _,
            } => {
                type_id.hash(state);
                variant_id.hash(state);
            }
            RuntimeValue::Function(func) => func.func_id.hash(state),
            RuntimeValue::NativeFunction(name) => name.as_ref().hash(state),
            RuntimeValue::Arc(inner) => {
                core::mem::discriminant(&**inner).hash(state);
            }
            RuntimeValue::Weak(_) => {
                // Weak uses pointer identity for hashing
                core::mem::discriminant(self).hash(state);
            }
            RuntimeValue::Async(_) => {
                core::mem::discriminant(self).hash(state);
            }
            RuntimeValue::Ptr {
                kind,
                address,
                type_id,
            } => {
                kind.hash(state);
                address.hash(state);
                type_id.hash(state);
            }
            RuntimeValue::OpaqueHandle { type_name, ptr } => {
                type_name.hash(state);
                ptr.hash(state);
            }
        }
    }
}
