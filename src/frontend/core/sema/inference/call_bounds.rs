//! RFC-011 §2.4：用声明中的类型模板和已经绑定的实参建立跨任务能力义务。
//! 不读取单态化的候选序列：那里允许回退到按出现位置搜集变量，不能充当证明。

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::ast::{Expr, PlanId};
use crate::frontend::core::sema::task_safe::{
    check_with_bounds, is_task_safe_bound, TaskSafeVerdict,
};
use crate::frontend::core::sema::TypeEnvironment;
use crate::frontend::core::types::identity::DefPath;
use crate::frontend::core::types::{MonoType, TypeConstraintSolver};
use crate::frontend::module::FunctionTypeBounds;
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition, Result};
use crate::util::span::Span;

use super::{arg_binding, ScopeManager};

type Binding = (String, Span);
type Targets = BTreeSet<String>;
type Aliases = HashMap<Binding, Targets>;

/// 可调用别名按原绑定身份合流。每个可达目标的约束都必须满足，不能用最后遍历的分支覆盖。
pub(super) struct AliasJoin {
    entry: Aliases,
    exits: Aliases,
}

impl AliasJoin {
    pub(super) fn begin(bounds: Option<&CallBounds>) -> Self {
        Self {
            entry: bounds.map(|b| b.aliases.clone()).unwrap_or_default(),
            exits: Aliases::new(),
        }
    }

    fn merge(
        &mut self,
        aliases: Aliases,
    ) {
        for (binding, targets) in aliases {
            self.exits.entry(binding).or_default().extend(targets);
        }
    }

    pub(super) fn branch(
        &mut self,
        bounds: Option<&mut CallBounds>,
        body: &crate::ast::Block,
    ) {
        let Some(bounds) = bounds else { return };
        let exit = std::mem::replace(&mut bounds.aliases, self.entry.clone());
        if !crate::ast::block_diverges(&body.stmts) {
            self.merge(exit);
        }
    }

    pub(super) fn finish(
        mut self,
        bounds: Option<&mut CallBounds>,
        may_skip: bool,
    ) {
        let Some(bounds) = bounds else { return };
        if may_skip {
            self.merge(std::mem::take(&mut bounds.aliases));
        }
        bounds.aliases = self.exits;
    }

    /// 循环可能一次也不执行，必须保留入口约束。
    pub(super) fn finish_loop(
        mut self,
        mut bounds: Option<&mut CallBounds>,
        body: &crate::ast::Block,
    ) {
        self.branch(bounds.as_deref_mut(), body);
        self.finish(bounds, true);
    }
}

/// 来自同一声明分类的类型参数；空约束位也保留，不按类型变量编号恢复顺序。
pub(in crate::frontend::core::sema) fn lower_type_param_bounds(
    params: &[crate::ast::GenericParam],
    lower: impl Fn(&crate::ast::Type) -> MonoType,
) -> Vec<(String, Vec<MonoType>)> {
    params
        .iter()
        .filter(|p| matches!(p.kind, crate::ast::GenericParamKind::Type))
        .map(|p| (p.name.clone(), p.constraints.iter().map(&lower).collect()))
        .collect()
}

#[derive(Debug, Clone)]
struct Field {
    ty: MonoType,
    site: Span,
    closure: Option<PlanId>,
    parameters: Arc<[(String, Vec<MonoType>)]>,
}

struct CaptureFrame {
    plan_id: PlanId,
    outer: HashSet<Binding>,
    captured: HashSet<Binding>,
    parameters: Arc<[(String, Vec<MonoType>)]>,
    fields: Vec<Field>,
}

#[derive(Default)]
pub(in crate::frontend::core::sema) struct CallBounds {
    pub(in crate::frontend::core::sema) functions: HashMap<String, FunctionTypeBounds>,
    aliases: Aliases,
    closures: HashMap<Binding, PlanId>,
    frames: Vec<CaptureFrame>,
    captures: HashMap<PlanId, Vec<Field>>,
    obligations: Vec<(Span, Vec<Field>)>,
}

