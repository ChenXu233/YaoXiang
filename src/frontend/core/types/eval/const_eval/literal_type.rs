//! 字面量类型验证：`LiteralTypeValidator` 与 Const 参数类型检查。
//!
//! 职责边界见 `const_eval` 父模块的模块文档；本文件只放这一类。

use super::*;
use crate::frontend::core::types::MonoType;

// LiteralTypeValidator
/// 字面量类型验证
///
/// 实现 Const 泛型的字面量类型验证和类型检查。
///
/// 支持：
/// - 字面量类型到 ConstValue 的转换
/// - Const 参数的类型验证
/// - 字面量类型约束检查
use crate::ast::{GenericParam, GenericParamKind, Type};
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::ConstKind;

/// Integer types for const parameters
const INT_TYPES: &[&str] = &["Int", "I8", "I16", "I32", "I64", "U8", "U16", "U32", "U64"];
/// Float types for const parameters
const FLOAT_TYPES: &[&str] = &["Float", "F32", "F64"];

/// 字面量类型信息
#[derive(Debug, Clone)]
pub struct LiteralTypeInfo {
    /// 字面量名称
    pub name: String,
    /// 对应的 ConstValue
    pub value: ConstValue,
    /// 基础类型
    pub base_type: MonoType,
}

/// Helper to convert type name to ConstKind
fn type_name_to_const_kind(name: &str) -> Option<ConstKind> {
    if INT_TYPES.contains(&name) {
        Some(ConstKind::Int(None))
    } else if name == "Bool" {
        Some(ConstKind::Bool)
    } else if FLOAT_TYPES.contains(&name) {
        Some(ConstKind::Float(None))
    } else if name == "Char" {
        Some(ConstKind::Int(None))
    } else {
        None
    }
}

/// 字面量类型验证器
#[derive(Debug, Clone, Default)]
pub struct LiteralTypeValidator {
    /// 注册的字面量类型
    literal_types: HashMap<String, LiteralTypeInfo>,
    /// Const 参数绑定
    const_params: HashMap<String, ConstValue>,
}

impl LiteralTypeValidator {
    /// 创建新的验证器
    pub fn new() -> Self {
        Self {
            literal_types: HashMap::new(),
            const_params: HashMap::new(),
        }
    }

    /// 注册字面量类型
    pub fn register_literal_type(
        &mut self,
        name: String,
        value: ConstValue,
        base_type: MonoType,
    ) {
        self.literal_types.insert(
            name.clone(),
            LiteralTypeInfo {
                name,
                value,
                base_type,
            },
        );
    }

    /// 绑定 Const 参数
    pub fn bind_const_param(
        &mut self,
        name: String,
        value: ConstValue,
    ) {
        self.const_params.insert(name, value);
    }

    /// 解析 AST 类型为字面量类型信息
    pub fn parse_literal_type<'a>(
        &'a self,
        ty: &'a Type,
    ) -> Option<(String, ConstValue)> {
        match ty {
            Type::Literal { name, .. } => {
                // 首先检查是否是已注册的 Const 参数
                if let Some(value) = self.const_params.get(name) {
                    return Some((name.clone(), value.clone()));
                }
                // 然后检查是否是已注册的字面量类型
                if let Some(info) = self.literal_types.get(name) {
                    return Some((info.name.clone(), info.value.clone()));
                }
                // 尝试从名称解析
                if let Some(value) = ConstValue::from_literal_name(name) {
                    return Some((name.clone(), value));
                }
                None
            }
            Type::Name { name, .. } => {
                // 检查是否是已注册的 Const 参数
                if let Some(value) = self.const_params.get(name) {
                    return Some((name.clone(), value.clone()));
                }
                None
            }
            _ => None,
        }
    }

    /// 验证类型是否是有效的 Const 类型
    pub fn validate_const_type(
        &self,
        ty: &Type,
    ) -> Option<ConstKind> {
        match ty {
            Type::Name { name, .. } => type_name_to_const_kind(name),
            Type::Literal { name, .. } => {
                ConstValue::from_literal_name(name).and_then(|v| v.kind())
            }
            _ => None,
        }
    }

    /// 检查值是否是给定类型的有效值
    pub fn matches_type(
        &self,
        value: &ConstValue,
        kind: &ConstKind,
    ) -> bool {
        kind.matches(value)
    }

    /// 获取所有注册的 Const 参数
    pub fn const_params(&self) -> &HashMap<String, ConstValue> {
        &self.const_params
    }

    /// 获取所有注册的字面量类型
    pub fn literal_types(&self) -> &HashMap<String, LiteralTypeInfo> {
        &self.literal_types
    }

    /// 清除所有绑定
    pub fn clear(&mut self) {
        self.literal_types.clear();
        self.const_params.clear();
    }
}

/// 从 AST GenericParam 提取 Const 参数信息
pub fn extract_const_param_info(param: &GenericParam) -> Option<(String, ConstKind)> {
    match &param.kind {
        GenericParamKind::Const { const_type } => {
            let name = param.name.clone();
            if let Type::Name {
                name: type_name, ..
            } = const_type.as_ref()
            {
                type_name_to_const_kind(type_name).map(|kind| (name, kind))
            } else {
                None
            }
        }
        GenericParamKind::Type => None,
    }
}

/// 将 AST 类型转换为 MonoType
pub fn ast_type_to_mono_type(ty: &Type) -> Option<MonoType> {
    match ty {
        Type::Name { name, .. } => Some(MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&(name.clone())))
                .expect("type name must be bare and non-empty"),
        )),
        _ => None,
    }
}

/// 按深度 0 的逗号切分实参串（`A, B(C, D)` ⇒ `["A", "B(C, D)"]`）。
///
/// 6.9.3b 决策 5：本函数原属 `normalizer.rs`，是那里唯一**仍被生产路径使用**的
/// 纯字符串助手（类型族实参切分）；`TypeNormalizer`/`ReductionConfig` 等第三套
/// 归约随模块一并删除，助手随调用方（`const_eval` 的类型族解析）落到这里。
pub(crate) fn split_args_at_depth_zero(args_str: &str) -> Result<Vec<String>, ()> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut depth = 0;

    for c in args_str.chars() {
        match c {
            ',' if depth == 0 => {
                if !current.trim().is_empty() {
                    args.push(current.trim().to_string());
                }
                current = String::new();
            }
            '(' => {
                depth += 1;
                current.push(c);
            }
            ')' => {
                if depth == 0 {
                    return Err(());
                }
                depth -= 1;
                current.push(c);
            }
            _ => current.push(c),
        }
    }

    if !current.trim().is_empty() {
        args.push(current.trim().to_string());
    }

    Ok(args)
}
