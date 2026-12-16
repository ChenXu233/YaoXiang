//! Result 标准库模块
//!
//! 提供 `Result(T, E)` 类型的构造函数和实用方法，
//! 以及 `Error` 类型（作为 Result 的 Err 载体）。
//!
//! 运行时表示（#323 M4：Error 携带规范化错误码）：
//! - Result.ok(value): RuntimeValue::Enum { type_id: ENUM, variant_id: 0, payload: value }
//! - Result.err(error): RuntimeValue::Enum { type_id: ENUM, variant_id: 1, payload: error }
//! - Error: RuntimeValue::Struct(StructValue { type_id: TypeId::STRUCT, fields: [code, message], vtable: [] })
//!   - code: RFC-013 E6xxx/E7xxx 段注册码（跨版本稳定契约）
//!   - message: 人类可读描述
//!
//! 运行时错误值码注册表：[`RUNTIME_ERROR_CODES`]（与 RFC-013 码表、locales
//! 三方对齐，由构建期 code-tables 校验——build.rs 任一不一致即拒绝编译）。

use crate::backends::common::value::{StructValue, TypeId};
use crate::backends::common::{HeapValue, RuntimeValue};
use crate::backends::ExecutorError;
use crate::frontend::core::types::eval::dependent_types::AssociatedTypeDef;
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::mono::{Shape, StructBody};
use crate::frontend::core::types::MonoType;
use crate::std::{NativeContext, NativeExport, StdModule, TypeFamilyExport};
use std::sync::Arc;

/// 运行时错误值码注册表（码 → 默认语义）。
///
/// 码复用 RFC-013 E6xxx（运行时错误）段位；新码按真实触发面分配、先注册后使用。
pub static RUNTIME_ERROR_CODES: &[(&str, &str)] = &[
    ("E6009", "invalid range step（range 步长非法，如 step=0）"),
    ("E6010", "parse_int failed（整数解析失败）"),
    ("E6011", "parse_float failed（浮点解析失败）"),
    ("E6012", "invalid codepoint（码点非法，from_char_code）"),
    ("E6013", "json parse failed（JSON 解析失败，json.parse）"),
];

#[derive(Default)]
pub struct ResultModule;

impl StdModule for ResultModule {
    fn module_path(&self) -> &str {
        "std.result"
    }

    /// `Error`：`Result(T, E)` 的 Err 载体。
    ///
    /// 运行时是 `Struct { fields: [code, message] }`（#323 M4）——code 是 RFC-013
    /// E6xxx/E7xxx 段注册码，message 是人类可读描述。
    ///
    /// 此前它**从未被声明**：签名里用了 26 处（`(self: &Error) -> String` 等）
    /// 却没有任何导出/定义，靠 `MonoType::from` 的 `_ => TypeRef(name)`
    /// 静默兜底活着。后果见 #371/#372——形参/字段注解里的类型名没人校验，
    /// 因为「已知类型」根本无从判定。此处起它有了正式身份。
    fn type_families(&self) -> Vec<TypeFamilyExport> {
        vec![TypeFamilyExport::new(
            "Error",
            vec![],
            crate::frontend::core::types::eval::dependent_types::SortSpace::Data,
            AssociatedTypeDef::Direct(MonoType::Struct(
                crate::frontend::core::types::mono::StructType::new(
                    Nominal::flat(AsRef::<str>::as_ref(&("Error")))
                        .expect("type name must be bare and non-empty"),
                    Vec::new(),
                    Arc::new(StructBody::new(
                        Vec::new(),
                        vec![
                            // 类型族结果记录：旧表示为空默认值向量（required=0），逐字段保持。
                            crate::frontend::core::types::mono::StructFieldInfo {
                                name: "code".to_string(),
                                ty: MonoType::make_string(),
                                quantity: None,
                                is_mut: false,
                                has_default: true,
                            },
                            crate::frontend::core::types::mono::StructFieldInfo {
                                name: "message".to_string(),
                                ty: MonoType::make_string(),
                                quantity: None,
                                is_mut: false,
                                has_default: true,
                            },
                        ],
                        std::collections::HashMap::new(),
                        vec![],
                    )),
                    Shape::Synthetic,
                ),
            )),
        )]
    }

    fn exports(&self) -> Vec<NativeExport> {
        vec![
            export!(
                "is_ok",
                "std.result.is_ok",
                "(T: Type, E: Type)(self: &Result(T, E)) -> Bool",
                native_result_is_ok
            ),
            export!(
                "is_err",
                "std.result.is_err",
                "(T: Type, E: Type)(self: &Result(T, E)) -> Bool",
                native_result_is_err
            ),
            export!(
                "unwrap",
                "std.result.unwrap",
                "(T: Type, E: Type)(self: &Result(T, E)) -> T",
                native_result_unwrap
            ),
            export!(
                "unwrap_or",
                "std.result.unwrap_or",
                "(T: Type, E: Type)(self: &Result(T, E), default: T) -> T",
                native_result_unwrap_or
            ),
            // #323 M4：错误值可观测面——unwrap_err 取出 Err 载体，
            // code/message 读取规范化错误码与消息
            export!(
                "unwrap_err",
                "std.result.unwrap_err",
                "(T: Type, E: Type)(self: &Result(T, E)) -> E",
                native_result_unwrap_err
            ),
            export!(
                "code",
                "std.result.code",
                "(self: &Error) -> String",
                native_result_error_code
            ),
            export!(
                "message",
                "std.result.message",
                "(self: &Error) -> String",
                native_result_error_message
            ),
            // 纯 yx 层构造 Error 的唯一通道（Error 类型族只注册类型身份，
            // 无值空间构造子——yx 里 `Error("E…", msg)` 会 IR 层 E3006）。
            export!(
                "error",
                "std.result.error",
                "(code: &String, message: &String) -> Error",
                native_result_error_new
            ),
        ]
    }
}

