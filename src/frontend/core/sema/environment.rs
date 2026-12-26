//! 类型环境模块
//!
//! 管理类型检查过程中的所有状态信息

use std::collections::{HashMap, HashSet};

use crate::frontend::core::types::eval::const_eval::ConstFunction;
use crate::frontend::core::types::identity::DefPath;
use crate::frontend::core::types::{MonoType, PolyType, TypeConstraintSolver};

use super::import_face::ImportFace;
use super::passes::overload;
use super::types::ImportInfo;
use crate::frontend::core::sema::proof::verdict::ProofFailure;
use crate::frontend::core::types::eval::written_table::{identity_from_poly, TypeTable};
use crate::frontend::core::types::identity::Nominal;

/// 类型错误收集器
pub type TypeErrorCollector = crate::util::diagnostic::ErrorCollector;

/// 泛型类型定义模板
///
/// 存储泛型类型构造器的模板信息，用于类型实例化展开。
/// 例如 `List: (T: Type) -> Type = { data: Array(T), length: Int }` 中：
/// - type_param_names = ["T"]
/// - poly = PolyType { type_binders: [("T", Type)], body: Struct { ... } }
#[derive(Debug, Clone)]
pub struct GenericTypeDef {
    /// 多态类型（type_binders + const_binders + body）
    pub poly: PolyType,
    /// 类型参数名，按声明顺序，与 poly.type_binders 一一对应
    /// 用于实例化时匹配模板体中的 TypeRef 占位符
    pub type_param_names: Vec<String>,
    /// 每个类型参数声明的接口约束（与 type_param_names 同序同长）。
    ///
    /// 元素来自声明形参的 constraints（如 `(T: Add + Multiply)` 的 Add/Multiply）；
    /// 空内层表 = 该参数无约束。实例化与应用面用它判「实参是否满足约束」；
    /// 跨模块随 Export::type_payload 的 GenericTypeDef 一起携带，不另造平行表。
    pub type_param_bounds: Vec<Vec<MonoType>>,
}

/// #454 / t14：原生导出一个签名的**形参名 + 必需下限**（同一签名串的两个事实）。
///
/// `required_min` = 至少要有实参的**值形参个数**（`?name` 可选位与 `...args` 变参
/// 尾位不计入）。调用点把「第 required_min 位及其后」标为可选位喂共享判据；
/// 两侧（typecheck 原生臂与 ir_gen）都必须从这里取，避免各算一份而分歧。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportParamInfo {
    /// 声明序形参名（不含接收者位；原生导出无接收者）
    pub names: Vec<String>,
    /// 必需个数下限（0..=names.len()）
    pub required_min: usize,
}

/// 泛型类型实例化结果。
///
/// `unevaluable_constraints` 携带编译期不可求值的 const 约束描述——
/// environment 层产事实、调用方发诊断（W1063）；空 vec = 全部约束可判定。
/// 此前 Unproven 在 `instantiate_generic_type` 被空臂静默丢弃（02 §41-52
/// 「失败不产生信号」类缺陷，全仓零登记），本字段是其上达通道。
#[derive(Debug, Clone)]
pub struct InstantiatedGeneric {
    /// 实例化得到的类型
    pub ty: MonoType,
    /// 编译期不可求值的 const 约束描述（调用方应发射 W1063）
    pub unevaluable_constraints: Vec<String>,
}

/// RFC-011a §5.3: 实现证明——某类型完整实现了某接口的编译期凭证。
/// 纯编译期概念，运行时擦除（RFC-011a §6.4）；阶段 3 动态分发的类型收集
/// 将以此为依据枚举某接口的全部实现类型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImplementationProof {
    /// 实现类型名（如 "Dog"）
    pub type_name: String,
    /// 接口名（如 "Animal"）
    pub interface_name: String,
    /// 已验证签名匹配的方法名列表
    pub methods: Vec<String>,
}

/// RFC-010 记录式和类型：变体定义（声明序即 variant_id）。
/// params 保留声明形态（形参名为 TypeRef），实例化时按类型实参替换。
#[derive(Debug, Clone)]
pub struct SumVariantDef {
    pub name: String,
    pub params: Vec<MonoType>,
}

/// RFC-011b: 接口实现登记表条目。
///
/// `ImplementationProof` 不带类型实参，无法区分同一接口的不同实例化
/// （`Add(Int, Float, Float)` 与 `Add(Point, Point, Point)`）；运算符查询
/// 与约束求解需要实参维度，故另立此表，与 proof 在实例化检查通过时
/// 同步写入（check_interface_instantiation）。
#[derive(Debug, Clone)]
pub struct InterfaceImplEntry {
    /// 实现类型头名（用户条目如 "Point"；native 条目为 "Int" 等基本类型名）
    pub impl_type: String,
    /// 接口类型实参，与接口形参表一一对应（如 [Point, Point, Point]）
    pub args: Vec<MonoType>,
    /// 已验证的方法名
    pub methods: Vec<String>,
    /// 核心默认登记：原生指令路径，无用户方法绑定（运算符代码生成不走方法调用）
    pub native: bool,
}

/// 类型环境
///
/// 存储类型检查过程中的所有状态信息：
/// - 变量绑定
/// - 类型定义
/// - 约束求解器
/// - 错误收集
/// - 导入/导出信息
/// - 方法绑定
/// - Trait 表
/// - Native 函数签名
///
/// base 的语义归属：类型空间 / 类型值空间 / 未知（issue #180 F 组）。
///
/// typechecker 据此把 `X.字段 = 右值` 分流到类型空间或类型值空间，
/// 不靠语法形式 / 大小写，查类型表与变量表。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseKind {
    /// base 是类型（在类型表）→ 类型空间
    TypeSpace,
    /// base 是变量/实例（在变量表）→ 类型值空间
    ValueSpace,
    /// 既非类型也非已知变量
    Unknown,
}

/// 定义侧方法重载候选的**一个键位**（RFC-029f 改进 4 / / issue #464）。
///
/// 键是方法身份 [`DefPath`]：无模块类型投影
/// `Type.method`，用户类型投影 `{module}.{Type}.{method}`。
///
/// 打包而非两张平行表的理由：候选与声明期形参名是**同序**配对不变式
/// （调用点按候选序取名，定义侧按声明序混编）。跨单元传递若拆成两条独立通路，
/// 任一条漏接或错序都会让调用名与定义名不再对应——这里让配对随值一起走，
/// 注入侧只做**整组同序追加**。
///
/// 混编 IR 名不再单列一张平行表：`#序` 是**定义侧混编后缀**，由候选组内序
/// （[`method_ir_name`]）在需要时拼出，消费端用
/// [`method_ordinal`] 从同一后缀读回序位。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MethodOverloadCandidates {
    /// 候选签名（定义侧声明序）
    pub candidates: Vec<MonoType>,
    /// 与 `candidates` 同序的声明期形参名（不可得时为空表 = 不按名匹配）
    pub param_names: Vec<Vec<String>>,
    /// 与 candidates 同序的真实外部目标；普通 YX 定义为 None。
    pub targets: Vec<Option<String>>,
    /// 与 `candidates` 同序的泛型形参声明约束：每候选一项，内部按声明序
    /// 与类型参数对齐（非泛型候选为空表，无约束参数为空表）。
    pub type_param_bounds: Vec<Vec<Vec<MonoType>>>,
}

/// 方法身份的 IR 最终函数名（D-8）——**唯一**的生成实现。
///
/// 多文件 = [`DefPath::project`]（`{module}.{Type}.{method}`）；单文件 = 本单元
/// 绑定无模块归属 ⇒ 投影即裸名。std 等外部模块在两种形态下都带模块键
/// （注册表注入面一致），故不需要第二个分支。
/// 0 号候选是裸名，其后追加 `#序`（定义侧混编后缀，读回见 [`method_ordinal`]）。
pub fn method_ir_name(
    key: &DefPath,
    ordinal: usize,
) -> String {
    let projected = key.project();
    if ordinal == 0 {
        projected
    } else {
        format!("{projected}#{ordinal}")
    }
}

