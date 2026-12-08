//! 前端类型到依赖核心的迁移接口（A-05）
//!
//! 迁移期纪律（RFC-011c §5.10）：语义只有 core 一套，HM/MonoType 是 elaboration 与
//! 降级表示；同一批声明只走一条路径。能落到核心的子集走 [Route::Core]，其余显式登记为
//! [Route::Legacy] 并保留理由；验证相关声明必须 core（[MigrationLedger::require_core]）。
//!
//! - DepFn 激活为 Π：参数按声明顺序成为 Π 的绑定；依赖只经 Refined 的谓词表达。
//! - HM 的 PolyType 泛化变成隐式 Π（类型参数与 const 参数都隐式）。
//! - Refined 的谓词由 [PredicateLowering] 编译；未接入谓词编译器时保持 legacy。
//! - MonoType 的结构/枚举/函数/泛型应用直接落到记录、族应用与 Π。

use std::collections::BTreeMap;
use std::fmt;

use crate::frontend::core::types::const_data::ConstExpr;
use crate::frontend::core::types::mono::{DepParam, MonoType, PolyType};
use crate::frontend::core::types::var::TypeVar;
use crate::middle::dep_core::prelude::{float_type, int_type};
use crate::middle::dep_core::signature::Signature;
use crate::middle::dep_core::term::{Binder, ConstId, FieldType, Term};

/// 迁移失败。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MigrateError {
    /// 该类型不在核心可表达的子集里；可显式登记 legacy。
    UnsupportedType { detail: String },
    /// 声明级迁移失败（如 const 参数带约束）。
    UnsupportedDeclaration { name: String, reason: String },
    /// 核心签名的前导缺少被引用的常量。
    MissingConstant { name: String },
    /// 同一声明被登记了两条路径。
    RouteConflict { name: String },
    /// 验证相关声明不能走 legacy。
    VerificationMustBeCore { name: String },
}

impl fmt::Display for MigrateError {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        match self {
            MigrateError::UnsupportedType { detail } => write!(
                f,
                "类型无法迁移到核心：{}（规则：迁移期未 core 化的声明走 legacy 并显式登记；修法：接入谓词编译器或登记 legacy）",
                detail
            ),
            MigrateError::UnsupportedDeclaration { name, reason } => write!(
                f,
                "声明 {} 无法迁移到核心：{}（规则：同一批声明只走一条路径；修法：登记 legacy 或补核心表示）",
                name, reason
            ),
            MigrateError::MissingConstant { name } => write!(
                f,
                "核心签名缺少常量 {}（规则：迁移目标必须已登记前导；修法：先装 core_prelude 或登记同名常量）",
                name
            ),
            MigrateError::RouteConflict { name } => write!(
                f,
                "声明 {} 已登记了另一条迁移路径（规则：同一批声明只走一条路径；修法：统一登记）",
                name
            ),
            MigrateError::VerificationMustBeCore { name } => write!(
                f,
                "验证相关声明 {} 必须 core 化（规则：verification 声明不得走 legacy；修法：补核心表示）",
                name
            ),
        }
    }
}

impl std::error::Error for MigrateError {}

/// 声明的迁移路径。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Route {
    /// 已落到核心。
    Core,
    /// 保留在旧路径，显式登记。
    Legacy,
}

/// 迁移分类账：一个声明一条路径。
#[derive(Clone, Default, Debug)]
pub struct MigrationLedger {
    routes: BTreeMap<String, Route>,
    reasons: BTreeMap<String, String>,
}

impl MigrationLedger {
    /// 空账本。
    pub fn new() -> Self {
        MigrationLedger::default()
    }

    /// 登记为已 core 化。
    pub fn record_core(
        &mut self,
        name: impl Into<String>,
    ) -> Result<(), MigrateError> {
        self.record(name.into(), Route::Core, None)
    }

    /// 登记为 legacy，并记录理由。
    pub fn record_legacy(
        &mut self,
        name: impl Into<String>,
        reason: impl Into<String>,
    ) -> Result<(), MigrateError> {
        self.record(name.into(), Route::Legacy, Some(reason.into()))
    }

