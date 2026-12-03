//! 统一的类型替换模块
//!
//! 提供通用的类型替换算法，消除各模块间的重复代码。

use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::mono::StructFieldInfo;
use crate::frontend::core::types::mono::{Shape, StructBody};
use crate::frontend::core::types::{EnumType, MonoType, StructType, TypeVar};
use std::collections::HashMap;
use std::sync::Arc;

/// 类型替换映射（使用类型变量索引）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Substitution {
    bindings: HashMap<usize, MonoType>,
}

impl Substitution {
    /// 创建新的替换
    pub fn new() -> Self {
        Self {
            bindings: HashMap::new(),
        }
    }

    /// 添加绑定（使用 TypeVar）
    pub fn bind(
        &mut self,
        tv: TypeVar,
        ty: MonoType,
    ) {
        self.bindings.insert(tv.index(), ty);
    }

    /// 添加绑定（使用索引）
    pub fn insert(
        &mut self,
        index: usize,
        ty: MonoType,
    ) {
        self.bindings.insert(index, ty);
    }

    /// 获取绑定
    pub fn get(
        &self,
        index: &usize,
    ) -> Option<&MonoType> {
        self.bindings.get(index)
    }

    /// 检查是否包含变量
    pub fn contains_var(
        &self,
        index: &usize,
    ) -> bool {
        self.bindings.contains_key(index)
    }

    /// 合并替换
    pub fn merge(
        &self,
        other: &Substitution,
    ) -> Substitution {
        let mut result = self.clone();
        for (k, v) in &other.bindings {
            result.bindings.insert(*k, v.clone());
        }
        result
    }

    /// 获取所有绑定的变量索引
    pub fn bound_vars(&self) -> Vec<usize> {
        self.bindings.keys().cloned().collect()
    }

    /// 获取绑定数量
    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    /// 检查是否为空
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }
}

/// 应用头部的构造器名：`TypeRef("Vec")` / `Generic{"Vec", []}` 都表示构造器 `Vec`。
///
/// 用于「构造器变量只能出现在应用头部」这条规则的绑定与替换（RFC-010 元类型
/// 层级：Type1/Type2+ 的构造器在类型实参位以**名字**传递）。
pub fn ctor_head_name(ty: &MonoType) -> Option<String> {
    match ty {
        // 构造器变量的实参是**名字**（平路径）：带模块的 TypeRef 是具体名义
        // 类型（D64），不是构造器变量，参与「按名改头部」会把身份压成裸名。
        MonoType::TypeRef(name) if name.module().is_empty() => {
            Some(name.clone().bare().to_string())
        }
        MonoType::Generic { name, args } if args.is_empty() && name.module().is_empty() => {
            Some(name.clone().bare().to_string())
        }
        _ => None,
    }
}

/// 构造器变量在**应用头部**的重绑表：类型形参名 → 实参的构造器名。
///
/// **「唯一」只对规则形态成立，不对调用点成立**：`ctor_head_map` 是「形参有序表 × 实参」
/// 这一形态的唯一实现；生产调用点共 5 处，逐个列出（`git grep substitute_ctor_heads`）：
/// 1. `types/mono.rs::apply_params` 第 4 步；
/// 2. `sema/environment.rs::replace_type_params`；
/// 3. `sema/inference/expressions/mod.rs::substitute_type_params_with_vars`（输入是绑定表，见下）；
/// 4. `sema/inference/expressions/call/mod.rs` 的 `ctor_heads`（含槽位分配，见下）；
/// 5. `middle/passes/mono` 的 IR 侧特化。
///
/// **输入是「形参名表 × 实参表」**（按位对应）。仓库里另有两处**形态不同**的头部改名，
/// 不是本函数的漏收，列在这里以免下次又被当成重复实现：
/// - `sema/inference/expressions/mod.rs::substitute_type_params_with_vars`：输入是
///   **绑定表**（`HashMap<参数名, 已绑定类型>`，由推断产出），没有「形参名有序表」这一维；
///   它按绑定值逐个 `ctor_head_name` 生成同形状的表，语义不同（顺序无关、只对已绑定项生效）。
/// - `sema/inference/expressions/call/mod.rs` 的 `ctor_heads`：除名字映射外还要用
///   `is_ctor_reference` 判定「该实参占不占类型变量槽」并推进 `slot_cursor`（跳槽），
///   是「槽位分配 + 头部改名」两件事，收敛进来会把槽位分配拖进本函数。
pub fn ctor_head_map(
    type_param_names: &[String],
    args: &[MonoType],
) -> std::collections::HashMap<String, String> {
    type_param_names
        .iter()
        .enumerate()
        .filter_map(|(i, n)| {
            args.get(i)
                .and_then(ctor_head_name)
                .map(|head| (n.clone(), head))
        })
        .collect()
}