/// 定义侧混编名 → `(投影基名, 候选序位)`：**唯一为身份解析 `#序` 后缀的地方**。
///
/// `#序` 是定义侧的**名字混编后缀**（同名重载候选按声明序区分），它是名字的
/// 修饰，**不是** [`DefPath`] 的一段：投影只用点号连接「模块/归属/裸名」三段，
/// 语法里没有 `#`。两个生成点各自唯一（[`method_ir_name`] 拼后缀、
/// [`DefPath::project`] 拼投影），互不冒充。类型名与方法名都是标识符
/// （不含点、不含 `#`），故末尾 `#` 之后必是十进制序位。
///
/// 唯一的例外是**诊断**用的叶子段：`lower::query::call_name_leaf` 为「形参名表 /
/// 报错文面」取名字末段（`Temp.pick#1` → `pick`），它也去掉 `#序`，但只看名字
/// 表面、不产出任何身份——凡需要 [`DefPath`] 的地方都只经本函数。
pub fn split_definition_name(definition_name: &str) -> (&str, usize) {
    match definition_name.rsplit_once('#') {
        Some((base, digits))
            if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            match digits.parse::<usize>() {
                Ok(ordinal) => (base, ordinal),
                // 溢出等退化形态：整名当作基名（0 号候选），不猜序位
                Err(_) => (definition_name, 0),
            }
        }
        _ => (definition_name, 0),
    }
}

/// 从定义侧混编名读回候选序位（生成点见 [`method_ir_name`]）。
pub fn method_ordinal(
    definition_name: &str,
    key: &DefPath,
) -> Option<usize> {
    let (base, ordinal) = split_definition_name(definition_name);
    (base == key.project()).then_some(ordinal)
}

/// IR 调用名 → 方法身份（投影索引查回 [`DefPath`]，混编后缀由
/// [`split_definition_name`] 剥离）。
///
/// 消费端手里只有 typecheck 产出的 IR 最终函数名（D-8）时（driver 的逐候选
/// 归因标记），身份要从**投影索引**读回——只认本项目自己投影过的名字，
/// 不反解字符串分段。方法调用的形参名不在此列：它随决议载荷
/// （`MethodResolution::param_names`）直达 IR 生成（D-3）。
pub fn method_key_of_definition(
    definition_name: &str,
    symbols: &crate::frontend::module::symbol::SymbolTable,
) -> Option<(DefPath, usize)> {
    let (base, ordinal) = split_definition_name(definition_name);
    let id = symbols.def_by_projection(base)?;
    Some((symbols.path(id).clone(), ordinal))
}

impl MethodOverloadCandidates {
    /// 候选数
    pub fn len(&self) -> usize {
        self.candidates.len()
    }

    /// 是否没有候选
    pub fn is_empty(&self) -> bool {
        self.candidates.is_empty()
    }
}

#[derive(Debug, Default)]
pub struct TypeEnvironment {
    pub vars: HashMap<String, PolyType>,
    /// 类型表（**键 = 类型身份**， 表键归一；形状见 [`TypeTable`]）。
    ///
    /// 写名入口 `get` 经唯一解析点 `resolve_written`；身份入口 `get_by_identity`。
    pub types: TypeTable,
    /// **已声明类型名**（SPEC type-system §7.1 的窄口径命名空间）。
    ///
    /// 这是**名字集合**，不是类型表、也不是身份索引：§7.1 问的是「写出来的这个
    /// **名字**是否解析到已声明类型」，其消费者 `classify_generic_params` 的
    /// `is_type_name` 是纯函数、只持有字符串。唯一写者是 [`Self::add_type`]
    /// （与类型表同笔）；类型表的键此后改身份时，本集合仍留在写名域——两件事
    /// 同源（同一次登记）不同域（名字 vs 身份）。
    pub declared_type_names: HashSet<String>,
    pub solver: TypeConstraintSolver,
    pub errors: TypeErrorCollector,
    /// 导入追踪 - 模块导入信息
    /// 包含源模块ID用于访问控制
    pub imports: Vec<ImportInfo>,
    /// 方法绑定关系：方法身份 → FunctionType（RFC-004 组合形态的显式绑定）。
    ///
    /// 键是 [DefPath]（用户类型带模块键、内建类型无模块归属），由
    /// [Self::resolve_method_key] 唯一解析。此前按 `Type.method` 字符串键控：
    /// 同名类型分属两个单元时字符串键互相覆盖。
    pub method_bindings: HashMap<DefPath, MonoType>,
    /// RFC-011b: 同名方法的重载候选表（方法身份 → 候选组，定义侧声明序）。
    ///
    /// 单值表 `method_bindings` 的同键条目互相覆盖；接口实例化的完整性检查
    /// 需要「任一候选签名匹配」语义（同一类型的同名接口多实例化共存，
    /// 如 Grid 同时实现 Index(Grid, Int, V) 与 Index(Grid, Tuple(Int,Int), V)）。
    ///
    /// 候选组携带声明期形参名（#452）——命名实参进入调用点决议的唯一名字来源：
    /// 位置实参占前导槽位、命名实参按名入槽，两者落在同一槽位即冲突（不得静默
    /// 择一）。名字拿不到（形参数与候选签名对不齐、跨模块外部绑定）时**留空**，
    /// 调用点据此退回「不按名匹配」，不伪装成「名字已核对」。
    pub method_overloads: HashMap<DefPath, MethodOverloadCandidates>,
    /// 本单元的模块键（D-4）：用户声明类型的身份前缀。
    ///
    /// 单文件形态为空串（与 lower 的 `module_key` 开关同源）：路径没有模块归属，
    /// 投影就是扁平名 `Type.method`——与既有 IR 函数表逐字相同。
    pub unit_key: String,
    /// 本单元是否按模块键限定方法身份（D-8）：多文件 = true，单文件 = false。
    ///
    /// 由 driver 与 lower 从**同一个**形态判定得到（都读单元键是否存在），
    /// 不在两处各判一次。
    pub qualify_methods: bool,
    /// 导入面（D-5）：类型名 → 提供模块，加整体导入的命名空间前缀。
    ///
    /// 由 [Self::install_import_face] 在 `check_module` 入口建一次；
    /// 方法身份的所有构造点都只经 [Self::resolve_method_key] 问它。
    pub import_face: ImportFace,
    /// RFC-011a: 已通过的接口实现证明（编译期，运行时擦除）
    pub implementation_proofs: Vec<ImplementationProof>,
    /// RFC-011b: 接口实现登记表（接口名 → 实例化条目，带类型实参维度）。
    /// 运算符查询与约束求解的唯一判据；不经普通名字解析（§名字与登记）。
    pub interface_impl_registry: HashMap<String, Vec<InterfaceImplEntry>>,
    /// RFC-010: 记录式和类型登记表（**键 = 类型身份**，变体定义表，声明序）。
    /// 判定规则见 RFC-010「记录式和类型的变体构造（权威定义）」：
    /// 字段全为函数且返回自身 → 判定，全部函数字段升格为变体构造器。
    /// 写名查询走 [`Self::sum_type`] / [`Self::has_sum_type`]（唯一解析点）。
    pub sum_types: HashMap<Nominal, Vec<SumVariantDef>>,
    /// 模块名称
    pub module_name: String,
    /// 重载候选存储: 函数名 -> 多个重载版本
    /// 用于支持函数重载解析
    pub overload_candidates: HashMap<String, Vec<overload::OverloadCandidate>>,
    /// Trait 表：存储所有已解析的 Trait 定义和实现
    pub trait_table: crate::frontend::core::types::TraitTable,
    /// Native 函数签名表：存储已注册的 native 函数类型签名
    /// Key: 函数名（如 "std.io.println"），Value: 函数类型
    pub native_signatures: HashMap<String, MonoType>,
    /// Native 函数 arity 区间表（#387）：按签名 `?`（可选）/`...`（变参）标记
    /// 解析出的 [min, max]。Key 与 native_signatures 同（全限定名 + 短名）；
    /// max=None 表示变参不设上限。手注 FFI 签名（[`Self::add_native_signature`]
    /// 路径）无表项——检查层对无表项的 native 维持旧宽容（#456 只补齐了形参名表，
    /// arity 区间仍不灌，故元数判定维持原口径）。
    ///
    /// 形参名表（[`Self::native_param_names`]）与签名表**同键同源**：手注 FFI 与
    /// std 导出都经 `signature::export_signature_param_info` 灌装（#456 已修，
    /// 此前手注路径缺这张表 ⇒ 命名实参被静默丢弃）。
    pub native_arity: HashMap<String, (usize, Option<usize>)>,
    /// #454 / t14：原生导出的**形参名 + 必需下限**（全限定名 + 短名）。
    /// 与 native_signatures / native_arity 同源灌装（同一签名串、同一解析入口
    /// `signature::export_signature_param_info`）——命名实参在原生导出上的按名绑定、
    /// 未知名/重复命名判定、以及「可选位允许缺席」都只从这张表取，调用点不各算一份。
    pub native_param_names: HashMap<String, ExportParamInfo>,
    /// 裸名歧义的标准库短名表（issue #577，用户裁决乙案）：短名 → 导出该短名的
    /// Std 单元全路径列表（`std.string`、`std.list`）。**仅收被 ≥2 个 Std 单元
    /// 同时导出**的 Function/Constant 短名，由 [`crate::frontend::core::sema::add_native_function_types`]
    /// 在同一次调用内先枚举后注册（登记-消费唯一生产端；不是注册循环的同一次
    /// 遍历——枚举按 `export.name` × 模块路径分组先完成，注册循环随后逐导出
    /// 查表跳过短名键）。这些短名**不注册**短名键
    /// （native_signatures / native_arity / native_param_names 三表对齐跳过）——
    /// 没有权威赢家就不该有静默赢家；裸名引用在 Var 臂查不到条目时按本表发
    /// E1116（显式消歧），单一导出与全限定名键不受影响。
    pub ambiguous_std_short_names: HashMap<String, Vec<String>>,
    /// 模块注册表 - 提供统一的模块查询接口
    pub module_registry: crate::frontend::module::registry::ModuleRegistry,
    /// 已注册为「模块 Struct」的别名集合（#396：register_module_as_struct 与
    /// 分组导入的子模块命名空间登记）。FieldAccess 在这些别名上取成员失败时报
    /// E1043（模块语义）而非 E1042（struct 语义）——模块不是 struct，码义不得借道。
    pub module_aliases: std::collections::HashSet<String>,
    /// Const 函数表 - 存储编译期常量函数
    /// 用于值依赖类型的编译期求值
    pub const_functions: HashMap<String, ConstFunction>,
    /// 泛型类型定义模板表（**键 = 类型身份**， 表键归一）
    /// 存储泛型类型构造器的模板，用于 List(Int) → { data: Array(Int), length: Int } 的展开
    ///
    /// 查询走 [`Self::generic_def`] / [`Self::has_generic_def`]（写名经唯一解析点
    /// `resolve_written`）；需要身份直查的消费者用 `generic_type_defs.get(&nominal)`。
    pub generic_type_defs: HashMap<Nominal, GenericTypeDef>,
    /// 编译期谓词定义表
    /// 存储已注册的编译期谓词模板，供 PredicateResolver 使用
    pub predicate_defs:
        HashMap<String, crate::frontend::core::sema::predicate_resolver::PredicateDef>,
    /// 依赖记录 Σ 的记录模型（**键 = 类型身份**）。B.2 声明期一遍的
    /// **唯一写入点**；消费面 = 构造义务（refined walk）与 IR 量词传播（经
    /// `TypeCheckResult`）。写名查询走 [`Self::record_model`]（唯一解析点）。
    pub record_models: HashMap<Nominal, crate::frontend::core::sema::record_model::RecordModel>,
    // 派生索引（身份 → 首个本地键）与写名正向映射都由 [`TypeTable`] 持有：
    // 表项、正向映射、索引三者同一对象、同一写路径（insert / extend_from），
    // 不存在「表项进了表、索引没跟上」的中间态。
    // 写名 → 身份的正向映射由 [`TypeTable`] 持有（与表项同一份存储，
    // 见 `types.identities()`）：解析规则只有一处实现，这里不留副本。
}

