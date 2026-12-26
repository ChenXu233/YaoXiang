//! 通用模块系统
//!
//! 提供统一的模块注册、加载和解析接口。
//! 支持 std 标准库模块和用户自定义模块。
//!
//! # 模块结构
//!
//! - [`registry`] - 模块注册表（拥有项目级符号表）
//! - [`symbol`] - DefPath/DefId 符号表（绑定身份 + 静态 vtable）
//! - [`resolver`] - 名字解析器（名字 → 限定名 → DefId 的唯一所有者）
//! - [`orchestrator`] - 多文件编译编排
//!
//! # 设计目标
//!
//! 1. std 模块和用户模块使用统一的接口
//! 2. 支持模块搜索路径和缓存
//! 3. 支持循环依赖检测

pub mod borrow_summary;
pub mod consistency;
pub mod orchestrator;
pub mod registry;
pub mod resolver;
pub mod roles;
pub mod symbol;

#[cfg(test)]
mod tests;

pub use borrow_summary::{AccessPath, BorrowOrigin, FunctionBorrowSummary};

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::frontend::core::sema::environment::MethodOverloadCandidates;
use crate::frontend::core::types::identity::{DefPath, Nominal};
use crate::frontend::core::types::mono::MonoType;
use crate::frontend::core::types::trait_data::TraitImplementation;
use crate::util::span::Span;

/// 导出项类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportKind {
    /// 函数导出
    Function,
    /// 常量导出
    Constant,
    /// 子模块导出
    SubModule,
    /// 类型导出
    Type,
}

