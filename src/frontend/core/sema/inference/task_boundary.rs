//! 任务边界捕获探针：以词法绑定身份识别 Spawn/SpawnFor 实际引用的外层变量。

use std::collections::{HashMap, HashSet};

use crate::frontend::core::sema::inference::scope::{ScopeManager, SemanticRefEvent};
use crate::frontend::core::types::{MonoType, TypeConstraintSolver};
use crate::util::span::Span;

/// 一个实际跨越任务边界的外部绑定。
#[derive(Debug, Clone)]
pub(super) struct CapturedBinding {
    pub(super) name: String,
    pub(super) ty: MonoType,
    pub(super) span: Span,
}

/// 边界前后快照：外层绑定身份表 + 读取/写入事件游标。
pub(super) struct TaskBoundaryProbe {
    outer: HashMap<(String, Span), MonoType>,
    start_references: usize,
    start_writes: usize,
}

impl TaskBoundaryProbe {
    /// 在进入任务体前快照当前可见的词法绑定。
    pub(super) fn begin(
        scope: &ScopeManager,
        excluded_globals: &HashSet<String>,
    ) -> Self {
        let scoped = scope.vars_with_mut();
        let mut names: HashSet<String> = scoped.keys().cloned().collect();
        names.extend(scope.globals().keys().cloned());
        let mut outer = HashMap::new();
        for name in names {
            if excluded_globals.contains(&name) {
                continue;
            }
            let Some(info) = scope.get_var_info(&name) else {
                continue;
            };
            if info.compile_time_only || info.imported {
                continue;
            }
            let is_scoped = scoped.contains_key(&name);
            if !is_scoped {
                if info.definition_span.is_dummy() {
                    continue;
                }
                // 模块级函数/类型值是全局符号而非任务环境字段；模块命名空间别名
                // 由调用方 excluded_globals 排除。
                if matches!(
                    info.poly.body,
                    MonoType::Fn { .. }
                        | MonoType::DepFn { .. }
                        | MonoType::MetaType { .. }
                        | MonoType::Void
                        | MonoType::LibraryRef { .. }
                        | MonoType::ExternRef { .. }
                ) {
                    continue;
                }
            }
            outer.insert((name, info.definition_span), info.poly.body.clone());
        }
        Self {
            outer,
            start_references: scope.reference_event_count(),
            start_writes: scope.write_reference_event_count(),
        }
    }

    /// 任务体检查结束后，按绑定身份收集实际命中外层绑定的读写。
    pub(super) fn finish(
        self,
        scope: &ScopeManager,
        solver: &TypeConstraintSolver,
    ) -> Vec<CapturedBinding> {
        let mut events: Vec<SemanticRefEvent> = scope
            .reference_events_since(self.start_references)
            .iter()
            .chain(scope.write_reference_events_since(self.start_writes).iter())
            .cloned()
            .collect();
        events.sort_by_key(|event| (event.span.start.offset, event.span.end.offset));
        let mut remaining = self.outer;
        let mut captures = Vec::new();
        for event in events {
            let key = (event.name.clone(), event.resolves_to_span);
            if let Some(ty) = remaining.remove(&key) {
                captures.push(CapturedBinding {
                    name: event.name,
                    ty: solver.resolve_type(&ty),
                    span: event.span,
                });
            }
        }
        captures
    }
}
