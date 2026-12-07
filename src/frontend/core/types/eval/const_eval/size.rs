//! 泛型类型的编译期尺寸计算：`GenericSize` / `SizeExpr` / `SizeResult`。
//!
//! 职责边界见 `const_eval` 父模块的模块文档；本文件只放这一类。

use super::literal_type::split_args_at_depth_zero;
use crate::frontend::core::types::identity::Nominal;

// GenericSize
/// RFC-011 泛型尺寸计算
///
/// 实现泛型类型的尺寸计算，用于Const泛型和数组类型。
use crate::frontend::core::types::MonoType;

/// 泛型尺寸计算器
///
/// 计算泛型类型的编译期尺寸
#[derive(Debug, Clone, Default)]
pub struct GenericSize {
    /// 基础类型大小（字节）
    base_sizes: std::collections::HashMap<&'static str, usize>,
}

impl GenericSize {
    /// 创建新的尺寸计算器
    pub fn new() -> Self {
        let mut base_sizes = std::collections::HashMap::new();
        base_sizes.insert("Bool", 1);
        base_sizes.insert("Int", 8);
        base_sizes.insert("Float", 8);
        base_sizes.insert("String", 8); // 指针
        base_sizes.insert("Void", 0);
        base_sizes.insert("Never", 0);

        Self { base_sizes }
    }

    /// 计算类型的尺寸
    pub fn size_of(
        &self,
        ty: &MonoType,
    ) -> Result<usize, String> {
        match ty {
            MonoType::Bool => self
                .base_sizes
                .get("Bool")
                .cloned()
                .ok_or("Bool not found".to_string()),
            MonoType::Int(_) => self
                .base_sizes
                .get("Int")
                .cloned()
                .ok_or("Int not found".to_string()),
            MonoType::Float(_) => self
                .base_sizes
                .get("Float")
                .cloned()
                .ok_or("Float not found".to_string()),
            MonoType::Generic { name, .. } if name == "String" => self
                .base_sizes
                .get("String")
                .cloned()
                .ok_or("String not found".to_string()),
            MonoType::Void => self
                .base_sizes
                .get("Void")
                .cloned()
                .ok_or("Void not found".to_string()),
            MonoType::Never => Ok(0),
            MonoType::TypeRef(name) => {
                // 检查是否是 Array<T, N> 类型
                if let Some((elem_type, count)) = self.parse_array_type(name.bare()) {
                    return self.size_of_array(elem_type.as_ref(), count);
                }
                // 对于类型引用，尝试查找基础大小
                self.base_sizes
                    .get(name.as_str())
                    .cloned()
                    .ok_or_else(|| format!("TypeRef {} not found", name))
            }
            MonoType::Generic { name, args } if name == "Tuple" => {
                let mut total = 0;
                for ty in args {
                    total += self.size_of(ty)?;
                }
                Ok(total)
            }
            MonoType::Generic { name, .. } if name == "List" => {
                // List<T> 大小未知（动态大小），返回错误
                Err("Cannot compute size of dynamic List type".to_string())
            }
            MonoType::TypeVar(_) => Err("Cannot compute size of type variable".to_string()),
            MonoType::Fn { .. } => Ok(8), // 指针
            _ => Err(format!("Unknown type: {:?}", ty)),
        }
    }

    /// 解析 Array<T, N> 类型的元素类型和数量
    fn parse_array_type(
        &self,
        type_name: &str,
    ) -> Option<(Box<MonoType>, usize)> {
        if !type_name.starts_with("Array(") {
            return None;
        }

        // 提取泛型参数部分
        let args_str = &type_name["Array(".len()..type_name.len().saturating_sub(1)];

        // 分割参数，找到元素类型和数量
        let args = split_args_at_depth_zero(args_str).unwrap_or_default();

        if args.len() < 2 {
            return None;
        }

        // 解析元素类型
        let elem_type = Box::new(MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&(args[0].clone())))
                .expect("type name must be bare and non-empty"),
        ));

        // 解析数组长度（尝试解析为整数）
        let count = args[1].parse::<usize>().ok()?;

        Some((elem_type, count))
    }

    /// 计算数组的尺寸
    fn size_of_array(
        &self,
        elem_type: &MonoType,
        count: usize,
    ) -> Result<usize, String> {
        let elem_size = self.size_of(elem_type)?;
        Ok(elem_size.saturating_mul(count))
    }
}

/// 尺寸表达式
///
/// 用于表示类型尺寸的表达式
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SizeExpr {
    /// 常量
    Const(usize),

    /// 乘法
    Mul(Box<SizeExpr>, Box<SizeExpr>),

    /// 加法
    Add(Box<SizeExpr>, Box<SizeExpr>),
}

impl SizeExpr {
    /// 计算表达式
    pub fn eval(&self) -> Result<SizeResult, String> {
        match self {
            SizeExpr::Const(n) => Ok(SizeResult::new(*n, true)),
            SizeExpr::Mul(a, b) => {
                let a_result = a.eval()?;
                let b_result = b.eval()?;
                Ok(SizeResult::new(
                    a_result.size.saturating_mul(b_result.size),
                    a_result.is_const && b_result.is_const,
                ))
            }
            SizeExpr::Add(a, b) => {
                let a_result = a.eval()?;
                let b_result = b.eval()?;
                Ok(SizeResult::new(
                    a_result.size.saturating_add(b_result.size),
                    a_result.is_const && b_result.is_const,
                ))
            }
        }
    }
}

/// 泛型尺寸计算结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeResult {
    /// 尺寸值
    pub size: usize,

    /// 是否是常量
    pub is_const: bool,
}

impl SizeResult {
    /// 创建成功结果
    pub fn new(
        size: usize,
        is_const: bool,
    ) -> Self {
        Self { size, is_const }
    }
}

/// 预定义的尺寸计算
pub mod predefined_sizes {
    use super::*;

    /// 计算类型数组的尺寸
    pub fn array_type_size(
        elem_type: MonoType,
        count: usize,
    ) -> Result<SizeResult, String> {
        let elem_size = GenericSize::new().size_of(&elem_type)?;
        Ok(SizeResult::new(elem_size * count, true))
    }

    /// 计算元组的尺寸
    pub fn tuple_size(types: &[MonoType]) -> Result<SizeResult, String> {
        let mut total = 0;
        let mut all_const = true;

        for ty in types {
            let size = GenericSize::new().size_of(ty)?;
            total += size;
            if matches!(ty, MonoType::TypeVar(_)) {
                all_const = false;
            }
        }

        Ok(SizeResult::new(total, all_const))
    }
}