impl CallBounds {
    fn target(
        &self,
        expr: &Expr,
        scope: &ScopeManager,
        namespaces: Option<&HashMap<String, String>>,
    ) -> Option<Targets> {
        if self.functions.is_empty() {
            return None;
        }
        match expr {
            Expr::Var(name, _) => {
                let info = scope.get_var_info(name)?;
                if let Some(key) = self.aliases.get(&(name.clone(), info.definition_span)) {
                    return Some(key.clone());
                }
                if scope.var_in_local_scopes(name) && !info.imported {
                    return None;
                }
                self.functions
                    .contains_key(name)
                    .then(|| Targets::from([name.clone()]))
            }
            Expr::FieldAccess { expr, field, .. } => {
                let Expr::Var(alias, _) = expr.as_ref() else {
                    return None;
                };
                if scope.var_in_local_scopes(alias) && !scope.get_var_info(alias)?.imported {
                    return None;
                }
                let module = namespaces?.get(alias)?;
                let key = DefPath::item(module, field).project();
                self.functions
                    .contains_key(&key)
                    .then(|| Targets::from([key]))
            }
            _ => None,
        }
    }

    fn closure(
        &self,
        expr: &Expr,
        scope: &ScopeManager,
    ) -> Option<PlanId> {
        match expr {
            Expr::Lambda { plan_id, .. } => plan_id.is_planned().then_some(*plan_id),
            Expr::Var(name, _) => {
                let info = scope.get_var_info(name)?;
                self.closures
                    .get(&(name.clone(), info.definition_span))
                    .copied()
            }
            _ => None,
        }
    }

    pub(super) fn bind_value(
        &mut self,
        name: &str,
        at: Span,
        value: &Expr,
        mutable: bool,
        scope: &ScopeManager,
        namespaces: Option<&HashMap<String, String>>,
    ) {
        let binding = (name.to_string(), at);
        if let Some(target) = self.target(value, scope, namespaces) {
            self.aliases.insert(binding.clone(), target);
        }
        if !mutable {
            if let Some(closure) = self.closure(value, scope) {
                self.closures.insert(binding, closure);
            }
        }
    }

    /// 重赋值沿用原始定义身份；不能把上一次绑定的闭包环境移给新值。
    pub(super) fn reassign(
        &mut self,
        name: &str,
        value: &Expr,
        scope: &ScopeManager,
        namespaces: Option<&HashMap<String, String>>,
    ) {
        let Some(info) = scope.get_var_info(name) else {
            return;
        };
        let binding = (name.to_string(), info.definition_span);
        self.closures.remove(&binding);
        if let Some(target) = self.target(value, scope, namespaces) {
            self.aliases.insert(binding, target);
        } else {
            self.aliases.remove(&binding);
        }
    }

    fn parameters(&self) -> Arc<[(String, Vec<MonoType>)]> {
        self.frames
            .last()
            .map(|frame| frame.parameters.clone())
            .unwrap_or_default()
    }

    pub(super) fn enter(
        &mut self,
        plan_id: PlanId,
        scope: &ScopeManager,
        declared: Option<Vec<(String, Vec<MonoType>)>>,
    ) {
        // 箭头 lambda 的形参可能在表达式 span 之外，不能用源码区间推断自由变量。
        // 命名函数有捕获屏障，外层值不可见，不需要克隆已有局部作用域。
        let mut parameters = self.parameters();
        let outer = if let Some(declared) = declared {
            if !declared.is_empty() {
                let mut inherited = parameters.to_vec();
                inherited.extend(declared);
                parameters = inherited.into();
            }
            HashSet::new()
        } else {
            scope
                .var_bindings()
                .into_iter()
                .map(|((site, name), _)| (name, site))
                .collect()
        };
        self.frames.push(CaptureFrame {
            plan_id,
            outer,
            captured: HashSet::new(),
            parameters,
            fields: Vec::new(),
        });
    }

