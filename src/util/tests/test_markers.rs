//! `test_markers.rs` 的单元测试（自源文件中 `mod tests` 迁出）

use super::*;

fn parse(content: &str) -> TestFileSpec {
    TestFileSpec::parse_str(content)
}

// RFC-036 §8.2：指令文法解析

#[test]
fn behavior_when_no_directives() {
    let spec = parse("// 标题\n\nmain = {\n    x = 1\n}\n");
    assert_eq!(spec.expectation, Expectation::Behavior);
    assert!(spec.invalid.is_none());
    assert!(spec.skip_reason.is_none());
    assert!(spec.mode.is_none());
}

#[test]
fn compile_error_with_codes() {
    let spec = parse("// expect: compile-error E1002 E1003\n");
    assert_eq!(
        spec.expectation,
        Expectation::CompileError(vec!["E1002".into(), "E1003".into()])
    );
    assert!(spec.invalid.is_none());
}

#[test]
fn runtime_error_single_code() {
    let spec = parse("// expect: runtime-error E6003\n");
    assert_eq!(
        spec.expectation,
        Expectation::RuntimeError(vec!["E6003".into()])
    );
}

#[test]
fn unknown_kind_is_invalid() {
    let spec = parse("// expect: ok\n");
    assert_eq!(spec.expectation, Expectation::Behavior);
    assert!(spec.invalid.unwrap().contains("unknown expectation kind"));
}

#[test]
fn missing_code_is_invalid() {
    let spec = parse("// expect: compile-error\n");
    assert!(spec.invalid.unwrap().contains("requires at least one"));
}

#[test]
fn trailing_prose_is_invalid() {
    // 严格文法：码后跟任何非 EXDDD token 都拒绝（构造期拒绝散文回潮）
    let spec = parse("// expect: compile-error E1002（注解）\n");
    assert!(spec.invalid.unwrap().contains("invalid code token"));
}

#[test]
fn duplicate_expect_is_invalid() {
    let spec = parse("// expect: compile-error E1002\n// expect: compile-error E1003\n");
    assert!(spec.invalid.unwrap().contains("duplicate"));
}

#[test]
fn lowercase_code_is_invalid() {
    let spec = parse("// expect: compile-error e1002\n");
    assert!(spec.invalid.unwrap().contains("invalid code token"));
}

#[test]
fn skip_directive() {
    let spec = parse("// skip: 等待错误恢复落地\n");
    assert_eq!(spec.skip_reason.as_deref(), Some("等待错误恢复落地"));
}

#[test]
fn mode_directive_valid_and_invalid() {
    let spec = parse("// mode: standard\n");
    assert_eq!(spec.mode.as_deref(), Some("standard"));
    let bad = parse("// mode: turbo\n");
    assert!(bad.invalid.unwrap().contains("invalid // mode:"));
}

#[test]
fn chinese_prose_is_immune() {
    // 旧文法的散文 `预期:` 行不再被识别（行为测试不受污染）
    let spec = parse("// 预期: 编译并运行通过，g(99) 返回 42\n");
    assert_eq!(spec.expectation, Expectation::Behavior);
    assert!(spec.invalid.is_none());
}

#[test]
fn directives_outside_header_window_ignored() {
    let mut content = String::from("// 标题\n");
    for i in 0..20 {
        content.push_str(&format!("// filler {i}\n"));
    }
    content.push_str("// expect: compile-error E1002\n");
    let spec = parse(&content);
    assert_eq!(spec.expectation, Expectation::Behavior);
}

// RFC-036 §8.2：输出码扫描（pretty 与 parse-Debug 双形态）

#[test]
fn scan_pretty_and_debug_forms() {
    // 括号形态与 Debug 形态都抓取；非 EXDDD 形态（如 3 位数）不抓
    let codes = emitted_error_codes("error [E1002] bad\nParse error: Diagnostic { code: \"E0012\", message: \"see [E999] note\" }\n");
    assert_eq!(codes, vec!["E1002", "E0012"]);
}

#[test]
fn scan_ignores_bare_mentions() {
    let codes = emitted_error_codes("see E1002 or (E6003) for details");
    assert!(codes.is_empty());
}

#[test]
fn code_comparison_reports_missing() {
    let spec = parse("// expect: runtime-error E6003\n");
    let err = spec
        .check_expected_codes("error [E6001] divides by zero")
        .unwrap_err();
    assert!(err.contains("E6003"));
    assert!(err.contains("E6001"));
    assert!(spec.check_expected_codes("error [E6003] oob").is_ok());
}
