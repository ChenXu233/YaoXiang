//! 普通函数的有限执行证据（RFC-011 §2.4、RFC-027 §7、§12.3）。
//! 定义侧按已解析的方法身份合成可观察步骤。没有结构证明或原生声明的调用
//! 不产生契约；消费者只读取导出的证明，不能从可调用签名推断终止性。
//! 无捕获的局部函数值与闭包只在调用点展开其结构步骤；捕获或无法静态解析的调用不产证。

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
use crate::util::span::Span;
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
                    .map(|_| CallContract::new(name, &method.signature, trace.steps));
            }
        }
    }
}

#[derive(Default)]
struct CallTrace {
    stack: HashSet<String>,
    steps: Vec<CallStep>,
}

/// 表达式求值结果的结构事实：只有标量或无捕获函数值；未知形态在调用方返回 None。
#[derive(Clone)]
enum ExprValue<'a> {
    Scalar,
    Callable(Box<Callable<'a>>),
}

#[derive(Clone)]
enum Callable<'a> {
    Named {
        name: String,
        signature: Option<MonoType>,
    },
    Closure {
        params: &'a [Param],
        body: &'a Block,
        span: Span,
        signature: Option<MonoType>,
        captured_scalars: HashMap<String, MonoType>,
        captured_callables: HashMap<String, Callable<'a>>,
    },
}

struct Scope<'a> {
    scalars: HashMap<String, MonoType>,
    callables: HashMap<String, Callable<'a>>,
    outer_bound: HashSet<String>,
}

impl Scope<'_> {
    fn is_bound(
        &self,
        name: &str,
    ) -> bool {
        self.scalars.contains_key(name)
            || self.callables.contains_key(name)
            || self.outer_bound.contains(name)
    }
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

impl<'a> FunctionBodies<'a> {
    /// 调用本身也计入预算，避免空函数的扇出产生指数级展开。
    fn call(
        &self,
        name: &str,
        signature: Option<&MonoType>,
        returned: bool,
        trace: &mut CallTrace,
    ) -> Option<ExprValue<'a>> {
        if trace.stack.len() >= 64 || trace.steps.len() >= 4096 {
            return None;
        }
        let Some(definition) = self.definitions.get(name) else {
            trace
                .steps
                .push(self.effects.get_effect_spec(name)?.runtime_step.clone()?);
            return Some(ExprValue::Scalar);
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
        let returns_value = !matches!(**return_type, MonoType::Void);
        let result = self.analyze_body(
            params,
            body,
            types,
            Some(&**return_type),
            returns_value,
            returned,
            &HashMap::new(),
            &HashMap::new(),
            trace,
        )?;
        trace.stack.remove(name);
        Self::match_return_signature(result, Some(&**return_type))
    }