/// 模块导出项
///
/// 描述一个模块导出的单个符号，包含名称、完整路径、类型和签名信息。
#[derive(Debug, Clone)]
pub struct Export {
    /// 短名称（如 "print"）
    pub name: String,
    /// 完整路径（如 `std.io.print`）—— [`crate::frontend::core::types::identity::DefPath::project`] 的**投影**。
    ///
    /// 权威身份不在这里：它是项目符号表里该绑定的 [`crate::frontend::core::types::identity::DefPath`]（模块键 + 可选归属段 +
    /// 裸名），本字段只是那份路径的像，供导出面按名查找/展示。构造点一律经
    /// `DefPath::item(..).project()`；native 导出的 FFI 字面量（如 `int.to_string`）不是
    /// 「模块键 + 裸名」形状，那类按无模块扁平路径登记（见
    /// `ModuleRegistry::intern_module`），投影仍与本字段逐字相同。
    pub full_path: String,
    /// 导出类型
    pub kind: ExportKind,
    /// 函数签名描述（如 "(value: Any) -> Void"）
    pub signature: String,
    /// 真实类型（用户模块由三遍机制提取；native std 为 None，走宽松类型）
    ///
    /// ponytail: std 精度提升是独立后续任务（见后续 issue），native FFI 边界本就丢精度。
    pub mono_type: Option<MonoType>,
    /// 该导出函数的**声明期类型参数名**（按声明序），非泛型为 None。
    ///
    /// 跨模块调用（`list.len(v)`）的单态化需要这些名字：调用方的
    /// `generic_fn_type_params` 只登记本模块的函数，拿不到被调模块的声明名，
    /// 于是签名里的 `TypeRef("A")` 无人绑定、实参无法与 `&Vec(A)` unify（E1002）。
    /// 随导出一并携带可让调用方直接使用**真实名字**，无需从签名形态反推
    /// （反推无法区分类型参数与普通类型名，会误伤 `Dict(K,V)` / `File` 等）。
    ///
    /// 两条来源的层级（谁权威、何时兜底）：
    ///
    /// 1. **权威**：本字段。声明期快照按声明序给出真实名字（std 见
    ///    `crate::std::yx_sources`，用户模块见 `orchestrator::extract_module_info`），
    ///    导入方 `export_type` 据它登记短名与限定名两个键，调用点才拿得到
    ///    类型参数名（`lookup_type_params`）与实例化请求的 `generic_id`。
    /// 2. **兜底**：从签名形态反推——真实落点是 `collect_instantiation_request`
    ///    的第二条分支（`inference/expressions/call/instantiation.rs` 的 `collect_instantiation_request` 里 `let mut type_var_indices = …` 那段
    ///    位置直扫：只收「参数位直接是 TypeVar」的位），底层取变量用
    ///    `collect_type_vars_positional`。只在第 1 条拿不到名字时生效，且
    ///    **收不全**——类型参数只出现在嵌套/借用位置（`x: &T`、`Vec(T)`）时
    ///    位置直扫什么也取不到（形参位是 `Ref(TypeRef)` 而非 `TypeVar`），
    ///    故它不能替代本字段，只能服务老路径。
    pub type_params: Option<Vec<String>>,
    /// 该导出函数的泛型形参声明约束，按 [`Export::type_params`] 的声明序对齐。
    ///
    /// 与类型参数名同属声明期快照：每个泛型形参一项，项内为该形参声明的
    /// `MonoType` 约束（复用既有类型表示，无约束为空表）；非泛型函数/常量/
    /// 类型导出为 None。跨模块调用据此在导入方恢复函数泛型 bounds，
    /// 使 TaskSafe 等约束校验与本地声明一致。
    pub type_param_bounds: Option<Vec<Vec<MonoType>>>,
    /// 该导出函数的**声明期形参名**（按声明序），无参或未知为 None。
    ///
    /// 命名参数调用（`list.push(item = 9, list = v)`）必须按**名字**把实参
    /// 重排到声明序。定义方的 `fn_param_names` 只在本模块的 IR 生成器实例里，
    /// 调用方拿不到（`FunctionIR.params` 只有类型没有名字）——所以随导出携带。
    pub param_names: Option<Vec<String>>,
    /// 类型定义导出载荷（仅 `ExportKind::Type`）：泛型模板 + 和类型变体表 +
    /// 接口实现登记。
    ///
    /// 类型导出曾只携带 `mono_type` 快照——导入方 typecheck 环境的三张表
    /// （`generic_type_defs` / `sum_types` / `interface_impl_registry`）全部落空，
    /// 变体构造、match 变体解构在导入方即失败。载荷随导出传播，导入方
    /// `register_use_export` 据此写入同构的三张表。
    pub type_payload: Option<TypeDefPayload>,
    /// 该导出在**定义文件**中的名源位置：用户/embedded-yx 模块
    /// 由签名收集（`orchestrator::extract_module_info`）从 AST 标识符节点填
    /// `Some`，与 typecheck 定义事件（`VarInfo.definition_span`）同源同值；
    /// native std 导出无源码位置，为 `None`——导入方跨文件 `resolves_to`
    /// 据此回退到 use 行名源位置（现状语义）。
    pub definition_span: Option<Span>,
    /// 编译期谓词 def 载荷（#524 甲案，仅谓词声明导出非 None）。
    ///
    /// 谓词（返回 `Type` 的单参数声明）解析为**类型**（TypeDefinition 形态）
    /// 或函数（Assign 形态），但其消费面要两样数据：`env.predicate_defs`
    /// 的约束体模板（正格化 `IsPositive(N)` → `N > 0`）与 proof-fn 形态
    /// 变量（`proof_fn_bases` 剥基类型的判据源）。本地面两样由第零遍 +
    /// `add_type_definition` 登记；导入面此前全缺 ⇒ E1012 + E1002。
    /// def 构建判据单源在 `predicate_resolver::collect_predicate_defs`
    /// （第零遍与导出提取共同委托）；导入方 `register_use_export` 按 use
    /// 门控并入（未导入的谓词解析失败是正确行为，2026-11-03 用户裁决）。
    pub predicate_def: Option<crate::frontend::core::sema::predicate_resolver::PredicateDef>,
    /// proof-fn 形态的形参类型清单（#527/#551，声明序；定义方 vars 形态不是
    /// proof-fn 形态——`Fn` 且返回 `MetaType`——为 None）。
    ///
    /// 全部 proof-fn 形态（单参数与多参数）统一从定义方 `env.vars` 的
    /// **已登记形态**直读（判据单源仍是 add_type_definition 与
    /// `PredicateDef::proof_fn_type`，导出面不重新推导）；导入方
    /// `register_use_export` 据此经 `proof_fn_type` 重建同构变量——
    /// 「导入谓词与本地面同权」（#524 甲案）在全部 proof-fn 形态成立。
    /// #527 缘起：多参数谓词拿不到 def（def 构建判据按单参数收窄，
    /// `PredicateResolver::try_resolve` 的阶段 1 模型即单参数），导入面曾
    /// 回退成 Struct poly ⇒ 导入使用被 E1012 + E1002 拒绝。#551 补齐单参数
    /// 侧：**不再按「def 缺席」分流**——单参数无标注形参的谓词 def 有登记
    /// 但 vars 形参表为空（本地 Phase 2.5 臂丢弃无标注形参），若此字段只在
    /// def 缺席时携带，导入面会拿 `def.param_type` 的 Int(64) 默认值重建出
    /// 本地面没有的形参表 ⇒ 两臂构造的 Fn 形态分歧（本地拒绝、导入放行）。
    /// 模板面分流不随行：多参数谓词的 def 仍不进 `env.predicate_defs`
    /// （阶段 1 单参数模型，E1093 设计面）；单参数 def 由 `predicate_def`
    /// 载荷照旧并入（#524 甲案语义不变）；use 门控不变。
    ///
    /// **本载荷只服务 Type 臂**（`ExportKind::Type`，TypeDefinition 形态
    /// 谓词——`P: (x: Int) -> Type = { x > 0 }`）。Assign 形态谓词（体是
    /// lambda/表达式，`StmtKind::Assign` 导出臂）走的是另一条双通道：
    /// proof-fn 形态变量由导出 `mono_type` 直读携带（定义方 vars 已登记
    /// 形态，`export_register_type` 原样入值空间）、约束体模板由
    /// `predicate_def` 并入——`proof_fn_params` 对该形态恒为 None，
    /// `register_use_export` 的非 Type 臂也不消费它。
    pub proof_fn_params: Option<Vec<MonoType>>,
    /// 该导出函数的 **q=0（编译期值）binder**（声明序；定义方
    /// `PolyType::const_binders` 的已登记形态直读，不从 AST 重推），
    /// 非 const 泛型函数为空表。
    ///
    /// E1113（6.9.2-B）的调用点证据检查要按 q=0 槽位判——定义方的
    /// binder 清单登记在签名收集期写入的 `PolyType` 里，此前导出面只取
    /// `body` 丢弃 binder，导入面 `const_names` 为空 ⇒ 整段判定
    /// `NotTarget`，运行期值填 q=0 槽静默通过（issue #539 的缺口）。
    /// 消费点唯一：导入方 `import_binding` 按本清单重建同构 `PolyType`
    /// （与定义方 `check_fn_stmt` 的登记形态一致），判定函数零改动。
    pub const_binders: Vec<crate::frontend::core::types::const_data::ConstVarDef>,
    /// 该导出函数的**调用点实参序列形参名**（声明序拍平口径、q=0 位保留；
    /// 定义方 `declared_call_site_params` 槽位表的已登记形态直读），
    /// 无名可取为空表。
    ///
    /// E1113 的槽位判据按**调用点序列**把实参对到 q=0 槽上——名字只在
    /// 声明 AST 里（`Type::runtime_value_params` 是这条序列的唯一实现），
    /// 导入方拿不到定义方 AST，随导出携带。消费点唯一：导入方
    /// `import_binding` 写进同一张 `declared_call_site_params` 表（函数条目
    /// 同款：`const_params` 留空，q=0 名以 [`Export::const_binders`] 为登记口），
    /// 判定函数零改动。
    pub call_site_params: Vec<String>,
    /// 该导出函数的返回借用来源摘要（变量借用签名）。只对顶层自由函数中
    /// 声明直接返回共享 `&T` 的候选为 `Some`（无法闭合时为 `Unproven`，仍随
    /// 导出携带以便调用点响亮拒绝）；普通函数、类型、常量与 native 导出为
    /// `None`。导入方据此登记符号调用事实，不读取定义方 AST 或实现体。
    pub borrow_summary: Option<FunctionBorrowSummary>,
}