/// 结构体**字段类型重写**的唯一实现（WBS 4.9.11；11 处同名实现按 coding-rules
/// 禁令三 A 收敛到此处）。
///
/// 此前同一条行为在 11 处各写一遍（本文件的 `Substituter` / `substitute_ctor_heads` /
/// 名义身份解析、`types/solver.rs` 的 `expand_type`/`expand_type_mut`、
/// `sema/environment.rs` 的 `replace_type_params_walk`/`resolve_type_refs`、
/// `sema/passes/overload.rs` 的返回值代换、`sema/inference/expressions/mod.rs` 的两处遍历、
/// `.../call/instantiation.rs` 的 `substitute_type_refs`）：每一处都
/// 「保 identity/methods/interfaces、只把 `f` 作用在字段类型上」——命中 coding-rules
/// 禁令三 A（同一行为 ≥2 处复制）。全仓 `..field_info.clone()` 的手写重写形态
/// 只剩本函数自身。
///
/// **按 shape 的三分派（现行实现）**：
/// - `Nominal` 且 `args` 非空（已实例化）⇒ 只按 `f` 重写 `args`，`body` 用
///   `Arc::clone` 复用（定义体是共享不可变的，逐字段重建等于又抄一份字段表）；
/// - `Nominal` 且 `args` 为空（**定义体**）⇒ **no-op**：原样返回（`Arc` 共享不变），
///   外加一条 `debug_assert`——`f` 在该义体字段上必须**恒等**。定义体是声明期装配好的
///   （字段已具体），任何会改动字段的 `f` 都说明装配漏了解析；
/// - `Synthetic`（就地合成的内联记录，如匿名记录 / `NamedStruct` 注解物化）⇒ 重建字段表，
///   `shape`/`params`/`args` 原样保留。
///
/// **偏离「定义体不得进入本函数」的原因（实测，不是取舍）**：定义体是**值级**类型——
/// 任何 `resolve_type` / `expand_type` 作用在**持有该 Struct 的值**上都会走到这里，
/// 而不只是显式直传的那几个入口。按字面写 `debug_assert!(false, "定义体不得进入")` 后，
/// 一次 `run fast` 在 `backends::interpreter`、`driver::tests` 等 **10+ 条用例**上 panic
/// （`…/call/method.rs` 的 `scope.get_var(..).body` 路径就是其中之一）。因此守卫口径改成
/// 「`f` 在定义体字段上恒等」：它同样能抓住「定义体含未解析干净的字段」，但不会误炸。
///
/// **定义体入口的账（当前）**：**4 处显式改直读**（不再把定义体送进本函数）——
/// `…/call/method.rs` 的 `type_defs` 字段名查询、`…/expressions/dispatch.rs` 的字段量词/
/// witness 查询、`…/inference/existential.rs` 的变量体取用、`…/expressions/call/mod.rs`
/// 的接口形参前 TypeRef→定义体替换；**1 处值级保留**——`…/call/method.rs` 的
/// `scope.get_var(..).body`（经 `resolve_type`，值级必然经过，no-op + 恒等断言兜底）；
/// **1 处由 S4 分流**——`sema/environment.rs::instantiate_generic_type`（带形参表的
/// Struct 走 `instantiate_struct`，不落本函数）。
///
/// **恒等断言的两个前提**：(1) 只在 debug 构建生效（release 下整条 no-op，零成本）；
/// (2) 它**会实际调用 `f`**（`expand_type_mut` 的 find 路径压缩等实现是有状态的
/// `FnMut`）——所以各 `f` 必须是纯 / 幂等的，且**不得依赖本断言产生的额外调用**。
pub fn rewrite_struct_fields<F>(
    s: &StructType,
    f: &mut F,
) -> StructType
where
    F: FnMut(&MonoType) -> MonoType,
{
    // 已实例化（Nominal 且 args 非空）：定义体是共享的、不可变 ⇒ 只按 f 重写 args。
    if s.shape == Shape::Nominal && !s.args.is_empty() {
        return StructType::new(
            s.identity.clone(),
            s.args.iter().map(&mut *f).collect(),
            Arc::clone(&s.body),
            s.shape,
        );
    }
    // **定义体臂（Nominal 且 args 为空）**：定义体是注册表里那一份共享不可变体，
    // 不在这里逐字段重写——需要「这一次出现」的字段请走 `instantiated_fields()`。
    // 6 条曾把定义体送进来的路径（method/dispatch/existential/call/mod 的两处、
    // environment 的 `replace_type_params` 入口）已改为直接用定义体（S5）。
    if s.shape == Shape::Nominal {
        // 守卫口径 = 「f 在这些字段上确实是恒等的」：这才是它能安全 no-op 的前提。
        // 定义体是声明期装配好的（字段已具体），任何会改动字段的 f 都说明装配漏了解析。
        debug_assert!(
            s.instantiated_fields()
                .iter()
                .all(|field| f(&field.ty) == field.ty),
            "定义体字段必须已具体：若 f 会改动它们，说明定义体未在声明期解析干净"
        );
        return s.clone();
    }
    // Synthetic：重建字段表，**shape、body.params、args 原样保留**——
    // params 是形参表，与字段重写无关；丢了它会让后续装配把形参静默清空。
    StructType::new(
        s.identity.clone(),
        s.args.clone(),
        Arc::new(StructBody::new(
            s.body.params.clone(),
            s.instantiated_fields()
                .iter()
                .map(|field_info| StructFieldInfo {
                    ty: f(&field_info.ty),
                    ..field_info.clone()
                })
                .collect(),
            s.methods().clone(),
            s.interfaces().clone(),
        )),
        s.shape,
    )
}