pub const RESULT_MODULE: ResultModule = ResultModule;

// 公共辅助函数（供 parse_int/parse_float 等复用）

/// 构造 Result.ok(value)，variant_id=0
pub fn result_ok(value: RuntimeValue) -> RuntimeValue {
    RuntimeValue::Enum {
        type_id: crate::backends::common::value::TypeId::RESULT,
        variant_id: 0,
        payload: Box::new(value),
    }
}

/// 构造 Result.err(error)，variant_id=1
pub fn result_err(error: RuntimeValue) -> RuntimeValue {
    RuntimeValue::Enum {
        type_id: crate::backends::common::value::TypeId::RESULT,
        variant_id: 1,
        payload: Box::new(error),
    }
}

/// 构造 Error 值（Struct { code, message }），使用 ctx.heap 分配字段
pub fn error_new(
    code: &str,
    message: &str,
    ctx: &mut NativeContext<'_>,
) -> RuntimeValue {
    let field_values = vec![
        RuntimeValue::String(code.into()),
        RuntimeValue::String(message.into()),
    ];
    let handle = ctx.heap.allocate(HeapValue::Tuple(field_values));
    RuntimeValue::Struct(Box::new(StructValue {
        type_id: TypeId::STRUCT,
        fields: handle,
        // Error 无方法：空方法表不用分配内存
        vtable: Arc::default(),
    }))
}

// Result 方法 native 实现

pub(crate) fn native_result_is_ok(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    match args.first() {
        Some(RuntimeValue::Enum { variant_id: 0, .. }) => Ok(RuntimeValue::Bool(true)),
        _ => Ok(RuntimeValue::Bool(false)),
    }
}

pub(crate) fn native_result_is_err(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    match args.first() {
        Some(RuntimeValue::Enum { variant_id: 1, .. }) => Ok(RuntimeValue::Bool(true)),
        _ => Ok(RuntimeValue::Bool(false)),
    }
}

pub(crate) fn native_result_unwrap(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    match args.first() {
        Some(RuntimeValue::Enum {
            variant_id: 0,
            payload,
            ..
        }) => Ok((**payload).clone()),
        // #327：透传 Error 值的原始码与消息——用户在 unwrap 处就能看到失败原因，
        // 不必再 unwrap_err 手查
        _ => {
            let detail = args
                .first()
                .and_then(|v| match v {
                    RuntimeValue::Enum { payload, .. } => error_code_message(payload),
                    _ => None,
                })
                .map(|(code, message)| format!("unwrap called on Err value ({code}: {message})"))
                .unwrap_or_else(|| "unwrap called on Err value".to_string());
            Err(ExecutorError::runtime_only(detail))
        }
    }
}

/// 从 Error 值（`RuntimeValue::Struct` 的 fields: [code, message]）提取 (code, message)；形态异常返回 None
fn error_code_message(payload: &RuntimeValue) -> Option<(String, String)> {
    if let RuntimeValue::Struct(sv) = payload {
        let value = sv.fields.lock();
        if let HeapValue::Tuple(v) = &*value {
            if v.len() == 2 {
                if let (RuntimeValue::String(code), RuntimeValue::String(message)) = (&v[0], &v[1])
                {
                    return Some((code.to_string(), message.to_string()));
                }
            }
        }
    }
    None
}

pub(crate) fn native_result_unwrap_or(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    match args.first() {
        Some(RuntimeValue::Enum {
            variant_id: 0,
            payload,
            ..
        }) => Ok((**payload).clone()),
        _ => Ok(args.get(1).cloned().unwrap_or(RuntimeValue::Void)),
    }
}

// #323 M4：错误值可观测面

pub(crate) fn native_result_unwrap_err(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    match args.first() {
        Some(RuntimeValue::Enum {
            variant_id: 1,
            payload,
            ..
        }) => Ok((**payload).clone()),
        _ => Err(ExecutorError::runtime_only("unwrap_err called on Ok value")),
    }
}

/// 读取 Error 值的字段（fields: [code, message]，堆上 Tuple）
fn error_field(
    args: &[RuntimeValue],
    index: usize,
) -> Result<RuntimeValue, ExecutorError> {
    match args.first() {
        Some(RuntimeValue::Struct(sv)) if sv.type_id == TypeId::STRUCT => {
            let value = sv.fields.lock();
            match &*value {
                HeapValue::Tuple(v) if index < v.len() => Ok(v[index].clone()),
                _ => Err(ExecutorError::runtime_only(
                    "Error value has unexpected shape (expected [code, message])",
                )),
            }
        }
        _ => Err(ExecutorError::runtime_only(
            "code/message called on non-Error value",
        )),
    }
}

pub(crate) fn native_result_error_code(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    error_field(args, 0)
}

pub(crate) fn native_result_error_message(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    error_field(args, 1)
}

/// `result.error(code, message)`：纯 yx 层构造 Error 值。
/// 与 parse_int 等 native 内部 `error_new` 同一运行时表示
/// （Struct { code, message }，#323 M4）。
pub(crate) fn native_result_error_new(
    args: &[RuntimeValue],
    ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    let code = args
        .first()
        .map(crate::std::string::extract_string)
        .unwrap_or_default();
    let message = args
        .get(1)
        .map(crate::std::string::extract_string)
        .unwrap_or_default();
    Ok(error_new(&code, &message, ctx))
}
