//! 类型约束求解器
//!
//! 实现类型系统的核心求解算法：
//! - TypeConstraintSolver: 类型约束求解器（union-find 实现）

use crate::frontend::core::types::constraint::TypeConstraint;
use crate::frontend::core::types::error::TypeConstraintError;
use crate::frontend::core::types::mono::{EnumType, MonoType, TypeBinding};
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};
use crate::util::span::Span;
use std::collections::HashMap;

/// 类型约束求解器（union-find 实现）
///
/// 负责管理类型变量的绑定和约束求解
#[derive(Debug, Clone, Default)]
pub struct TypeConstraintSolver {
    /// 类型变量的绑定状态
    bindings: Vec<TypeBinding>,
    /// 收集的约束
    constraints: Vec<TypeConstraint>,
    /// 下一个类型变量的索引
    next_var: usize,
    /// 泛型变量集合（不应被实例化）
    generic_vars: HashMap<usize, usize>,
    /// 回滚日志（6.9.3d）：每次 `bind` **覆盖前**记下 (下标, 旧绑定)。
    ///
    /// 为什么不是整份 `bindings.clone()`：判定点（`decide`）在每次判定前都要能回滚，
    /// 克隆是 O(全部变量)，日志是 O(本次尝试的绑定数)。RFC-027 §12.1 要求
    /// 「回滚统一尝试产生的部分绑定」，日志正是这条要求的直接实现。
    journal: Vec<(usize, TypeBinding)>,
    /// 未提交的 `journal_mark` 层数。为 0 时不记日志（无回滚需求即零开销）。
    journal_depth: usize,
}

/// RFC-027 §6.1：精化类型对统一**透明**——取其基类型。
///
/// `{x: T | p(x)}` 是编译期约束，不是独立的运行时类型。只剥**顶层**：嵌套在
/// 泛型实参里的精化（`List(NonNegative)`）目前不剥——先只覆盖实际用例，
/// 若出现需要再下推（避免无证据的深展开）。
fn strip_refined_for_unify(ty: MonoType) -> MonoType {
    match ty {
        MonoType::Refined { base, .. } => *base,
        other => other,
    }
}

impl TypeConstraintSolver {
    /// 创建新的求解器
    pub fn new() -> Self {
        TypeConstraintSolver {
            bindings: Vec::new(),
            constraints: Vec::new(),
            next_var: 0,
            generic_vars: HashMap::new(),
            journal: Vec::new(),
            journal_depth: 0,
        }
    }

    /// 重置求解器
    pub fn reset(&mut self) {
        self.bindings.clear();
        self.constraints.clear();
        self.next_var = 0;
        self.generic_vars.clear();
        self.journal.clear();
        self.journal_depth = 0;
    }

    /// 创建新的类型变量
    pub fn new_var(&mut self) -> MonoType {
        let var = super::var::TypeVar::new(self.next_var);
        self.next_var += 1;
        self.bindings.push(TypeBinding::Unbound);
        MonoType::TypeVar(var)
    }

    /// 创建新的泛型变量
    pub fn new_generic_var(&mut self) -> super::var::TypeVar {
        let var = super::var::TypeVar::new(self.next_var);
        self.next_var += 1;
        self.bindings.push(TypeBinding::Unbound);
        self.generic_vars
            .insert(var.index(), self.generic_vars.len());
        var
    }

    /// 查找类型变量的最终绑定（路径压缩）
    pub fn find(
        &mut self,
        var: super::var::TypeVar,
    ) -> super::var::TypeVar {
        match self.bindings.get(var.index()) {
            Some(TypeBinding::Link(next)) => {
                let root = self.find(*next);
                // 路径压缩
                if let Some(binding) = self.bindings.get_mut(var.index()) {
                    *binding = TypeBinding::Link(root);
                }
                root
            }
            Some(TypeBinding::Bound(_)) => var,
            Some(TypeBinding::Unbound) => var,
            None => var,
        }
    }

    /// 获取类型变量的当前绑定
    pub fn get_binding(
        &self,
        var: super::var::TypeVar,
    ) -> Option<&TypeBinding> {
        self.bindings.get(var.index())
    }

