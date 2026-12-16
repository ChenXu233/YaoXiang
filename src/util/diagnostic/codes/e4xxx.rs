//! 错误码定义（define_codes! 单源条目，#326）

use super::{DiagnosticBuilder, ErrorCategory, ErrorCodeDefinition};

define_codes!(E4XXX, {
    // E4001 类型不满足特质约束
    ("E4001", Generic, false, trait_bound_not_satisfied(type_: &str, trait_: &str) => .param("type", type_).param("trait", trait_)),
    // E4002 特质未找到
    ("E4002", Generic, false, trait_not_found(trait_: &str) => .param("trait", trait_)),
    // E4003 特质实现缺失
    ("E4003", Generic, false, missing_trait_impl(trait_: &str, type_: &str) => .param("trait", trait_).param("type", type_)),
    // E4004 特质实现冲突
    ("E4004", Generic, false, conflicting_trait_impls(trait_: &str) => .param("trait", trait_)),
    // E4005 关联类型未找到
    ("E4005", Generic, false, associated_type_not_found(assoc_type: &str, container: &str) => .param("assoc_type", assoc_type) .param("container", container)),
    // E4010 常量除零
    ("E4010", Generic, false, const_division_by_zero() => ),
    // E4011 常量溢出
    ("E4011", Generic, false, const_overflow() => ),
    // E4012 常量递归过深
    ("E4012", Generic, false, const_recursion_too_deep(limit: usize) => .param("limit", limit.to_string())),
    // E4014 常量求值失败
    ("E4014", Generic, true, const_eval_failed(reason: &str) => .param("reason", reason)),
    // E4018 精化谓词违反
    ("E4018", Generic, true, refinement_violated(constraint: &str) => .param("constraint", constraint)),
    // E4019 类型等式不成立（证明管道内）
    ("E4019", Generic, false, type_mismatch_in_proof(expected: &str, found: &str) => .param("expected", expected) .param("found", found)),
    // E4020 需要证明函数来验证约束
    ("E4020", Generic, false, proof_function_required() => ),
    // E4021 循环终止性无法自动证明
    // span_exempt=false：位置经 `UnprovenReason::LoopTerminationUnproven { span }`
    // 从终止检查层透传，诊断指向具体循环。
    // 无 param：文案全部由 locales 提供，避免在 Rust 侧写死中文而污染其他语言输出。
    ("E4021", Generic, false, loop_termination_unproven() => ),
    // E4022 测度不成立（RFC-027a §义务生成）
    // span_exempt=false：位置是具体递归调用点（`MeasureObligation::span`），
    // 诊断须指向它而非豁免——与 E4021 同族（证明未成立类），但 E4021 的
    // span 由 `UnprovenReason` 透传，本码由发射处直接 `.at()`。
    ("E4022", Generic, false, measure_not_decreasing(counterexample: &str) => .param("counterexample", counterexample)),
    // E4023 一般性「无法证明」（t64 / RFC-027 §12.3）
    // span_exempt=false：位置由 `ProofFailure::Unproven { span }` 透传（义务点位置）；
    // 确无位置时由 `to_diagnostic` 回落 `Span::dummy()` 并记日志。
    // 与 E2031 的分工：E2031 只服务精化通道（带真实 assigned/var 两槽）；E4023 是
    // 一般兜底（类型判等、符号名未绑定、预算耗尽等），模板 `无法证明：{proposition}（{reason}）`。
    ("E4023", Generic, false, unproven_general(proposition: &str, reason: &str) => .param("proposition", proposition).param("reason", reason)),
});

impl ErrorCodeDefinition {
    /// E4018 精化谓词违例的单源构造器（含反例段渲染与结构化 `Counterexample` 挂载）：
    /// 由 `sema/proof/verdict.rs`、`sema/checker/refinement.rs` 与 `middle/verification/state.rs`
    /// 三方共用，杜绝重复拼装反例段与漏挂结构化反例。
    pub fn refinement_violated_with_counterexample(
        constraint: &str,
        assignments: &[(String, String)],
    ) -> DiagnosticBuilder {
        let mut builder = Self::refinement_violated(constraint);
        if assignments.is_empty() {
            builder = builder.param("counterexample", "");
        } else {
            let formatted = assignments
                .iter()
                .map(|(k, v)| format!("  {k} = {v}"))
                .collect::<Vec<_>>()
                .join("\n");
            builder = builder
                .param("assignments", formatted)
                .param_from_key("counterexample", "E4018.counterexample.section")
                .with_counterexample(constraint, assignments.to_vec());
        }
        builder
    }
}