impl TypeEnvironment {
    /// 创建新的类型环境
    pub fn new() -> Self {
        Self::default()
    }

    /// 创建新的类型环境（带模块名）
    ///
    /// `unit_key` 默认等于 `module_name`（D-4）；多文件入口由 driver 显式改写成
    /// 单元键，单文件入口把 `qualify_methods` 保持 false（本单元绑定无模块归属）。
    pub fn new_with_module(module_name: String) -> Self {
        Self {
            unit_key: module_name.clone(),
            module_name,
            trait_table: crate::frontend::core::types::TraitTable::default(),
            module_registry: crate::frontend::module::registry::ModuleRegistry::with_std(),
            ..Self::default()
        }
    }

    /// RFC-011b: 登记方法重载候选（同签名去重）
    pub fn add_method_overload(
        &mut self,
        type_name: &str,
        method_name: &str,
        ty: MonoType,
    ) -> Option<String> {
        self.add_method_overload_with_params(type_name, method_name, ty, Vec::new())
    }

    /// 方法身份的**唯一解析入口**（D-1/D-2/D-5/D-7）：委托导入面的同一实现。
    pub fn resolve_method_key(
        &self,
        written_type: &str,
        method: &str,
    ) -> Option<DefPath> {
        self.import_face.method_key(
            super::import_face::WrittenTypeName::from_ast(written_type),
            method,
        )
    }

    /// 建导入面（D-5）：`check_module` 入口一次。
    pub fn install_import_face(
        &mut self,
        ast: &crate::ast::Module,
    ) {
        // 单文件形态（`qualify_methods == false`）没有模块键：本单元类型按
        // 无模块归属落表，投影即扁平名——与 lower 的同名开关同源。
        let own_module = if self.qualify_methods {
            self.unit_key.clone()
        } else {
            String::new()
        };
        self.import_face = ImportFace::build(ast, &self.module_registry, &own_module);
    }

    /// RFC-011a §3 / #452：登记方法重载候选**并携带其声明期形参名**。
    ///
    /// 形参名是命名实参进入调用点决议的唯一依据（位置实参占前导槽位、命名实参
    /// 按名入槽）。名字长度与候选签名对不齐时**留空**——调用点退回「不按名匹配」，
    /// 宁可不匹配也不拿错位的名字去匹配（错位比缺失更危险）。
    ///
    /// 返回该方法身份在 IR 函数表里的名字（0 号候选裸名、其后 `#序`），供定义侧
    /// 登记「声明身份 → 名字」；无身份（D-7）时返回 None 且不落表。
    pub fn add_method_overload_with_params(
        &mut self,
        type_name: &str,
        method_name: &str,
        ty: MonoType,
        param_names: Vec<String>,
    ) -> Option<String> {
        self.add_method_overload_impl(type_name, method_name, ty, param_names, None, Vec::new())
    }

    /// 登记声明期方法重载候选，并携带与类型参数声明序对齐的泛型约束。
    pub fn add_method_overload_with_bounds(
        &mut self,
        type_name: &str,
        method_name: &str,
        ty: MonoType,
        param_names: Vec<String>,
        type_param_bounds: Vec<Vec<MonoType>>,
    ) -> Option<String> {
        self.add_method_overload_impl(
            type_name,
            method_name,
            ty,
            param_names,
            None,
            type_param_bounds,
        )
    }

    pub fn add_external_method_overload(
        &mut self,
        type_name: &str,
        method_name: &str,
        ty: MonoType,
        target: String,
    ) -> Option<String> {
        self.add_method_overload_impl(
            type_name,
            method_name,
            ty,
            Vec::new(),
            Some(target),
            Vec::new(),
        )
    }

    fn add_method_overload_impl(
        &mut self,
        type_name: &str,
        method_name: &str,
        ty: MonoType,
        param_names: Vec<String>,
        target: Option<String>,
        type_param_bounds: Vec<Vec<MonoType>>,
    ) -> Option<String> {
        let key = self.resolve_method_key(type_name, method_name)?;
        // 形参名必须与候选签名逐一对应；对不齐视为「这个名字的来源不可信」。
        let param_names = match &ty {
            MonoType::Fn { params, .. } if params.len() == param_names.len() => param_names,
            _ => Vec::new(),
        };
        // 同签名去重（RFC-011b 原口径）：已登记过同一签名 ⇒ 不占新声明序
        let ordinal = match self.method_overloads.get(&key) {
            Some(group) if group.candidates.contains(&ty) => return None,
            Some(group) => group.candidates.len(),
            None => 0,
        };
        let ir_name = method_ir_name(&key, ordinal);
        // 候选表的唯一写入点（顺序/配对规则只有一份）
        self.append_overload_group(
            key,
            MethodOverloadCandidates {
                candidates: vec![ty],
                param_names: vec![param_names],
                targets: vec![target],
                type_param_bounds: vec![type_param_bounds],
            },
        );
        // 把同一处算出的名字交还调用方登记「声明身份 → 名字」（typecheck 产出的
        // 唯一权威映射），IR 生成只读消费、不再按定义序二次推导。
        Some(ir_name)
    }

