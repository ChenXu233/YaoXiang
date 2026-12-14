//! 目标平台 C ABI 数据模型与结构体布局计算器（RFC-026b §4）。
//!
//! 职责单一：给定目标三元组（LP64 / LLP64）与解析后的 C 类型，机械计算：
//! - 基础类型的字节大小、自然对齐与对应的 YaoXiang 类型名；
//! - 透明 `struct` 逐字段偏移（offset）、大小（size）、对齐（align）及结构体总大小与对齐。

use std::collections::HashMap;

use anyhow::{bail, Result};

/// 目标平台 C ABI 规格。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetAbi {
    /// Linux x86_64 SysV ABI（LP64：`long` = 8B, `ptr` = 8B）
    X86_64LinuxGnu,
    /// macOS arm64 AAPCS64 ABI（LP64：`long` = 8B, `ptr` = 8B）
    Aarch64AppleDarwin,
    /// Windows x86_64 MSVC ABI（LLP64：`long` = 4B, `ptr` = 8B）
    X86_64WindowsMsvc,
}

impl TargetAbi {
    /// 自动探测当前宿主平台对应的目标 ABI。
    pub fn host() -> Self {
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Self::Aarch64AppleDarwin
        } else if cfg!(target_os = "windows") {
            Self::X86_64WindowsMsvc
        } else {
            Self::X86_64LinuxGnu
        }
    }

    /// 按 CLI `--target` 字符串解析目标 ABI。
    pub fn parse(spec: &str) -> Result<Self> {
        match spec.trim().to_ascii_lowercase().as_str() {
            "host" | "" => Ok(Self::host()),
            "x86_64-unknown-linux-gnu" | "x86_64-linux-gnu" | "linux-x86_64" | "linux" => {
                Ok(Self::X86_64LinuxGnu)
            }
            "aarch64-apple-darwin" | "arm64-apple-darwin" | "macos-arm64" | "macos" => {
                Ok(Self::Aarch64AppleDarwin)
            }
            "x86_64-pc-windows-msvc" | "x86_64-windows-msvc" | "windows-x86_64" | "windows" => {
                Ok(Self::X86_64WindowsMsvc)
            }
            other => bail!(
                "unsupported bindgen target {other:?}; expected host, x86_64-linux-gnu, aarch64-apple-darwin, or x86_64-windows-msvc"
            ),
        }
    }

    /// 目标平台规范三元组文本。
    pub fn triple(self) -> &'static str {
        match self {
            Self::X86_64LinuxGnu => "x86_64-unknown-linux-gnu",
            Self::Aarch64AppleDarwin => "aarch64-apple-darwin",
            Self::X86_64WindowsMsvc => "x86_64-pc-windows-msvc",
        }
    }

    /// C `long` / `unsigned long` 在目标平台的字节宽度（LP64=8, LLP64=4）。
    pub fn c_long_size(self) -> usize {
        match self {
            Self::X86_64LinuxGnu | Self::Aarch64AppleDarwin => 8,
            Self::X86_64WindowsMsvc => 4,
        }
    }

    /// 指针字节宽度（三种支持目标均为 64 位 = 8B）。
    pub fn pointer_size(self) -> usize {
        8
    }
}

/// 标准化后的 C 类型抽象（用于 ABI 布局计算与 YaoXiang 类型映射）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CType {
    Void,
    Bool,
    Char,
    SChar,
    UChar,
    Short,
    UShort,
    Int,
    UInt,
    Long,
    ULong,
    LongLong,
    ULongLong,
    Int8,
    UInt8,
    Int16,
    UInt16,
    Int32,
    UInt32,
    Int64,
    UInt64,
    SizeT,
    SSizeT,
    IntPtr,
    UIntPtr,
    TimeT,
    Float,
    Double,
    /// C `long double`（x86_64 SysV 为 16B x87 80-bit，ARM64/MSVC 为 8B，独立建模不混同 `double`）
    LongDouble,
    /// `char *` / `const char *`
    CString {
        is_const: bool,
    },
    /// `void *` / `const void *`
    VoidPtr {
        is_const: bool,
    },
    /// 指向具名类型的单层指针（如 `sqlite3 *`、`struct Point *`）
    Pointer {
        pointee: Box<CType>,
        is_const: bool,
    },
    /// 具名类型（struct / 不透明句柄 / 未展开 typedef 名）
    Named(String),
    /// 定长数组 `T[N]`（结构体字段布局计算用）
    Array {
        elem: Box<CType>,
        len: usize,
    },
}

