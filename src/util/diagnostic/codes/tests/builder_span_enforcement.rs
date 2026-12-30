//! `builder.rs` 的单元测试（自源文件中 `mod span_enforcement_tests` 迁出）

use super::*;
use crate::util::diagnostic::ErrorCodeDefinition;
use crate::util::span::Position;

fn test_span() -> Span {
    Span::new(Position::new(1, 1), Position::new(1, 5))
}

#[test]
#[should_panic(expected = "missing span")]
fn test_required_span_panics_without_context() {
    // E1002 非豁免码：无显式 .at() 且不在 walk 上下文 → 拒绝构造。
    // panic 文案经 locales 渲染（#509 残留①：文案不在发射点硬编）——
    // 钉住 en 使断言与环境语言配置无关（先例：arg_binding.rs 同款写法）。
    crate::util::i18n::set_lang_from_string("en".to_string());
    let _ = ErrorCodeDefinition::type_mismatch("Int", "String").build();
}

#[test]
fn test_exempt_code_builds_without_span() {
    // E8001 豁免：无上下文可直接构造
    let diag = ErrorCodeDefinition::internal_error("boom").build();
    assert!(diag.span.is_none());
}

#[test]
fn test_walk_context_autofills_span() {
    let span = test_span();
    let guard = push_current_span(span);
    let diag = ErrorCodeDefinition::type_mismatch("Int", "String").build();
    drop(guard);
    assert_eq!(diag.span, Some(span), "walk 上下文应自动填入 span");
}

#[test]
fn test_explicit_at_overrides_context() {
    let ctx_span = test_span();
    let explicit = Span::new(Position::new(9, 9), Position::new(9, 12));
    let guard = push_current_span(ctx_span);
    let diag = ErrorCodeDefinition::type_mismatch("Int", "String")
        .at(explicit)
        .build();
    drop(guard);
    assert_eq!(diag.span, Some(explicit), "显式 .at() 应优先于上下文");
}

#[test]
fn test_guard_nesting_restores_previous() {
    let outer = test_span();
    let inner = Span::new(Position::new(5, 5), Position::new(5, 8));

    let g1 = push_current_span(outer);
    assert_eq!(current_span(), Some(outer));
    {
        let g2 = push_current_span(inner);
        assert_eq!(current_span(), Some(inner));
        drop(g2);
    }
    assert_eq!(current_span(), Some(outer), "内层 drop 应恢复外层");
    drop(g1);
    assert_eq!(current_span(), None, "最外层 drop 应清空上下文");
}