    /// 定义侧候选表的**快照**：跨单元方法调用的决议输入
    /// （RFC-029f 改进 4 / / issue #464）。
    ///
    /// 键是方法身份：不同模块的同名类型各占一条路径，合并无覆盖、与 HashMap
    /// 迭代序无关——确定性来自身份，不来自排序。
    pub fn method_overload_snapshot(&self) -> Vec<(DefPath, MethodOverloadCandidates)> {
        self.method_overloads
            .iter()
            .map(|(key, group)| {
                // 快照是跨单元通路的出口：配对不变式在这里再响一次，不让错位的
                // 「候选 ↔ 形参名」配对流到别的编译单元。
                debug_assert_eq!(
                    group.candidates.len(),
                    group.param_names.len(),
                    "快照候选组必须等长（键 {}：候选 {} / 形参名 {}）",
                    key.project(),
                    group.candidates.len(),
                    group.param_names.len()
                );
                debug_assert_eq!(
                    group.candidates.len(),
                    group.targets.len(),
                    "快照候选组 targets 必须等长（键 {}：候选 {} / targets {}）",
                    key.project(),
                    group.candidates.len(),
                    group.targets.len()
                );
                debug_assert_eq!(
                    group.candidates.len(),
                    group.type_param_bounds.len(),
                    "快照候选组 type_param_bounds 必须等长（键 {}：候选 {} / bounds {}）",
                    key.project(),
                    group.candidates.len(),
                    group.type_param_bounds.len()
                );
                (key.clone(), group.clone())
            })
            .collect()
    }

    /// 注入跨模块的方法重载候选（#464 / 4.9.10 D-1）：
    /// 键是方法身份，注入只是把**别的单元**的候选组按各自路径落表——
    /// 与自有候选不会撞键（同名类型分属两单元也各有路径），无需作用域裁剪。
    pub fn inject_method_overloads(
        &mut self,
        table: Vec<(DefPath, MethodOverloadCandidates)>,
    ) {
        for (key, group) in table {
            self.append_overload_group(key, group);
        }
    }

    /// 把一组候选**同序展开**进候选表——候选表**唯一**的写入点。
    ///
    /// 声明期登记（[Self::add_method_overload_with_params]）与跨单元注入
    /// （[Self::inject_method_overloads]）都经此处落表：顺序/配对规则只有一份，
    /// 两处各写一套「push candidate、push param_names」正是配对分叉的入口（禁令三）。
    /// 落表前校验两向量等长（debug 构建响亮失败）。
    fn append_overload_group(
        &mut self,
        key: DefPath,
        group: MethodOverloadCandidates,
    ) {
        let MethodOverloadCandidates {
            candidates,
            param_names,
            targets,
            type_param_bounds,
        } = group;
        debug_assert_eq!(
            candidates.len(),
            param_names.len(),
            "落表候选组必须等长（键 {}：候选 {} / 形参名 {}）",
            key.project(),
            candidates.len(),
            param_names.len()
        );
        debug_assert_eq!(
            candidates.len(),
            targets.len(),
            "候选组 targets 必须等长（键 {}：候选 {} / targets {}）",
            key.project(),
            candidates.len(),
            targets.len()
        );
        debug_assert_eq!(
            candidates.len(),
            type_param_bounds.len(),
            "候选组 type_param_bounds 必须等长（键 {}：候选 {} / bounds {}）",
            key.project(),
            candidates.len(),
            type_param_bounds.len()
        );
        let entry = self.method_overloads.entry(key.clone()).or_default();
        entry.candidates.extend(candidates);
        entry.param_names.extend(param_names);
        entry.targets.extend(targets);
        entry.type_param_bounds.extend(type_param_bounds);
        debug_assert_eq!(
            entry.candidates.len(),
            entry.targets.len(),
            "候选组合并后 targets 必须等长（键 {}）",
            key.project()
        );
        debug_assert_eq!(
            entry.candidates.len(),
            entry.type_param_bounds.len(),
            "候选组合并后 type_param_bounds 必须等长（键 {}）",
            key.project()
        );
    }

    /// RFC-011b: 查方法重载候选（键是方法身份）
    pub fn get_method_overloads(
        &self,
        key: &DefPath,
    ) -> Option<&Vec<MonoType>> {
        self.method_overloads
            .get(key)
            .map(|group| &group.candidates)
    }

    /// 方法身份 → 候选组（决议点要候选签名 + 声明期形参名**同序**读）
    pub fn overload_group(
        &self,
        key: &DefPath,
    ) -> Option<&MethodOverloadCandidates> {
        self.method_overloads.get(key)
    }

    /// RFC-010: 写名是否为已判定的和类型（写名经唯一解析点）。
    pub fn is_sum_type(
        &self,
        name: &str,
    ) -> bool {
        self.has_sum_type(name)
    }

    /// RFC-011b: 登记接口实现（完全同参的重复条目去重）
    pub fn add_interface_impl(
        &mut self,
        interface_name: &str,
        entry: InterfaceImplEntry,
    ) {
        let list = self
            .interface_impl_registry
            .entry(interface_name.to_string())
            .or_default();
        if !list
            .iter()
            .any(|e| e.impl_type == entry.impl_type && e.args == entry.args)
        {
            list.push(entry);
        }
    }

    /// 添加变量绑定
    pub fn add_var(
        &mut self,
        name: String,
        poly: PolyType,
    ) {
        self.vars.insert(name, poly);
    }

    /// 添加函数绑定（支持方法绑定）
    ///
    /// 统一处理 Binding 的注册：
    /// - 如果 `type_name` 存在，则为方法绑定，同时注册到 vars 和 method_bindings
    /// - 否则仅注册到 vars
    ///
    /// 这确保了 Binding 被正确转换为 MonoType::Fn 并注册到环境
    pub fn add_fn_binding(
        &mut self,
        name: &str,
        type_name: Option<&str>,
        fn_type: MonoType,
    ) {
        // 注册到 vars
        self.vars
            .insert(name.to_string(), PolyType::mono(fn_type.clone()));

        // 如果有 type_name，注册为方法绑定
        if let Some(ty) = type_name {
            self.add_method_binding(ty, name, fn_type);
        }
    }

    /// 获取变量类型
    pub fn get_var(
        &self,
        name: &str,
    ) -> Option<&PolyType> {
        self.vars.get(name)
    }

    /// 获取求解器
    pub fn solver(&mut self) -> &mut TypeConstraintSolver {
        &mut self.solver
    }

    /// 添加类型定义（**唯一逐条写入口**；批量预载走 [`TypeTable::extend_from`]）。
    ///
    /// 同一次登记产生三件事实，域各不相同：类型表（键 = 身份）、写名正向映射与
    /// §7.1 派生索引（后两者由 [`TypeTable`] 与表项同笔维护）、§7.1 名字集合
    /// （写名域，供纯函数分类器问答）。调用方不直接改这些表。
    /// 表项、写名正向映射与 §7.1 派生索引三件事实由 [`TypeTable::insert`] 同笔
    /// 维护（同一对象、同一写路径）：flat（单文件/内建/幻名）不入索引，重复身份
    /// 首登记为准。
    pub fn add_type(
        &mut self,
        name: String,
        poly: PolyType,
    ) {
        self.declared_type_names.insert(name.clone());
        self.types.insert(name, poly);
    }

    /// 带显式身份的类型登记（#623）：别名（`IntList: Type = List(Int)`）没有
    /// 「体形状」可推身份，身份只能由定义点给出——否则它在**带模块的引用**
    /// （`nominal.module()` 非空）下查不到，别名在限定单元里等于不存在。
    pub fn add_type_with_identity(
        &mut self,
        name: String,
        poly: PolyType,
        identity: Nominal,
    ) {
        self.declared_type_names.insert(name.clone());
        self.types.insert_with_identity(name, identity, poly);
    }

