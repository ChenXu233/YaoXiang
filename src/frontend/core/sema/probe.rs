//! 类型环境探针的 L3 实现（RFC-039 P6 6.4 / 03 §5.4）。
//!
//! parser（L2）只持有判定的**接口**（`parser::probe::TypeEnvProbe`），本模块给出
//! 以类型环境为权威来源的**实现**：运算符接口表（约束名）、内置谓词判定、内置名
//! 解析表（`MonoType::from_builtin_name`）。依赖方向是 L3 → L2（读 L2 的接口定义），
//! 不是 L2 → L3。
//!
//! 本模块同时是**内置谓词名的单一判定口**：`Terminates` 是语言内置谓词
//! （RFC-027 §6.9，无源码声明），此前在类型检查的多处被逐点硬编码字符串比较；
//! 现在一律经 [`is_builtin_predicate_name`]。
//!
//! 同理，**可作 const 泛型参数的类型名**表（[`CONST_PARAM_TYPES`]）的唯一权威也在
//! 本模块（WBS 6.6.9 从 AST 模块移回，6.7.1a 起该模块是顶层 `ast/`）：parser 只经
//! [`TypeEnvProbe::is_const_param_type`](crate::frontend::core::parser::probe::TypeEnvProbe)
//! 提问，不再持有副本（`check-boundary.py` B6 归零）。
//!
//! 本模块还是**「名是不是谓词」声明级判定的判定口**（WBS 3.20.9 / #522）：
//! [`TypeLevelNamespace`] 把谓词名从检查期状态（`predicate_defs` 表 / `env.vars`）
//! 提升为声明面扫描的事实，[`predicate_decl_shape`] 是声明形态匹配的全仓单点
//! （第零遍登记与 namespace scan 共用）。

// 依赖倒置：L3 实现 L2 定义的判定接口（TypeEnvProbe），读的是接口契约而不是
// parser 的行为；方向仍是「L3 实现者 → L2 接口」，不构成 L2→L3 反向依赖。
// reason: 接口契约属数据面（同 lexer::tokens 的豁免口径），非 parser 行为
use crate::frontend::core::parser::probe::{NameKind, TypeEnvProbe};
// 数据面引用（parser::ast 豁免口径，同上）——`TypeLevelNamespace::scan` 的参数类型
use crate::ast::Module;
// #441 调用形态约束判据的数据面引用（同上豁免口径）
use crate::ast::{Expr, Type, TypeBodyItem};
use crate::frontend::core::types::const_data::ConstExpr;
use crate::frontend::core::types::eval::const_eval::convert_expr_to_const_expr;
use crate::frontend::core::types::MonoType;
use std::collections::HashSet;

/// 内置谓词名（语言级封闭集，RFC-027 §6.9）。
///
/// 目前只有 `Terminates`（终止测度）。其余谓词无源码声明就不是谓词——
/// 用户声明的「返回 `Type` 的函数」由类型环境另行判定，不进本表。
pub const BUILTIN_PREDICATES: &[&str] = &["Terminates"];

/// 该名字是否为**内置谓词**（无源码声明的语言内置谓词）。
pub fn is_builtin_predicate_name(name: &str) -> bool {
    BUILTIN_PREDICATES.contains(&name)
}

/// 可作 **const 泛型参数**的类型名（`(N: Int)` 的 `Int`）。
///
/// 语义 = 「内置名表（`MonoType::from_builtin_name`）里可被 const 参数接受的**子集**」。
/// 本表是 L3 的**唯一权威**（WBS 6.6.9 从 AST 模块移回此处，现为顶层 `ast/`）：parser（L2）只经
/// `TypeEnvProbe::is_const_param_type` 提问，不再持有副本。
///
/// 6.4 删掉了 10 个旧拼写（`I8` / `I16` / `I32` / `I64` / `U8` / `U16` / `U32` /
/// `U64` / `F32` / `F64`）：它们是 6.1 已删除的实现内拼写，留在表里会产生**无法 lower**
/// 的 const 参数名（Uint 族在 `MonoType` 里没有变体，位宽缩写也不是内置名）。
/// 规范名（`Int8` …）不进本表——它们自始不在 const 参数的可接受集合里，加入会拓宽
/// 泛型参数登记，属行为变更（`tools/type-tables` 的 T2 表 B 逐名对账守住这一点）。
pub const CONST_PARAM_TYPES: &[&str] = &["Int", "Bool", "Float", "Char", "String"];