    pub(super) fn leave(
        &mut self,
        success: bool,
        binding: Option<(&str, Span)>,
    ) {
        let Some(CaptureFrame {
            plan_id,
            fields: captures,
            ..
        }) = self.frames.pop()
        else {
            return;
        };
        if success && plan_id.is_planned() {
            self.captures.insert(plan_id, captures);
            if let Some((name, site)) = binding {
                self.closures.insert((name.to_string(), site), plan_id);
            }
        }
    }

    /// 任务没有可供稍后调用的闭包值；其环境在创建点立即产生能力义务。
    pub(super) fn leave_task(
        &mut self,
        span: Span,
        success: bool,
        payload: Option<(Span, MonoType)>,
    ) {
        let frame = self.frames.pop().expect("paired task capture scope");
        if !success {
            return;
        }
        let mut fields = frame.fields;
        if let Some((site, ty)) = payload {
            fields.push(Field {
                site,
                ty,
                closure: None,
                parameters: frame.parameters,
            });
        }
        // 无捕获的任务是闭合环境，与无法求出泛型实参的空证据不同。
        if !fields.is_empty() {
            self.obligations.push((span, fields));
        }
    }

    /// 从两个已解析引用入口投影环境字段。按名字与定义位的绑定身份去重，
    /// 不把 lambda 内部的同名参数或局部变量当作外部捕获。
    pub(super) fn record_reference(
        &mut self,
        name: &str,
        site: Span,
        scope: &ScopeManager,
        ty: &MonoType,
        module_aliases: Option<&HashSet<String>>,
        native_signatures: &HashMap<String, MonoType>,
    ) {
        if self.frames.is_empty() {
            return;
        }
        let Some(info) = scope.get_var_info(name) else {
            return;
        };
        if info.compile_time_only {
            return;
        }
        let binding = (name.to_string(), info.definition_span);
        let global = !scope.var_in_local_scopes(name);
        // 静态命名空间和已登记的原生函数无需环境槽；同名局部绑定仍是运行时值。
        if global
            && (module_aliases.is_some_and(|aliases| aliases.contains(name))
                || (info.imported && native_signatures.get(name) == Some(ty)))
        {
            return;
        }
        for frame in &mut self.frames {
            if (global || frame.outer.contains(&binding)) && frame.captured.insert(binding.clone())
            {
                frame.fields.push(Field {
                    ty: ty.clone(),
                    site,
                    parameters: frame.parameters.clone(),
                    closure: self.closures.get(&binding).copied(),
                });
            }
        }
    }

    pub(super) fn record_call(
        &mut self,
        func: &Expr,
        scope: &ScopeManager,
        namespaces: Option<&HashMap<String, String>>,
        explicit: &[MonoType],
        positional: (&[Expr], &[MonoType]),
        named: (&[(String, Expr)], &[&MonoType]),
    ) -> Result<()> {
        let Some(keys) = self.target(func, scope, namespaces) else {
            return Ok(());
        };
        for key in keys {
            let signature = &self.functions[&key];
            let (args, types) = positional;
            let (named, named_types) = named;
            let span = func.span();
            let parameters = self.parameters();
            let slots = if explicit.is_empty() {
                let names = signature
                    .value_params
                    .iter()
                    .map(|(n, _)| n.clone())
                    .collect::<Vec<_>>();
                arg_binding::bind_args_to_params(
                    &key,
                    &names,
                    args,
                    named,
                    0,
                    &vec![false; names.len()],
                    span,
                )?
            } else {
                Vec::new()
            };
            for (index, (param, bounds)) in signature.parameters.iter().enumerate() {
                if !bounds.iter().any(is_task_safe_bound) {
                    continue;
                }
                let mut evidence = Vec::new();
                if !explicit.is_empty() {
                    if let Some(ty) = explicit.get(index) {
                        evidence.push(Field {
                            ty: ty.clone(),
                            site: args[index].span(),
                            closure: None,
                            parameters: parameters.clone(),
                        });
                    }
                } else {
                    let values = args.iter().chain(named.iter().map(|(_, e)| e));
                    let actuals = types.iter().chain(named_types.iter().copied());
                    for ((value, actual), slot) in values.zip(actuals).zip(&slots) {
                        let Some((_, formal)) = signature.value_params.get(*slot) else {
                            continue;
                        };
                        // 只有实参本身是该类型参数时，它的闭包环境才是该参数的事实。
                        let closure = self.closure(value, scope);
                        collect_fields(
                            formal,
                            actual,
                            param,
                            value.span(),
                            closure,
                            &parameters,
                            &mut evidence,
                        );
                    }
                }
                // 空集合也保留：缺少实际绑定不是已证明。
                self.obligations.push((span, evidence));
            }
        }
        Ok(())
    }