/// 恢复导出值中定义模块自己的名义类型；只有定义模块实际导出的
/// Type 才参与替换，标准库和其它模块的同名写名保持原身份。
pub(in crate::frontend) fn qualify_export_type(
    registry: &registry::ModuleRegistry,
    export: &Export,
    ty: MonoType,
) -> MonoType {
    let Some((module_key, _)) = export.full_path.rsplit_once('.') else {
        return ty;
    };
    let Some(exports) = registry.get_exports(module_key) else {
        return ty;
    };
    let qualify = |name: &Nominal| {
        if !name.module().is_empty() {
            return None;
        }
        exports
            .get(name.bare())
            .filter(|export| export.kind == ExportKind::Type && export.mono_type.is_some())
            .and_then(|_| Nominal::item(module_key, name.bare()))
    };
    match ty {
        MonoType::TypeRef(name) => qualify(&name)
            .map(MonoType::TypeRef)
            .unwrap_or(MonoType::TypeRef(name)),
        MonoType::Struct(mut structure) => {
            if let Some(identity) = qualify(&structure.identity) {
                structure.identity = identity;
            }
            MonoType::Struct(structure)
        }
        MonoType::Enum(mut enumeration) => {
            if let Some(identity) = qualify(&enumeration.name) {
                enumeration.name = identity;
            }
            MonoType::Enum(enumeration)
        }
        MonoType::Generic { name, args } => {
            let name = qualify(&name).unwrap_or(name);
            let args = args
                .into_iter()
                .map(|arg| qualify_export_type(registry, export, arg))
                .collect();
            MonoType::Generic { name, args }
        }
        MonoType::Fn {
            params,
            return_type,
        } => MonoType::Fn {
            params: params
                .into_iter()
                .map(|param| qualify_export_type(registry, export, param))
                .collect(),
            return_type: Box::new(qualify_export_type(registry, export, *return_type)),
        },
        MonoType::Ref { mutable, inner } => MonoType::Ref {
            mutable,
            inner: Box::new(qualify_export_type(registry, export, *inner)),
        },
        other => other,
    }
}

