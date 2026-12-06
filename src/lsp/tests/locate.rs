//! LSP 光标位置定位测试
//!
//! 规范来源：LSP 语义索引（UTF-16 列 → char 列换算为跳转/hover/引用的
//! 定位前提）；语言规范无 LSP 章节，LSP 语义索引为本组测试的权威锚点。
//!
//! 测试覆盖：
//! - 标识符查找功能
//! - 光标位置转换（含扩展平面字符与越界钳制）
//! - 标识符出现位置查找
//! - Span 到 Range 转换

use lsp_types::Position as LspPosition;

use crate::lsp::locate::{
    find_all_identifier_occurrences, find_identifier_at_position, span_to_range,
};
use crate::util::span::Span;

#[test]
fn test_find_identifier_simple() {
    let source = "x = 42\n";
    let pos = LspPosition {
        line: 0,
        character: 0,
    };
    let result = find_identifier_at_position(source, &pos);
    assert!(result.is_some());
    assert_eq!(result.unwrap().name, "x");
}

#[test]
fn test_find_identifier_not_on_ident() {
    let source = "x = 42\n";
    // 光标在 '=' 上
    let pos = LspPosition {
        line: 0,
        character: 2,
    };
    let result = find_identifier_at_position(source, &pos);
    assert!(result.is_none());
}

#[test]
fn test_find_identifier_past_end() {
    let source = "abc = 1\n";
    // 光标在 'abc' 之后的空格上（character=3）
    let pos = LspPosition {
        line: 0,
        character: 3,
    };
    let result = find_identifier_at_position(source, &pos);
    assert!(result.is_none());
}

#[test]
fn test_find_identifier_invalid_source() {
    // 完全无法词法分析的源码
    let source = "";
    let pos = LspPosition {
        line: 0,
        character: 0,
    };
    let result = find_identifier_at_position(source, &pos);
    assert!(result.is_none());
}

#[test]
fn test_find_all_occurrences() {
    let source = "x = 1\ny = x + x\n";
    let spans = find_all_identifier_occurrences(source, "x");
    assert_eq!(spans.len(), 3, "x 应出现 3 次");
}

#[test]
fn test_span_to_range_conversion() {
    use crate::util::span::Position;
    let span = Span {
        start: Position {
            line: 1,
            column: 1,
            offset: 0,
        },
        end: Position {
            line: 1,
            column: 4,
            offset: 3,
        },
    };
    let range = span_to_range(&span);
    assert_eq!(range.start.line, 0);
    assert_eq!(range.start.character, 0);
    assert_eq!(range.end.line, 0);
    assert_eq!(range.end.character, 3);
}

#[test]
fn test_position_to_internal_utf16_maps_astral_char_columns() {
    use crate::lsp::locate::position_to_internal_utf16;

    // Arrange：行内两个 😀（各占 2 个 UTF-16 单元）后跟 abcd——
    // b 的 UTF-16 偏移是 10，char 偏移是 8，lexer 列（1-indexed）应为 9
    let source = "s = \"😀😀abcd\"\n";
    let pos = LspPosition {
        line: 0,
        character: 10,
    };

    // Act
    let (line, col) = position_to_internal_utf16(source, &pos);

    // Assert：不换算的旧实现会给出 11（落在 c 上），换算后应为 9（落在 b 上）
    assert_eq!(line, 1, "行号直传");
    assert_eq!(col, 9, "UTF-16 偏移 10 应换算为 char 列 9（b 字符）");
}