    /// 获取类型变量的当前绑定（可变）
    pub fn get_binding_mut(
        &mut self,
        var: super::var::TypeVar,
    ) -> Option<&mut TypeBinding> {
        self.bindings.get_mut(var.index())
    }

    /// 绑定类型变量到类型
    ///
    /// 如果类型变量已经绑定，会尝试合并
    #[allow(clippy::result_large_err)]
    pub fn bind(
        &mut self,
        var: super::var::TypeVar,
        ty: &MonoType,
    ) -> Result<(), Diagnostic> {
        let resolved_var = self.find(var);

        // 展开类型变量链
        let ty = self.expand_type(ty);

        // 完整 occurs check：禁止无限类型（包括嵌套出现）
        if self.contains_var(&ty, resolved_var) {
            return Err({
                let names = crate::frontend::core::types::mono::render_type_names(&[
                    &MonoType::TypeVar(resolved_var),
                    &ty,
                ]);
                ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
            });
        }

        // 绑定（唯一写点）：覆盖前把旧值记进日志，供 journal_rollback 还原。
        //
        // 取值先 clone 一次再写，避免同时持有 bindings 的可变借用与 journal 的
        // 可变借用；Unbound 臂的 clone 是零成本形态，只有重复绑定才会复制 Bound
        // 载荷（那条路径本来就要舍弃旧值）。
        let index = resolved_var.index();
        match self.bindings.get(index).cloned() {
            Some(TypeBinding::Unbound) => {
                if self.journal_depth > 0 {
                    self.journal.push((index, TypeBinding::Unbound));
                }
                self.bindings[index] = TypeBinding::Bound(ty);
                Ok(())
            }
            Some(TypeBinding::Bound(existing)) => {
                // 已绑定，检查是否一致
                if existing == ty {
                    Ok(())
                } else {
                    Err({
                        let names = crate::frontend::core::types::mono::render_type_names(&[
                            &existing, &ty,
                        ]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    })
                }
            }
            // Link 与越界都不该在 find 之后出现；保持既有「静默 Ok」形态。
            _ => Ok(()),
        }
    }

    /// 开一个回滚标记（返回日志位点）。与 journal_commit / journal_rollback 配对，
    /// 成对关系由 journal_depth 记账；最外层提交时日志清空。
    pub fn journal_mark(&mut self) -> usize {
        self.journal_depth += 1;
        self.journal.len()
    }

    /// 提交标记：保留本次绑定，丢弃窗口内的日志条目。
    ///
    /// 只在最外层（journal_depth 归零）清空——内层提交后外层仍可能回滚到更早位点。
    pub fn journal_commit(&mut self) {
        self.journal_depth = self.journal_depth.saturating_sub(1);
        if self.journal_depth == 0 {
            self.journal.clear();
        }
    }

    /// 回滚到标记：按逆序还原被覆盖的绑定，并截断日志。
    ///
    /// 只还原 bind 写过的条目；find 的路径压缩写 Link（不改变解析结果），
    /// 不记日志也不还原。
    pub fn journal_rollback(
        &mut self,
        mark: usize,
    ) {
        debug_assert!(mark <= self.journal.len(), "回滚位点超出日志长度");
        for i in (mark..self.journal.len()).rev() {
            let (index, old) = self.journal[i].clone();
            if index < self.bindings.len() {
                self.bindings[index] = old;
            }
        }
        self.journal.truncate(mark);
        self.journal_depth = self.journal_depth.saturating_sub(1);
        if self.journal_depth == 0 {
            self.journal.clear();
        }
    }

    /// 展开类型变量，获取具体类型
    fn expand_type(
        &self,
        ty: &MonoType,
    ) -> MonoType {
        match ty {
            MonoType::TypeVar(v) => {
                let root = self.find_readonly(*v);
                if let Some(TypeBinding::Bound(bound_ty)) = self.bindings.get(root.index()) {
                    self.expand_type(bound_ty)
                } else {
                    MonoType::TypeVar(root)
                }
            }
            MonoType::TypeRef(name) => self
                .resolve_builtin_type_ref(name.bare())
                .unwrap_or_else(|| ty.clone()),
            MonoType::Struct(s) => MonoType::Struct(
                crate::frontend::core::types::substitute::rewrite_struct_fields(s, &mut |t| {
                    self.expand_type(t)
                }),
            ),
            MonoType::Enum(e) => MonoType::Enum(EnumType {
                name: e.name.clone(),
                variants: e.variants.clone(),
            }),
            MonoType::Union(types) => {
                MonoType::Union(types.iter().map(|t| self.expand_type(t)).collect())
            }
            // 交集类型展开
            MonoType::Intersection(types) => {
                MonoType::Intersection(types.iter().map(|t| self.expand_type(t)).collect())
            }
            // 关联类型（真实变体，保留）
            MonoType::AssocType {
                host_type,
                assoc_name,
                assoc_args,
            } => MonoType::AssocType {
                host_type: Box::new(self.expand_type(host_type)),
                assoc_name: assoc_name.clone(),
                assoc_args: assoc_args.iter().map(|t| self.expand_type(t)).collect(),
            },
            // 函数类型（真实变体，保留）
            MonoType::Fn {
                params,
                return_type,
            } => MonoType::Fn {
                params: params.iter().map(|t| self.expand_type(t)).collect(),
                return_type: Box::new(self.expand_type(return_type)),
            },
            MonoType::MetaType {
                universe_level,
                type_params,
            } => MonoType::MetaType {
                universe_level: universe_level.clone(),
                type_params: type_params.iter().map(|t| self.expand_type(t)).collect(),
            },
            MonoType::Literal {
                name,
                base_type,
                value,
            } => MonoType::Literal {
                name: name.clone(),
                base_type: Box::new(self.expand_type(base_type)),
                value: value.clone(),
            },
            MonoType::Generic { name, args } => MonoType::Generic {
                name: name.clone(),
                args: args.iter().map(|t| self.expand_type(t)).collect(),
            },
            MonoType::Ref { mutable, inner } => MonoType::Ref {
                mutable: *mutable,
                inner: Box::new(self.expand_type(inner)),
            },
            _ => ty.clone(),
        }
    }

    /// 展开类型变量，获取具体类型（公开版本）
    ///
    /// 将 TypeVar 替换为其绑定的类型，将 TypeRef 替换为内置类型。
    /// 用于泛型函数调用后的返回类型解析。
    pub fn expand_type_shallow(
        &self,
        ty: &MonoType,
    ) -> MonoType {
        self.expand_type(ty)
    }

    /// 添加类型约束
    pub fn add_constraint(
        &mut self,
        left: MonoType,
        right: MonoType,
        span: Span,
    ) {
        self.constraints
            .push(TypeConstraint::new(left, right, span));
    }

    /// 求解所有约束
    ///
    /// 返回求解后的类型环境状态
    pub fn solve(&mut self) -> Result<(), Vec<TypeConstraintError>> {
        let mut errors = Vec::new();

        // 逐一求解约束
        for constraint in std::mem::take(&mut self.constraints) {
            if let Err(e) = self.unify(&constraint.left, &constraint.right) {
                errors.push(TypeConstraintError {
                    error: e,
                    span: constraint.span,
                });
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// 解析类型，展开所有类型变量（需要 &mut self 以调用 find）
    pub fn resolve(
        &mut self,
        ty: &MonoType,
    ) -> MonoType {
        self.expand_type_mut(ty)
    }

    /// 解析类型，展开所有类型变量
    pub fn resolve_type(
        &self,
        ty: &MonoType,
    ) -> MonoType {
        self.expand_type(ty)
    }

    /// 展开类型变量（可变版本，能跟随链接）
    fn expand_type_mut(
        &mut self,
        ty: &MonoType,
    ) -> MonoType {
        match ty {
            MonoType::TypeVar(v) => {
                // 使用 find 找到 root var
                let root = self.find(*v);
                // 先克隆 bound_ty 以避免借用问题
                let bound_ty = self.bindings.get(root.index()).and_then(|b| match b {
                    TypeBinding::Bound(ty) => Some(ty.clone()),
                    _ => None,
                });
                if let Some(bound_ty) = bound_ty {
                    self.expand_type_mut(&bound_ty)
                } else {
                    MonoType::TypeVar(root)
                }
            }
            MonoType::TypeRef(name) => self
                .resolve_builtin_type_ref(name.bare())
                .unwrap_or_else(|| ty.clone()),
            MonoType::Struct(s) => MonoType::Struct(
                crate::frontend::core::types::substitute::rewrite_struct_fields(s, &mut |t| {
                    self.expand_type_mut(t)
                }),
            ),
            MonoType::Enum(e) => MonoType::Enum(EnumType {
                name: e.name.clone(),
                variants: e.variants.clone(),
            }),
            MonoType::Union(types) => {
                MonoType::Union(types.iter().map(|t| self.expand_type_mut(t)).collect())
            }
            MonoType::Intersection(types) => {
                MonoType::Intersection(types.iter().map(|t| self.expand_type_mut(t)).collect())
            }
            // 关联类型（真实变体，保留）
            MonoType::AssocType {
                host_type,
                assoc_name,
                assoc_args,
            } => MonoType::AssocType {
                host_type: Box::new(self.expand_type_mut(host_type)),
                assoc_name: assoc_name.clone(),
                assoc_args: assoc_args.iter().map(|t| self.expand_type_mut(t)).collect(),
            },
            // 函数类型（真实变体，保留）
            MonoType::Fn {
                params,
                return_type,
            } => MonoType::Fn {
                params: params.iter().map(|t| self.expand_type_mut(t)).collect(),
                return_type: Box::new(self.expand_type_mut(return_type)),
            },
            MonoType::MetaType {
                universe_level,
                type_params,
            } => MonoType::MetaType {
                universe_level: universe_level.clone(),
                type_params: type_params
                    .iter()
                    .map(|t| self.expand_type_mut(t))
                    .collect(),
            },
            MonoType::Literal {
                name,
                base_type,
                value,
            } => MonoType::Literal {
                name: name.clone(),
                base_type: Box::new(self.expand_type_mut(base_type)),
                value: value.clone(),
            },
            MonoType::Ref { mutable, inner } => MonoType::Ref {
                mutable: *mutable,
                inner: Box::new(self.expand_type_mut(inner)),
            },
            // #299：容器/复合类型统一走 Generic 递归展开
            MonoType::Generic { name, args } => MonoType::Generic {
                name: name.clone(),
                args: args.iter().map(|t| self.expand_type_mut(t)).collect(),
            },
            _ => ty.clone(),
        }
    }

    /// Unify 两个类型
    ///
    /// 尝试将两个类型统一，返回约束或错误
    #[allow(clippy::result_large_err)]
    pub fn unify(
        &mut self,
        t1: &MonoType,
        t2: &MonoType,
    ) -> Result<(), Diagnostic> {
        // eprintln!("DEBUG unify: t1={:?}, t2={:?}", t1, t2);
        let t1 = self.expand_type(t1);
        let t2 = self.expand_type(t2);
        // RFC-027 §6.1：精化类型对**统一透明**——`{x: T | p(x)}` 是编译期约束，
        // 不是独立的运行时类型；它的值就是一个 `T` 的值，凡接受 `T` 处皆应接受它。
        //
        // 此前该规则只在变量绑定位逐点手动剥除（`statements.rs`），形参位、
        // 调用实参位、操作数位都不成立，同一件事散在多处且漏。提到统一入口后
        // 一条规则覆盖全部比较点。
        //
        // **不在 `expand_type` 里做**：`Refined` 的原始形态是别处需要的东西
        // （`collect_refined_var_names` 靠它判定哪些变量带精化标注，进而决定
        // 循环是否进验证模式），全局展开会打断那条链路。
        let t1 = strip_refined_for_unify(t1);
        let t2 = strip_refined_for_unify(t2);
        // eprintln!("DEBUG unify: after expand, t1={:?}, t2={:?}", t1, t2);

        match (&t1, &t2) {
            // 爆炸原理：`Never <: T` 对任意 `T` 成立（类型系统 §2.2 / RFC-010a 规则②）。
            // 与 `is_subtype` 保持一致——此前 `is_subtype(Never, T)` 为真而
            // `unify(Never, T)` 报错，两者矛盾。
            //
            // 不绑定类型变量：`Never` 可归约到任意 `T`，把 `T` 绑成 `Never`
            // 会丢失调用点已定型的类型（如 `list.map(xs, x => x * 2)` 中
            // 由 `xs: List(Int)` 定出的 `T = Int` 被误绑为 `Never`）。
            // 必须排在 TypeVar 分支之前，否则 `(_, TypeVar(v))` 会先绑走。
            (MonoType::Never, MonoType::Never) => Ok(()),
            (MonoType::Never, _) | (_, MonoType::Never) => Ok(()),

            // 顶层类型 `Any`：任意 `T <: Any`，`unify(Any, T)` 恒成立（与 `Never`
            // 上下对称）。native 签名里大量使用 `fn(Any) -> Any` 形态的多态槽位
            // （std.range.map / std.list.map 等），若 `Any` 只能与 `Any` 统一，
            // 传具体类型的 lambda（`x => x * 2` 推断为 `fn(Int) -> Int`）会被拒，
            // 而这些槽位在运行期本就不关心元素类型。
            //
            // 不绑定类型变量（同 `Never` 的理由）：把 `T` 绑成 `Any` 会丢信息。
            // 必须在 TypeVar 分支之前，否则 `(_, TypeVar(v))` 会先绑走。
            (MonoType::TypeRef(n), _) if n == "Any" => Ok(()),
            (_, MonoType::TypeRef(n)) if n == "Any" => Ok(()),

            // 非泛型类型的双表示等价：构造器产物 `Generic{Maybe, []}` 与
            // 注解形态 `TypeRef(Maybe)` 是同一名义类型（RFC-010 记录式和
            // 类型的构造分支对零参数类型返回零实参 Generic，与 `Maybe.just(..)`
            // 的返回注解 `-> Maybe` 在此汇合）。空实参限定等价范围，不会
            // 吞掉真正的 `Generic` 实参不匹配。
            (MonoType::Generic { name, args }, MonoType::TypeRef(n))
                if args.is_empty() && name == n =>
            {
                Ok(())
            }
            (MonoType::TypeRef(n), MonoType::Generic { name, args })
                if args.is_empty() && name == n =>
            {
                Ok(())
            }

            // 类型变量 unify
            (MonoType::TypeVar(v1), MonoType::TypeVar(v2)) => {
                let v1 = self.find(*v1);
                let v2 = self.find(*v2);
                if v1 == v2 {
                    Ok(())
                } else {
                    // 建立链接
                    self.bind(v1, &MonoType::TypeVar(v2))
                }
            }
            (MonoType::TypeVar(v), _) => self.bind(*v, &t2),
            (_, MonoType::TypeVar(v)) => self.bind(*v, &t1),

            // 具体类型 unify
            (MonoType::Void, MonoType::Void) => Ok(()),

            // MetaType unify：层级必须相等
            (
                MonoType::MetaType {
                    universe_level: l1,
                    type_params: p1,
                },
                MonoType::MetaType {
                    universe_level: l2,
                    type_params: p2,
                },
            ) => {
                if l1 != l2 {
                    return Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    });
                }
                if p1.len() != p2.len() {
                    return Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    });
                }
                for (a, b) in p1.iter().zip(p2.iter()) {
                    self.unify(a, b)?;
                }
                Ok(())
            }
            (MonoType::Bool, MonoType::Bool) => Ok(()),
            (MonoType::Int(n1), MonoType::Int(n2)) if n1 == n2 => Ok(()),
            (MonoType::Float(n1), MonoType::Float(n2)) if n1 == n2 => Ok(()),
            (MonoType::Char, MonoType::Char) => Ok(()),

            // #300：字面量类型 unify——const 泛型实参（Array(T, N) 的 N）按值比较。
            // 缺失本臂时相同 Literal 落 catch-all，Array(Int,3) 无法跨函数边界。
            // 6.8.7：单值类型 <: 基类型——`int64::3` 的值可以进 `int64` 槽位。
            // 反向**不成立**（基类型不保证等于那个唯一值）：`f(42)(5)` 的 5 是
            // int64，与形参 int64::42 因此仍报 E1002。
            (MonoType::Literal { base_type, .. }, other) if base_type.as_ref() == other => Ok(()),

            (MonoType::Literal { value: v1, .. }, MonoType::Literal { value: v2, .. }) => {
                if v1 == v2 {
                    Ok(())
                } else {
                    Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    })
                }
            }