/// 构造器变量在**应用头部**的替换：把 `F(A)` 的头部名按 `head_map`
///（构造器参数名 → 实参构造器名）改写为真实构造器。
///
/// 共享实现在此（复审轮 1 F2 校正：此前 `sema/environment.rs` 与
/// `sema/inference/expressions/mod.rs` 的 `substitute_type_params_with_vars` 各有一份内联改名，与当时「只有一处
/// 实现」的表述不符；历史提交信息不改写，此处按事实更正）。两处调用点现均为
/// 「先做各自的 TypeRef/变量遍历，再调用本函数」。
///
/// 普通替换（按 TypeVar 或 TypeRef）覆盖不到 `MonoType::Generic` 的头部字符串，
/// 而 `F(A)` 的 F 正是声明里绑定的构造器变量——只按名在头部替换，不触碰实参位。
pub fn substitute_ctor_heads(
    ty: &MonoType,
    head_map: &HashMap<String, String>,
) -> MonoType {
    if head_map.is_empty() {
        return ty.clone();
    }
    match ty {
        MonoType::Generic { name, args } => MonoType::Generic {
            // 只改写**命中**的头部（构造器变量按名绑定到实参构造器）；未命中的
            // 头部原样保留——把未命中的身份头也重建成平路径会丢模块（D64），
            // 同一次替换里另一位的平路径构造器足以让所有头被压平。
            name: match head_map.get(name.bare()) {
                Some(replacement) => Nominal::flat(AsRef::<str>::as_ref(&(replacement.clone())))
                    .expect("type name must be bare and non-empty"),
                None => name.clone(),
            },
            args: args
                .iter()
                .map(|a| substitute_ctor_heads(a, head_map))
                .collect(),
        },
        MonoType::Fn {
            params,
            return_type,
        } => MonoType::Fn {
            params: params
                .iter()
                .map(|p| substitute_ctor_heads(p, head_map))
                .collect(),
            return_type: Box::new(substitute_ctor_heads(return_type, head_map)),
        },
        MonoType::Struct(s) => MonoType::Struct(rewrite_struct_fields(s, &mut |t| {
            substitute_ctor_heads(t, head_map)
        })),
        MonoType::Ref { mutable, inner } => MonoType::Ref {
            mutable: *mutable,
            inner: Box::new(substitute_ctor_heads(inner, head_map)),
        },
        MonoType::Union(ts) => MonoType::Union(
            ts.iter()
                .map(|t| substitute_ctor_heads(t, head_map))
                .collect(),
        ),
        MonoType::Intersection(ts) => MonoType::Intersection(
            ts.iter()
                .map(|t| substitute_ctor_heads(t, head_map))
                .collect(),
        ),
        MonoType::MetaType {
            universe_level,
            type_params,
        } => MonoType::MetaType {
            universe_level: universe_level.clone(),
            type_params: type_params
                .iter()
                .map(|t| substitute_ctor_heads(t, head_map))
                .collect(),
        },
        MonoType::AssocType {
            host_type,
            assoc_name,
            assoc_args,
        } => MonoType::AssocType {
            host_type: Box::new(substitute_ctor_heads(host_type, head_map)),
            assoc_name: assoc_name.clone(),
            assoc_args: assoc_args
                .iter()
                .map(|t| substitute_ctor_heads(t, head_map))
                .collect(),
        },
        MonoType::Literal {
            name,
            base_type,
            value,
        } => MonoType::Literal {
            name: name.clone(),
            base_type: Box::new(substitute_ctor_heads(base_type, head_map)),
            value: value.clone(),
        },
        _ => ty.clone(),
    }
}