    fn record(
        &mut self,
        name: String,
        route: Route,
        reason: Option<String>,
    ) -> Result<(), MigrateError> {
        if let Some(existing) = self.routes.get(&name) {
            if *existing != route {
                return Err(MigrateError::RouteConflict { name });
            }
        }
        self.routes.insert(name.clone(), route);
        if let Some(reason) = reason {
            self.reasons.insert(name, reason);
        }
        Ok(())
    }

    /// 查询声明的路径。
    pub fn route(
        &self,
        name: &str,
    ) -> Option<Route> {
        self.routes.get(name).copied()
    }

    /// legacy 理由。
    pub fn legacy_reason(
        &self,
        name: &str,
    ) -> Option<&str> {
        self.reasons.get(name).map(String::as_str)
    }

    /// 验证相关声明必须 core。
    pub fn require_core(
        &self,
        name: &str,
    ) -> Result<(), MigrateError> {
        match self.routes.get(name) {
            Some(Route::Core) => Ok(()),
            _ => Err(MigrateError::VerificationMustBeCore {
                name: name.to_string(),
            }),
        }
    }

    /// 已 core 化的声明数。
    pub fn core_count(&self) -> usize {
        self.routes
            .values()
            .filter(|route| **route == Route::Core)
            .count()
    }

    /// legacy 声明数。
    pub fn legacy_count(&self) -> usize {
        self.routes
            .values()
            .filter(|route| **route == Route::Legacy)
            .count()
    }
}

/// 精化类型谓词的编译接口。
///
/// parameters 是前序参数名（按声明序）；返回项的上下文是
/// 外层 outer_depth 个绑定 + 前序参数 + 当前被约束的值（最内层绑定 Var(0)）。
/// 谓词只应引用前序参数与当前值；外层绑定对实现者不透明。
pub trait PredicateLowering {
    /// 把约束表达式 lowered 成核心命题。
    fn lower_predicate(
        &mut self,
        constraint: &ConstExpr,
        parameters: &[String],
        outer_depth: usize,
    ) -> Result<Term, MigrateError>;
}

/// 未接入谓词编译器：精化类型保持 legacy。
pub struct NoPredicates;

impl PredicateLowering for NoPredicates {
    fn lower_predicate(
        &mut self,
        _constraint: &ConstExpr,
        _parameters: &[String],
        _outer_depth: usize,
    ) -> Result<Term, MigrateError> {
        Err(MigrateError::UnsupportedType {
            detail: "精化类型的谓词未接入编译器（Refined 的约束需要 P1/P2 的谓词编译）".to_string(),
        })
    }
}

#[derive(Clone, Copy, Debug)]
enum ScopeBinder {
    Type(TypeVar),
    Const,
}

/// 前端类型 → 核心项的 lowerer。
pub struct Lowerer<'signature, 'predicates> {
    signature: &'signature Signature,
    predicates: &'predicates mut dyn PredicateLowering,
}

impl<'signature, 'predicates> Lowerer<'signature, 'predicates> {
    /// 构造 lowerer。
    pub fn new(
        signature: &'signature Signature,
        predicates: &'predicates mut dyn PredicateLowering,
    ) -> Self {
        Lowerer {
            signature,
            predicates,
        }
    }

    /// 单态类型（无外层类型变量）。
    pub fn lower_type(
        &mut self,
        ty: &MonoType,
    ) -> Result<Term, MigrateError> {
        self.lower_at(ty, &[], 0)
    }