    pub(super) fn check(
        &self,
        solver: &TypeConstraintSolver,
        env: &TypeEnvironment,
    ) -> Vec<Diagnostic> {
        let mut seen = HashSet::new();
        let mut errors = Vec::new();
        for (span, fields) in &self.obligations {
            if fields.is_empty() {
                errors.push(
                    ErrorCodeDefinition::unproven_general(
                        "TaskSafe",
                        "missing declared type argument binding",
                    )
                    .at(*span)
                    .build(),
                );
                continue;
            }
            let mut pending: Vec<_> = fields.iter().rev().collect();
            let mut visited = HashSet::new();
            let mut missing = None;
            while let Some(field) = pending.pop() {
                let ty = solver.resolve_type(&field.ty);
                if let (MonoType::Fn { .. }, Some(key)) = (&ty, field.closure) {
                    if let Some(captures) = self.captures.get(&key) {
                        if visited.insert(key) {
                            pending.extend(captures.iter().rev());
                        }
                        continue;
                    }
                }
                let verdict = check_with_bounds(&ty, env, &field.parameters);
                if let Some(diagnostic) = verdict.diagnostic(&ty, field.site) {
                    if matches!(verdict, TaskSafeVerdict::Unsafe { .. }) {
                        missing = Some(diagnostic);
                        break;
                    }
                    missing.get_or_insert(diagnostic);
                }
            }
            if let Some(diagnostic) = missing {
                if seen.insert((*span, diagnostic.span, diagnostic.code.clone())) {
                    errors.push(diagnostic);
                }
            }
        }
        errors
    }
}

/// 沿正式类型的相同构造位置读取 T；不从变量序号或形参首次出现位置猜测。
fn collect_fields(
    formal: &MonoType,
    actual: &MonoType,
    name: &str,
    site: Span,
    closure: Option<PlanId>,
    parameters: &Arc<[(String, Vec<MonoType>)]>,
    out: &mut Vec<Field>,
) {
    match (formal, actual) {
        (MonoType::TypeRef(id), _) if id.module().is_empty() && id.bare() == name => {
            out.push(Field {
                ty: actual.clone(),
                site,
                closure,
                parameters: parameters.clone(),
            });
            return;
        }
        (MonoType::Ref { inner, .. }, _) => {
            let value = match actual {
                MonoType::Ref { inner, .. } => inner.as_ref(),
                other => other,
            };
            collect_fields(inner, value, name, site, None, parameters, out);
            return;
        }
        (MonoType::Generic { name: left, .. }, MonoType::Generic { name: right, .. })
            if left == right => {}
        (MonoType::Generic { name, .. }, MonoType::Struct(record)) if name == &record.identity => {}
        (MonoType::Struct(a), MonoType::Struct(b)) if a.identity == b.identity => {}
        (MonoType::Fn { .. }, MonoType::Fn { .. }) => {}
        _ => return,
    }
    let expected = formal.type_children();
    let found = actual.type_children();
    if expected.len() == found.len() {
        for (template, argument) in expected.into_iter().zip(found) {
            collect_fields(template, argument, name, site, None, parameters, out);
        }
    }
}