/// 类型表示层身份解析：把**平路径**名义名按导入面解析成 (module, 定义名) 身份。
///
/// 用途（RFC-039 D63/D64）：类型构造点从 AST 写出名得到的是平路径
/// （`Nominal::flat`）；身份的唯一解析实现是导入面
/// [`crate::frontend::core::sema::import_face::ImportFace::type_identity`]，
/// 它知道本单元声明 / 花括号导入 / std 已声明类型，也只把**已声明类型**
/// 解析成身份（幻名、类型族、内建名、类型参数保持平路径）。
///
/// 幂等：已经带模块的身份原样保留——否则把 a.Result 传进一个只看得见
/// std.result 的模块就会被改写成 std.result.Result（身份被猜测覆盖）。
/// 平路径才查表；查不到保持平路径（D64：module="" 即内建/参数/合成名）。
///
/// 与 [`substitute_ctor_heads`] 的分工：那是泛型应用头部的**改名**；本函数
/// 不改名，只把平路径升格为身份（同名不同模块因此可分）。与
/// [`MonoType::substitute`] 的分工：那是类型**变量**替换；本函数按名义
/// 引用语义结构递归全部变体。
pub fn resolve_nominal_identities(
    ty: &MonoType,
    resolve: &impl Fn(&str) -> Option<Nominal>,
) -> MonoType {
    let resolve_face = |name: &Nominal| -> Nominal {
        if !name.module().is_empty() || name.bare().is_empty() {
            return name.clone();
        }
        resolve(name.bare()).unwrap_or_else(|| name.clone())
    };
    match ty {
        MonoType::TypeRef(name) => MonoType::TypeRef(resolve_face(name)),
        MonoType::Fn {
            params,
            return_type,
        } => MonoType::Fn {
            params: params
                .iter()
                .map(|p| resolve_nominal_identities(p, resolve))
                .collect(),
            return_type: Box::new(resolve_nominal_identities(return_type, resolve)),
        },
        MonoType::Generic { name, args } => MonoType::Generic {
            name: resolve_face(name),
            args: args
                .iter()
                .map(|a| resolve_nominal_identities(a, resolve))
                .collect(),
        },
        MonoType::Struct(s) => {
            let rewritten =
                rewrite_struct_fields(s, &mut |t| resolve_nominal_identities(t, resolve));
            // 接口实现名是名义名位（语义与 TypeRef 引用体同）。
            let resolved_interfaces: Vec<Nominal> =
                rewritten.interfaces().iter().map(resolve_face).collect();
            // **共享不被顺手打断**：只有当接口表真的变了（或字段表被改写需要新 body）才重建；
            // 否则 `Arc::clone` 复用同一份定义体——身份/实参的改写不构成重建 body 的理由。
            let body = if resolved_interfaces == *rewritten.interfaces()
                && Arc::ptr_eq(&rewritten.body, &s.body)
            {
                Arc::clone(&s.body)
            } else {
                Arc::new(crate::frontend::core::types::mono::StructBody::new(
                    rewritten.body.params.clone(),
                    rewritten.body.fields.clone(),
                    rewritten.body.methods.clone(),
                    resolved_interfaces,
                ))
            };
            MonoType::Struct(StructType::new(
                resolve_face(&rewritten.identity),
                rewritten.args.clone(),
                body,
                rewritten.shape,
            ))
        }
        MonoType::Enum(e) => MonoType::Enum(EnumType {
            name: resolve_face(&e.name),
            ..e.clone()
        }),
        MonoType::Ref { mutable, inner } => MonoType::Ref {
            mutable: *mutable,
            inner: Box::new(resolve_nominal_identities(inner, resolve)),
        },
        MonoType::Union(types) => MonoType::Union(
            types
                .iter()
                .map(|t| resolve_nominal_identities(t, resolve))
                .collect(),
        ),
        MonoType::Intersection(types) => MonoType::Intersection(
            types
                .iter()
                .map(|t| resolve_nominal_identities(t, resolve))
                .collect(),
        ),
        MonoType::MetaType {
            universe_level,
            type_params,
        } => MonoType::MetaType {
            universe_level: universe_level.clone(),
            type_params: type_params
                .iter()
                .map(|t| resolve_nominal_identities(t, resolve))
                .collect(),
        },
        MonoType::AssocType {
            host_type,
            assoc_name,
            assoc_args,
        } => MonoType::AssocType {
            host_type: Box::new(resolve_nominal_identities(host_type, resolve)),
            assoc_name: assoc_name.clone(),
            assoc_args: assoc_args
                .iter()
                .map(|t| resolve_nominal_identities(t, resolve))
                .collect(),
        },
        MonoType::Literal {
            name,
            base_type,
            value,
        } => MonoType::Literal {
            name: name.clone(),
            base_type: Box::new(resolve_nominal_identities(base_type, resolve)),
            value: value.clone(),
        },
        MonoType::Refined { base, constraint } => MonoType::Refined {
            base: Box::new(resolve_nominal_identities(base, resolve)),
            constraint: constraint.clone(),
        },
        MonoType::DepFn {
            params,
            return_type,
        } => MonoType::DepFn {
            params: params
                .iter()
                .map(|dep_param| crate::frontend::core::types::mono::DepParam {
                    name: dep_param.name.clone(),
                    ty: resolve_nominal_identities(&dep_param.ty, resolve),
                })
                .collect(),
            return_type: Box::new(resolve_nominal_identities(return_type, resolve)),
        },
        // 无名义引用位的变体——逐名显式穷尽、无兜底臂（3.24.3 t3 F1）：
        // 新增变体时编译器在此指路，不再静默吞掉。TypeVar 由求解器管理，
        // 原语（Never/Void/Bool/Int/Float/Char）与 FFI 形态无名义引用位。
        MonoType::Never | MonoType::Void | MonoType::Bool | MonoType::Char => ty.clone(),
        MonoType::Int(width) => MonoType::Int(*width),
        MonoType::Float(width) => MonoType::Float(*width),
        MonoType::TypeVar(tv) => MonoType::TypeVar(*tv),
        MonoType::LibraryRef { mechanism, lib } => MonoType::LibraryRef {
            mechanism: mechanism.clone(),
            lib: lib.clone(),
        },
        MonoType::ExternRef {
            mechanism,
            lib,
            symbol,
        } => MonoType::ExternRef {
            mechanism: mechanism.clone(),
            lib: lib.clone(),
            symbol: symbol.clone(),
        },
    }
}

