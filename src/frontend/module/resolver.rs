//! 名字解析器 —— 「名字 → 限定名 → DefId」的唯一所有者（RFC-029 重构核心）
//!
//! 此前名字解析散落多处、各按隐式字符串语法各自为政：ir_gen 的 `is_namespace_call` /
//! `extract_namespace_path`、orchestrator 的导入别名构建。本解析器把这些语义收敛到一处，
//! 且**不依赖 AST**——只收字符串（命名空间头 + 字段段列表），AST 的扁平化（FieldAccess 链
//! → 段列表）留给消费方。这样解析逻辑可独立单测，并可被 **typecheck**（语义解析的归属地，
//! 而非只管语法的 parser）与 IR 生成共用。
//!
//! 解析规则（与既有约定一致，保证行为不变）：
//! - `std`            → `std.{field...}`
//! - std 子模块 `io`   → `std.io.{field...}`
//! - 用户命名空间别名  → 其模块限定键 + `{field...}`（`use math.geometry` 后 `geometry.foo` → `math.geometry.foo`）
//! - 其余裸名         → 视为模块/类型前缀直接限定
//!
//! 限定名生成统一经 [`DefPath::project`]（唯一的拼接实现）；DefId 反查分两条口：
//! 持有模块/归属/裸名三段时走 [`SymbolTable::def_path`]（权威），只持有本编译期
//! **投影产物**（命名空间路径本身就是投影）时走 [`SymbolTable::def_by_projection`]。

use std::collections::HashMap;

use super::registry::ModuleRegistry;
use super::symbol::SymbolTable;
use crate::frontend::core::types::identity::{DefId, DefPath};
use std::cell::Ref;

/// 名字解析器：在给定文件上下文（模块键 + 用户命名空间）下把名字解析为限定名 / DefId。
///
/// 符号表经 `Ref` 借用（注册表内为 `Rc<RefCell>`），按解析上下文（通常一个文件）临时构造。
pub struct Resolver<'a> {
    /// 项目级符号表（限定名 → DefId）
    symbols: Ref<'a, SymbolTable>,
    /// 模块注册表（用于判定 std 子模块）
    registry: &'a ModuleRegistry,
    /// 当前文件的模块限定键
    module_key: &'a str,
    /// 用户模块命名空间：别名 → 模块限定键（来自整体导入 `use lib` / `use lib as l`）
    user_namespaces: &'a HashMap<String, String>,
}

impl<'a> Resolver<'a> {
    pub fn new(
        symbols: Ref<'a, SymbolTable>,
        registry: &'a ModuleRegistry,
        module_key: &'a str,
        user_namespaces: &'a HashMap<String, String>,
    ) -> Self {
        Self {
            symbols,
            registry,
            module_key,
            user_namespaces,
        }
    }

    /// `name` 是否是命名空间头（`std`、std 子模块、或用户模块别名）。
    pub fn is_namespace(
        &self,
        name: &str,
    ) -> bool {
        name == "std"
            || self.registry.is_std_submodule(name)
            || self.user_namespaces.contains_key(name)
    }

    /// 命名空间**头**对应的模块键：`std` 原样；std 子模块 `io` → `std.io`；
    /// 用户别名 → 其模块键；其余裸名视为模块/类型前缀原样。
    fn namespace_head_key(
        &self,
        head: &str,
    ) -> String {
        if head == "std" {
            "std".to_string()
        } else if self.registry.is_std_submodule(head) {
            DefPath::item("std", head).project()
        } else if let Some(mk) = self.user_namespaces.get(head) {
            mk.clone()
        } else {
            head.to_string()
        }
    }

    /// 命名空间路径的**模块键**：头键 + 前缀段逐段并成。
    ///
    /// 段与段的拼接仍只经 [`DefPath::project`]（本函数不自行用点号拼字符串）。
    fn namespace_module_key(
        &self,
        head: &str,
        prefix: &[&str],
    ) -> String {
        prefix
            .iter()
            .fold(self.namespace_head_key(head), |acc, seg| {
                DefPath::item(&acc, seg).project()
            })
    }

    /// 命名空间路径的**路径**：最后一段是裸名，其余段并成模块键。
    ///
    /// 无字段段（只有命名空间头）时没有裸名可言 → `None`（结果就是模块键本身）。
    fn namespace_def_path(
        &self,
        head: &str,
        fields: &[&str],
    ) -> Option<DefPath> {
        let (name, prefix) = fields.split_last()?;
        Some(DefPath::item(
            &self.namespace_module_key(head, prefix),
            name,
        ))
    }

    /// 把命名空间路径（头 + 字段段列表）解析为限定名（路径的投影）。
    ///
    /// 例：`resolve_namespace("io", &["println"])` → `std.io.println`；
    /// `resolve_namespace("geometry", &["foo"])`（geometry → math.geometry）→ `math.geometry.foo`。
    pub fn resolve_namespace(
        &self,
        head: &str,
        fields: &[&str],
    ) -> String {
        match self.namespace_def_path(head, fields) {
            Some(path) => path.project(),
            // 只有命名空间头：结果就是模块键本身，无需拼接
            None => self.namespace_head_key(head),
        }
    }

    /// 把命名空间路径解析为 DefId。路径三段齐备，故走**权威反查**。
    pub fn resolve_namespace_def(
        &self,
        head: &str,
        fields: &[&str],
    ) -> Option<DefId> {
        self.symbols
            .def_path(&self.namespace_def_path(head, fields)?)
    }

    /// 解析本文件顶层绑定（函数/类型/常量）的 DefId。
    pub fn resolve_local(
        &self,
        bare: &str,
    ) -> Option<DefId> {
        self.symbols.def_path(&DefPath::item(self.module_key, bare))
    }

    /// 解析本文件类型上的方法 DefId（经静态 vtable 按名查槽）。
    pub fn resolve_method(
        &self,
        type_bare: &str,
        method: &str,
    ) -> Option<DefId> {
        let type_def = self.resolve_local(type_bare)?;
        self.symbols
            .vtable(type_def)
            .iter()
            .find(|(n, _)| n == method)
            .map(|(_, d)| *d)
    }
}

#[cfg(test)]
#[path = "tests/resolver.rs"]
mod tests;
