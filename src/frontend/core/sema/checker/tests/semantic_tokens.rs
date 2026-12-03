//! 语义 token 收集期的「已声明名」累积语义
//!
//! 行为契约：`TokenCollectCtx::declared` 是**跨分支、跨语句共享**的已声明名表
//! （`checker/semantic_tokens.rs` 的 `TokenCollectCtx` 类型注释），
//! `Declaration` / `Mutable` 修饰符的判定依赖这个全局累积状态——同一作用域里
//! 第一次出现的名字标 `Declaration`，此后再出现标 `Mutable`。
//!
//! 回归背景（issue #597）：WBS S12 批次变异 M1 把该表换成逐分支独立副本
//! （`declared: &mut *self.declared` → `Box::leak(Box::new(self.declared.clone()))`）
//! 后，全量 fast 套件仍全绿——此前无任何测试能区分「分支共享一张表」与
//! 「每分支各自一张表」，属存量覆盖缺口（事故形态：语义静默退化而不被任何门禁发现）。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse;
use crate::frontend::core::sema::probe::TypeLevelNamespace;
use crate::frontend::core::sema::semantic_db::{SemanticDB, SemanticToken, SemanticTokenModifier};
use crate::frontend::core::sema::TypeChecker;

/// 以生产管线检查源码，返回文件键为 `uri` 的 SemanticDB
/// （tokenize → parse → `check_module_collect_all`，与 LSP server 同管线）
fn check_to_semantic_db(
    uri: &str,
    source: &str,
) -> SemanticDB {
    let tokens = tokenize(source).expect("测试源码必须可词法分析");
    let parsed = parse(&tokens);
    let mut checker = TypeChecker::new(uri);
    checker
        .check_module_collect_all(
            &parsed.module,
            &TypeLevelNamespace::scan_one(&parsed.module),
        )
        .semantic_db
}

/// 取指定名字的全部 token（按收集顺序，即源码出现顺序）
fn tokens_named<'a>(
    db: &'a SemanticDB,
    uri: &str,
    name: &str,
) -> Vec<&'a SemanticToken> {
    db.get_tokens(uri)
        .unwrap_or(&[])
        .iter()
        .filter(|token| token.name == name)
        .collect()
}

#[test]
fn test_semantic_tokens_declared_table_is_shared_across_branches() {
    // Arrange：同名 `x` 在 if / else 两个兄弟分支各赋值一次。两分支都由语句层
    // 经 `TokenCollectCtx::branch` 派生、scope_idx 相同；「已声明」这件事必须
    // 从时序在前的那一支延伸到后一支，后一支才会被判为 Mutable。
    let uri = "file:///branches.yx";
    let source = "main: () -> Void = {
    if true {
        x = 1
    } else {
        x = 2
    }
}
";

    // Act：走生产管线收集语义 token
    let db = check_to_semantic_db(uri, source);
    let xs = tokens_named(&db, uri, "x");

    // Assert：两处 x 都入库；第一处是声明，第二处必须是「非声明」——
    // 第二处若也标 Declaration，说明分支拿到的是独立副本，跨分支累积已失效。
    assert_eq!(
        xs.len(),
        2,
        "if / else 两支各有一处 x，都必须产出 Variable token"
    );
    assert!(
        xs[0]
            .modifiers
            .contains(&SemanticTokenModifier::Declaration),
        "首支出现的 x 是声明位，应标 Declaration"
    );
    assert!(
        !xs[1]
            .modifiers
            .contains(&SemanticTokenModifier::Declaration),
        "次支的 x 必须看到首支的登记而标 Mutable；仍标 Declaration 说明          declared 表在 TokenCollectCtx::branch 被逐分支克隆（共享语义已失效）"
    );
    assert!(
        xs[1].modifiers.contains(&SemanticTokenModifier::Mutable),
        "次支的 x 是重新赋值形态，应标 Mutable"
    );
}