/// 单个类型的字节大小与对齐。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeLayout {
    pub size: usize,
    pub align: usize,
}

/// 透明结构体单个字段的计算布局。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldLayout {
    pub name: String,
    pub c_type: CType,
    pub yx_type: String,
    pub offset: usize,
    pub size: usize,
    pub align: usize,
}

/// 透明结构体完整 ABI 布局（总大小已按结构体总对齐向上取整）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructAbiLayout {
    pub fields: Vec<FieldLayout>,
    pub size: usize,
    pub align: usize,
}

/// 向上对齐 `offset` 到 `align` 的倍数（`align >= 1`）。
pub fn align_up(
    offset: usize,
    align: usize,
) -> usize {
    if align <= 1 {
        return offset;
    }
    let rem = offset % align;
    if rem == 0 {
        offset
    } else {
        offset + (align - rem)
    }
}

impl TargetAbi {
    /// 计算单个 C 类型在目标平台上的 `(size, align)`。
    pub fn layout_of(
        self,
        ty: &CType,
        known_structs: &HashMap<String, StructAbiLayout>,
    ) -> Option<TypeLayout> {
        let ptr = TypeLayout {
            size: self.pointer_size(),
            align: self.pointer_size(),
        };
        let long_sz = self.c_long_size();
        match ty {
            CType::Void => None,
            CType::Bool
            | CType::Char
            | CType::SChar
            | CType::UChar
            | CType::Int8
            | CType::UInt8 => Some(TypeLayout { size: 1, align: 1 }),
            CType::Short | CType::UShort | CType::Int16 | CType::UInt16 => {
                Some(TypeLayout { size: 2, align: 2 })
            }
            CType::Int | CType::UInt | CType::Int32 | CType::UInt32 | CType::Float => {
                Some(TypeLayout { size: 4, align: 4 })
            }
            CType::Long | CType::ULong => Some(TypeLayout {
                size: long_sz,
                align: long_sz,
            }),
            CType::LongLong
            | CType::ULongLong
            | CType::Int64
            | CType::UInt64
            | CType::SizeT
            | CType::SSizeT
            | CType::IntPtr
            | CType::UIntPtr
            | CType::TimeT
            | CType::Double => Some(TypeLayout { size: 8, align: 8 }),
            CType::LongDouble => match self {
                Self::X86_64LinuxGnu => Some(TypeLayout {
                    size: 16,
                    align: 16,
                }),
                Self::Aarch64AppleDarwin | Self::X86_64WindowsMsvc => {
                    Some(TypeLayout { size: 8, align: 8 })
                }
            },
            CType::CString { .. } | CType::VoidPtr { .. } | CType::Pointer { .. } => Some(ptr),
            CType::Named(name) => known_structs.get(name).map(|s| TypeLayout {
                size: s.size,
                align: s.align,
            }),
            CType::Array { elem, len } => {
                let el = self.layout_of(elem, known_structs)?;
                Some(TypeLayout {
                    size: el.size.checked_mul(*len)?,
                    align: el.align,
                })
            }
        }
    }

