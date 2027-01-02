//! Trait 数据定义与求解
//!
//! 核心 trait 系统：数据结构 + 标准库初始化 + trait 满足性检查 + 自动派生。

use crate::frontend::core::types::eval::dependent_types::{CallContract, CallStep, StepFailure};
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::mono::MonoType;
use std::collections::HashMap;

// 数据结构

/// Trait 方法签名
#[derive(Debug, Clone)]
pub struct TraitMethodSignature {
    pub name: String,
    pub params: Vec<MonoType>,
    pub return_type: MonoType,
    pub is_static: bool,
}

/// Trait 实现中的一个可调用方法。
///
/// `signature` 是普通函数签名；`target` 是定义侧已经解析出的最终调用名。
/// 旧的签名-only 条目（Clone/Debug 自动派生与内建 marker）没有目标，不能被
/// 当作可调用的 Dup/Drop 契约。
#[derive(Debug, Clone)]
pub struct TraitMethodImplementation {
    pub target: Option<String>,
    pub signature: MonoType,
    pub contract: Option<CallContract>,
    pub span: Option<crate::util::span::Span>,
    /// 直接声明的 Drop 方法在自己的 IR 出口结算字段；外部绑定的普通函数不改体。
    pub declared_drop_body: bool,
}

impl TraitMethodImplementation {
    pub fn proves_lifecycle(
        &self,
        operation: &str,
    ) -> bool {
        let (Some(name), Some(proof)) = (self.target.as_deref(), &self.contract) else {
            return false;
        };
        proof.covers(name, &self.signature)
            && match operation {
                "Dup" => proves_copy_steps(proof.steps()),
                "Drop" => true,
                _ => false,
            }
    }

    pub fn signature_only(signature: MonoType) -> Self {
        Self {
            target: None,
            contract: None,
            signature,
            span: None,
            declared_drop_body: false,
        }
    }

    pub fn resolved(
        target: String,
        signature: MonoType,
        contract: Option<CallContract>,
        span: crate::util::span::Span,
    ) -> Self {
        Self {
            target: Some(target),
            contract,
            signature,
            span: Some(span),
            declared_drop_body: false,
        }
    }
}

/// RFC-011 §2.4：复制步骤更新计数或构造新所有者之后，不能再执行可能溢出的算术。
fn proves_copy_steps(steps: &[CallStep]) -> bool {
    let mut updated = false;
    for step in steps {
        if !step.is_copy_step() {
            return false;
        }
        if updated
            && step
                .failures()
                .contains(&StepFailure::ArithmeticBeforeWrite)
        {
            return false;
        }
        if matches!(
            step,
            CallStep::AdjustCounter { .. }
                | CallStep::Retain { .. }
                | CallStep::RetainWeak
                | CallStep::Construct(_)
        ) {
            updated = true;
        }
    }
    true
}

/// Trait 定义
#[derive(Debug, Clone)]
pub struct TraitDefinition {
    pub name: String,
    pub methods: HashMap<String, TraitMethodSignature>,
    pub parent_traits: Vec<String>,
    pub generic_params: Vec<String>,
    pub span: Option<crate::util::span::Span>,
    pub is_marker: bool,
}

/// Trait 边界（用于泛型约束）
#[derive(Debug, Clone, Hash, PartialEq, Eq)]
pub struct TraitBound {
    pub trait_name: String,
    pub self_type: MonoType,
}

pub type TraitBounds = Vec<TraitBound>;

