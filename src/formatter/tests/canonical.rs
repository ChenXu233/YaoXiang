//! B-05：canonical 示例语料必须是 yx format 的不动点。
//!
//! 语料 [tests/yaoxiang/02-type-system/spec/canonical_surface.yx] 是规格表面
//! （设计纲要 §5.1a 三条规则 + 两条约定）的 canonical 写法集合；它的作用是让
//! 「什么是 canonical」有可执行的定义，而不只是散文约定。格式化工具改规则时，
//! 这条测试会指出该语料是否仍处于 canonical 形态。
//!
//! 准入依据（test-specification §7.2）：性质门——canonical 语料的定义就是
//! 「格式化不改变它」；换一个正确的格式化实现，只要它仍遵守 canonical 规则，
//! 这条断言不会因为渲染细节而红（红 = canonical 规则或语料至少一方变了）。

use crate::formatter::{format_source, FormatOptions};

#[test]
fn test_canonical_corpus_is_format_fixed_point() {
    // Arrange
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/yaoxiang/02-type-system/spec/canonical_surface.yx");
    let source = std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!("canonical 示例语料必须存在（{}）：{error}", path.display())
    });

    // Act
    let formatted = format_source(&source, &FormatOptions::default())
        .expect("canonical 示例语料必须能被 yx format 解析");

    // Assert
    assert_eq!(
        formatted, source,
        "canonical 示例语料必须是 yx format 的不动点；若格式化输出不同，说明语料或 canonical 规则已漂移"
    );
}
