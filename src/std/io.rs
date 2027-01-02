//! Standard IO library (YaoXiang)
//!
//! This module provides input/output functionality for YaoXiang programs.
//! All IO functions are declared as `Native("std.io.xxx")` bindings, meaning
//! their actual implementations live in the FFI registry.

#[cfg(not(target_arch = "wasm32"))]
use std::io::BufRead;

use crate::backends::common::{HeapValue, RuntimeValue};
use crate::backends::ExecutorError;
use crate::std::{NativeContext, NativeExport, StdModule};

// Wasm output buffer — captures print output for browser Playground

#[cfg(target_arch = "wasm32")]
pub mod wasm_output {
    use std::sync::Mutex;

    static OUTPUT_BUFFER: Mutex<Vec<u8>> = Mutex::new(Vec::new());

    pub fn write(data: &[u8]) {
        if let Ok(mut buf) = OUTPUT_BUFFER.lock() {
            buf.extend_from_slice(data);
        }
    }

    pub fn take() -> String {
        let mut buf = OUTPUT_BUFFER.lock().unwrap();
        let s = String::from_utf8_lossy(&buf).to_string();
        buf.clear();
        s
    }

    pub fn clear() {
        if let Ok(mut buf) = OUTPUT_BUFFER.lock() {
            buf.clear();
        }
    }
}

// IoModule - StdModule Implementation

/// IO module implementation.
#[derive(Default)]
pub struct IoModule;

impl StdModule for IoModule {
    fn module_path(&self) -> &str {
        "std.io"
    }

    fn exports(&self) -> Vec<NativeExport> {
        vec![
            export!("print", "std.io.print", "(...args) -> Void", native_print),
            export!(
                "println",
                "std.io.println",
                "(...args) -> ()",
                native_println
            )
            .with_step(crate::std::CallStep::Output),
            #[cfg(not(target_arch = "wasm32"))]
            export!(
                "read_line",
                "std.io.read_line",
                "() -> String",
                native_read_line
            ),
            // 文件整体读写已迁往 std.fs（#104）：read_file/write_file/append_file
            export!(
                "format_fallback",
                "std.io.format_fallback",
                "(value, type_name: &String) -> String",
                native_format_fallback
            ),
        ]
    }
}

/// Singleton instance for std::io module.
pub const IO_MODULE: IoModule = IoModule;

// Native Function Implementations

/// Native implementation: print (without newline)
fn native_print(
    args: &[RuntimeValue],
    ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    let output = args
        .iter()
        .map(|arg| format_runtime_value(arg, ctx.heap))
        .collect::<Vec<String>>()
        .join(" ");
    #[cfg(target_arch = "wasm32")]
    {
        wasm_output::write(output.as_bytes());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        print!("{}", output);
    }
    Ok(RuntimeValue::Void)
}

/// Native implementation: println (with newline)
fn native_println(
    args: &[RuntimeValue],
    ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    let output = args
        .iter()
        .map(|arg| format_runtime_value(arg, ctx.heap))
        .collect::<Vec<String>>()
        .join(" ");
    #[cfg(target_arch = "wasm32")]
    {
        wasm_output::write(output.as_bytes());
        wasm_output::write(b"\n");
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        println!("{}", output);
    }
    Ok(RuntimeValue::Void)
}

/// Format a runtime value, resolving heap references for List/Dict/Tuple
fn format_runtime_value(
    val: &RuntimeValue,
    heap: &crate::backends::common::Heap,
) -> String {
    // 使用公共格式化函数，prefix 为空
    format_value_with_prefix(val, heap, "")
}

