//! Standard library
//!
//! This module contains built-in functions and types.

/// 一行声明一个 NativeExport（handler 版）
macro_rules! export {
    ($name:literal, $native:literal, $sig:literal, $handler:ident) => {
        NativeExport::new($name, $native, $sig, $handler as $crate::std::NativeHandler)
    };
    // 常量导出形式（3 参数）保留：当前无调用者，但属公开宏接口的一部分，
    // 供后续以「求值函数」方式实现常量时使用。详见 plan 文档 D5。
    ($name:literal, $native:literal, $sig:literal) => {
        NativeExport::constant($name, $native, $sig)
    };
}

pub mod assert;
#[cfg(not(target_arch = "wasm32"))]
pub mod concurrent;
pub mod convert;
pub mod dict;
#[cfg(not(target_arch = "wasm32"))]
pub mod fs;
pub mod gen_docs;
pub mod gen_interfaces;
pub mod io;
// pub mod list; // #117 硬切换：std.list 已由纯 yx 实现接管（src/std/list.yx）
pub mod math;
#[cfg(not(target_arch = "wasm32"))]
pub mod net;
#[cfg(not(target_arch = "wasm32"))]
pub mod os;
pub mod ownership;
pub mod range;
pub mod result;
pub mod string;
pub mod time;
#[cfg(not(target_arch = "wasm32"))]
pub mod weak;
pub mod yx_sources;

#[cfg(test)]
mod tests;

use std::sync::MutexGuard;

use crate::backends::common::{Handle, Heap, HeapValue, RuntimeValue};
use crate::backends::interpreter::ffi::FfiRegistry;
use crate::backends::ExecutorError;
pub use crate::frontend::core::types::eval::dependent_types::{CallStep, Effect, EffectSpec};
use crate::frontend::core::types::identity::DefPath;
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::TaskSafeContract;
use crate::frontend::module::{Export, ExportKind, ModuleInfo, ModuleSource};

/// Type alias for native function call signature
/// Simplifies complex type definitions
type CallFn = dyn FnMut(&RuntimeValue, &[RuntimeValue]) -> Result<RuntimeValue, ExecutorError>;

/// Execution context passed to native functions.
///
/// This gives native functions access to the heap (for allocating/reading
/// List/Dict values) and provides a callback for invoking YaoXiang functions
/// (enabling higher-order functions like map/filter/reduce).
pub struct NativeContext<'a> {
    /// Heap memory manager
    pub heap: &'a mut Heap,
    /// Callback to invoke a YaoXiang function value with given arguments.
    /// The closure takes (function_value, args) and returns a RuntimeValue.
    /// Use `call_function()` instead of accessing this directly.
    call_fn: Option<&'a mut CallFn>,
}

impl<'a> NativeContext<'a> {
    /// Create a new NativeContext with heap access only (no function callback).
    pub fn new(heap: &'a mut Heap) -> Self {
        Self {
            heap,
            call_fn: None,
        }
    }

    /// Create a NativeContext with both heap access and function call capability.
    pub fn with_call_fn(
        heap: &'a mut Heap,
        call_fn: &'a mut CallFn,
    ) -> Self {
        Self {
            heap,
            call_fn: Some(call_fn),
        }
    }

    /// Invoke a YaoXiang function value with the given arguments.
    ///
    /// Returns an error if no call_fn callback is available.
    pub fn call_function(
        &mut self,
        func: &RuntimeValue,
        args: &[RuntimeValue],
    ) -> Result<RuntimeValue, ExecutorError> {
        if let Some(ref mut callback) = self.call_fn {
            callback(func, args)
        } else {
            Err(ExecutorError::runtime_only(
                "Cannot call YaoXiang functions from this native context".to_string(),
            ))
        }
    }