/// 该名字是否可作 **const 泛型参数**的类型名（窄入口，探针与 T2 对账共用）。
///
/// 只做表成员判定：**不**在这里再叠「是不是内置名」的二次过滤——表里混进非内置名
/// 必须由对账用例/T2 报红，而不是被静默滤掉。
pub fn is_const_param_type_name(name: &str) -> bool {
    CONST_PARAM_TYPES.contains(&name)
}

/// 该名字是否为**约束名**（运算符接口，见 `operator_interfaces::SPECS`）。
///
/// 窄入口：调用方（parser 的探针实现、IR 生成的约束形参判定）只问「是不是
/// 约束名」，不直接摸运算符接口表——表是 RFC-011b 的内部表示，不是对外判据。
pub fn is_constraint_name(name: &str) -> bool {
    super::operator_interfaces::spec(name).is_some()
}

/// 该名字能否作 **trait 约束名**（`T: Add` / `T: Draw`）的完整判据：已登记的
/// trait ∪ 运算符接口名（RFC-011b）。
///
/// 调用点只提供「已登记 trait」的查表闭包——各层持有不同的表对象（L3 的
/// `TypeEnvironment` 与 `StatementChecker.trait_table`、L4 的 `trait_table`），
/// 这半条判据本就该由本层注入；但运算符接口那半条只有本函数一个入口：约束名
/// 不得绕过窄入口直接摸 `operator_interfaces::SPECS`（RFC-011b 的表是内部表示）。
pub fn is_trait_bound_name(
    name: &str,
    is_trait: impl Fn(&str) -> bool,
) -> bool {
    is_trait(name) || is_constraint_name(name)
}

/// 谓词声明的形态识别产物——**声明形态匹配的全仓单点**
/// （WBS 3.20.9 / #522：第零遍 `collect_predicate_defs` 与
/// [`TypeLevelNamespace::scan`] 共用，shape matching 不许有第二份）。
///
/// 两种声明形态（与第零遍登记判据同源）：
/// - `TypeDefinition`：`= { x > 0 }` 被解析成类型体，约束在
///   `Type::Struct` 的 `TypeBodyItem::Expr(Type::ConstExpr)` 里（主形态）
/// - `Assign`：函数体形态，注解为 `Type::Fn` 且返回 `Type`（`MetaType`
///   与 `Name { "Type" }` 两拼写同义）
pub(crate) struct PredicateDeclShape<'a> {
    /// 被绑定的谓词名（`TypeDefinition` 的类型名 / `Assign` 的左值名）。
    pub name: &'a str,
    /// 声明注解（形参从 `Type::Fn` 链拍平；第零遍登记用，scan 不消费）。
    pub type_annotation: Option<&'a crate::ast::Type>,
    /// 约束体（常量表达式形态；第零遍登记用，scan 不消费）。
    pub constraint: crate::frontend::core::types::const_data::ConstExpr,
}