/// 类型定义导出载荷（见 [`Export::type_payload`]）。
#[derive(Debug, Clone)]
pub struct TypeDefPayload {
    /// 泛型模板（声明序类型参数名 + poly），非泛型类型为 None
    pub type_def: Option<crate::frontend::core::sema::environment::GenericTypeDef>,
    /// 和类型变体（声明序即 variant_id）；非和类型为空
    pub sum_variants: Vec<crate::frontend::core::sema::environment::SumVariantDef>,
    /// 类型体内接口应用（`Try(Result(T, E), T, E)` / `Equal` 等）：
    /// （接口名，实现登记）列表。实参引用声明类型参数的抽象条目原样携带
    /// （与定义方待决队列同源），具体条目与 finalize 产物同构。
    pub interface_impls: Vec<(
        String,
        crate::frontend::core::sema::environment::InterfaceImplEntry,
    )>,
    /// 已在定义单元通过既有接口完整性证明的 Dup/Drop 调用契约。
    pub trait_implementations: Vec<TraitImplementation>,
    /// 证据/自引用义务的导出载体；无义务记录为 None（B.4 §三.2）
    pub record_model: Option<crate::frontend::core::sema::record_model::RecordModel>,
    /// 导出侧证据环境指纹（不是 §4.1 签名；B.4 §六）
    pub signature_hash: crate::util::content_hash::ContentHash,
}

