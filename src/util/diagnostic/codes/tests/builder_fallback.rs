//! `builder.rs` 的单元测试（自源文件中 `mod fallback_tests` 迁出）

use super::*;
use std::collections::HashMap;

/// 构造仅含指定 (code, template) 条目的注册表（title 取 code 自身便于断言）
fn registry_with(entries: &[(&'static str, &'static str)]) -> I18nRegistry {
    let mut templates = HashMap::new();
    let mut titles = HashMap::new();
    for (code, tpl) in entries {
        templates.insert(*code, *tpl);
        titles.insert(*code, *code);
    }
    I18nRegistry {
        lang: "zh",
        templates,
        titles,
        helps: HashMap::new(),
        examples: HashMap::new(),
        error_outputs: HashMap::new(),
        zen_messages: HashMap::new(),
    }
}

#[test]
fn test_chain_lookup_falls_back_to_next_registry() {
    let en = registry_with(&[("E9000", "en E9000")]);
    let zh = registry_with(&[("E9000", "zh E9000"), ("E9001", "zh E9001")]);
    let chain = [&en, &zh];

    // 命中链首：不回退
    assert_eq!(
        chain_lookup(&chain, |r| r.templates.get("E9000").copied()),
        Some("en E9000")
    );
    // 链首缺失：回退到下一级
    assert_eq!(
        chain_lookup(&chain, |r| r.templates.get("E9001").copied()),
        Some("zh E9001")
    );
    // 全链缺失：None（上层决定缺省值）
    assert_eq!(
        chain_lookup(&chain, |r| r.templates.get("E9999").copied()),
        None
    );
}

#[test]
fn test_fallbacks_dedup_real_registries() {
    // ja/ja 回退链 = [ja, en, zh] 三级
    let ja = I18nRegistry::new("ja");
    assert_eq!(ja.fallbacks().len(), 3);
    // zh 自身即链尾，不重复入链
    let zh = I18nRegistry::new("zh");
    assert_eq!(zh.fallbacks().len(), 2);
    // en 在链中只出现一次
    let en = I18nRegistry::new("en");
    assert_eq!(en.fallbacks().len(), 2);
}

#[test]
fn test_real_registry_fallback_template_readable() {
    // 真实注册表：所有码在 zh 齐全（构建期门槛保证），任意语言查询都能取到模板
    let ja = I18nRegistry::new("ja");
    assert!(
        ja.get_template("E1001").is_some(),
        "E1001 模板经回退链应可读"
    );
}