/// 识别单条语句是不是**谓词声明**，是则给出其形态产物。
///
/// 只做形态匹配、无环境副作用；第零遍在此之上叠加「仅单参数形态登记」
/// 的收窄（`PredicateResolver::try_resolve` 的阶段 1 模型），scan 则对
/// 全部命中形态收名——收窄差异是刻意的，见 `collect_predicate_defs`。
pub(crate) fn predicate_decl_shape(stmt: &crate::ast::Stmt) -> Option<PredicateDeclShape<'_>> {
    use crate::ast::{Expr, StmtKind, Type, TypeBodyItem};
    use crate::frontend::core::types::eval::const_eval::convert_expr_to_const_expr;

    match &stmt.kind {
        StmtKind::TypeDefinition {
            name,
            type_annotation,
            definition,
            ..
        } => {
            let Type::Struct { body } = definition else {
                return None;
            };
            // 内核形态（现状判据逐字保留）：第一个 `Expr(ConstExpr)` 项；
            // 存在但转换失败 = 整体不登记（不换项重试，避免「挑后面一项」
            // 的静默语义漂移）。
            let expr = body.iter().find_map(|item| match item {
                TypeBodyItem::Expr(Type::ConstExpr(e)) => Some(e.as_ref()),
                _ => None,
            });
            let c = match expr {
                Some(expr) => convert_expr_to_const_expr(expr)?,
                // #441 调用形态：纯断言体里的 `Expr(Generic)` 项——
                // `{ check_nn(x) }` 形（RFC-027 §1 的 `{ 断言 }` 体，头是
                // 用户函数调用）。转换失败同样整体不登记：普通泛型 /
                // 别名应用语义不变（探针 p18/p19 实证其应用本就不走谓词）。
                None => generic_call_constraint(body)?,
            };
            Some(PredicateDeclShape {
                name,
                type_annotation: type_annotation.as_ref(),
                constraint: c,
            })
        }
        StmtKind::Assign {
            target,
            type_annotation: fn_annotation,
            value: Some(v),
            ..
        } => {
            let Some(Type::Fn { return_type, .. }) = fn_annotation else {
                return None;
            };
            let Expr::Var(name, _) = target.as_ref() else {
                return None;
            };
            // 返回 Type 才是谓词（`MetaType` 与 `Name{Type}` 两形态同义）
            let returns_type = matches!(return_type.as_ref(), Type::MetaType { .. })
                || matches!(return_type.as_ref(), Type::Name { name: n, .. } if n == "Type");
            if !returns_type {
                return None;
            }
            let body = super::checker::extract_fn_body(Some(v.as_ref()))?;
            let expr = body.stmts.iter().find_map(|s| match &s.kind {
                StmtKind::Expr(e) => Some(e.as_ref()),
                StmtKind::Return(Some(e)) => Some(e.as_ref()),
                _ => None,
            })?;
            let c = convert_expr_to_const_expr(expr)
                // #441 调用形态：体即调用（`(x) => check_nn(x)` 形）——与
                // TypeDefinition 形态的 `{ check_nn(x) }` 同一约束通道、同一
                // 命运（#524 导入面注释已预期 Assign 形态 def 并入模板面）。
                // 头为裸名的调用才转换；实参仍走常量判据，不放宽。
                .or_else(|| call_expr_to_const_expr(expr))?;
            Some(PredicateDeclShape {
                name,
                type_annotation: fn_annotation.as_ref(),
                constraint: c,
            })
        }
        _ => None,
    }
}

/// 类型体**约束项**判据（#441；模板面 [`predicate_decl_shape`] 与 proof-fn
/// 登记面 `add_type_definition` 共用——判据单源，不各写一份）：
///
/// - `Expr(ConstExpr)`：内核形态（既有判据，行为不变）。
/// - `Expr(Generic)`：调用形态（`{ check_nn(x) }`）——只在**纯断言体**
///   （全部项都是表达式项，无 Field 项）成立。带字段的记录体是 RFC-027
///   §14 依赖记录形态，其 `Assert(N > 0)` 项走记录义务面，不得被谓词
///   登记劫持（`Wrap: (N: Int) -> Type = { v: Int, Assert(N > 0) }` 的
///   `Wrap(3)` 注解修前修后都必须走记录构造面）。
pub(crate) fn is_constraint_body_item(
    item: &TypeBodyItem,
    body: &[TypeBodyItem],
) -> bool {
    match item {
        TypeBodyItem::Expr(Type::ConstExpr(_)) => true,
        TypeBodyItem::Expr(Type::Generic { .. }) => {
            body.iter().all(|i| matches!(i, TypeBodyItem::Expr(_)))
        }
        _ => false,
    }
}