/// 模块源类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleSource {
    /// 内置标准库模块
    Std,
    /// 用户定义的模块（从文件系统加载）
    User,
    /// 来自 vendor 目录的依赖模块
    Vendor,
}

/// 模块信息
///
/// 表示一个已注册的模块，包含其导出项和元数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReturnedFunctionTarget {
    /// 调用该导出后得到的泛型函数在定义模块内的导出全路径。
    pub target: String,
    /// 该目标函数的声明期泛型 bounds（与目标声明序对齐）。
    pub bounds: Option<Vec<Vec<MonoType>>>,
    /// true 表示目标来自混合可能出口中的保守 TaskSafe 证据（未证明所有路径同一目标）。
    pub conservative: bool,
}

#[derive(Debug, Clone)]
pub struct ModuleInfo {
    /// 模块完整路径（如 "std.io"）
    pub path: String,
    /// 模块来源
    pub source: ModuleSource,
    /// 导出项（name -> Export）
    pub exports: HashMap<String, Export>,
    /// 方法绑定（方法身份 → 函数类型）。
    /// RFC-029：跨文件方法调用解析——导入一个类型时也带来它的方法签名。
    ///
    /// 键是 [`crate::frontend::core::types::identity::DefPath`]：
    /// 用户类型带模块键、内建类型无模块归属；同名类型分属两个单元时各有路径，
    /// 合并不会互相覆盖。
    pub method_bindings: HashMap<DefPath, MonoType>,
    /// 方法**重载候选**表（方法身份 → 候选组，定义侧声明序）。
    /// RFC-029f 改进 4（issue #464）：`method_bindings` 是单值表
    /// （同名多定义互相覆盖），跨单元的方法调用决议需要**逐候选的有序表**；
    /// 本字段是它跨单元通路的载体（注入面 = 注册表全部模块除本单元）。
    ///
    /// 由签名收集一趟产出（`orchestrator::extract_module_info`），与
    /// `method_bindings` 同一处导出；std 模块的构造路径不填此表（候选面
    /// 当前只覆盖用户单元， 的登记边界）。
    pub method_overloads: HashMap<DefPath, MethodOverloadCandidates>,
    /// 方法面的**调用点槽位事实**（方法身份投影 → 槽位表；issue #568）。
    ///
    /// method_bindings 携带方法类型跨界，但调用点的 E1113 判定还要槽位事实
    /// （checker 的 declared_call_site_params）——该表此前只在本单元登记，
    /// 导入方调用跨模块方法时查不到键 ⇒ 整段判定 NotTarget，运行期值填 q=0
    /// 槽静默通过。可见面与 method_bindings 同一份（注册表全部模块）；
    /// 键是方法身份的投影（DefPath::project，与槽位表同一构造，不拆名）。
    pub method_call_site_slots:
        HashMap<String, crate::frontend::core::sema::checker::CallSiteSlots>,
    /// 用户方法/关联函数的返回借用摘要，键为定义模块内的规范方法身份
    /// `DefPath::method(module, Type, method)`（投影含模块路径，同名类型/方法不覆盖）。
    /// 与 `method_bindings` 同源晾出，由 ImportFace 按受导入类型门控登记；native/
    /// 未证明方法缺项时由调用点保守拒绝。
    pub method_borrow_summaries: HashMap<DefPath, FunctionBorrowSummary>,
    /// **纯 yx 实现**的导出名集（RFC-036 §4）：该模块里由嵌入 YaoXiang 源
    /// （`crate::std::yx_sources` 的 `STD_YX_FILES`）**定义**的导出。
    ///
    /// native 导出不进本集合，且一个模块可能两者兼有——`std.result` 就是
    /// native（`is_ok`/`unwrap` 等工具族）与纯 yx（`Result` 类型 + Try 方法）
    /// 的混合面。因此「导出是不是代码」只能**按名字逐项**问（#493），模块
    /// 粒度或 `ModuleSource` 粒度都会判错：嵌入模块同样带 `ModuleSource::Std`。
    ///
    /// 写入点唯一：`registry::ModuleRegistry::register_std_modules` 在把嵌入
    /// 模块导出并入表面时逐个标记；读取点唯一：`ModuleRegistry::is_yx_std_export`。
    yx_defined_exports: HashSet<String>,
    /// 原生不透明泛型类型头 → 声明的类型参数个数。
    ///
    /// 这些名字由本模块的 `类型头.方法` 原生导出共同提供，不是 yx 结构体声明；
    /// 模块键 + 类型头 + 元数是限定注解校验的单一来源，不能凭任意前缀匹配或由
    /// 呼叫点猜测。仅原生 StdModule 的声明面写入；普通模块保持空表。
    pub native_type_arities: HashMap<String, usize>,
    /// 子模块名称列表
    pub submodules: Vec<String>,
    /// 模块的**定义文件**：Registry 臂按 `DiscoveredFile` 填
    /// `Some`（含 vendor 依赖——vendor 文件同样是磁盘真实文件）；
    /// std 虚拟模块为 `None`。跨文件 `resolves_to` 的文件身份与 4.9.4 的
    /// use 项路径解析都以此为唯一来源。
    pub definition_file: Option<PathBuf>,
    /// 导出名 → 调用该导出返回的泛型函数目标与 bounds（仅可证明的不可变 getter）。
    pub return_function_targets: HashMap<String, ReturnedFunctionTarget>,
}

