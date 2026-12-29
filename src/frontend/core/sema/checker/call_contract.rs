//! 普通函数的有限执行证据（RFC-011 §2.4、RFC-027 §7、§12.3）。
//! 定义侧按已解析的方法身份合成可观察步骤。没有结构证明或原生声明的调用
//! 不产生契约；消费者只读取导出的证明，不能从可调用签名推断终止性。

use super::TypeChecker;
use crate::ast::{BinOp, Block, Expr, Module, Param, StmtKind};
use crate::frontend::core::lexer::tokens::Literal;
use crate::frontend::core::sema::layers::borrow_provenance::resolve_field;
use crate::frontend::core::types::eval::dependent_types::{
    CallContract, CallStep, DependentTypeEnv,
};
use crate::frontend::core::types::eval::TypeTable;
use crate::frontend::core::types::identity::DefPath;
use crate::frontend::core::types::{MonoType, PolyType};
use std::collections::{HashMap, HashSet};

impl TypeChecker {
    pub(in crate::frontend) fn finalize_callable_contracts(
        &mut self,
        module: &Module,
    ) {
        self.finalize_interface_instantiations();
        let mut methods = self.env.trait_table.resolved_methods_mut().peekable();
        if methods.peek().is_none() {
            return;
        }
        let mut definitions = HashMap::new();
        let mut constructors = HashSet::new();
        for stmt in &module.items {
            match &stmt.kind {
                StmtKind::TypeDefinition { name, .. } => {
                    constructors.insert(name.as_str());
                }
                StmtKind::Assign {
                    target,
                    value: Some(value),
                    ..
                } => {
                    let name = match target.as_ref() {
                        Expr::Var(name, _) => name,
                        _ => {
                            let Some(name) = self.method_def_ir_names.get(&stmt.plan_id) else {
                                continue;
                            };
                            name
                        }
                    };
                    if let Expr::Lambda { params, body, .. } = value.as_ref() {
                        // 重名或重载无法由裸名唯一选择，不能让后声明者覆盖证明。
                        definitions
                            .entry(name.as_str())
                            .and_modify(|entry| *entry = None)
                            .or_insert(Some((params.as_slice(), body.as_ref())));
                    }
                }
                _ => {}
            }
        }
        let functions = FunctionBodies {
            definitions,
            constructors,
            effects: &self.dependent_type_env,
            imports: &self.env.import_face,
            globals: &self.early_value_bindings,
            signatures: &self.env.vars,
            types: &self.env.types,
        };
        for method in methods {
            if let Some(name) = method.target.as_deref() {
                let mut trace = CallTrace::default();
                method.contract = functions
                    .call(name, Some(&method.signature), true, &mut trace)
                    .map(|()| CallContract::new(name, &method.signature, trace.steps));
            }
        }
    }
}

#[derive(Default)]
struct CallTrace {
    stack: HashSet<String>,
    steps: Vec<CallStep>,
}

struct FunctionBodies<'a> {
    definitions: HashMap<&'a str, Option<(&'a [Param], &'a Block)>>,
    constructors: HashSet<&'a str>,
    effects: &'a DependentTypeEnv,
    imports: &'a crate::frontend::core::sema::import_face::ImportFace,
    globals: &'a HashMap<String, PolyType>,
    signatures: &'a HashMap<String, PolyType>,
    types: &'a TypeTable,
}

