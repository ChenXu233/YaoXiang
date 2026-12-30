//! `roles.rs` 的单元测试（自源文件中 `mod test_rules_tests` 迁出）

use super::*;

fn root() -> std::path::PathBuf {
    // 用真实存在的根避免 starts_with 语义歧义；路径仅做前缀比较
    std::env::temp_dir()
}

fn file_under(
    root: &Path,
    rel: &str,
) -> std::path::PathBuf {
    canonical(&root.join(rel))
}

#[test]
fn default_rules_hit_tests_dir() {
    let r = root();
    let rules = TestRules::default_rules();
    assert!(rules.is_test(&file_under(&r, "tests/util_test.yx"), &r));
    assert!(!rules.is_test(&file_under(&r, "src/util.yx"), &r));
}

#[test]
fn custom_patterns_hit_nested_dir() {
    let r = root();
    let rules = TestRules {
        include: vec!["feature_tests/**/*.yx".to_string()],
        exclude: vec![],
    };
    assert!(
        rules.is_test(&file_under(&r, "feature_tests/sub/case.yx"), &r),
        "自定义 pattern 目录子树应命中"
    );
    assert!(!rules.is_test(&file_under(&r, "src/case.yx"), &r));
}

#[test]
fn exclude_removes_from_include_subtree() {
    let r = root();
    let rules = TestRules {
        include: vec!["tests/**/*.yx".to_string()],
        exclude: vec!["tests/fixtures/**".to_string()],
    };
    assert!(rules.is_test(&file_under(&r, "tests/a.yx"), &r));
    assert!(
        !rules.is_test(&file_under(&r, "tests/fixtures/dataset.yx"), &r),
        "exclude 子树应从测试判定剔除（RFC-036 §2）"
    );
}