impl ModuleInfo {
    /// 创建新的模块信息
    pub fn new(
        path: String,
        source: ModuleSource,
    ) -> Self {
        Self {
            path,
            source,
            exports: HashMap::new(),
            yx_defined_exports: HashSet::new(),
            method_bindings: HashMap::new(),
            method_overloads: HashMap::new(),
            method_call_site_slots: HashMap::new(),
            method_borrow_summaries: HashMap::new(),
            native_type_arities: HashMap::new(),
            submodules: Vec::new(),
            definition_file: None,
            return_function_targets: HashMap::new(),
        }
    }

    /// 添加导出项
    pub fn add_export(
        &mut self,
        export: Export,
    ) {
        self.exports.insert(export.name.clone(), export);
    }

    /// 添加子模块
    pub fn add_submodule(
        &mut self,
        name: String,
    ) {
        if !self.submodules.contains(&name) {
            self.submodules.push(name);
        }
    }

    /// 登记一个**纯 yx 实现**的导出名（见 `ModuleInfo` 的 `yx_defined_exports`）。
    ///
    /// 只应由嵌入 std 模块的注册路径调用——集合的语义是「定义来自嵌入 yx 源」，
    /// 不是「我猜它是函数」。
    pub fn mark_yx_defined_export(
        &mut self,
        name: &str,
    ) {
        self.yx_defined_exports.insert(name.to_string());
    }

    /// 该导出是否**纯 yx 实现**（导出粒度；native 导出返回 false）。
    pub fn is_yx_defined_export(
        &self,
        name: &str,
    ) -> bool {
        self.yx_defined_exports.contains(name)
    }

    /// 获取导出项
    pub fn get_export(
        &self,
        name: &str,
    ) -> Option<&Export> {
        self.exports.get(name)
    }

    /// 检查是否有指定的导出项
    pub fn has_export(
        &self,
        name: &str,
    ) -> bool {
        self.exports.contains_key(name)
    }

    /// 获取所有导出项名称
    pub fn export_names(&self) -> Vec<&str> {
        self.exports.keys().map(|s| s.as_str()).collect()
    }