impl FunctionBodies<'_> {
    /// 调用本身也计入预算，避免空函数的扇出产生指数级展开。
    fn call(
        &self,
        name: &str,
        signature: Option<&MonoType>,
        returned: bool,
        trace: &mut CallTrace,
    ) -> Option<()> {
        if trace.stack.len() >= 64 || trace.steps.len() >= 4096 {
            return None;
        }
        let Some(definition) = self.definitions.get(name) else {
            trace
                .steps
                .push(self.effects.get_effect_spec(name)?.runtime_step.clone()?);
            return Some(());
        };
        let (params, body) = (*definition)?;
        let MonoType::Fn {
            params: types,
            return_type,
        } = signature?
        else {
            return None;
        };
        if !trace.stack.insert(name.to_owned()) {
            return None;
        }
        trace.steps.push(CallStep::Invoke(name.to_owned()));
        // 泛型方法把值参数留在外层类型抽象的唯一尾 lambda 中。
        let (params, body) = match body.stmts.as_slice() {
            [stmt] => match &stmt.kind {
                StmtKind::Expr(value) => match value.as_ref() {
                    Expr::Lambda { params, body, .. } => (params.as_slice(), body.as_ref()),
                    _ => (params, body),
                },
                _ => (params, body),
            },
            _ => (params, body),
        };
        if params.len() != types.len() {
            return None;
        }
        let locals = params
            .iter()
            .zip(types)
            .map(|(p, ty)| (p.name.as_str(), ty))
            .collect();
        let transfers = returned && !matches!(**return_type, MonoType::Void);
        for (i, stmt) in body.stmts.iter().enumerate() {
            let tail = transfers && i + 1 == body.stmts.len();
            match &stmt.kind {
                StmtKind::Expr(value) => self.expr(value, &locals, tail, trace)?,
                StmtKind::Return(Some(value)) => self.expr(value, &locals, transfers, trace)?,
                StmtKind::Return(None) => break,
                StmtKind::Assign {
                    target,
                    value: Some(value),
                    ..
                } => {
                    // 只能从已解析的标量原地增减证明计数更新。其他赋值可能
                    // 产生需要结算的局部所有者，不能遗漏其隐式析构调用。
                    let Expr::Var(name, _) = target.as_ref() else {
                        return None;
                    };
                    let Expr::BinOp {
                        left, right, op, ..
                    } = value.as_ref()
                    else {
                        return None;
                    };
                    if locals.contains_key(name.as_str())
                        || !matches!(left.as_ref(), Expr::Var(var, _) if var == name)
                    {
                        return None;
                    }
                    let Expr::Lit(Literal::Int(amount), _) = right.as_ref() else {
                        return None;
                    };
                    self.expr(value, &locals, false, trace)?;
                    let delta = if *op == BinOp::Add {
                        *amount
                    } else {
                        amount.checked_neg()?
                    };
                    trace.steps.push(CallStep::AdjustCounter {
                        target: name.clone(),
                        delta,
                    });
                }
                _ => return None,
            }
            if crate::ast::block_diverges(std::slice::from_ref(stmt)) {
                break;
            }
        }
        trace.stack.remove(name);
        Some(())
    }

    fn value_type(
        &self,
        expr: &Expr,
        locals: &HashMap<&str, &MonoType>,
    ) -> Option<MonoType> {
        match expr {
            Expr::Var(name, _) => locals
                .get(name.as_str())
                .copied()
                .or_else(|| self.globals.get(name).map(|value| &value.body))
                .cloned(),
            Expr::FieldAccess { expr, field, .. } => {
                let base = self.value_type(expr, locals)?;
                let ty = match base.strip_ref() {
                    MonoType::Generic { ref name, .. } => &self.types.get_by_identity(name)?.body,
                    _ => &base,
                };
                resolve_field(ty, self.types, field).map(|(_, ty)| ty)
            }
            _ => None,
        }
    }

    fn expr(
        &self,
        expr: &Expr,
        locals: &HashMap<&str, &MonoType>,
        returned: bool,
        trace: &mut CallTrace,
    ) -> Option<()> {
        if trace.steps.len() >= 4096 {
            return None;
        }
        match expr {
            Expr::Return(None, _) => {}
            Expr::Return(Some(value), _) => self.expr(value, locals, returned, trace)?,
            Expr::Lit(
                Literal::Bool(_) | Literal::Char(_) | Literal::Int(_) | Literal::Float(_),
                _,
            ) => trace.steps.push(CallStep::Scalar),
            Expr::Var(..) | Expr::FieldAccess { .. } => {
                let ty = self.value_type(expr, locals)?;
                if !ty.is_numeric() && !matches!(ty, MonoType::Bool | MonoType::Char) {
                    return None;
                }
                trace.steps.push(CallStep::Scalar);
            }
            Expr::BinOp {
                op: BinOp::Add | BinOp::Sub,
                left,
                right,
                ..
            } => {
                for value in [left, right] {
                    if !matches!(
                        value.as_ref(),
                        Expr::Lit(Literal::Int(_) | Literal::Float(_), _)
                    ) && !self.value_type(value, locals)?.is_numeric()
                    {
                        return None;
                    }
                }
                trace.steps.push(CallStep::Arithmetic);
            }
            Expr::Call {
                func,
                args,
                named_args,
                ..
            } => {
                for value in args.iter().chain(named_args.iter().map(|(_, value)| value)) {
                    self.expr(value, locals, false, trace)?;
                }
                let name = match func.as_ref() {
                    Expr::Var(name, _) if !locals.contains_key(name.as_str()) => name.clone(),
                    Expr::Call {
                        func: constructor,
                        args: types,
                        named_args: named_types,
                        ..
                    } => {
                        let Expr::Var(name, _) = constructor.as_ref() else {
                            return None;
                        };
                        if !self.constructors.contains(name.as_str())
                            || locals.contains_key(name.as_str())
                            || !named_types.is_empty()
                            || !types
                                .iter()
                                .all(|arg| matches!(arg, Expr::Var(..) | Expr::Lit(..)))
                        {
                            return None;
                        }
                        name.clone()
                    }
                    Expr::FieldAccess { expr, field, .. } => {
                        let Expr::Var(base, _) = expr.as_ref() else {
                            return None;
                        };
                        if locals.contains_key(base.as_str()) {
                            return None;
                        }
                        DefPath::item(self.imports.namespace_module(base)?, field).project()
                    }
                    _ => return None,
                };
                if self.constructors.contains(name.as_str()) {
                    // 非返回构造还会触发隐式 Drop；没有该调用的证明不能算作纯构造。
                    if !returned {
                        return None;
                    }
                    trace.steps.push(CallStep::Construct(name));
                } else {
                    let signature = self.signatures.get(&name).map(|p| &p.body);
                    self.call(&name, signature, returned, trace)?;
                }
            }
            _ => return None,
        }
        Some(())
    }
}