/// 公开的跨任务能力事实。
///
/// 这份元数据属于类型契约注册面；TaskSafe 消费者只匹配契约事实，不按库类型
/// 名字猜测同步或本地语义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskSafeContract {
    /// 由运行时隔离快照复制载荷；不意味着允许对原对象并发读取。
    Isolated { arity: usize },
    /// 该句柄只能留在创建它的任务域。
    LocalOnly,
    /// 该句柄的载荷必须 TaskSafe，并且访问契约必须满足指定模式。
    AtomicShared { access: TaskSafeAccess },
    /// 该弱句柄只能指向指定所有者契约。
    Weak { owner: TaskSafeOwner },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskSafeAccess {
    ReadOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskSafeOwner {
    AtomicShared,
}

/// Trait 实现
#[derive(Debug, Clone)]
pub struct TraitImplementation {
    pub trait_name: String,
    pub for_type_name: String,
    pub methods: HashMap<String, TraitMethodImplementation>,
}

// TraitTable

/// Trait 表 - 存储所有已解析的 Trait 定义和实现
#[derive(Debug, Clone, Default)]
pub struct TraitTable {
    traits: HashMap<String, TraitDefinition>,
    implementations: HashMap<(String, String), TraitImplementation>,
    task_safe_contracts: HashMap<Nominal, TaskSafeContract>,
}

impl TraitTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// 获取类型在 trait 注册中使用的 key
    ///
    /// `type_name()` 返回 "int32"、"float64" 等，但 trait 注册用 "Int"、"Float"。
    fn trait_key(ty: &MonoType) -> String {
        match ty {
            MonoType::Int(_) => "Int".to_string(),
            MonoType::Float(_) => "Float".to_string(),
            MonoType::Bool => "Bool".to_string(),
            MonoType::Char => "Char".to_string(),
            MonoType::Void => "Void".to_string(),
            MonoType::Never => "Never".to_string(),
            // 实现按定义模块的名义头登记；显示用的裸名不能用作跨模块身份。
            _ => ty
                .nominal_head()
                .map_or_else(|| ty.type_name(), Nominal::project),
        }
    }

    // ---- 基础 CRUD ----

    pub fn add_trait(
        &mut self,
        definition: TraitDefinition,
    ) {
        self.traits.insert(definition.name.clone(), definition);
    }

    pub fn get_trait(
        &self,
        name: &str,
    ) -> Option<&TraitDefinition> {
        self.traits.get(name)
    }

    pub fn has_trait(
        &self,
        name: &str,
    ) -> bool {
        self.traits.contains_key(name)
    }

    pub fn has_impl(
        &self,
        trait_name: &str,
        for_type: &str,
    ) -> bool {
        self.implementations
            .contains_key(&(trait_name.to_string(), for_type.to_string()))
    }

    pub fn get_impl(
        &self,
        trait_name: &str,
        for_type: &str,
    ) -> Option<&TraitImplementation> {
        self.implementations
            .get(&(trait_name.to_string(), for_type.to_string()))
    }

    /// 添加 Trait 实现
    ///
    /// 返回 `true` 表示新插入，`false` 表示已存在（不覆盖）
    pub fn add_impl(
        &mut self,
        impl_: TraitImplementation,
    ) -> bool {
        let key = (impl_.trait_name.clone(), impl_.for_type_name.clone());
        if self.implementations.contains_key(&key) {
            return false;
        }
        self.implementations.insert(key, impl_);
        true
    }

    /// 条件能力和否定事实都不是无条件的 trait 实现。
    /// 仅结构证明入口可消费这些策略，并检查实例的实际载荷。
    pub fn add_task_safe_contract(
        &mut self,
        name: Nominal,
        contract: TaskSafeContract,
    ) -> bool {
        match self.task_safe_contracts.entry(name) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(contract);
                true
            }
            std::collections::hash_map::Entry::Occupied(_) => false,
        }
    }

    /// 已解析的名义身份必须精确命中，禁止用另一个模块的同名策略兜底。
    pub fn task_safe_contract_for(
        &self,
        name: &Nominal,
    ) -> Option<&TaskSafeContract> {
        self.task_safe_contracts.get(name)
    }

    pub fn get_method_impl(
        &self,
        trait_name: &str,
        for_type: &str,
        method_name: &str,
    ) -> Option<&MonoType> {
        self.implementations
            .get(&(trait_name.to_string(), for_type.to_string()))
            .and_then(|impl_| impl_.methods.get(method_name))
            .map(|method| &method.signature)
    }

    /// 按已经解析的类型身份查实现；内建标量的注册键仍由 `trait_key` 归一。
    pub fn implementation_for(
        &self,
        trait_name: &str,
        ty: &MonoType,
    ) -> Option<&TraitImplementation> {
        self.get_impl(trait_name, &Self::trait_key(ty))
    }

    /// 读取实现方法的可调用载荷（目标 + 签名 + 定义位置）。
    pub fn method_for(
        &self,
        trait_name: &str,
        ty: &MonoType,
        method_name: &str,
    ) -> Option<&TraitMethodImplementation> {
        self.implementation_for(trait_name, ty)
            .and_then(|implementation| implementation.methods.get(method_name))
    }

    pub fn trait_names(&self) -> impl Iterator<Item = &String> {
        self.traits.keys()
    }

    /// 获取所有已注册的 trait 实现
    pub fn all_implementations(
        &self
    ) -> impl Iterator<Item = (&(String, String), &TraitImplementation)> {
        self.implementations.iter()
    }
    /// 在声明模块完成重载选择之后，给选中的实际目标绑定执行证据。
    pub(in crate::frontend) fn resolved_methods_mut(
        &mut self
    ) -> impl Iterator<Item = &mut TraitMethodImplementation> {
        self.implementations
            .values_mut()
            .flat_map(|implementation| implementation.methods.values_mut())
            .filter(|method| method.target.is_some())
    }

    // ---- trait 满足性检查 ----

    /// 检查 MonoType 是否满足某 trait（统一入口）
    ///
    /// 1. 先查 TraitTable 已注册的实现
    /// 2. 复合类型（Struct/Tuple/List 等）递归检查内部类型
    pub fn satisfies(
        &self,
        trait_name: &str,
        ty: &MonoType,
    ) -> bool {
        // 本表没有类型环境，不能以空聚合、枚举或不完整的载荷证明跨任务能力。
        if trait_name == "TaskSafe" {
            return false;
        }
        if self.implementation_for(trait_name, ty).is_some() {
            return true;
        }

        match ty {
            // 基本类型：已注册则 true，否则 false
            MonoType::Int(_)
            | MonoType::Float(_)
            | MonoType::Bool
            | MonoType::Char
            | MonoType::Void => false,

            // 内建元组按分量派生；同名库类型不能复用内建元组的语义。
            MonoType::Generic { name, args } if name.module().is_empty() && name == "Tuple" => {
                args.iter().all(|e| self.satisfies(trait_name, e))
            }
            // 结构体：所有字段都满足
            MonoType::Struct(s) => s
                .instantiated_fields()
                .iter()
                .all(|f| self.satisfies(trait_name, &f.ty)),

            // 枚举：变体仅含名称（无关联数据），视为满足
            MonoType::Enum(_) => true,

            // &T（不可变引用令牌）：Dup 和 Clone 都满足
            MonoType::Ref { mutable: false, .. } => matches!(trait_name, "Clone" | "Dup"),

            // TypeRef 已按完整身份查过；其他形态不自动满足。
            _ => false,
        }
    }

    /// 检查 AST Type 是否满足某 trait（用于自动派生阶段，操作 AST 而非 MonoType）
    pub fn satisfies_ast_type(
        &self,
        trait_name: &str,
        ty: &crate::ast::Type,
    ) -> bool {
        use crate::ast::Type;
        match ty {
            Type::Name { name, .. } => self.has_impl(trait_name, name),
            Type::Generic { name, args, .. } => {
                self.has_impl(trait_name, name)
                    && args
                        .iter()
                        .all(|arg| self.satisfies_ast_type(trait_name, arg))
            }
            Type::Tuple(elems) => elems.iter().all(|e| self.satisfies_ast_type(trait_name, e)),
            Type::Fn { .. } => false,
            _ => false,
        }
    }

    // ---- 自动派生 ----

    /// 内置可派生 trait 列表
    ///
    /// RFC-011b: `Equal` 移出——其判定改由接口实现登记表 + 结构推导承担
    /// （旧签名桩自动登记只有类型无实现，且全仓零消费点）。
    /// Clone / Debug 维持现状，将来统一另议。
    pub const BUILTIN_DERIVES: &[&str] = &["Clone", "Debug"];

    /// 检查 Record 的所有字段是否都满足某 trait（AST 层面）
    pub fn can_auto_derive(
        &self,
        trait_name: &str,
        fields: &[crate::ast::StructField],
    ) -> bool {
        fields
            .iter()
            .all(|f| self.satisfies_ast_type(trait_name, &f.ty))
    }

    /// 检查 MonoType 结构体是否可以自动派生某 trait
    pub fn can_auto_derive_for_monotype(
        &self,
        trait_name: &str,
        struct_ty: &crate::frontend::core::types::mono::StructType,
    ) -> bool {
        struct_ty
            .instantiated_fields()
            .iter()
            .all(|f| self.satisfies(trait_name, &f.ty))
    }

    /// 为 Record 类型生成自动派生实现
    pub fn generate_auto_derive(
        type_name: &str,
        trait_name: &str,
    ) -> Option<TraitImplementation> {
        let mut methods = HashMap::new();
        match trait_name {
            "Clone" => {
                methods.insert(
                    "clone".to_string(),
                    TraitMethodImplementation::signature_only(MonoType::Fn {
                        params: vec![MonoType::TypeRef(
                            Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                                .expect("type name must be bare and non-empty"),
                        )],
                        return_type: Box::new(MonoType::TypeRef(
                            Nominal::flat(AsRef::<str>::as_ref(&(type_name)))
                                .expect("type name must be bare and non-empty"),
                        )),
                    }),
                );
            }
            "Equal" => {
                methods.insert(
                    "equal".to_string(),
                    TraitMethodImplementation::signature_only(MonoType::Fn {
                        params: vec![
                            MonoType::TypeRef(
                                Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                                    .expect("type name must be bare and non-empty"),
                            ),
                            MonoType::TypeRef(
                                Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                                    .expect("type name must be bare and non-empty"),
                            ),
                        ],
                        return_type: Box::new(MonoType::Bool),
                    }),
                );
            }
            "Debug" => {
                methods.insert(
                    "debug".to_string(),
                    TraitMethodImplementation::signature_only(MonoType::Fn {
                        params: vec![
                            MonoType::TypeRef(
                                Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                                    .expect("type name must be bare and non-empty"),
                            ),
                            MonoType::TypeRef(
                                Nominal::flat(AsRef::<str>::as_ref(&("Formatter")))
                                    .expect("type name must be bare and non-empty"),
                            ),
                        ],
                        return_type: Box::new(MonoType::Void),
                    }),
                );
            }
            _ => return None,
        }
        Some(TraitImplementation {
            trait_name: trait_name.to_string(),
            for_type_name: type_name.to_string(),
            methods,
        })
    }

    // ---- 类型属性 ----

    /// 原语值类型：编译器内置值复制，不属于 Dup
    pub fn is_primitive_value_type(ty: &MonoType) -> bool {
        matches!(
            ty,
            MonoType::Int(_) | MonoType::Float(_) | MonoType::Bool | MonoType::Char
        )
    }

    // ---- 标准库初始化 ----

    /// 创建包含标准库 trait 定义和原语实现的 TraitTable
    pub fn with_std() -> Self {
        let mut table = Self::new();
        table.init_std_traits();
        table.init_primitive_impls();
        table
    }

    fn init_std_traits(&mut self) {
        // Clone
        self.add_trait(TraitDefinition {
            name: "Clone".to_string(),
            methods: HashMap::from([(
                "clone".to_string(),
                TraitMethodSignature {
                    name: "clone".to_string(),
                    params: vec![MonoType::TypeRef(
                        Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                            .expect("type name must be bare and non-empty"),
                    )],
                    return_type: MonoType::TypeRef(
                        Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                            .expect("type name must be bare and non-empty"),
                    ),
                    is_static: false,
                },
            )]),
            parent_traits: Vec::new(),
            generic_params: Vec::new(),
            span: None,
            is_marker: false,
        });

        // Dup：复制只借用来源，返回同类型的新持有者。
        self.add_trait(TraitDefinition {
            name: "Dup".to_string(),
            methods: HashMap::from([(
                "dup".to_string(),
                TraitMethodSignature {
                    name: "dup".to_string(),
                    params: vec![MonoType::Ref {
                        mutable: false,
                        inner: Box::new(MonoType::TypeRef(
                            Nominal::flat("Self").expect("Self must be a valid type name"),
                        )),
                    }],
                    return_type: MonoType::TypeRef(
                        Nominal::flat("Self").expect("Self must be a valid type name"),
                    ),
                    is_static: false,
                },
            )]),
            parent_traits: Vec::new(),
            generic_params: vec!["Self".to_string()],
            span: None,
            is_marker: false,
        });

        // Drop：消费一个持有者；普通函数契约负责效果、失败与终止性。
        self.add_trait(TraitDefinition {
            name: "Drop".to_string(),
            methods: HashMap::from([(
                "drop".to_string(),
                TraitMethodSignature {
                    name: "drop".to_string(),
                    params: vec![MonoType::TypeRef(
                        Nominal::flat("Self").expect("Self must be a valid type name"),
                    )],
                    return_type: MonoType::Void,
                    is_static: false,
                },
            )]),
            parent_traits: Vec::new(),
            generic_params: vec!["Self".to_string()],
            span: None,
            is_marker: false,
        });

        // Equal
        self.add_trait(TraitDefinition {
            name: "Equal".to_string(),
            methods: HashMap::from([(
                "equal".to_string(),
                TraitMethodSignature {
                    name: "equal".to_string(),
                    params: vec![
                        MonoType::TypeRef(
                            Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                                .expect("type name must be bare and non-empty"),
                        ),
                        MonoType::TypeRef(
                            Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                                .expect("type name must be bare and non-empty"),
                        ),
                    ],
                    return_type: MonoType::Bool,
                    is_static: false,
                },
            )]),
            parent_traits: Vec::new(),
            generic_params: Vec::new(),
            span: None,
            is_marker: false,
        });

        // Debug
        self.add_trait(TraitDefinition {
            name: "Debug".to_string(),
            methods: HashMap::from([(
                "debug".to_string(),
                TraitMethodSignature {
                    name: "debug".to_string(),
                    params: vec![
                        MonoType::TypeRef(
                            Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                                .expect("type name must be bare and non-empty"),
                        ),
                        MonoType::TypeRef(
                            Nominal::flat(AsRef::<str>::as_ref(&("Formatter")))
                                .expect("type name must be bare and non-empty"),
                        ),
                    ],
                    return_type: MonoType::Void,
                    is_static: false,
                },
            )]),
            parent_traits: Vec::new(),
            generic_params: Vec::new(),
            span: None,
            is_marker: false,
        });

        // Iterator
        self.add_trait(TraitDefinition {
            name: "Iterator".to_string(),
            methods: HashMap::from([(
                "next".to_string(),
                TraitMethodSignature {
                    name: "next".to_string(),
                    params: vec![MonoType::TypeRef(
                        Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                            .expect("type name must be bare and non-empty"),
                    )],
                    return_type: MonoType::TypeRef(
                        Nominal::flat(AsRef::<str>::as_ref(&("Option")))
                            .expect("type name must be bare and non-empty"),
                    ),
                    is_static: false,
                },
            )]),
            parent_traits: Vec::new(),
            generic_params: vec!["T".to_string()],
            span: None,
            is_marker: false,
        });

        // TaskSafe（标记 trait，RFC-011 §跨任务能力 TaskSafe）：注册只负责约束名与
        // 泛型参数分类；三态结构判定由 sema::task_safe 完成，不接入本文件的 bool
        // satisfies 路径，避免把未知当 false 或把 Enum 无条件放行。
        self.add_trait(TraitDefinition {
            name: "TaskSafe".to_string(),
            methods: HashMap::new(),
            parent_traits: Vec::new(),
            generic_params: Vec::new(),
            span: None,
            is_marker: true,
        });

        // Resource（标记 trait）
        self.add_trait(TraitDefinition {
            name: "Resource".to_string(),
            methods: HashMap::new(),
            parent_traits: Vec::new(),
            generic_params: vec![],
            span: None,
            is_marker: true,
        });

        // 内置资源类型
        for type_name in &["FilePath", "HttpUrl", "DBUrl", "Console"] {
            self.add_impl(TraitImplementation {
                trait_name: "Resource".to_string(),
                for_type_name: type_name.to_string(),
                methods: HashMap::new(),
            });
        }
    }

    fn init_primitive_impls(&mut self) {
        // 与原生值边界的逐节点快照契约对应。只有登记的内建身份可递归派生。
        for (name, arity) in [("Vec", 1), ("Dict", 2), ("Arc", 1)] {
            let identity = Nominal::flat(name).expect("builtin type identity");
            assert!(self.add_task_safe_contract(identity, TaskSafeContract::Isolated { arity }));
        }

        let clone_fn = || -> HashMap<String, TraitMethodImplementation> {
            HashMap::from([(
                "clone".to_string(),
                TraitMethodImplementation::signature_only(MonoType::Fn {
                    params: vec![MonoType::TypeRef(
                        Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                            .expect("type name must be bare and non-empty"),
                    )],
                    return_type: Box::new(MonoType::TypeRef(
                        Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                            .expect("type name must be bare and non-empty"),
                    )),
                }),
            )])
        };
        let equal_fn = || -> HashMap<String, TraitMethodImplementation> {
            HashMap::from([(
                "equal".to_string(),
                TraitMethodImplementation::signature_only(MonoType::Fn {
                    params: vec![
                        MonoType::TypeRef(
                            Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                                .expect("type name must be bare and non-empty"),
                        ),
                        MonoType::TypeRef(
                            Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                                .expect("type name must be bare and non-empty"),
                        ),
                    ],
                    return_type: Box::new(MonoType::Bool),
                }),
            )])
        };
        let debug_fn = || -> HashMap<String, TraitMethodImplementation> {
            HashMap::from([(
                "debug".to_string(),
                TraitMethodImplementation::signature_only(MonoType::Fn {
                    params: vec![
                        MonoType::TypeRef(
                            Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                                .expect("type name must be bare and non-empty"),
                        ),
                        MonoType::TypeRef(
                            Nominal::flat(AsRef::<str>::as_ref(&("Formatter")))
                                .expect("type name must be bare and non-empty"),
                        ),
                    ],
                    return_type: Box::new(MonoType::Void),
                }),
            )])
        };

        // 值类型：Clone + Equal + Debug（不是 Dup）
        for type_name in &["Int", "Float", "Bool", "Char"] {
            self.add_impl(TraitImplementation {
                trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Clone")))
                    .expect("type name must be bare and non-empty")
                    .bare()
                    .to_string(),
                for_type_name: (*type_name).into(),
                methods: clone_fn(),
            });
            self.add_impl(TraitImplementation {
                trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Equal")))
                    .expect("type name must be bare and non-empty")
                    .bare()
                    .to_string(),
                for_type_name: (*type_name).into(),
                methods: equal_fn(),
            });
            self.add_impl(TraitImplementation {
                trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Debug")))
                    .expect("type name must be bare and non-empty")
                    .bare()
                    .to_string(),
                for_type_name: (*type_name).into(),
                methods: debug_fn(),
            });
        }

        // String: Clone + Dup + Equal + Debug
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Clone")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("String")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: clone_fn(),
        });
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Dup")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("String")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: HashMap::new(),
        });
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Equal")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("String")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: equal_fn(),
        });
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Debug")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("String")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: debug_fn(),
        });

        // Bytes: Clone + Dup + Debug（不是 Equal）
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Clone")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("Bytes")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: clone_fn(),
        });
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Dup")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("Bytes")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: HashMap::new(),
        });
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Debug")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("Bytes")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: debug_fn(),
        });

        // 显式复制与隐式复制分别登记，一个契约不蕴含另一个。
        self.add_impl(TraitImplementation {
            trait_name: "Clone".to_string(),
            for_type_name: "Arc".to_string(),
            methods: clone_fn(),
        });
        self.add_impl(TraitImplementation {
            trait_name: "Dup".to_string(),
            for_type_name: "Arc".to_string(),
            methods: HashMap::new(),
        });

        // Void: Dup + Equal + Debug（不是 Clone）
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Dup")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("Void")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: HashMap::new(),
        });
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Equal")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("Void")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: equal_fn(),
        });
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Debug")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("Void")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: debug_fn(),
        });

        // Never: Dup + Equal + Debug（底部类型，无实例可构造）
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Dup")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("Never")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: HashMap::new(),
        });
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Equal")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("Never")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: equal_fn(),
        });
        self.add_impl(TraitImplementation {
            trait_name: Nominal::flat(AsRef::<str>::as_ref(&("Debug")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            for_type_name: Nominal::flat(AsRef::<str>::as_ref(&("Never")))
                .expect("type name must be bare and non-empty")
                .bare()
                .to_string(),
            methods: debug_fn(),
        });
    }
}