    /// 检查是否是命名空间模块（只包含子模块）
    pub fn is_namespace(&self) -> bool {
        !self.submodules.is_empty()
            && self
                .exports
                .values()
                .all(|e| e.kind == ExportKind::SubModule)
    }
}

/// 把模块导出表展开成命名空间成员字段。
///
/// 原生类型方法以 `类型名.方法名` 的点式导出名登记（如 `LocalShared.new`）。
/// 成员访问按标识符逐段解析，不能把整条点式名当成一个字段：同一类型前缀的
/// 导出收成嵌套的合成命名空间，叶子名去掉前缀并由调用方提供真实成员类型。
/// 不含点式导出的模块保持原有逐导出字段顺序与形态。
pub(crate) fn namespace_member_fields<'a, F>(
    exports: impl IntoIterator<Item = &'a Export>,
    mut type_of: F,
) -> Vec<crate::frontend::core::types::mono::StructFieldInfo>
where
    F: FnMut(&Export) -> MonoType,
{
    let mut fields = Vec::new();
    let mut type_groups: std::collections::BTreeMap<String, Vec<&Export>> =
        std::collections::BTreeMap::new();
    let mut plain_exports = Vec::new();
    for export in exports {
        if let Some((type_name, method)) = export.name.split_once('.') {
            if !type_name.is_empty() && !method.is_empty() && !method.contains('.') {
                type_groups
                    .entry(type_name.to_string())
                    .or_default()
                    .push(export);
                continue;
            }
        }
        plain_exports.push(export);
    }
    for export in plain_exports {
        fields.push(crate::frontend::core::types::mono::StructFieldInfo {
            name: export.name.clone(),
            ty: type_of(export),
            quantity: None,
            is_mut: false,
            has_default: true,
        });
    }
    for (type_name, mut members) in type_groups {
        members.sort_by(|left, right| left.name.cmp(&right.name));
        let nested_fields = members
            .into_iter()
            .map(|export| {
                let method = export
                    .name
                    .split_once('.')
                    .map(|(_, method)| method)
                    .unwrap_or(&export.name);
                crate::frontend::core::types::mono::StructFieldInfo {
                    name: method.to_string(),
                    ty: type_of(export),
                    quantity: None,
                    is_mut: false,
                    has_default: true,
                }
            })
            .collect();
        let group_ty = MonoType::Struct(crate::frontend::core::types::mono::StructType::new(
            Nominal::flat(AsRef::<str>::as_ref(&type_name))
                .expect("native type namespace must be a non-empty name"),
            Vec::new(),
            std::sync::Arc::new(crate::frontend::core::types::mono::StructBody::new(
                Vec::new(),
                nested_fields,
                HashMap::new(),
                vec![],
            )),
            crate::frontend::core::types::mono::Shape::Synthetic,
        ));
        fields.push(crate::frontend::core::types::mono::StructFieldInfo {
            name: type_name,
            ty: group_ty,
            quantity: None,
            is_mut: false,
            has_default: true,
        });
    }
    fields
}

/// 模块系统错误
#[derive(Debug, Clone, thiserror::Error)]
pub enum ModuleError {
    /// 模块未找到
    #[error("module not found: '{path}'")]
    NotFound {
        path: String,
        searched_paths: Vec<String>,
    },

    /// 导出项未找到
    #[error("export '{name}' not found in module '{module_path}'")]
    ExportNotFound {
        name: String,
        module_path: String,
        available: Vec<String>,
    },

    /// 循环依赖
    #[error("cyclic dependency detected: {cycle}")]
    CyclicDependency { cycle: String },

    /// 无效的模块路径
    #[error("invalid module path: '{path}'")]
    InvalidPath { path: String },

    /// 重复导入
    #[error("duplicate import: '{name}'")]
    DuplicateImport { name: String },
}