    /// 取堆中 List（克隆值，句柄无效或类型不符返回运行时错误）
    pub fn heap_list(
        &self,
        handle: Handle,
    ) -> Result<Vec<RuntimeValue>, ExecutorError> {
        match &*handle.lock() {
            HeapValue::List(items) => Ok(items.clone()),
            _ => Err(ExecutorError::runtime_only(
                "Invalid list handle".to_string(),
            )),
        }
    }

    /// 取堆中 List（可变借用，guard 生命周期绑定调用方的句柄）
    ///
    /// 变体不符返回错误；调用方通过 `&mut *guard` 访问 Vec。
    pub fn heap_list_mut<'h>(
        &mut self,
        handle: &'h Handle,
    ) -> Result<MutexGuard<'h, HeapValue>, ExecutorError> {
        if !matches!(&*handle.lock(), HeapValue::List(_)) {
            return Err(ExecutorError::runtime_only(
                "Invalid list handle".to_string(),
            ));
        }
        Ok(handle.lock())
    }

    /// 取堆中 Dict（克隆值）
    pub fn heap_dict(
        &self,
        handle: Handle,
    ) -> Result<std::collections::HashMap<RuntimeValue, RuntimeValue>, ExecutorError> {
        match &*handle.lock() {
            HeapValue::Dict(map) => Ok(map.clone()),
            _ => Err(ExecutorError::runtime_only(
                "Invalid dict handle".to_string(),
            )),
        }
    }

    /// 取堆中 Dict（可变借用，guard 生命周期绑定调用方的句柄）
    pub fn heap_dict_mut<'h>(
        &mut self,
        handle: &'h Handle,
    ) -> Result<MutexGuard<'h, HeapValue>, ExecutorError> {
        if !matches!(&*handle.lock(), HeapValue::Dict(_)) {
            return Err(ExecutorError::runtime_only(
                "Invalid dict handle".to_string(),
            ));
        }
        Ok(handle.lock())
    }
}

/// 解构第一个参数为 Dict 句柄（类型不符返回 type_only 错误）
pub(crate) fn expect_dict(
    args: &[RuntimeValue],
    what: &str,
) -> Result<Handle, ExecutorError> {
    match args.first() {
        Some(RuntimeValue::Dict(h)) => Ok(h.clone()),
        _ => Err(ExecutorError::type_only(format!(
            "{} expects a Dict as first argument",
            what
        ))),
    }
}