/// 类型替换器
#[derive(Debug, Clone, Default)]
pub struct Substituter;

impl Substituter {
    /// 创建新的替换器
    pub fn new() -> Self {
        Self
    }

    /// 替换单个类型变量
    pub fn substitute_var(
        &self,
        ty: &MonoType,
        var: &TypeVar,
        replacement: &MonoType,
    ) -> MonoType {
        let mut lookup = |tv: &TypeVar| {
            if tv == var {
                Some(replacement.clone())
            } else {
                None
            }
        };
        self.substitute_internal(ty, &mut lookup)
    }

    /// 批量替换（使用 Substitution）
    pub fn substitute(
        &self,
        ty: &MonoType,
        sub: &Substitution,
    ) -> MonoType {
        let mut lookup = |tv: &TypeVar| sub.get(&tv.index()).cloned();
        self.substitute_internal(ty, &mut lookup)
    }

    /// 批量替换（使用 HashMap<usize, MonoType>）
    pub fn substitute_with_map(
        &self,
        ty: &MonoType,
        substitutions: &HashMap<usize, MonoType>,
    ) -> MonoType {
        let mut lookup = |tv: &TypeVar| substitutions.get(&tv.index()).cloned();
        self.substitute_internal(ty, &mut lookup)
    }

    /// 泛型参数替换（按索引顺序）
    pub fn substitute_generic_params(
        &self,
        ty: &MonoType,
        args: &[MonoType],
    ) -> MonoType {
        let mut lookup = |tv: &TypeVar| {
            let index = tv.index();
            if index < args.len() {
                Some(args[index].clone())
            } else {
                None
            }
        };
        self.substitute_internal(ty, &mut lookup)
    }