    #[allow(clippy::too_many_arguments)]
    fn analyze_body(
        &self,
        params: &'a [Param],
        body: &'a Block,
        param_types: &[MonoType],
        return_type: Option<&MonoType>,
        returns_value: bool,
        returned: bool,
        captured_scalars: &HashMap<String, MonoType>,
        captured_callables: &HashMap<String, Callable<'a>>,
        trace: &mut CallTrace,
    ) -> Option<ExprValue<'a>> {
        if params.len() != param_types.len() {
            return None;
        }
        let mut scope = Scope {
            scalars: captured_scalars.clone(),
            callables: captured_callables.clone(),
            outer_bound: HashSet::new(),
        };
        scope.scalars.extend(
            params
                .iter()
                .zip(param_types)
                .map(|(param, ty)| (param.name.clone(), ty.clone())),
        );
        let transfers = returned && returns_value;
        let mut result = ExprValue::Scalar;
        for (i, stmt) in body.stmts.iter().enumerate() {
            let tail = transfers && i + 1 == body.stmts.len();
            match &stmt.kind {
                StmtKind::Expr(value) => match value.as_ref() {
                    Expr::Return(Some(inner), _) => {
                        result =
                            self.expr_value(inner.as_ref(), &scope, transfers, return_type, trace)?;
                    }
                    Expr::Return(None, _) => {
                        result = ExprValue::Scalar;
                        break;
                    }
                    _ if tail => {
                        result =
                            self.expr_value(value.as_ref(), &scope, transfers, return_type, trace)?;
                    }
                    _ => match self.expr(value.as_ref(), &scope, false, trace)? {
                        ExprValue::Scalar => {}
                        ExprValue::Callable(_) => return None,
                    },
                },
                StmtKind::Return(Some(value)) => {
                    result =
                        self.expr_value(value.as_ref(), &scope, transfers, return_type, trace)?;
                }
                StmtKind::Return(None) => {
                    result = ExprValue::Scalar;
                    break;
                }
                StmtKind::Assign {
                    target,
                    type_annotation,
                    value: Some(value),
                    ..
                } => {
                    let Expr::Var(name, _) = target.as_ref() else {
                        return None;
                    };
                    if let Expr::BinOp {
                        left, right, op, ..
                    } = value.as_ref()
                    {
                        // 只能从已解析的标量原地增减证明计数更新。其他赋值可能
                        // 产生需要结算的局部所有者，不能遗漏其隐式析构调用。
                        if scope.is_bound(name.as_str())
                            || !matches!(left.as_ref(), Expr::Var(var, _) if var == name)
                        {
                            return None;
                        }
                        let Expr::Lit(Literal::Int(amount), _) = right.as_ref() else {
                            return None;
                        };
                        self.expr(value.as_ref(), &scope, false, trace)?;
                        let delta = if *op == BinOp::Add {
                            *amount
                        } else {
                            amount.checked_neg()?
                        };
                        trace.steps.push(CallStep::AdjustCounter {
                            target: name.clone(),
                            delta,
                        });
                    } else {
                        // 局部函数值：可验证无捕获且能由结构契约展开；显式函数类型标注
                        // 为 lambda 提供声明签名，避免把已由类型检查确认的标注当作未知。
                        if scope.is_bound(name.as_str()) {
                            return None;
                        }
                        let declared_signature = type_annotation
                            .as_ref()
                            .map(|ty| MonoType::from(ty.clone()));
                        let callable = self.assignment_callable(
                            value.as_ref(),
                            declared_signature.as_ref(),
                            &scope,
                            trace,
                        )?;
                        scope.callables.insert(name.clone(), callable);
                    }
                }
                _ => return None,
            }
            if crate::ast::block_diverges(std::slice::from_ref(stmt)) {
                break;
            }
        }
        Some(result)
    }

    fn expr_value(
        &self,
        expr: &'a Expr,
        scope: &Scope<'a>,
        returned: bool,
        return_type: Option<&MonoType>,
        trace: &mut CallTrace,
    ) -> Option<ExprValue<'a>> {
        if let Expr::Lambda {
            params, body, span, ..
        } = expr
        {
            let Some(MonoType::Fn { .. }) = return_type else {
                return None;
            };
            let callable = self.make_closure(
                params.as_slice(),
                body.as_ref(),
                *span,
                return_type.cloned(),
                scope,
            )?;
            return Some(ExprValue::Callable(Box::new(callable)));
        }
        let value = self.expr(expr, scope, returned, trace)?;
        match &value {
            ExprValue::Scalar => Some(value),
            ExprValue::Callable(_) => {
                if matches!(return_type, Some(MonoType::Fn { .. })) {
                    Some(value)
                } else {
                    None
                }
            }
        }
    }

    fn assignment_callable(
        &self,
        value: &'a Expr,
        declared_signature: Option<&MonoType>,
        scope: &Scope<'a>,
        trace: &mut CallTrace,
    ) -> Option<Callable<'a>> {
        match value {
            Expr::Lambda {
                params, body, span, ..
            } => self.make_closure(
                params.as_slice(),
                body.as_ref(),
                *span,
                declared_signature.cloned(),
                scope,
            ),
            Expr::Var(name, _) => {
                if let Some(callable) = scope.callables.get(name.as_str()) {
                    return Some(callable.clone());
                }
                if scope.scalars.contains_key(name.as_str())
                    || scope.outer_bound.contains(name.as_str())
                {
                    return None;
                }
                self.named_callable(name.as_str())
            }
            Expr::Call { .. } => match self.expr(value, scope, false, trace)? {
                ExprValue::Callable(callable) => Some(*callable),
                ExprValue::Scalar => None,
            },
            _ => None,
        }
    }

    fn named_callable(
        &self,
        name: &str,
    ) -> Option<Callable<'a>> {
        let signature = self
            .signatures
            .get(name)
            .map(|signature| &signature.body)
            .or_else(|| self.globals.get(name).map(|value| &value.body));
        match signature {
            Some(ty @ MonoType::Fn { .. }) => Some(Callable::Named {
                name: name.to_owned(),
                signature: Some(ty.clone()),
            }),
            _ => None,
        }
    }

    fn make_closure(
        &self,
        params: &'a [Param],
        body: &'a Block,
        span: Span,
        signature: Option<MonoType>,
        scope: &Scope<'a>,
    ) -> Option<Callable<'a>> {
        match &signature {
            Some(MonoType::Fn { params: types, .. }) => {
                if params.len() != types.len() {
                    return None;
                }
            }
            Some(_) => return None,
            None => {
                if !params.is_empty() {
                    return None;
                }
                block_returns_value(body)?;
            }
        }
        let callable = Callable::Closure {
            params,
            body,
            span,
            signature,
            captured_scalars: scope.scalars.clone(),
            captured_callables: scope.callables.clone(),
        };
        // 先在独立 trace 中验证无捕获且能由普通结构契约展开；验证步骤不计入真实证明。
        let mut dry = CallTrace::default();
        self.call_closure(&callable, params.len(), true, &mut dry)?;
        Some(callable)
    }

    fn call_callable(
        &self,
        callable: &Callable<'a>,
        arg_count: usize,
        returned: bool,
        trace: &mut CallTrace,
    ) -> Option<ExprValue<'a>> {
        match callable {
            Callable::Named { name, signature } => {
                self.call(name, signature.as_ref(), returned, trace)
            }
            Callable::Closure { .. } => self.call_closure(callable, arg_count, returned, trace),
        }
    }

    fn call_closure(
        &self,
        callable: &Callable<'a>,
        arg_count: usize,
        returned: bool,
        trace: &mut CallTrace,
    ) -> Option<ExprValue<'a>> {
        let Callable::Closure {
            params,
            body,
            span,
            signature,
            captured_scalars,
            captured_callables,
        } = callable
        else {
            return None;
        };
        if trace.stack.len() >= 64 || trace.steps.len() >= 4096 {
            return None;
        }
        let (params, body): (&'a [Param], &'a Block) = (*params, *body);
        let (param_types, returns_value, return_type) = match signature {
            Some(MonoType::Fn {
                params: types,
                return_type,
            }) => {
                if params.len() != types.len() || arg_count != params.len() {
                    return None;
                }
                (
                    types.clone(),
                    !matches!(**return_type, MonoType::Void),
                    Some(&**return_type),
                )
            }
            Some(_) => return None,
            None => {
                if !params.is_empty() || arg_count != 0 {
                    return None;
                }
                (Vec::new(), block_returns_value(body)?, None)
            }
        };
        let key = format!("<closure@{}:{}>", span.start.offset, span.end.offset);
        if !trace.stack.insert(key.clone()) {
            return None;
        }
        trace.steps.push(CallStep::Invoke("<closure>".to_owned()));
        let result = self.analyze_body(
            params,
            body,
            &param_types,
            return_type,
            returns_value,
            returned,
            captured_scalars,
            captured_callables,
            trace,
        )?;
        trace.stack.remove(&key);
        Self::match_return_signature(result, return_type)
    }

    fn match_return_signature(
        value: ExprValue<'a>,
        return_type: Option<&MonoType>,
    ) -> Option<ExprValue<'a>> {
        match value {
            ExprValue::Scalar => Some(ExprValue::Scalar),
            ExprValue::Callable(callable) => {
                if !matches!(return_type, Some(MonoType::Fn { .. })) {
                    return None;
                }
                let has_signature = match callable.as_ref() {
                    Callable::Named { signature, .. } => signature.is_some(),
                    Callable::Closure { signature, .. } => signature.is_some(),
                };
                has_signature.then_some(ExprValue::Callable(callable))
            }
        }
    }

    fn constructor_application_name(
        &self,
        func: &Expr,
    ) -> Option<String> {
        let Expr::Call {
            func: constructor,
            args: types,
            named_args,
            ..
        } = func
        else {
            return None;
        };
        let Expr::Var(name, _) = constructor.as_ref() else {
            return None;
        };
        if !self.constructors.contains(name.as_str())
            || !named_args.is_empty()
            || !types
                .iter()
                .all(|arg| matches!(arg, Expr::Var(..) | Expr::Lit(..)))
        {
            return None;
        }
        Some(name.clone())
    }

    fn value_type(
        &self,
        expr: &Expr,
        scope: &Scope<'a>,
    ) -> Option<MonoType> {
        match expr {
            Expr::Var(name, _) => {
                if let Some(ty) = scope.scalars.get(name.as_str()) {
                    Some(ty.clone())
                } else if scope.outer_bound.contains(name.as_str()) {
                    None
                } else {
                    self.globals
                        .get(name.as_str())
                        .map(|value| value.body.clone())
                }
            }
            Expr::FieldAccess { expr, field, .. } => {
                let base = self.value_type(expr, scope)?;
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
        expr: &'a Expr,
        scope: &Scope<'a>,
        returned: bool,
        trace: &mut CallTrace,
    ) -> Option<ExprValue<'a>> {
        if trace.steps.len() >= 4096 {
            return None;
        }
        match expr {
            Expr::Return(None, _) => return Some(ExprValue::Scalar),
            Expr::Return(Some(value), _) => {
                return self.expr(value.as_ref(), scope, returned, trace);
            }
            Expr::Lit(
                Literal::Bool(_) | Literal::Char(_) | Literal::Int(_) | Literal::Float(_),
                _,
            ) => trace.steps.push(CallStep::Scalar),
            Expr::Var(name, _) => {
                if let Some(callable) = scope.callables.get(name.as_str()) {
                    return Some(ExprValue::Callable(Box::new(callable.clone())));
                }
                if scope.outer_bound.contains(name.as_str()) {
                    return None;
                }
                if !scope.scalars.contains_key(name.as_str()) {
                    if let Some(callable) = self.named_callable(name.as_str()) {
                        return Some(ExprValue::Callable(Box::new(callable)));
                    }
                }
                let ty = self.value_type(expr, scope)?;
                if !ty.is_numeric() && !matches!(ty, MonoType::Bool | MonoType::Char) {
                    return None;
                }
                trace.steps.push(CallStep::Scalar);
            }
            Expr::FieldAccess { .. } => {
                let ty = self.value_type(expr, scope)?;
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
                    ) && !self.value_type(value.as_ref(), scope)?.is_numeric()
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
                    match self.expr(value, scope, false, trace)? {
                        ExprValue::Scalar => {}
                        ExprValue::Callable(_) => return None,
                    }
                }
                let mut static_constructor = None;
                let callee = match func.as_ref() {
                    Expr::Var(name, _) => {
                        if let Some(callable) = scope.callables.get(name.as_str()) {
                            Some(callable.clone())
                        } else if scope.scalars.contains_key(name.as_str())
                            || scope.outer_bound.contains(name.as_str())
                        {
                            return None;
                        } else {
                            None
                        }
                    }
                    Expr::Call { .. } => {
                        if let Some(name) = self.constructor_application_name(func.as_ref()) {
                            if scope.is_bound(name.as_str()) {
                                return None;
                            }
                            static_constructor = Some(name);
                            None
                        } else {
                            match self.expr(func.as_ref(), scope, false, trace)? {
                                ExprValue::Callable(callable) => Some(*callable),
                                ExprValue::Scalar => return None,
                            }
                        }
                    }
                    _ => None,
                };
                if let Some(callable) = callee {
                    return self.call_callable(&callable, args.len(), returned, trace);
                }
                let name = if let Some(name) = static_constructor {
                    name
                } else {
                    match func.as_ref() {
                        Expr::Var(name, _) => name.clone(),
                        Expr::FieldAccess { expr, field, .. } => {
                            let Expr::Var(base, _) = expr.as_ref() else {
                                return None;
                            };
                            if scope.is_bound(base.as_str()) {
                                return None;
                            }
                            DefPath::item(self.imports.namespace_module(base)?, field).project()
                        }
                        _ => return None,
                    }
                };
                if self.constructors.contains(name.as_str()) {
                    // 非返回构造还会触发隐式 Drop；没有该调用的证明不能算作纯构造。
                    if !returned {
                        return None;
                    }
                    trace.steps.push(CallStep::Construct(name));
                    return Some(ExprValue::Scalar);
                }
                let signature = self.signatures.get(&name).map(|p| &p.body);
                return self.call(&name, signature, returned, trace);
            }
            _ => return None,
        }
        Some(ExprValue::Scalar)
    }
}

/// 无签名闭包的返回形状：只接受显式 return 或尾表达式可确定的一支，混用或缺失即拒绝。
fn block_returns_value(block: &Block) -> Option<bool> {
    let mut value_return = false;
    let mut void_return = false;
    let mut tail_value = false;
    for (index, stmt) in block.stmts.iter().enumerate() {
        let is_last = index + 1 == block.stmts.len();
        match &stmt.kind {
            StmtKind::Return(Some(_)) => value_return = true,
            StmtKind::Return(None) => void_return = true,
            StmtKind::Expr(value) => match value.as_ref() {
                Expr::Return(Some(_), _) => value_return = true,
                Expr::Return(None, _) => void_return = true,
                _ if is_last => tail_value = true,
                _ => {}
            },
            _ => {}
        }
    }
    if value_return && void_return {
        return None;
    }
    if value_return {
        return Some(true);
    }
    if void_return {
        return Some(false);
    }
    if tail_value {
        return Some(true);
    }
    None
}