    /// 获取类型定义（写名入口：内部经 [`Self::resolve_written`] 取键）
    pub fn get_type(
        &self,
        name: &str,
    ) -> Option<&PolyType> {
        self.types.get(name)
    }

    /// 写名 → 类型身份：**sema 内唯一解析点**。
    ///
    /// 判据唯一实现在**类型层**自由函数 `resolve_written_in`（本函数经
    /// [`TypeTable::resolve_written`] 转调，L3 的 `written_identity` 也转调同一函数）：
    /// 导入面登记过的写名 ⇒ 它的身份，否则 `Nominal::flat(写名)`；不从名字串
    /// 反解模块（类型身份 / SPEC §2.5）。
    pub fn resolve_written(
        &self,
        written: &str,
    ) -> Option<Nominal> {
        self.types.resolve_written(written)
    }

    /// §7.1 派生索引（身份 → 首个本地键）；与表项同源、同一写路径。
    pub fn type_identity_index(&self) -> &HashMap<Nominal, String> {
        self.types.index()
    }

    /// 写名正向映射（写名 → 身份）；与表项、身份索引同在一个 [`TypeTable`] 中，
    /// 由同一写路径（[`TypeTable::insert`] / [`TypeTable::extend_from`]）维护。
    /// 消费者按写名取身份只读这张表：索引只留首个写名，别名的第二个写名
    /// 在索引里没有条目（读索引会落空后错误回退）。
    pub fn type_identity_by_local_key(&self) -> &HashMap<String, Nominal> {
        self.types.identities()
    }