/// Type alias for native function handlers.
///
/// Native handlers now receive a `NativeContext` which provides:
/// - `ctx.heap` for heap allocation (List/Dict creation)
/// - `ctx.call_function()` for invoking YaoXiang functions (higher-order functions)
pub type NativeHandler =
    fn(args: &[RuntimeValue], ctx: &mut NativeContext<'_>) -> Result<RuntimeValue, ExecutorError>;

/// Native function export declaration (type-safe alternative to tuple).
///
/// This replaces the previous tuple format: (name, native_name, signature).
#[derive(Debug, Clone)]
pub struct NativeExport {
    /// Short name (e.g., "print")
    pub name: &'static str,
    /// Fully qualified FFI name (e.g., "std.io.print")
    pub native_name: &'static str,
    /// Function signature (e.g., "(value: Any) -> Void")
    pub signature: &'static str,
    /// Native handler function (optional, for FFI registration)
    pub handler: Option<NativeHandler>,
    /// 原生行为由处理函数的声明提供，裸签名不蕴含任何保证。
    pub runtime_step: Option<CallStep>,
}

impl NativeExport {
    pub fn with_step(
        mut self,
        step: CallStep,
    ) -> Self {
        self.runtime_step = Some(step);
        self
    }

    /// Create a new native export with a handler.
    pub const fn new(
        name: &'static str,
        native_name: &'static str,
        signature: &'static str,
        handler: NativeHandler,
    ) -> Self {
        Self {
            name,
            native_name,
            signature,
            handler: Some(handler),
            runtime_step: None,
        }
    }

    /// Create a constant export (without handler, e.g., for PI).
    pub const fn constant(
        name: &'static str,
        native_name: &'static str,
        signature: &'static str,
    ) -> Self {
        Self {
            name,
            native_name,
            signature,
            handler: None,
            runtime_step: None,
        }
    }
}

/// Trait for std modules to self-register.
///
/// Each std sub-module (io, math, net, etc.) implements this trait
///
/// 类型族导出声明（类型宇宙的函数导出）。
///
/// 与 NativeExport（值宇宙）平行——std 模块可同时导出两者。
#[derive(Debug, Clone)]
pub struct TypeFamilyExport {
    /// 短名称（如 "Assert"）
    pub name: &'static str,
    /// 类型参数名（如 ["cond"]）
    pub params: Vec<&'static str>,
    /// 所属空间（Proof/Data；RFC-027 §14.1 的 space 判据唯一登记点）
    pub space: crate::frontend::core::types::eval::dependent_types::SortSpace,
    /// 关联类型定义
    pub definition: crate::frontend::core::types::eval::dependent_types::AssociatedTypeDef,
}

impl TypeFamilyExport {
    pub fn new(
        name: &'static str,
        params: Vec<&'static str>,
        space: crate::frontend::core::types::eval::dependent_types::SortSpace,
        definition: crate::frontend::core::types::eval::dependent_types::AssociatedTypeDef,
    ) -> Self {
        Self {
            name,
            params,
            space,
            definition,
        }
    }
}
/// to provide its exports and FFI handlers.
pub trait StdModule {
    /// Returns the module path (e.g., "std.io").
    fn module_path(&self) -> &str;

    /// Returns all exports declared by this module.
    fn exports(&self) -> Vec<NativeExport>;

    /// 具有已审计原生 Dup / Drop 实现的单参数不透明句柄（名称、类型参数）。
    fn native_handles(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }

    /// 导出类型宇宙的跨任务能力事实；默认无能力契约。
    fn task_safe_contracts(&self) -> Vec<(Nominal, TaskSafeContract)> {
        vec![]
    }

    /// 导出类型族（类型宇宙的函数）。默认空——现有模块不受影响。
    fn type_families(&self) -> Vec<TypeFamilyExport> {
        vec![]
    }

    /// 声明本模块 native 符号的效应。默认空。
    fn effect_specs(&self) -> Vec<crate::frontend::core::types::eval::dependent_types::EffectSpec> {
        self.exports()
            .into_iter()
            .filter_map(|export| {
                export
                    .runtime_step
                    .map(|step| EffectSpec::runtime(export.native_name, step))
            })
            .collect()
    }

    /// Registers this module's functions into the FFI registry.
    fn register_ffi(
        &self,
        registry: &mut FfiRegistry,
    ) {
        for export in self.exports() {
            // 无 handler 的导出（常量形式）在此跳过：FFI 注册表只登记可调用函数。
            // 注意：常量导出**当前无任何调用者**，且**尚无**独立的常量注册路径
            // （原先的 `if let` 与「漏注册」在语义上不可区分，见 plan 文档 D5）。
            // 若将来启用常量导出，需在此之外补注册逻辑，否则调用会运行时报
            // 「函数未找到」而声明处无提示。
            if let Some(handler) = export.handler {
                registry.register(export.native_name, handler);
            }
        }
    }

    /// 注册类型族到依赖类型环境。
    fn register_type_families(
        &self,
        dep_env: &mut crate::frontend::core::types::eval::dependent_types::DependentTypeEnv,
    ) {
        for export in self.type_families() {
            let family = crate::frontend::core::types::eval::dependent_types::TypeFamily::new(
                export.name.to_string(),
                export.params.iter().map(|s| s.to_string()).collect(),
                vec![],
                export.definition.clone(),
                export.space,
            );
            dep_env.register_type_family(family);
        }
    }

    /// Converts exports to ModuleInfo for the frontend module system.
    fn to_module_info(&self) -> ModuleInfo {
        let path = self.module_path().to_string();
        let mut module = ModuleInfo::new(path, ModuleSource::Std);

        for export in self.exports() {
            let kind = if export.signature.starts_with('(') {
                ExportKind::Function
            } else {
                ExportKind::Constant
            };

            module.add_export(Export {
                name: export.name.to_string(),
                full_path: export.native_name.to_string(),
                kind,
                signature: export.signature.to_string(),
                mono_type: None,
                type_params: None,
                param_names: None,
                type_param_bounds: None,
                borrow_summary: None,
                type_payload: None,
                definition_span: None, // native std 导出无源码定义位置（4.6.1）
                predicate_def: None,   // native std 无谓词 def（#524 载荷面）
                proof_fn_params: None, // 同上（#527 载荷面）
                const_binders: Vec::new(), // native 导出无 yx 登记面（#539 载荷面）
                call_site_params: Vec::new(),
            });
        }

        // 类型族导出映射为 ExportKind::Type
        for export in self.type_families() {
            module.add_export(Export {
                name: export.name.to_string(),
                full_path: DefPath::item(self.module_path(), export.name).project(),
                kind: ExportKind::Type,
                signature: format!("({}) -> Type", export.params.join(", ")),
                mono_type: None,
                type_params: None,
                param_names: None,
                type_param_bounds: None,
                borrow_summary: None,
                type_payload: None,
                definition_span: None, // native std 导出无源码定义位置（4.6.1）
                predicate_def: None,   // native std 无谓词 def（#524 载荷面）
                proof_fn_params: None, // 同上（#527 载荷面）
                const_binders: Vec::new(), // native 导出无 yx 登记面（#539 载荷面）
                call_site_params: Vec::new(),
            });
        }

        let handles = self.native_handles();
        if !handles.is_empty() {
            let effects = self.effect_specs();
            for &(name, parameter) in handles {
                let ty = native_handle_export(&module, name, parameter, &effects);
                module.add_export(ty);
            }
        }
        module
    }
}

/// RFC-009 §3.2/§3.3：公开名义类型及其生命周期调用均从该模块的真实导出取证。
/// 类型模板使用声明参数；方法签名则交给与普通 native 调用相同的解析器绑定。
fn native_handle_export(
    module: &ModuleInfo,
    name: &str,
    parameter: &str,
    effects: &[EffectSpec],
) -> Export {
    use crate::frontend::core::sema::{
        parse_signature, GenericTypeDef, InterfaceImplEntry, TypeEnvironment,
    };
    use crate::frontend::core::types::TraitImplementation;
    use crate::frontend::core::types::{MonoType, PolyType, TraitMethodImplementation, TypeVar};
    use crate::frontend::module::TypeDefPayload;
    use crate::util::content_hash::ContentHash;
    use crate::util::span::Span;

    let identity =
        Nominal::item(&module.path, name).expect("native handle must have a nominal identity");
    let body = MonoType::Generic {
        name: identity.clone(),
        args: vec![MonoType::TypeRef(
            Nominal::flat(parameter).expect("native type parameter"),
        )],
    };
    let mut interface_impls = Vec::new();
    let mut trait_implementations = Vec::new();
    // 只需要签名解析器的局部求解器；不可在注册 std 时再次构造带 std 的环境。
    let mut env = TypeEnvironment::default();
    for (interface, method) in [("Dup", "dup"), ("Drop", "drop")] {
        let key = DefPath::method("", name, method).project();
        let export = module
            .get_export(&key)
            .filter(|e| e.kind == ExportKind::Function)
            .unwrap_or_else(|| panic!("missing native lifecycle function: {key}"));
        let signature = parse_signature(&export.signature, &mut env)
            .unwrap_or_else(|d| panic!("invalid native signature for {key}: {}", d.message));
        let signature = crate::frontend::core::types::substitute::resolve_nominal_identities(
            &signature,
            &|written| (written == name).then(|| identity.clone()),
        );
        let contract = effects
            .iter()
            .find(|spec| spec.name == export.full_path)
            .and_then(|spec| spec.runtime_contract(&signature));
        let implementation = TraitMethodImplementation::resolved(
            export.full_path.clone(),
            signature,
            contract,
            Span::dummy(),
        );
        trait_implementations.push(TraitImplementation {
            trait_name: interface.to_string(),
            for_type_name: identity.project(),
            methods: [(method.to_string(), implementation)].into_iter().collect(),
        });
        interface_impls.push((
            interface.to_string(),
            InterfaceImplEntry {
                impl_type: name.to_string(),
                args: vec![body.clone()],
                methods: vec![method.to_string()],
                native: true,
            },
        ));
    }
    let type_def = GenericTypeDef {
        poly: PolyType {
            type_binders: vec![TypeVar::new(0)],
            const_binders: Vec::new(),
            body,
        },
        type_param_names: vec![parameter.to_string()],
        type_param_bounds: vec![Vec::new()],
    };
    Export {
        name: name.to_string(),
        full_path: identity.project(),
        kind: ExportKind::Type,
        signature: format!("({parameter}: Type) -> Type"),
        mono_type: Some(MonoType::TypeRef(identity)),
        type_payload: Some(TypeDefPayload {
            type_def: Some(type_def),
            sum_variants: Vec::new(),
            interface_impls,
            trait_implementations,
            record_model: None,
            signature_hash: ContentHash::of_text(""),
        }),
        type_params: None,
        param_names: None,
        type_param_bounds: None,
        borrow_summary: None,
        definition_span: None,
        predicate_def: None,
        proof_fn_params: None,
        const_binders: Vec::new(),
        call_site_params: Vec::new(),
    }
}

// Built-in generic functions (replacing hardcoded interpreter special cases)

/// Built-in `dict_keys` function that returns a list of keys from a dictionary.
fn builtin_dict_keys(
    args: &[RuntimeValue],
    ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    if args.len() != 1 {
        return Err(ExecutorError::type_only(
            "dict_keys expects exactly 1 argument".to_string(),
        ));
    }
    let keys = match &args[0] {
        RuntimeValue::Dict(handle) => match &*handle.lock() {
            HeapValue::Dict(map) => map.keys().cloned().collect::<Vec<_>>(),
            _ => Vec::new(),
        },
        _ => {
            return Err(ExecutorError::type_only(
                "dict_keys only supports dict".to_string(),
            ));
        }
    };
    let list_handle = ctx.heap.allocate(HeapValue::List(keys));
    Ok(RuntimeValue::List(list_handle))
}

/// Register all std modules into the FFI registry.
///
/// This is the single entry point that ffi.rs should call.
/// New std modules only need to be added to this function.
pub fn register_all(
    registry: &mut FfiRegistry,
    dep_env: &mut crate::frontend::core::types::eval::dependent_types::DependentTypeEnv,
) {
    // RFC-011b（约束同判据）：约束泛型的原生背书——泛型定义体的运算符派发发射
    // `Call "T.add"`，mono 按类型实参改写为 `Call "Int.add"` 等（原语类型
    // 没有用户方法，FFI 条目即运算符接口 Add 的原生实现）
    registry.register("Int.add", native_builtin_int_add);
    registry.register("Float.add", native_builtin_float_add);
    registry.register("String.add", native_builtin_string_add);
    #[cfg(not(target_arch = "wasm32"))]
    concurrent::ConcurrentModule.register_ffi(registry);
    convert::ConvertModule.register_ffi(registry);
    dict::DictModule.register_ffi(registry);
    #[cfg(not(target_arch = "wasm32"))]
    fs::FsModule.register_ffi(registry);
    io::IoModule.register_ffi(registry);
    math::MathModule.register_ffi(registry);
    #[cfg(not(target_arch = "wasm32"))]
    net::NetModule.register_ffi(registry);
    result::RESULT_MODULE.register_ffi(registry);
    range::RANGE_MODULE.register_ffi(registry);
    string::StringModule.register_ffi(registry);
    time::TimeModule.register_ffi(registry);
    #[cfg(not(target_arch = "wasm32"))]
    os::OsModule.register_ffi(registry);
    ownership::OwnershipModule.register_ffi(registry);
    #[cfg(not(target_arch = "wasm32"))]
    weak::WeakModule.register_ffi(registry);
    assert::AssertModule.register_ffi(registry);
    assert::AssertModule.register_type_families(dep_env);
    for spec in standard_effect_specs() {
        dep_env.register_effect_spec(spec);
    }
    // Register built-in generic functions (replacing hardcoded interpreter special cases)
    registry.register("dict_keys", builtin_dict_keys as NativeHandler);

    // Safety-net handlers for Native.c/rs (should never execute at runtime —
    // real dispatch happens via CallNative with mechanism dispatch)
    registry.register("Native.c", |_args, _ctx| {
        Err(ExecutorError::runtime_only(
            "Native.c was not resolved at compile time. This is a compiler bug.".to_string(),
        ))
    });
    registry.register("Native.rs", |_args, _ctx| {
        Err(ExecutorError::runtime_only(
            "Native.rs was not resolved at compile time. This is a compiler bug.".to_string(),
        ))
    });
}

/// 解释器与类型检查器使用同一组已声明的普通函数效应。
pub fn standard_effect_specs() -> impl Iterator<Item = EffectSpec> {
    assert::AssertModule
        .effect_specs()
        .into_iter()
        .chain(io::IoModule.effect_specs())
        .chain(ownership::OwnershipModule.effect_specs())
}

/// Get ModuleInfo for all std modules.
///
/// This is used by the frontend module system.
pub fn all_module_infos() -> Vec<ModuleInfo> {
    vec![
        #[cfg(not(target_arch = "wasm32"))]
        concurrent::ConcurrentModule.to_module_info(),
        convert::ConvertModule.to_module_info(),
        dict::DictModule.to_module_info(),
        #[cfg(not(target_arch = "wasm32"))]
        fs::FsModule.to_module_info(),
        io::IoModule.to_module_info(),
        math::MathModule.to_module_info(),
        #[cfg(not(target_arch = "wasm32"))]
        net::NetModule.to_module_info(),
        string::StringModule.to_module_info(),
        result::ResultModule.to_module_info(),
        range::RangeModule.to_module_info(),
        time::TimeModule.to_module_info(),
        #[cfg(not(target_arch = "wasm32"))]
        os::OsModule.to_module_info(),
        ownership::OwnershipModule.to_module_info(),
        #[cfg(not(target_arch = "wasm32"))]
        weak::WeakModule.to_module_info(),
        assert::AssertModule.to_module_info(),
    ]
}

// ---- 约束泛型的原生运算符背书（Int.add / Float.add / String.add）----

fn native_builtin_int_add(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    match (args.first(), args.get(1)) {
        (Some(RuntimeValue::Int(l)), Some(RuntimeValue::Int(r))) => l
            .checked_add(*r)
            .map(RuntimeValue::Int)
            .ok_or_else(|| ExecutorError::runtime_only("integer overflow in Int.add")),
        _ => Err(ExecutorError::runtime_only("Int.add expects (Int, Int)")),
    }
}

fn native_builtin_float_add(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    match (args.first(), args.get(1)) {
        (Some(RuntimeValue::Float(l)), Some(RuntimeValue::Float(r))) => {
            Ok(RuntimeValue::Float(l + r))
        }
        _ => Err(ExecutorError::runtime_only(
            "Float.add expects (Float, Float)",
        )),
    }
}

fn native_builtin_string_add(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    match (args.first(), args.get(1)) {
        (Some(RuntimeValue::String(l)), Some(RuntimeValue::String(r))) => {
            let mut result = (*l).to_string();
            result.push_str(r);
            Ok(RuntimeValue::String(result.into()))
        }
        _ => Err(ExecutorError::runtime_only(
            "String.add expects (String, String)",
        )),
    }
}