            // 函数类型 unify
            (
                MonoType::Fn {
                    params: p1,
                    return_type: r1,
                },
                MonoType::Fn {
                    params: p2,
                    return_type: r2,
                },
            ) => {
                if p1.len() != p2.len() {
                    return Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    });
                }
                // unify 参数和返回类型
                for (p1, p2) in p1.iter().zip(p2.iter()) {
                    self.unify(p1, p2)?;
                }
                self.unify(r1, r2)?;
                Ok(())
            }

            // 结构体类型 unify
            (MonoType::Struct(s1), MonoType::Struct(s2)) => {
                if s1.identity != s2.identity {
                    return Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    });
                }
                // v4 r1：**两侧都是实例** ⇒ identity + args 逐位；
                // 任一侧是匿名记录 / 定义体（模板）⇒ 退回 identity + 字段逐字段。
                //
                // **注意：unify 不比 shape**（与 `StructType::eq` 不同口径）。统一是「这个值能不能
                // 当作那个类型用」：一 Nominal 一 Synthetic 且 identity 相同时，落到下面的字段分支
                // 逐字段判——这正是 use_import 的命名空间记录（Synthetic 快照）能与声明体互认的原因。
                // 而 `Eq` 是**类型身份判等**（缓存键 / 集合成员）：混合形态直接不等。两者都是有意为之，
                // 不要为了「口径一致」把 shape 判等搬进 unify。
                if s1.is_instance() && s2.is_instance() {
                    if s1.args.len() != s2.args.len() {
                        return Err({
                            let names =
                                crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                            ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                        });
                    }
                    for (arg1, arg2) in s1.args.iter().zip(s2.args.iter()) {
                        self.unify(arg1, arg2)?;
                    }
                    return Ok(());
                }
                if s1.instantiated_fields().len() != s2.instantiated_fields().len() {
                    return Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    });
                }
                for (f1, f2) in s1
                    .instantiated_fields()
                    .iter()
                    .zip(s2.instantiated_fields().iter())
                {
                    // 可变性参与统一（旧实现显式比较与字段等长的可变性向量；收敛成
                    // 单列后按字段比，零行为——两侧同源构造时逐位取值不变）。
                    if f1.name != f2.name || f1.is_mut != f2.is_mut {
                        return Err({
                            let names =
                                crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                            ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                        });
                    }
                    self.unify(&f1.ty, &f2.ty)?;
                }
                Ok(())
            }

            // 枚举类型 unify
            (MonoType::Enum(e1), MonoType::Enum(e2)) => {
                if e1.name != e2.name || e1.variants != e2.variants {
                    return Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    });
                }
                Ok(())
            }

            // 泛型类型 unify
            (
                MonoType::Generic { name: n1, args: a1 },
                MonoType::Generic { name: n2, args: a2 },
            ) => {
                if n1 != n2 || a1.len() != a2.len() {
                    return Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    });
                }
                for (arg1, arg2) in a1.iter().zip(a2.iter()) {
                    self.unify(arg1, arg2)?;
                }
                Ok(())
            }

            // 类型引用 unify（仅比较名称）
            (MonoType::TypeRef(n1), MonoType::TypeRef(n2)) if n1 == n2 => Ok(()),

            // 联合类型 unify：T1 | T2 == T3 分解为 (T1 == T3) | (T2 == T3)
            // 即：检查 T3 是否是联合类型的超类型，或者 T3 是否兼容联合的每个成员
            (MonoType::Union(types1), MonoType::Union(types2)) => {
                if !self.unify_unordered(types1, types2) {
                    return Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    });
                }
                Ok(())
            }
            (MonoType::Union(types), other) | (other, MonoType::Union(types)) => {
                // 联合类型 == 具体类型：尝试与任一成员统一
                let snapshot = self.bindings.clone();
                for member in types {
                    if self.unify(member, other).is_ok() {
                        return Ok(());
                    }
                    self.bindings = snapshot.clone();
                }
                Err({
                    let names = crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                    ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                })
            }

            // 交集类型 unify：T1 & T2 == T3 分解为 (T1 == T3) & (T2 == T3)
            // 即：检查 T3 是否同时满足 T1 和 T2 的约束
            (MonoType::Intersection(types1), MonoType::Intersection(types2)) => {
                if !self.unify_unordered(types1, types2) {
                    return Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    });
                }
                Ok(())
            }
            (MonoType::Intersection(types), other) | (other, MonoType::Intersection(types)) => {
                // 交集类型 == 具体类型：检查具体类型是否与所有成员兼容
                for member in types {
                    self.unify(member, other)?;
                }
                Ok(())
            }

            // 借用令牌 unify：&T 和 &T、&mut T 和 &mut T
            (
                MonoType::Ref {
                    mutable: m1,
                    inner: i1,
                },
                MonoType::Ref {
                    mutable: m2,
                    inner: i2,
                },
            ) => {
                if m1 != m2 {
                    return Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    });
                }
                self.unify(i1, i2)
            }

            // 结构化子类型：Struct 声明实现了 TypeRef 接口，或类型名匹配
            (MonoType::Struct(s), MonoType::TypeRef(name))
            | (MonoType::TypeRef(name), MonoType::Struct(s)) => {
                if s.interfaces().contains(name) || s.identity == *name {
                    Ok(())
                } else {
                    Err({
                        let names =
                            crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
                    })
                }
            }

            // 记录式和类型的**两种表示**等价（RFC-010 §「记录式和类型的变体构造（权威
            // 定义）」）：声明面 `Maybe: Type = { some: (Int) -> Maybe, .. }` 经 δ 展开
            // 是记录形态 `Struct{Maybe, [some, none]}`（同节「判定规则：全有或全无」把
            // 全函数字段、返回自身的记录**判定为和类型**），而变体构造值
            // `Maybe.some(7)` 的推断类型是零实参构造 `Generic{Maybe, []}`（同节
            // 「推断：类型自足」：`Result(Int, String).ok : (Int) -> Result(Int, String)`）。
            // 两者是**同一名义类型**的两种表示，在此汇合；缺失本臂时形参注解位与构造
            // 值互不相等，合法程序被报 E1002（WBS 3.20.37）。
            //
            // 判据按**类型身份**（`s.name == *name`，`Nominal` 的 Eq 含模块键，D64）且
            // **空实参**：真泛型实例 `Maybe(Int)` 不与声明形态互相吞并；不用裸名相等。
            (MonoType::Struct(s), MonoType::Generic { name, args })
            | (MonoType::Generic { name, args }, MonoType::Struct(s))
                if args.is_empty() && s.identity == *name =>
            {
                Ok(())
            }

            // 不兼容类型
            _ => Err({
                let names = crate::frontend::core::types::mono::render_type_names(&[&t1, &t2]);
                ErrorCodeDefinition::type_mismatch(&names[0], &names[1]).build()
            }),
        }
    }

    /// 形态遍历：对类型树里的每个类型变量调用 f，f 返回 true 即短路。
    ///
    /// 单一实现：contains_var（含某个特定变量）与 has_type_var（含任何变量）
    /// 都从这一份遍历派生，避免出现第二份同形 walk。
    fn visit_vars(
        &self,
        ty: &MonoType,
        f: &mut dyn FnMut(super::var::TypeVar) -> bool,
    ) -> bool {
        match ty {
            MonoType::TypeVar(v) => f(*v),
            MonoType::Struct(s) => s
                .instantiated_fields()
                .iter()
                .any(|field| self.visit_vars(&field.ty, f)),
            MonoType::Enum(_) => false, // 枚举变体名不包含类型变量
            MonoType::Fn {
                params,
                return_type,
                ..
            } => params.iter().any(|t| self.visit_vars(t, f)) || self.visit_vars(return_type, f),
            MonoType::AssocType {
                host_type,
                assoc_args,
                ..
            } => self.visit_vars(host_type, f) || assoc_args.iter().any(|t| self.visit_vars(t, f)),
            MonoType::Union(types) | MonoType::Intersection(types) => {
                types.iter().any(|t| self.visit_vars(t, f))
            }
            // #299：容器/复合类型（List/Dict/Set/Tuple/Range/Arc/Weak/Option/Result/String/Bytes）统一走 Generic
            MonoType::Generic { args, .. } => args.iter().any(|t| self.visit_vars(t, f)),
            // 借用类型 `&T` / `&mut T`：内层是同一个值世界的类型，occurs check 必须
            // **穿透**。缺本臂时 occurs check 对借用位失灵：`bind(t, &t)` 被判「不含 t」
            // 而建立**自指绑定**，此后任何 `resolve_type(t)` → `expand_type` 展开
            // `&t` → 再展开 `t`，无限自递归。
            //
            // 承重在**单元级**：`types::tests::solver` 直接构造 `bind(t, &t)` 并断言被拒、
            // 且 `contains_var(&t, t)` 为真。端到端已不可达——6.8.3 把函数体形参的类型改成
            // 取声明标注原文（`TypeRef` 名义类型）后，出口 unify 直接成功、走不到这条 bind
            //（验证轮实测：闸掉本臂与出口对齐，全量用例仍绿）。
            MonoType::Ref { inner, .. } => self.visit_vars(inner, f),
            // 基本类型和类型引用不包含类型变量
            _ => false,
        }
    }

    /// 检查类型变量是否在作用域内
    pub fn contains_var(
        &self,
        ty: &MonoType,
        var: super::var::TypeVar,
    ) -> bool {
        self.visit_vars(ty, &mut |v| v == var)
    }

    /// 类型是否**含任何类型变量**（6.9.3d 判定点的 ground 判据）。
    ///
    /// 与 contains_unresolved_param 的区别是语义，不是重复：后者把 TypeRef 也算
    /// 「未解析」（#286 的构造器悬空实例判据），而判等需要的 ground 只排除类型变量
    /// ——TypeRef 正是 δ 展开的输入。
    pub fn has_type_var(
        &self,
        ty: &MonoType,
    ) -> bool {
        self.visit_vars(ty, &mut |_| true)
    }

    fn resolve_builtin_type_ref(
        &self,
        name: &str,
    ) -> Option<MonoType> {
        MonoType::from_builtin_name(name)
    }

    fn find_readonly(
        &self,
        mut var: super::var::TypeVar,
    ) -> super::var::TypeVar {
        let mut steps = 0;
        while steps <= self.bindings.len() {
            match self.bindings.get(var.index()) {
                Some(TypeBinding::Link(next)) => {
                    var = *next;
                    steps += 1;
                }
                _ => return var,
            }
        }
        var
    }

    fn unify_unordered(
        &mut self,
        left: &[MonoType],
        right: &[MonoType],
    ) -> bool {
        if left.len() != right.len() {
            return false;
        }
        let mut used = vec![false; right.len()];
        self.unify_unordered_recursive(left, right, 0, &mut used)
    }

    fn unify_unordered_recursive(
        &mut self,
        left: &[MonoType],
        right: &[MonoType],
        index: usize,
        used: &mut [bool],
    ) -> bool {
        if index == left.len() {
            return true;
        }

        for right_index in 0..right.len() {
            if used[right_index] {
                continue;
            }

            let snapshot = self.bindings.clone();
            if self.unify(&left[index], &right[right_index]).is_ok() {
                used[right_index] = true;
                if self.unify_unordered_recursive(left, right, index + 1, used) {
                    return true;
                }
                used[right_index] = false;
            }
            self.bindings = snapshot;
        }

        false
    }
}