/// 公共格式化函数（模块内共享）：格式化值，可选添加类型前缀
/// 如果 prefix 为空，返回基础表示（如 "123"）
/// 如果 prefix 不为空，返回带前缀的表示（如 "int(123)"）
pub(crate) fn format_value_with_prefix(
    val: &RuntimeValue,
    _heap: &crate::backends::common::Heap,
    prefix: &str,
) -> String {
    let prefix_fn = |s: &str| {
        if prefix.is_empty() {
            s.to_string()
        } else {
            format!("{}({})", prefix, s)
        }
    };

    match val {
        RuntimeValue::Void => prefix_fn("void"),
        RuntimeValue::Bool(b) => prefix_fn(&b.to_string()),
        RuntimeValue::Int(i) => prefix_fn(&i.to_string()),
        RuntimeValue::Float(f) => {
            let s = if f.fract() == 0.0 {
                format!("{:.1}", f)
            } else {
                f.to_string()
            };
            prefix_fn(&s)
        }
        RuntimeValue::Char(c) => {
            let s = char::from_u32(*c)
                .map(|ch| ch.to_string())
                .unwrap_or_else(|| format!("U+{:04X}", c));
            prefix_fn(&s)
        }
        RuntimeValue::String(s) => {
            // String 类型不添加前缀，直接返回内容
            s.to_string()
        }
        RuntimeValue::Bytes(b) => prefix_fn(&format!("bytes[{}]", b.len())),
        RuntimeValue::Tuple(handle) => {
            if let HeapValue::Tuple(items) = &*handle.lock() {
                let items_str: Vec<String> = items
                    .iter()
                    .map(|item| format_value_with_prefix(item, _heap, ""))
                    .collect();
                let s = format!("({})", items_str.join(", "));
                prefix_fn(&s)
            } else {
                prefix_fn(&format!("tuple@{}", handle.raw()))
            }
        }
        RuntimeValue::Range(r) => {
            // #302：与源码字面量同构——step==1 省略第三分量
            let s = if r.step == 1 {
                format!("{}..{}", r.start, r.end)
            } else {
                format!("{}..{}..{}", r.start, r.end, r.step)
            };
            prefix_fn(&s)
        }
        RuntimeValue::Array(handle) => {
            if let HeapValue::Array(arr) = &*handle.lock() {
                let items_str: Vec<String> = arr
                    .iter()
                    .map(|item| format_value_with_prefix(item, _heap, ""))
                    .collect();
                let s = format!("[{}]", items_str.join(", "));
                prefix_fn(&s)
            } else {
                prefix_fn(&format!("array@{}", handle.raw()))
            }
        }
        RuntimeValue::List(handle) => {
            if let HeapValue::List(items) = &*handle.lock() {
                let items_str: Vec<String> = items
                    .iter()
                    .map(|item| format_value_with_prefix(item, _heap, ""))
                    .collect();
                let s = format!("[{}]", items_str.join(", "));
                prefix_fn(&s)
            } else {
                prefix_fn(&format!("list@{}", handle.raw()))
            }
        }
        RuntimeValue::Dict(handle) => {
            if let HeapValue::Dict(entries) = &*handle.lock() {
                let entries_str: Vec<String> = entries
                    .iter()
                    .map(|(k, v)| {
                        format!(
                            "{}: {}",
                            format_value_with_prefix(k, _heap, ""),
                            format_value_with_prefix(v, _heap, "")
                        )
                    })
                    .collect();
                let s = format!("{{{}}}", entries_str.join(", "));
                prefix_fn(&s)
            } else {
                prefix_fn(&format!("dict@{}", handle.raw()))
            }
        }
        // #622：结构体按**字段值**打印，不打印堆地址——地址每次运行都不同，
        // 任何把结构体写进 stdout 的程序都会因此不可复现。字段在堆里是
        // `HeapValue::Tuple/List/Array`（位置式，见 `ops::elem` 的字段读取），
        // 运行时没有字段名可查（`TypeId` 只到类型编号），因此只给位置形式：
        // `P(1, 2)`；无字段时 `P()`。
        RuntimeValue::Struct(sv) => {
            let guard = sv.fields.lock();
            let rendered = match &*guard {
                HeapValue::Tuple(items) | HeapValue::List(items) | HeapValue::Array(items) => {
                    let items_str: Vec<String> = items
                        .iter()
                        .map(|item| format_value_with_prefix(item, _heap, ""))
                        .collect();
                    format!("({})", items_str.join(", "))
                }
                // 理论不可达（字段只能是上面三种序列），保留可读兜底而不是地址。
                _ => "(...)".to_string(),
            };
            drop(guard);
            // 不走 prefix_fn：它会给内容再包一层括号，字段序列本身已经是 `(…)`。
            format!("{prefix}{rendered}")
        }
        // 变体名不在运行时（`RuntimeValue::Enum` 只有 `variant_id`），保留编号；
        // 有载荷时一并给出，便于区分 `E.v1(42)` 与 `E.v1()`。
        RuntimeValue::Enum {
            variant_id,
            payload,
            ..
        } => {
            let payload_str = format_value_with_prefix(payload, _heap, "");
            let rendered = if matches!(**payload, RuntimeValue::Void) {
                format!(".v{variant_id}")
            } else {
                format!(".v{variant_id}({payload_str})")
            };
            prefix_fn(&rendered)
        }
        RuntimeValue::Function(_) => prefix_fn("function"),
        // #492：原生函数值的打印口径与闭包一致（不泄漏内部名字，避免行为面意外）
        RuntimeValue::NativeFunction(_) => prefix_fn("function"),
        RuntimeValue::Arc(inner) => prefix_fn(&format!("arc({})", inner)),
        RuntimeValue::Weak(_) => prefix_fn("weak(...)"),
        RuntimeValue::Async(_) => prefix_fn("async"),
        RuntimeValue::Ref { .. } => prefix_fn("borrowed location"),
        RuntimeValue::Ptr { kind, address, .. } => {
            prefix_fn(&format!("ptr({:?}, {:#x})", kind, address))
        }
        RuntimeValue::OpaqueHandle(o) => prefix_fn(&format!("opaque<{}>", o.type_name)),
    }
}

/// Native implementation: format_fallback
/// Formats a value using the fallback type info (used when type doesn't implement Stringable)
fn native_format_fallback(
    args: &[RuntimeValue],
    ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    if args.is_empty() {
        return Ok(RuntimeValue::String("()".into()));
    }

    let type_name = args
        .get(1)
        .and_then(|v| match v {
            RuntimeValue::String(s) => Some(s.as_ref()),
            _ => None,
        })
        .unwrap_or("unknown");

    let formatted = format_value_with_prefix(&args[0], ctx.heap, type_name);

    Ok(RuntimeValue::String(formatted.into()))
}

/// Native implementation: read_line
#[cfg(not(target_arch = "wasm32"))]
fn native_read_line(
    _args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    let stdin = std::io::stdin();
    let mut line = String::new();
    stdin
        .lock()
        .read_line(&mut line)
        .map_err(|e| ExecutorError::runtime_only(format!("Failed to read line: {}", e)))?;
    // Remove trailing newline
    if line.ends_with('\n') {
        line.pop();
        if line.ends_with('\r') {
            line.pop();
        }
    }
    Ok(RuntimeValue::String(line.into()))
}