    /// 名义类型 → 本地表键（身份→本地键；平路径裸名即键）。
    ///
    /// 带模块身份未登记 = 查不到（不回落裸名：同名不同模块正是裸名重合面）。
    pub fn local_type_key<'a>(
        &'a self,
        nominal: &'a Nominal,
    ) -> Option<&'a str> {
        if nominal.module().is_empty() {
            return Some(nominal.bare());
        }
        self.types.index().get(nominal).map(String::as_str)
    }

    /// 名义类型 → `env.types` 表项（L3-1b 消费入口）。
    pub fn get_type_by_nominal(
        &self,
        nominal: &Nominal,
    ) -> Option<&PolyType> {
        self.types.get_by_identity(nominal)
    }

    /// 写名 → 和类型变体表（写名经唯一解析点）。
    pub fn sum_type(
        &self,
        written: &str,
    ) -> Option<&Vec<SumVariantDef>> {
        self.types
            .resolve_written(written)
            .and_then(|identity| self.sum_types.get(&identity))
    }

    /// 写名是否登记为已判定的和类型（等价于 [`Self::sum_type`] 命中）。
    pub fn has_sum_type(
        &self,
        written: &str,
    ) -> bool {
        self.sum_type(written).is_some()
    }

    /// 登记和类型变体表（写名 → 身份 → 表项；唯一写入口）。
    pub fn add_sum_type(
        &mut self,
        written: String,
        variants: Vec<SumVariantDef>,
    ) {
        let key = self
            .resolve_written(&written)
            .expect("已声明类型的写名必须是合法裸名");
        self.sum_types.insert(key, variants);
    }

    /// 名义类型 → 和类型变体表（键即身份，直接命中）。
    pub fn sum_type_by_nominal(
        &self,
        nominal: &Nominal,
    ) -> Option<&Vec<SumVariantDef>> {
        self.sum_types.get(nominal)
    }

    /// 名义类型 → 泛型类型定义模板（同一本地键口径）。
    pub fn generic_type_def_by_nominal(
        &self,
        nominal: &Nominal,
    ) -> Option<&GenericTypeDef> {
        self.generic_type_defs.get(nominal)
    }

    /// 写名 → 记录模型（写名经唯一解析点）。
    pub fn record_model(
        &self,
        written: &str,
    ) -> Option<&crate::frontend::core::sema::record_model::RecordModel> {
        self.types
            .resolve_written(written)
            .and_then(|identity| self.record_models.get(&identity))
    }

    /// 登记记录模型（写名 → 身份 → 表项；唯一写入口）。
    pub fn add_record_model(
        &mut self,
        written: &str,
        model: crate::frontend::core::sema::record_model::RecordModel,
    ) {
        let key = self
            .resolve_written(written)
            .expect("已声明类型的写名必须是合法裸名");
        self.record_models.insert(key, model);
    }

    /// 名义类型 → 记录模型（键即身份，直接命中）。
    pub fn record_model_by_nominal(
        &self,
        nominal: &Nominal,
    ) -> Option<&crate::frontend::core::sema::record_model::RecordModel> {
        self.record_models.get(nominal)
    }

    /// 写出类型名 → 类型身份（导入面唯一解析；未声明名返回 None）。
    pub fn type_identity(
        &self,
        written: &str,
    ) -> Option<Nominal> {
        self.import_face
            .type_identity(super::import_face::WrittenTypeName::from_ast(written))
    }

    /// 语义解析 base：是类型还是值（issue #180 F 组）。
    /// 不靠语法形式 / 大小写——查类型表（类型空间）与变量表（类型值空间）。
    pub fn resolve_base_kind(
        &self,
        name: &str,
    ) -> BaseKind {
        if self.types.contains_written(name) {
            BaseKind::TypeSpace
        } else if self.vars.contains_key(name) {
            BaseKind::ValueSpace
        } else {
            BaseKind::Unknown
        }
    }

    /// 添加泛型类型定义模板
    ///
    /// 记录泛型类型构造器的模板信息，用于后续的类型实例化展开。
    pub fn add_generic_type_def(
        &mut self,
        name: String,
        def: GenericTypeDef,
    ) {
        // 键 = 身份（与类型表、身份索引三笔同源）：定义体自带模块化名义头时用
        // 它自己（**注解实例化**的来源，类型身份）；否则回写名解析——平坦名回退也由
        // 那唯一一处规则（resolve_written）决定，这里不再写第二份 flat 回退。
        let key = identity_from_poly(&def.poly)
            .or_else(|| self.resolve_written(&name))
            .expect("泛型类型定义的写名必须是合法裸名");
        self.generic_type_defs.insert(key, def);
    }

    /// 写名 → 泛型模板（写名经唯一解析点；标量表与模板表同一身份口径）。
    pub fn generic_def(
        &self,
        written: &str,
    ) -> Option<&GenericTypeDef> {
        self.types
            .resolve_written(written)
            .and_then(|key| self.generic_type_defs.get(&key))
    }

    /// 写名 → 泛型模板（可变；声明期归一化 body 用）。
    pub fn generic_def_mut(
        &mut self,
        written: &str,
    ) -> Option<&mut GenericTypeDef> {
        let key = self.types.resolve_written(written)?;
        self.generic_type_defs.get_mut(&key)
    }

    /// 写名是否登记为泛型构造器（等价于 `generic_def(w).is_some()`）。
    pub fn has_generic_def(
        &self,
        written: &str,
    ) -> bool {
        self.generic_def(written).is_some()
    }

    /// 实例化泛型类型（静态方法，StatementChecker 也可调用）
    ///
    /// Layer 1: 类型匹配 — 验证 const 参数类型与 const_binders 的类型声明匹配
    /// Layer 2: 值约束求值 — 求值约束表达式（const 泛型约束）
    pub fn instantiate_generic_type(
        def: &GenericTypeDef,
        args: &[MonoType],
    ) -> Result<InstantiatedGeneric, crate::util::diagnostic::Diagnostic> {
        use crate::util::diagnostic::ErrorCodeDefinition;

        // 3.4.1：不可求值 const 约束事实（Unproven 臂收集，随结果上达）
        let mut unevaluable_constraints: Vec<String> = Vec::new();

        let type_arg_count = def.type_param_names.len();
        let const_arg_count = def.poly.const_binders.len();

        if args.len() != type_arg_count + const_arg_count {
            return Err(ErrorCodeDefinition::argument_count_mismatch(
                "generic type",
                type_arg_count + const_arg_count,
                args.len(),
            )
            .build());
        }

        let type_args = &args[..type_arg_count];
        let const_args = &args[type_arg_count..];

        // 实例化：类型体是 Struct 时走类型层的 `instantiate_struct`（type 段 + const 段同序、
        // 第 4 步 ctor-head 重绑已下沉到 `apply_params`）；其余形态（如和类型的 Generic 模板）
        // 仍走按名替换——它们没有字段表可代入。
        let body = match &def.poly.body {
            crate::frontend::core::types::MonoType::Struct(s) if !s.body.params.is_empty() => {
                // 声明期已装配形参表（S4 装配单例）⇒ 直接按 args 实例化：
                // `instantiate_struct` 用 `Arc::clone(&s.body)`，所以实例与 `def.poly.body`
                // **共用同一份定义体**（`Arc::ptr_eq` 可核）——不再每调用造一份字段表。
                crate::frontend::core::types::MonoType::Struct(
                    crate::frontend::core::types::mono::instantiate_struct(s, args),
                )
            }
            // 未装配形参表的 Struct（如运算符接口骨架里预置的模板）没有字段表可代入，
            // 沿用按名替换，避免退化成「不代入」。
            other => Self::replace_type_params(other, &def.type_param_names, type_args),
        };

        // const 验证（Layer 1 + Layer 2）
        if !const_args.is_empty() {
            // Layer 1: 类型匹配
            crate::frontend::core::sema::inference::bounds::validate_const_args(
                &def.poly.const_binders,
                const_args,
            )?;

            // Layer 2: 值约束求值
            let checker = crate::frontend::core::sema::inference::bounds::BoundsChecker::new();
            let result = checker.check_const_bounds(&def.poly.const_binders, const_args);
            match result {
                Ok(()) => {}
                Err(ProofFailure::Disproved(_)) => {
                    let var_info = def
                        .poly
                        .const_binders
                        .iter()
                        .zip(const_args.iter())
                        .filter_map(|(b, a)| {
                            if let crate::frontend::core::types::MonoType::Literal {
                                value, ..
                            } = a
                            {
                                Some(format!("{} = {}", b.name, value))
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    // #322 M3：走注册表快捷方法（i18n 模板渲染）
                    return Err(ErrorCodeDefinition::const_constraint_failed(&var_info).build());
                }
                Err(ProofFailure::Unproven { reason, .. }) => {
                    // 约束无法求值不再静默——事实上达，由调用方
                    // 发射 W1063（Warning，不阻断：实参非编译期常量 ≠ 程序错误，
                    // 但「约束保护失效」必须让用户知情——此前这里是全仓零登记的
                    // silent pass）。
                    use crate::frontend::core::sema::proof::verdict::UnprovenReason;
                    let desc = match &reason {
                        UnprovenReason::Symbolic(s) => s.clone(),
                        other => format!("{other:?}"),
                    };
                    unevaluable_constraints.push(desc);
                }
            }
        }

        Ok(InstantiatedGeneric {
            ty: Self::resolve_type_refs(&body),
            unevaluable_constraints,
        })
    }

    /// 按名称查找并实例化泛型类型（TypeEnvironment 便捷方法）
    pub fn instantiate_generic_type_by_name(
        &self,
        name: &str,
        args: &[MonoType],
    ) -> Result<InstantiatedGeneric, crate::util::diagnostic::Diagnostic> {
        let def = self.generic_def(name).ok_or_else(|| {
            crate::util::diagnostic::ErrorCodeDefinition::unknown_type(name).build()
        })?;
        Self::instantiate_generic_type(def, args)
    }

    /// 替换类型参数：将 TypeRef(param_name) 替换为具体的类型实参
    ///
    /// 两步合成（复审轮 1 F2）：先做 TypeRef 结构遍历，再对结果按
    /// 「构造器参数名 → 实参构造器名」改名——头部改名只有共享实现
    /// `types::substitute::substitute_ctor_heads` 一处，本函数不再内联。
    pub(crate) fn replace_type_params(
        ty: &MonoType,
        param_names: &[String],
        args: &[MonoType],
    ) -> MonoType {
        // 构造器变量（高阶类型参数）在**应用头部**：`F(A)` 的 F 绑定实参表
        // 对应位的真实构造器名（`Vec` / `Box`），不是普通类型实参的同位替换。
        let head_map = crate::frontend::core::types::substitute::ctor_head_map(param_names, args);
        let walked = Self::replace_type_params_walk(ty, param_names, args);
        crate::frontend::core::types::substitute::substitute_ctor_heads(&walked, &head_map)
    }

    /// `replace_type_params` 的结构遍历体：只替换 TypeRef 参数位，
    /// 头部改名由调用方交给共享实现 `substitute_ctor_heads`（F2）。
    fn replace_type_params_walk(
        ty: &MonoType,
        param_names: &[String],
        args: &[MonoType],
    ) -> MonoType {
        match ty {
            MonoType::TypeRef(name) => {
                // Check if this TypeRef is a type parameter name
                if let Some(pos) = param_names.iter().position(|p| p == name) {
                    if let Some(replacement) = args.get(pos) {
                        return replacement.clone();
                    }
                }
                ty.clone()
            }
            MonoType::Struct(s) => MonoType::Struct(
                crate::frontend::core::types::substitute::rewrite_struct_fields(s, &mut |t| {
                    Self::replace_type_params_walk(t, param_names, args)
                }),
            ),
            MonoType::Fn {
                params,
                return_type,
            } => {
                let new_params: Vec<MonoType> = params
                    .iter()
                    .map(|p| Self::replace_type_params_walk(p, param_names, args))
                    .collect();
                let new_ret = Self::replace_type_params_walk(return_type, param_names, args);
                MonoType::Fn {
                    params: new_params,
                    return_type: Box::new(new_ret),
                }
            }
            MonoType::Generic { name, args } if name == "Range" && args.len() == 1 => {
                let new_elem = Self::replace_type_params_walk(&args[0], param_names, args);
                MonoType::Generic {
                    name: Nominal::flat(AsRef::<str>::as_ref(&("Range")))
                        .expect("type name must be bare and non-empty"),
                    args: vec![new_elem],
                }
            }
            MonoType::Generic {
                name,
                args: generic_args,
            } => {
                let new_args = generic_args
                    .iter()
                    .map(|a| Self::replace_type_params_walk(a, param_names, args))
                    .collect();
                MonoType::Generic {
                    name: name.clone(),
                    args: new_args,
                }
            }
            // RFC-011a §3：impl 签名 = 接口签名经 Self↦具体类型替换——替换必须
            // 结构递归。此前 Ref 落入兜底原样克隆，接口 `speak: (self: &Self)` 与
            // impl `(self: &Dog)` 比较时 expected 侧内层仍是不变元 → E1099 误报。
            MonoType::Ref { mutable, inner } => MonoType::Ref {
                mutable: *mutable,
                inner: Box::new(Self::replace_type_params_walk(inner, param_names, args)),
            },
            _ => ty.clone(),
        }
    }

    /// 解析 TypeRef 中的内置类型名
    /// TypeRef("Int") → Int(64), TypeRef("Float") → Float(64), 等等。
    fn resolve_type_refs(ty: &MonoType) -> MonoType {
        match ty {
            MonoType::TypeRef(name) => {
                MonoType::from_builtin_name(name.bare()).unwrap_or_else(|| ty.clone())
            }
            MonoType::Struct(s) => MonoType::Struct(
                crate::frontend::core::types::substitute::rewrite_struct_fields(s, &mut |t| {
                    Self::resolve_type_refs(t)
                }),
            ),
            MonoType::Generic { name, args } => {
                let new_args = args.iter().map(Self::resolve_type_refs).collect();
                MonoType::Generic {
                    name: name.clone(),
                    args: new_args,
                }
            }
            MonoType::Fn {
                params,
                return_type,
            } => MonoType::Fn {
                params: params.iter().map(Self::resolve_type_refs).collect(),
                return_type: Box::new(Self::resolve_type_refs(return_type)),
            },
            _ => ty.clone(),
        }
    }

    /// 添加方法绑定（键由 [Self::resolve_method_key] 定身份）
    ///
    /// 例如 `Point.distance = distance` 在 `lib` 单元里落成
    /// `lib.Point.distance` → fn_type；无身份（D-7 歧义名）时不落表。
    pub fn add_method_binding(
        &mut self,
        type_name: &str,
        method_name: &str,
        fn_type: MonoType,
    ) {
        let Some(key) = self.resolve_method_key(type_name, method_name) else {
            return;
        };
        self.method_bindings.insert(key, fn_type);
    }

    /// 获取方法绑定（键与 [Self::add_method_binding] 同一解析入口）
    pub fn get_method_binding(
        &self,
        type_name: &str,
        method_name: &str,
    ) -> Option<&MonoType> {
        let key = self.resolve_method_key(type_name, method_name)?;
        self.method_bindings.get(&key)
    }

    // ============ Trait 相关方法 ============

    /// 添加 Trait 定义
    pub fn add_trait(
        &mut self,
        definition: crate::frontend::core::types::TraitDefinition,
    ) {
        self.trait_table.add_trait(definition);
    }

    /// 获取 Trait 定义
    pub fn get_trait(
        &self,
        name: &str,
    ) -> Option<&crate::frontend::core::types::TraitDefinition> {
        self.trait_table.get_trait(name)
    }

    /// 检查 Trait 是否已定义
    pub fn has_trait(
        &self,
        name: &str,
    ) -> bool {
        self.trait_table.has_trait(name)
    }

    /// 类型名在本环境里是否可解析（#371/#372）。
    ///
    /// **这是「合法类型名」的唯一真相源。** 此前不存在这样一个查询，各消费点
    /// 各自判断（有查 `types`、有查 `generic_type_defs`、有查 `trait_table`），
    /// 而 `MonoType::from(ast::Type)` 对 `Type::Name` 干脆不查——直接包成
    /// `TypeRef(name)`。后果是形参/字段里的错拼类型名静默变成一个「合法类型」，
    /// 该参数上的类型检查随之全部失效（任意实参都能传）。
    ///
    /// 允许集（按来源）：
    /// - **内置名**：`Int`/`String`/... —— `from_builtin_name`
    /// - **编译器级顶类型**：`Any` —— 与 `Void`/`Never` 同族，solver 特判，不需声明
    /// - **已登记类型**：`types`（本地类型定义 + `use` 导入的类型）
    /// - **泛型构造器**：`generic_type_defs`（`Vec`/`Array` + 用户泛型类型）
    /// - **接口/特质**：`trait_table`（存在类型位置，RFC-011a）
    /// - **std 导出类型**：`module_registry` 里标记为 `Type` 的导出
    ///   （`Error`/`File`/`Iterator`... —— 它们由 Rust 侧 `export!` 宏登记，
    ///   不进 `types`；此前完全无人可查，却能隐式通过）
    ///
    /// 注意：**不含**泛型参数名（`T`/`Self`）与编译期值参数名——那些是声明处
    /// 绑定的局部名字，由调用方（`TypeNameScope`）先行剔除后再查询。
    pub fn resolves_type_name(
        &self,
        name: &str,
    ) -> bool {
        if MonoType::from_builtin_name(name).is_some() {
            return true;
        }
        // `Any` 是编译器级顶类型：`from_builtin_name` 不含它，solver 直接特判
        // （`solver.rs` 的 `(TypeRef(n), _) if n == "Any" => Ok(())`）。
        // `Self` 是语言关键字：在类型体/接口方法签名里指当前类型，
        // 由接口实例化阶段替换（RFC-011a），同样没有也不可能有声明。
        if name == "Any" || name == "Self" {
            return true;
        }
        // RFC-027 §6.9：`Terminates` 是**内置谓词**，与 `Int`、`Never` 同属核心原语
        // （内建名，不是关键字）——它把一个测度绑定到一段计算上声明该计算终止。
        // 与 `Never` 同样不需也不可能存在源码声明；语义（测度与义务）由
        // `resolve_type_annotation` 与终止检查层消费（RFC-027a）。
        if crate::frontend::core::sema::is_builtin_predicate_name(name) {
            return true;
        }
        // 编译器级容器/引用类型：这些名字在类型位置由编译器直接识别
        // （`mono.rs` 的 `is_vec`/`is_arc`/`is_weak`/`is_range` 等谓词、
        // `type_name()` 的专门臂），不需要也不存在源码声明。
        // 注意：它们只在**类型位置**成立；值位置的构造器另有限制
        // （见 `is_builtin_generic_type_name`，那里只放 `Vec`/`Array`）。
        if Self::is_compiler_container_type(name) {
            return true;
        }
        if self.types.contains_written(name) || self.has_generic_def(name) {
            return true;
        }
        if self.has_trait(name) {
            return true;
        }
        // 限定写名由 ImportFace 经命名空间表还原（own / ownership → std.ownership）
        // 并核对目标模块的类型面（含声明元数的原生不透明类型头）；原始别名文本
        // 不充当模块身份，旧平名 std.weak.Weak 也不能借限定写法冒充 ownership。
        if name.contains('.') {
            return self
                .import_face
                .type_identity(
                    crate::frontend::core::sema::import_face::WrittenTypeName::from_ast(name),
                )
                .is_some();
        }
        // std 导出类型：`Error`/`File`/`Native`/`Weak`/`Arc` 等由 Rust 侧登记，
        // 只活在模块注册表里。逐个 std 子模块查同名 Type 导出。
        self.std_export_type_name(name)
    }

    /// 写出限定路径是否指向已导入命名空间模块的普通值导出（函数/常量）。
    /// 仅供类型位歧义表达式区分合法依赖调用与错拼类型名。
    pub fn is_qualified_value_reference(
        &self,
        written: &str,
    ) -> bool {
        self.import_face.is_qualified_value_reference(written)
    }

    /// 写出限定路径的前缀是否落在已导入/可见的命名空间模块上。
    pub fn is_known_namespace_path(
        &self,
        written: &str,
    ) -> bool {
        self.import_face.is_known_namespace_path(written)
    }

    /// 限定原生不透明类型声明的类型参数个数。未知或非原生类型返回 None。
    /// 先经 ImportFace 还原限定写名，再读取归属模块的权威声明表。
    pub fn native_type_arity(
        &self,
        name: &str,
    ) -> Option<usize> {
        let identity = self.import_face.type_identity(
            crate::frontend::core::sema::import_face::WrittenTypeName::from_ast(name),
        )?;
        self.module_registry
            .get(identity.module())?
            .native_type_arities
            .get(identity.bare())
            .copied()
    }

    /// 编译器直接识别的容器/引用类型名（类型位置合法，无源码声明）。
    ///
    /// 与 `mono.rs` 的 `is_vec`/`is_arc`/`is_weak`/`is_range` 等谓词同源——
    /// 那些谓词按名字判定，本表列出同一批名字，供名字解析查询。
    /// 新增此类内置容器时**两处都要改**（谓词 + 本表）。
    fn is_compiler_container_type(name: &str) -> bool {
        matches!(
            name,
            "Vec"
                | "Array"
                | "List"
                | "Dict"
                | "Tuple"
                | "Option"
                | "Result"
                | "Range"
                | "Bytes"
                | "Set"
                | "Arc"
                | "Weak"
        )
    }

    /// 名字是否是某个 std 子模块导出的**类型**（`ExportKind::Type`）。
    ///
    /// 兜底顺序上放在最后：它要遍历子模块，比前几项的表查询贵，
    /// 而绝大多数名字在前面就命中了。
    fn std_export_type_name(
        &self,
        name: &str,
    ) -> bool {
        use crate::frontend::module::ExportKind;
        self.module_registry
            .std_submodule_names()
            .iter()
            .any(|sub| {
                let path = DefPath::item("std", sub).project();
                self.module_registry
                    .get(&path)
                    .and_then(|m| m.get_export(name))
                    .is_some_and(|e| matches!(e.kind, ExportKind::Type))
            })
    }

    /// 添加 Trait 实现
    ///
    /// 返回 `true` 表示新插入，`false` 表示已存在（冲突）
    pub fn add_trait_impl(
        &mut self,
        impl_: crate::frontend::core::types::TraitImplementation,
    ) -> bool {
        self.trait_table.add_impl(impl_)
    }

    /// 检查类型是否实现了 Trait
    pub fn has_trait_impl(
        &self,
        trait_name: &str,
        for_type: &str,
    ) -> bool {
        self.trait_table.has_impl(trait_name, for_type)
    }

    /// 获取 Trait 实现
    pub fn get_trait_impl(
        &self,
        trait_name: &str,
        for_type: &str,
    ) -> Option<&crate::frontend::core::types::TraitImplementation> {
        self.trait_table.get_impl(trait_name, for_type)
    }

    /// 注册 native 函数签名（宿主嵌入 / 手注 FFI 路径）。
    ///
    /// 入参是**签名串**——与 stdlib 导出注册（`add_native_function_types`）同源：
    /// 同一个串既解析出函数类型，又经 `signature::export_signature_param_info`
    /// 灌装「形参名 + 必需下限」表。命名实参的按名绑定、未知名/重复命名判定、
    /// 「可选位允许缺席」都只从那张表取（`arg_binding::bind_args_to_params` 是判据
    /// 唯一实现），本函数**不得**自己解析形参名。
    ///
    /// 此前该 API 收 `MonoType`、只灌签名表：经它注册的宿主原生函数上命名实参
    /// 既不入槽也不报错（#456，语义修正分流 C 类静默不动作）。零在仓调用者，故同步改签名；
    /// 只拿得到 `MonoType` 的调用方应在自己那侧解析出签名串后再走本 API。
    ///
    /// 键与 `native_signatures` 完全一致（同一 `name`）——两张表必须同键，
    /// 否则消费者按同一个名字查两张表会得到一半事实。
    pub fn add_native_signature(
        &mut self,
        name: &str,
        signature: &str,
    ) -> crate::util::diagnostic::Result<()> {
        let fn_ty = crate::frontend::core::sema::signature::parse_signature(signature, self)?;
        self.native_signatures.insert(name.to_string(), fn_ty);
        if let Some((names, required_min)) =
            crate::frontend::core::sema::signature::export_signature_param_info(signature)
        {
            self.native_param_names.insert(
                name.to_string(),
                ExportParamInfo {
                    names,
                    required_min,
                },
            );
        }
        Ok(())
    }

    /// 获取 native 函数签名
    pub fn get_native_signature(
        &self,
        name: &str,
    ) -> Option<&MonoType> {
        self.native_signatures.get(name)
    }

    /// 检查是否是已注册的 native 函数
    pub fn is_native_function(
        &self,
        name: &str,
    ) -> bool {
        self.native_signatures.contains_key(name)
    }

    /// 注册 const 函数
    /// 用于值依赖类型的编译期求值
    pub fn add_const_function(
        &mut self,
        name: String,
        func: ConstFunction,
    ) {
        self.const_functions.insert(name, func);
    }

    /// 获取 const 函数
    pub fn get_const_function(
        &self,
        name: &str,
    ) -> Option<&ConstFunction> {
        self.const_functions.get(name)
    }

    /// 检查是否是 const 函数
    pub fn is_const_function(
        &self,
        name: &str,
    ) -> bool {
        self.const_functions.contains_key(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::core::types::mono::{Shape, StructBody};
    use std::sync::Arc;

    /// 造一个带模块化顶层身份的 PolyType（Struct{m.name = item(module, name)}）。
    fn struct_poly(
        module: &str,
        name: &str,
    ) -> PolyType {
        PolyType::mono(MonoType::Struct(
            crate::frontend::core::types::StructType::new(
                Nominal::item(module, name).expect("identity must be valid"),
                Vec::new(),
                Arc::new(StructBody::new(
                    Vec::new(),
                    Vec::new(),
                    HashMap::new(),
                    Vec::new(),
                )),
                Shape::Synthetic,
            ),
        ))
    }

    #[test]
    fn test_type_identity_index_and_entry_share_one_write_path() {
        // Arrange：类型表是唯一登记面（索引已移入表内，没有可旁路的第二条写路径）
        let mut env = TypeEnvironment::default();
        let identity = Nominal::item("m", "Bypass").expect("identity must be valid");
        let poly = struct_poly("m", "Bypass");
        // Act：表内插入
        env.types.insert("Bypass".to_string(), poly);
        // Assert：表项与派生索引同笔生成（不存在「表项进了表、索引没跟上」的中间态）
        assert!(
            env.types.get_by_identity(&identity).is_some(),
            "entry must be keyed by the declared identity"
        );
        assert_eq!(
            env.type_identity_index().get(&identity),
            Some(&"Bypass".to_string()),
            "derived identity index must be written on the same path as the entry"
        );
    }

    #[test]
    fn test_type_identity_index_first_registration_wins() {
        // Arrange：同一身份用两个本地键登记，另加一条 flat（无模块）定义
        let mut env = TypeEnvironment::default();
        env.add_type("First".to_string(), struct_poly("m", "T"));
        env.add_type("Second".to_string(), struct_poly("m", "T"));
        env.add_type(
            "Flat".to_string(),
            PolyType::mono(MonoType::Struct(
                crate::frontend::core::types::StructType::new(
                    Nominal::flat("Flat").expect("flat identity must be valid"),
                    Vec::new(),
                    Arc::new(StructBody::new(
                        Vec::new(),
                        Vec::new(),
                        HashMap::new(),
                        Vec::new(),
                    )),
                    Shape::Synthetic,
                ),
            )),
        );
        // Act
        let identity = Nominal::item("m", "T").expect("identity must be valid");
        let local = env.type_identity_index().get(&identity);
        // Assert：重复身份首登记为准；flat 定义不入索引；两个本地键都可查 types
        assert_eq!(
            local,
            Some(&"First".to_string()),
            "duplicate identity must keep the first registration"
        );
        assert_eq!(
            env.type_identity_index().len(),
            1,
            "flat definitions must not enter the identity index"
        );
        assert!(
            env.get_type("Second").is_some() && env.get_type("Flat").is_some(),
            "both local keys must remain queryable in env.types"
        );
    }

    #[test]
    fn test_type_identity_forward_map_registers_alias_and_definition_keys() {
        // Arrange：同一身份 m.T 用别名 TempB 与定义名 Temp 双登记
        let mut env = TypeEnvironment::default();
        env.add_type("Temp".to_string(), struct_poly("m", "T"));
        env.add_type("TempB".to_string(), struct_poly("m", "T"));

        // Act
        let identity = Nominal::item("m", "T").expect("identity must be valid");
        let forward = env.type_identity_by_local_key();

        // Assert：两个写名都解析到同一身份（索引只留首个，第二键不落空）
        assert_eq!(
            forward.get("Temp"),
            Some(&identity),
            "definition-name key must resolve to its identity"
        );
        assert_eq!(
            forward.get("TempB"),
            Some(&identity),
            "alias key must resolve to the same identity (second key must not miss)"
        );
        assert_eq!(
            env.type_identity_index().get(&identity),
            Some(&"Temp".to_string()),
            "identity index keeps the first-written local key"
        );
    }

    #[test]
    fn test_type_identity_forward_map_excludes_flat_and_first_registration_wins() {
        // Arrange：flat（无模块）定义 + 同一本地键重复登记（第二次换了身份）
        let mut env = TypeEnvironment::default();
        env.add_type(
            "Local".to_string(),
            PolyType::mono(MonoType::Struct(
                crate::frontend::core::types::StructType::new(
                    Nominal::flat("Local").expect("flat identity must be valid"),
                    Vec::new(),
                    Arc::new(StructBody::new(
                        Vec::new(),
                        Vec::new(),
                        HashMap::new(),
                        Vec::new(),
                    )),
                    Shape::Synthetic,
                ),
            )),
        );
        env.add_type("Temp".to_string(), struct_poly("a", "T"));
        env.add_type("Temp".to_string(), struct_poly("b", "T"));

        // Act
        let forward = env.type_identity_by_local_key();
        let first = Nominal::item("a", "T").expect("a.T");
        let second = Nominal::item("b", "T").expect("b.T");

        // Assert：flat 不进正向表（合法回退平路径）；同一写名首登记为准
        assert!(
            !forward.contains_key("Local"),
            "flat definitions are not identities and must not enter the forward map"
        );
        assert_eq!(
            forward.get("Temp"),
            Some(&first),
            "same local key keeps the first registration (identity b.T must not overwrite)"
        );
        assert_ne!(
            forward.get("Temp"),
            Some(&second),
            "second registration of the same local key must not win"
        );
    }
}