    /// HM 类型方案：泛化变量变成隐式 Π。
    pub fn lower_poly_type(
        &mut self,
        poly: &PolyType,
    ) -> Result<Term, MigrateError> {
        let mut binders: Vec<ScopeBinder> = Vec::new();
        for variable in &poly.type_binders {
            binders.push(ScopeBinder::Type(*variable));
        }
        for _ in &poly.const_binders {
            binders.push(ScopeBinder::Const);
        }
        let mut body = self.lower_at(&poly.body, &binders, 0)?;
        for binder in poly.const_binders.iter().rev() {
            if !binder.constraints.is_empty() {
                return Err(MigrateError::UnsupportedDeclaration {
                    name: binder.name.clone(),
                    reason: "const 参数带值约束，核心 v1 只接受无约束参数".to_string(),
                });
            }
            let domain = const_kind_type(&binder.kind)?;
            body = Term::pi(
                Binder::named(&binder.name).with_implicit(true),
                domain,
                body,
            );
        }
        for variable in poly.type_binders.iter().rev() {
            body = Term::pi(
                Binder::named(format!("t{}", variable.index())).with_implicit(true),
                Term::sort(0),
                body,
            );
        }
        Ok(body)
    }

    /// DepFn 激活：参数按声明顺序成为 Π 的绑定。
    pub fn lower_dep_fn(
        &mut self,
        params: &[DepParam],
        return_type: &MonoType,
    ) -> Result<Term, MigrateError> {
        self.lower_dep_fn_at(params, return_type, &[], 0)
    }

    fn lower_dep_fn_at(
        &mut self,
        params: &[DepParam],
        return_type: &MonoType,
        binders: &[ScopeBinder],
        depth: usize,
    ) -> Result<Term, MigrateError> {
        let names: Vec<String> = params
            .iter()
            .map(|parameter| parameter.name.clone())
            .collect();
        let mut result = self.lower_at(return_type, binders, depth + names.len())?;
        for (index, parameter) in params.iter().enumerate().rev() {
            let domain =
                self.lower_parameter(&parameter.ty, binders, depth + index, &names[..index])?;
            result = Term::pi(Binder::named(&parameter.name), domain, result);
        }
        Ok(result)
    }

    fn lower_parameter(
        &mut self,
        ty: &MonoType,
        binders: &[ScopeBinder],
        depth: usize,
        parameters: &[String],
    ) -> Result<Term, MigrateError> {
        match ty {
            MonoType::Refined { base, constraint } => {
                let base = self.lower_at(base, binders, depth)?;
                let outer_depth = depth.saturating_sub(parameters.len());
                let proposition =
                    self.predicates
                        .lower_predicate(constraint, parameters, outer_depth)?;
                Ok(Term::record_type(vec![
                    FieldType::new("value", base),
                    FieldType::new("proof", proposition),
                ]))
            }
            other => self.lower_at(other, binders, depth),
        }
    }