    /// 将 C 类型映射为 YaoXiang 类型名（用于生成 `.yx` 绑定草稿）。
    ///
    /// - 标量整数映射为 YaoXiang 真实支持的定宽整型 `Int8`/`Int16`/`Int32`/`Int64`
    ///   （`long` 按目标平台 LP64=Int64 / LLP64=Int32 自动区分）；
    /// - `float` / `double` 映射为 `Float32` / `Float64`；
    /// - `char*` / `const char*` 映射为 `String`（RFC-026b §3 默认隔离复制）；
    /// - 指向已注册不透明句柄类型 `T*` 映射为句柄名 `T`；
    /// - `void*` 与未知指针映射为不透明句柄/提示类型。
    pub fn yx_type_name(
        self,
        ty: &CType,
        opaque_map: &HashMap<String, String>,
        struct_map: &HashMap<String, String>,
    ) -> Result<String> {
        let long_yx = if self.c_long_size() == 8 {
            "Int64"
        } else {
            "Int32"
        };
        match ty {
            CType::Void => Ok("Void".to_string()),
            CType::Bool => Ok("Bool".to_string()),
            CType::Char | CType::SChar | CType::Int8 => Ok("Int8".to_string()),
            CType::Short | CType::Int16 => Ok("Int16".to_string()),
            CType::Int | CType::Int32 => Ok("Int32".to_string()),
            CType::Long => Ok(long_yx.to_string()),
            CType::LongLong | CType::Int64 | CType::SSizeT | CType::IntPtr | CType::TimeT => {
                Ok("Int64".to_string())
            }
            CType::UChar
            | CType::UShort
            | CType::UInt
            | CType::ULong
            | CType::ULongLong
            | CType::UInt8
            | CType::UInt16
            | CType::UInt32
            | CType::UInt64
            | CType::SizeT
            | CType::UIntPtr => bail!(
                "unsigned C integer type {ty:?} has no unsigned YaoXiang counterpart; skipped to avoid sign-extension corruption"
            ),
            CType::Float => Ok("Float32".to_string()),
            CType::Double => Ok("Float64".to_string()),
            CType::LongDouble => bail!(
                "C 'long double' has platform-specific ABI layout incompatible with Float64"
            ),
            CType::CString { is_const: true } => Ok("String".to_string()),
            CType::CString { is_const: false } => bail!(
                "mutable 'char *' may be an output buffer or caller-owned string; skipped for manual ownership review"
            ),
            CType::Named(name) => {
                if let Some(yx) = struct_map.get(name).or_else(|| opaque_map.get(name)) {
                    Ok(yx.clone())
                } else {
                    bail!("unresolved or skipped C type {name:?}")
                }
            }
            CType::Pointer { pointee, .. } => match pointee.as_ref() {
                CType::Named(name) => {
                    if let Some(yx) = opaque_map.get(name) {
                        Ok(yx.clone())
                    } else if let Some(yx) = struct_map.get(name) {
                        Ok(format!("*{yx}"))
                    } else {
                        bail!("pointer to unresolved or skipped C type {name:?}")
                    }
                }
                CType::Void => Ok("*Void".to_string()),
                other => {
                    let inner = self.yx_type_name(other, opaque_map, struct_map)?;
                    Ok(format!("*{inner}"))
                }
            },
            CType::VoidPtr { .. } => Ok("*Void".to_string()),
            CType::Array { elem, len } => {
                let inner = self.yx_type_name(elem, opaque_map, struct_map)?;
                Ok(format!("Array({inner}, {len})"))
            }
        }
    }

    /// 按 C ABI 自然对齐规则计算完整 `struct` 的字段偏移与总大小。
    pub fn compute_struct_layout(
        self,
        raw_fields: &[(String, CType)],
        known_structs: &HashMap<String, StructAbiLayout>,
        opaque_map: &HashMap<String, String>,
        struct_map: &HashMap<String, String>,
    ) -> Result<StructAbiLayout> {
        let mut offset = 0usize;
        let mut max_align = 1usize;
        let mut fields = Vec::with_capacity(raw_fields.len());
        for (name, c_type) in raw_fields {
            let layout = self.layout_of(c_type, known_structs).ok_or_else(|| {
                anyhow::anyhow!("cannot compute C ABI layout for field {name:?} of type {c_type:?}")
            })?;
            offset = align_up(offset, layout.align);
            max_align = max_align.max(layout.align);
            let yx_type = self.yx_type_name(c_type, opaque_map, struct_map)?;
            fields.push(FieldLayout {
                name: name.clone(),
                c_type: c_type.clone(),
                yx_type,
                offset,
                size: layout.size,
                align: layout.align,
            });
            offset += layout.size;
        }
        let total_size = align_up(offset, max_align);
        Ok(StructAbiLayout {
            fields,
            size: total_size,
            align: max_align,
        })
    }
}

/// 将 C 标识符（如 `sqlite3_stmt` / `demo_point`）规范化为 YaoXiang 类型的大驼峰名。
pub fn to_pascal_case(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches("_t");
    let source = if trimmed.is_empty() {
        raw.trim()
    } else {
        trimmed
    };
    let mut out = String::new();
    for part in source.split('_').filter(|s| !s.is_empty()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            for ch in first.to_uppercase() {
                out.push(ch);
            }
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() {
        "OpaqueType".to_string()
    } else {
        out
    }
}
