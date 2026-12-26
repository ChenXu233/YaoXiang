//! 调用裁决族 · 方法调用绑定键与接收者静态类型。
//!
//! 自 `inference/expressions.rs` 纯搬移：方法体与文档注释零改动，
//! 仅补跨模块可见性（`pub(super)`）。

use crate::frontend::core::types::identity::DefPath;
use crate::frontend::core::types::MonoType;

use super::super::extract_namespace_path;
use super::super::ExpressionInferrer;

impl<'a> ExpressionInferrer<'a> {
    /// #317：FieldAccess 调用目标是否解析自 method_bindings（impl 方法绑定形态）
    ///
    /// 返回 Some(方法键) 时，签名 params[0] 是接收者占位，实参对应 params[1..]。
    /// 判定链与字段访问推断臂同序：native 命名空间形态（assert.assert 等，
    /// receiver-less）与结构体同名函数字段（记录形态，d.draw）均返回 None；
    /// 动态分发/链式访问（obj 非局部变量）不在本检查范围，返回 None。
    fn resolve_method_binding_for_call(
        &self,
        func: &crate::ast::Expr,
    ) -> Option<(DefPath, bool)> {
        let crate::ast::Expr::FieldAccess {
            expr: obj, field, ..
        } = func
        else {
            return None;
        };
        let crate::ast::Expr::Var(obj_name, _) = &**obj else {
            return None;
        };

        // native 命名空间形态优先（同推断臂顺序）：命中即非方法绑定
        if let Some(ns_path) = extract_namespace_path(obj) {
            let full_path = format!("{}.{}", ns_path, field);
            if self.native_signatures.contains_key(&full_path)
                || self
                    .native_signatures
                    .keys()
                    .any(|k| k.starts_with(&full_path))
            {
                return None;
            }
        }

        // clippy manual_let_else：Option 上下文等价改写为 ?（CI Check 修复）
        let poly = self.scope.get_var(obj_name)?;
        let mut resolved = self.solver.resolve_type(&poly.body);
        while let MonoType::Ref { inner, .. } = resolved {
            resolved = *inner;
        }
        let resolved = self.solver.resolve_type(&resolved);

        // 结构字段优先（同推断臂顺序）：同名函数字段是记录形态调用，非方法绑定
        let (type_name, has_field) = match &resolved {
            MonoType::Struct(s) => (
                s.identity.clone(),
                s.instantiated_fields().iter().any(|f| &f.name == field),
            ),
            MonoType::TypeRef(n) => {
                // 定义体直接读：S4 后声明体带形参表、字段可由 `instantiated_fields()` 现算；
                // 不再把定义体送进字段重写入口（S5）。
                if let Some(MonoType::Struct(s)) = self.type_defs.get(n.bare()).map(|p| &p.body) {
                    (
                        s.identity.clone(),
                        s.instantiated_fields().iter().any(|fi| &fi.name == field),
                    )
                } else {
                    (n.clone(), false)
                }
            }
            MonoType::Generic { name, .. } => (name.clone(), false),
            _ => return None,
        };
        if has_field {
            return None;
        }

        // 身份：接收者绑定的**类型身份优先**（D-6，跨单元同名类型的唯一区分依据），
        // 否则按静态类型名经导入面解析（D-5）
        let key = match self.scope.type_identity(obj_name) {
            Some(identity) => DefPath::method(&identity.module, &identity.name, field),
            None => self.method_key(type_name.bare(), field)?,
        };
        let binding = self.method_bindings.get(&key)?;
        let MonoType::Fn { params, .. } = binding else {
            return None;
        };
        // 接收者校验：params[0] 解包 Ref 后的类型名须等于接收者类型名或 "Self"，
        // 确保首参确是接收者占位（auto_bind/显式 Type.method 两条注册路径的约定），
        // 而非恰好首参为 TypeRef 的普通函数
        let recv_ty = params.first()?;
        let mut recv = self.solver.resolve_type(recv_ty);
        while let MonoType::Ref { inner, .. } = recv {
            recv = *inner;
        }
        let recv_name = match self.solver.resolve_type(&recv) {
            MonoType::Struct(s) => s.identity.clone(),
            MonoType::TypeRef(n) => n.clone(),
            MonoType::Generic { name, .. } => name.clone(),
            _ => return Some((key, false)),
        };
        let has_receiver = recv_name == type_name || recv_name.bare() == "Self";
        Some((key, has_receiver))
    }

    /// 类型空间限定调用的无接收者关联函数键：`Type.id(x)` 的绑定首参不是
    /// `self` 占位时，按值实参而非 `params[1..]` 匹配。值变量/本地遮蔽与记录
    /// 字段同名函数不进入此形态。
    pub(super) fn associated_function_call_key(
        &self,
        func: &crate::ast::Expr,
    ) -> Option<DefPath> {
        let crate::ast::Expr::FieldAccess { expr: obj, .. } = func else {
            return None;
        };
        let crate::ast::Expr::Var(obj_name, _) = &**obj else {
            return None;
        };
        let type_space = self.type_defs.contains_written(obj_name)
            || self
                .generic_type_defs
                .keys()
                .any(|name| name.bare() == obj_name.as_str());
        if !type_space || self.scope.var_in_local_scopes(obj_name) {
            return None;
        }
        let (key, has_receiver) = self.resolve_method_binding_for_call(func)?;
        (!has_receiver).then_some(key)
    }

    pub(super) fn method_binding_call_key(
        &self,
        func: &crate::ast::Expr,
    ) -> Option<DefPath> {
        let (key, has_receiver) = self.resolve_method_binding_for_call(func)?;
        has_receiver.then_some(key)
    }

    /// 值接收者调用在方法绑定表命中、但绑定签名首参不是该接收者时的方法键。
    /// 这类签名来自含 `Type` 值形参的内层 Fn 被声明收集器误并入泛型参数，
    /// 绑定形状因此缺少接收者占位；调用侧仍按该候补保留幻型 TaskSafe 参数
    /// 未证明的诊断，不把 `Type` 值实参误当成显式类型实参。
    pub(super) fn unresolved_value_method_key(
        &self,
        func: &crate::ast::Expr,
    ) -> Option<DefPath> {
        let crate::ast::Expr::FieldAccess { expr: obj, .. } = func else {
            return None;
        };
        let crate::ast::Expr::Var(obj_name, _) = &**obj else {
            return None;
        };
        let type_space = self.type_defs.contains_written(obj_name)
            || self
                .generic_type_defs
                .keys()
                .any(|name| name.bare() == obj_name.as_str());
        if type_space {
            return None;
        }
        let (key, has_receiver) = self.resolve_method_binding_for_call(func)?;
        (!has_receiver).then_some(key)
    }

    /// 调用接收者的**静态类型**（无副作用）：只覆盖变量接收者。
    ///
    /// 5A 的方法接收者判定只需要「接收者是不是 witness-bearing 记录」；为此
    /// 重新推断接收者会产生引用登记/实例化请求等副作用，故这里只做 scope
    /// 查表（拿不到就返回 None——宁漏检不误报，嵌套接收者留待 B.2 的探针）。
    pub(super) fn call_receiver_static_type(
        &self,
        func: &crate::ast::Expr,
    ) -> Option<MonoType> {
        let crate::ast::Expr::FieldAccess { expr: receiver, .. } = func else {
            return None;
        };
        let crate::ast::Expr::Var(name, _) = receiver.as_ref() else {
            return None;
        };
        self.get_var(name).map(|poly| poly.body.clone())
    }
}