    fn lower_at(
        &mut self,
        ty: &MonoType,
        binders: &[ScopeBinder],
        depth: usize,
    ) -> Result<Term, MigrateError> {
        match ty {
            MonoType::Never => self.constant("Never"),
            MonoType::Void => self.constant("Void"),
            MonoType::Bool => self.constant("Bool"),
            MonoType::Char => self.constant("Char"),
            MonoType::Int(width) => {
                self.constant("Int")?;
                Ok(int_type(*width as u64))
            }
            MonoType::Float(width) => {
                self.constant("Float")?;
                Ok(float_type(*width as u64))
            }
            MonoType::Struct(structure) => {
                let fields = structure.instantiated_fields();
                let mut lowered = Vec::with_capacity(fields.len());
                for (index, field) in fields.iter().enumerate() {
                    lowered.push(FieldType::new(
                        field.name.clone(),
                        self.lower_at(&field.ty, binders, depth + index)?,
                    ));
                }
                Ok(Term::record_type(lowered))
            }
            MonoType::Enum(enumeration) => self.constant(enumeration.name.bare()),
            MonoType::Fn {
                params,
                return_type,
            } => {
                let mut result = self.lower_at(return_type, binders, depth + params.len())?;
                for (index, param) in params.iter().enumerate().rev() {
                    let domain = self.lower_at(param, binders, depth + index)?;
                    result = Term::pi(Binder::anonymous(), domain, result);
                }
                Ok(result)
            }
            MonoType::Generic { name, args } => {
                let mut lowered = Vec::with_capacity(args.len());
                for argument in args {
                    lowered.push(self.lower_at(argument, binders, depth)?);
                }
                Ok(Term::apps(self.constant(name.bare())?, lowered))
            }
            MonoType::TypeRef(name) => self.constant(name.bare()),
            MonoType::TypeVar(variable) => {
                let Some(position) = binders.iter().position(
                    |binder| matches!(binder, ScopeBinder::Type(found) if found == variable),
                ) else {
                    return Err(MigrateError::UnsupportedType {
                        detail: format!("类型变量 {} 不在当前泛化作用域里", variable),
                    });
                };
                let index = binders.len() - 1 - position + depth;
                Ok(Term::var(index as u32))
            }
            MonoType::MetaType {
                universe_level,
                type_params,
            } => {
                if !type_params.is_empty() {
                    return Err(MigrateError::UnsupportedType {
                        detail: "带类型参数的元类型（Type[T]）不在核心 v1 的 Type_i 里".to_string(),
                    });
                }
                let Ok(level) = universe_level.level.parse::<u32>() else {
                    return Err(MigrateError::UnsupportedType {
                        detail: format!("无法解析宇宙层 {}", universe_level.level),
                    });
                };
                Ok(Term::sort(level))
            }
            MonoType::Refined { .. } => Err(MigrateError::UnsupportedType {
                detail: "精化类型只支持作为 DepFn 的参数；其它位置请先写出 base 与谓词".to_string(),
            }),
            MonoType::Literal { name, .. } => Err(MigrateError::UnsupportedType {
                detail: format!(
                    "字面量单例类型 {} 不在核心 v1（值依赖用 Nat/Int 索引）",
                    name
                ),
            }),
            MonoType::Union(_) => Err(MigrateError::UnsupportedType {
                detail: "联合类型不在核心 v1".to_string(),
            }),
            MonoType::Intersection(_) => Err(MigrateError::UnsupportedType {
                detail: "交集类型不在核心 v1".to_string(),
            }),
            MonoType::Ref { .. } => Err(MigrateError::UnsupportedType {
                detail: "借用引用是运行期/所有权概念，不属于核心类型".to_string(),
            }),
            MonoType::AssocType { .. } => Err(MigrateError::UnsupportedType {
                detail: "关联类型访问需要先解到具体类型".to_string(),
            }),
            MonoType::LibraryRef { .. } => Err(MigrateError::UnsupportedType {
                detail: "LibraryRef 是编译期值，不属于核心类型".to_string(),
            }),
            MonoType::ExternRef { .. } => Err(MigrateError::UnsupportedType {
                detail: "ExternRef 是 FFI 绑定描述，不属于核心类型".to_string(),
            }),
            MonoType::DepFn {
                params,
                return_type,
            } => self.lower_dep_fn_at(params, return_type, binders, depth),
        }
    }

    fn constant(
        &self,
        name: &str,
    ) -> Result<Term, MigrateError> {
        let id = ConstId::new(name);
        if self.signature.const_type(&id).is_none() {
            return Err(MigrateError::MissingConstant {
                name: name.to_string(),
            });
        }
        Ok(Term::constant(name))
    }

    /// 迁移一个声明：成功落 core 并登记；不可表达则登记 legacy。
    pub fn migrate_type(
        &mut self,
        name: &str,
        ty: &MonoType,
        ledger: &mut MigrationLedger,
    ) -> Result<Option<Term>, MigrateError> {
        match self.lower_type(ty) {
            Ok(term) => {
                ledger.record_core(name)?;
                Ok(Some(term))
            }
            Err(
                error @ (MigrateError::UnsupportedType { .. }
                | MigrateError::UnsupportedDeclaration { .. }),
            ) => {
                ledger.record_legacy(name, error.to_string())?;
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}

fn const_kind_type(kind: &crate::frontend::core::types::ConstKind) -> Result<Term, MigrateError> {
    match kind {
        crate::frontend::core::types::ConstKind::Int(width) => {
            Ok(int_type(width.map_or(64, |width| width as u64)))
        }
        crate::frontend::core::types::ConstKind::Bool => Ok(Term::constant("Bool")),
        crate::frontend::core::types::ConstKind::Float(width) => {
            Ok(float_type(width.map_or(64, |width| width as u64)))
        }
    }
}