/// 纯断言体里的**调用形态约束**（#441）：取第一个可转换为
/// `ConstExpr::Call` 的 `Expr(Generic)` 项；体非纯断言体（含 Field 项）或
/// 不可转换 → `None`（整体不登记，普通泛型语义不变）。
fn generic_call_constraint(body: &[TypeBodyItem]) -> Option<ConstExpr> {
    let assertion_only = body
        .iter()
        .all(|item| matches!(item, TypeBodyItem::Expr(_)));
    if !assertion_only {
        return None;
    }
    body.iter().find_map(|item| match item {
        TypeBodyItem::Expr(ty) => generic_type_to_const_expr(ty),
        _ => None,
    })
}

/// `Type::Generic{…}` → `ConstExpr::Call`（#441 调用形态约束项）。
///
/// 实参转换：`ConstExpr` 项走 [`convert_expr_to_const_expr`]；`Name` 项是
/// 形参名占位（`check_nn(x)` 的 `x`——与实参代入的 `NamedVar` 约定同源，
/// `PredicateResolver::mono_type_to_const_expr` 同款）；嵌套 `Generic` 递归
/// 为嵌套调用；其余形态（元组/指针等）不可转换 → `None`。头必须是泛型应用
/// 名——本函数无环境可查（声明形态匹配不触环境），路径调用不在此列。
fn generic_type_to_const_expr(ty: &Type) -> Option<ConstExpr> {
    let Type::Generic { name, args, .. } = ty else {
        return None;
    };
    if args.is_empty() {
        return None;
    }
    let converted = args
        .iter()
        .map(|arg| match arg {
            Type::ConstExpr(e) => convert_expr_to_const_expr(e),
            Type::Name { name, .. } => Some(ConstExpr::NamedVar(name.clone())),
            Type::Generic { .. } => generic_type_to_const_expr(arg),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some(ConstExpr::Call {
        func: name.clone(),
        args: converted,
    })
}

/// `Expr::Call{ func: Var(name), args }` → `ConstExpr::Call`（#441 Assign
/// 形态调用体）。实参仍走 [`convert_expr_to_const_expr`] 常量判据——不放宽
/// （字面量/变量/运算可转，嵌套调用递归，其余不可转）。
fn call_expr_to_const_expr(expr: &Expr) -> Option<ConstExpr> {
    let Expr::Call { func, args, .. } = expr else {
        return None;
    };
    let Expr::Var(fname, _) = func.as_ref() else {
        return None;
    };
    let converted = args
        .iter()
        .map(|arg| match arg {
            Expr::Call { .. } => call_expr_to_const_expr(arg),
            _ => convert_expr_to_const_expr(arg),
        })
        .collect::<Option<Vec<_>>>()?;
    Some(ConstExpr::Call {
        func: fname.clone(),
        args: converted,
    })
}

/// 类型级命名空间——「名是不是谓词」的**声明级事实**
/// （WBS 3.20.9 / #522：判据从检查期状态提升到声明面）。
///
/// #522 的病灶：`collect_signatures`（Registry 阶段）不执行第零遍
/// `collect_predicate_defs` 且导入未并，检查期三臂判定（内置名 /
/// `predicate_defs` 表 / `env.vars` 的 MetaType 返回）对谓词判假 ⇒
/// 谓词应用实参位被误计 const 用途 ⇒ E1012 假拒绝。修复 = 判据改为
/// 对全部可见单元做**声明面扫描**的并集，任何阶段、任何调用形态都
/// 同源可见（过包含方向安全：scan 全集只会多认谓词名，多认的后果是
/// 「该排除时排除」，不会把类型引用误排除）。
///
/// 由 [`TypeLevelNamespace::scan`] 构造；`TypeChecker` 在
/// `check_module` / `check_module_collect_all` / `collect_signatures`
/// 入口经显式参数注入（无默认空集的静默路径——漏接即编译错误）。
#[derive(Clone, Debug, Default)]
pub struct TypeLevelNamespace {
    /// 内置谓词名 ∪ 各单元谓词声明名的并集。
    pub predicates: HashSet<String>,
}

/// `TypeLevelNamespace` 本身就是**一个探针**：它在
/// [`SemanticProbe`] 的问答之上叠加「本单元声明面的谓词名」——`Eq(n, N)` 这类
/// 用户声明的谓词，静态探针答不出（不是内置名），于是谓词应用实参位被误计成
/// 类型引用（RFC-027a 的反向错误：真值参数被当编译期值参数）。D62 起「名是不是
/// 谓词」的判定统一走这里：判据源就是 namespace 的声明面扫描，不另建名字表。
impl TypeEnvProbe for TypeLevelNamespace {
    fn is_constraint(
        &self,
        name: &str,
    ) -> bool {
        is_constraint_name(name)
    }

    fn is_predicate(
        &self,
        name: &str,
    ) -> bool {
        self.predicates.contains(name)
    }

    /// 定种：谓词声明面优先（与 `ParserState::kind_of` 同序——本单元已声明的
    /// 谓词优先，其余交静态探针）。
    fn kind_of(
        &self,
        name: &str,
    ) -> NameKind {
        if self.predicates.contains(name) {
            NameKind::Predicate
        } else {
            SemanticProbe.kind_of(name)
        }
    }

    fn is_const_param_type(
        &self,
        name: &str,
    ) -> bool {
        is_const_param_type_name(name)
    }
}

impl TypeLevelNamespace {
    /// 扫描全部可见单元的谓词声明名，与内置谓词名并成命名空间。
    ///
    /// 纯函数：只读 AST，不触环境。多单元调用方（多文件项目 / Registry
    /// 面）传全部单元；单文件入口传自身模块。
    pub fn scan<'a>(units: impl IntoIterator<Item = &'a Module>) -> Self {
        let mut predicates: HashSet<String> = BUILTIN_PREDICATES
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        for module in units {
            for stmt in &module.items {
                if let Some(decl) = predicate_decl_shape(stmt) {
                    predicates.insert(decl.name.to_string());
                }
            }
        }
        Self { predicates }
    }

    /// 单单元便捷形态（= `scan(std::iter::once(module))`）。
    pub fn scan_one(module: &Module) -> Self {
        Self::scan(std::iter::once(module))
    }
}

/// 以类型环境为权威来源的探针（L3 实现）。
///
/// IR 生成、语义 token 收集等需要「名字定种」的生产路径传它；parser 的单元
/// 测试传 `parser::probe::NullProbe`。
pub struct SemanticProbe;

impl TypeEnvProbe for SemanticProbe {
    fn is_constraint(
        &self,
        name: &str,
    ) -> bool {
        is_constraint_name(name)
    }

    fn is_predicate(
        &self,
        name: &str,
    ) -> bool {
        is_builtin_predicate_name(name)
    }

    fn kind_of(
        &self,
        name: &str,
    ) -> NameKind {
        if MonoType::from_builtin_name(name).is_some() {
            NameKind::Builtin
        } else if is_constraint_name(name) {
            NameKind::Constraint
        } else if is_builtin_predicate_name(name) {
            NameKind::Predicate
        } else {
            NameKind::UserType
        }
    }

    /// const 参数可接受的类型名：本实现是这张表的唯一权威（见 [`CONST_PARAM_TYPES`]）。
    fn is_const_param_type(
        &self,
        name: &str,
    ) -> bool {
        is_const_param_type_name(name)
    }
}