    /// 内部实现：使用闭包进行替换
    #[allow(clippy::only_used_in_recursion)]
    fn substitute_internal<F>(
        &self,
        ty: &MonoType,
        lookup: &mut F,
    ) -> MonoType
    where
        F: FnMut(&TypeVar) -> Option<MonoType>,
    {
        match ty {
            MonoType::TypeVar(tv) => {
                if let Some(replacement) = lookup(tv) {
                    replacement
                } else {
                    ty.clone()
                }
            }
            MonoType::Generic { name, args } => MonoType::Generic {
                name: name.clone(),
                args: args
                    .iter()
                    .map(|t| self.substitute_internal(t, lookup))
                    .collect(),
            },
            MonoType::Fn {
                params,
                return_type,
            } => {
                let new_params = params
                    .iter()
                    .map(|p| self.substitute_internal(p, lookup))
                    .collect();
                let new_return_type = Box::new(self.substitute_internal(return_type, lookup));
                MonoType::Fn {
                    params: new_params,
                    return_type: new_return_type,
                }
            }
            MonoType::Struct(struct_type) => {
                MonoType::Struct(rewrite_struct_fields(struct_type, &mut |t| {
                    self.substitute_internal(t, lookup)
                }))
            }
            MonoType::Enum(e) => MonoType::Enum(EnumType {
                name: e.name.clone(),
                variants: e.variants.clone(),
            }),
            MonoType::Union(types) => MonoType::Union(
                types
                    .iter()
                    .map(|t| self.substitute_internal(t, lookup))
                    .collect(),
            ),
            MonoType::Intersection(types) => MonoType::Intersection(
                types
                    .iter()
                    .map(|t| self.substitute_internal(t, lookup))
                    .collect(),
            ),
            MonoType::Ref { mutable, inner } => MonoType::Ref {
                mutable: *mutable,
                inner: Box::new(self.substitute_internal(inner, lookup)),
            },
            MonoType::AssocType {
                host_type,
                assoc_name,
                assoc_args,
            } => MonoType::AssocType {
                host_type: Box::new(self.substitute_internal(host_type, lookup)),
                assoc_name: assoc_name.clone(),
                assoc_args: assoc_args
                    .iter()
                    .map(|t| self.substitute_internal(t, lookup))
                    .collect(),
            },
            _ => ty.clone(),
        }
    }
}

/// 检查类型是否包含类型变量
#[allow(clippy::only_used_in_recursion)]
pub fn contains_type_vars(ty: &MonoType) -> bool {
    match ty {
        MonoType::TypeVar(_) => true,
        MonoType::Generic { name: _, args } => args.iter().any(contains_type_vars),
        MonoType::Fn {
            params,
            return_type,
            ..
        } => params.iter().any(contains_type_vars) || contains_type_vars(return_type),
        MonoType::Struct(struct_type) => struct_type
            .instantiated_fields()
            .iter()
            .any(|field| contains_type_vars(&field.ty)),
        MonoType::Union(types) | MonoType::Intersection(types) => {
            types.iter().any(contains_type_vars)
        }
        MonoType::AssocType {
            host_type,
            assoc_args,
            ..
        } => contains_type_vars(host_type) || assoc_args.iter().any(contains_type_vars),
        // 借用类型 `&T` / `&mut T`：与 `TypeConstraintSolver::contains_var` 同族，
        // 内层必须穿透——缺本臂时「含类型变量」对借用位恒为假，occurs check
        // 一类的判据在借用位整段失灵（同一缺陷的两份实现，见提交信息）。
        MonoType::Ref { inner, .. } => contains_type_vars(inner),
        _ => false,
    }
}

// ========== RFC-010: Universe Level Tests ==========
