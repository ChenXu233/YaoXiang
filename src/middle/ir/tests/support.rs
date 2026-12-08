//! IR 测试共用的直驱探针：源码 → 真实生成序列（lex → parse → typecheck → ir_gen）。
//!
//! 与 `src/middle/ir/tests/snapshots/` 的入库基线同源（不经 mono / 槽位分配），
//! 于是断言能读到 `Operand::Value` 与值表本体。多个判据文件共用这一处序列，
//! 避免各自复制一遍「先 tokenize 再 parse 再 check」的装配代码。

use std::path::Path;

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::TypeLevelNamespace;
use crate::frontend::core::sema::types::TypeCheckResult;
use crate::frontend::module::registry::ModuleRegistry;
use crate::middle::ir::ir::ModuleIR;
use crate::middle::lower::AstToIrGenerator;
use crate::util::diagnostic::Severity;

/// 源码 → `ModuleIR`（失败即 panic：夹具必须可编译）。
pub(crate) fn compile_ir(source: &str) -> ModuleIR {
    let tokens = tokenize(source).expect("夹具必须可 tokenize");
    let parsed = parse(&tokens);
    assert!(
        !parsed.has_errors,
        "夹具必须无语法错误: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("<ir-test-probe>");
    let type_result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );
    let errors: Vec<_> = type_result
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, Severity::Error))
        .collect();
    assert!(errors.is_empty(), "夹具必须无类型错误: {errors:?}");
    let mut generator = AstToIrGenerator::new_with_type_result(
        &type_result,
        ModuleRegistry::with_std(),
        None,
        TypeLevelNamespace::scan_one(&parsed.module),
    );
    generator
        .generate_module_ir(&parsed.module)
        .expect("夹具必须生成 IR")
}

/// 语料文件 → (类型检查结果, 模块 IR)；前缀阶段失败返回 `None`（不在判据面）。
///
/// 与 [`compile_ir`] 是同一条生成序列，差别只在入口：从磁盘读语料，并把
/// 「前缀阶段失败」（读不到 / 词法或语法错误 / 语义诊断 / IR 生成失败）折成
/// `None`——`skip:` 与 `expect: compile-error` 的语料本就不到达 IR 生成。
///
/// 返回 `TypeCheckResult` 的理由：PlanId 键控/消费判据要在生成**之后**读它自己的
/// 消费台账（`ReleasePlan::unconsumed`）——台账与产出表 `Arc` 同体，克隆共享。
pub(crate) fn compile_corpus(path: &Path) -> Option<(TypeCheckResult, ModuleIR)> {
    let source = std::fs::read_to_string(path).ok()?;
    let tokens = tokenize(&source).ok()?;
    let parsed = parse(&tokens);
    if parsed.has_errors {
        return None;
    }
    let mut checker = TypeChecker::new(&path.display().to_string());
    let type_result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );
    if !type_result.diagnostics.is_empty() {
        return None;
    }
    let mut generator = AstToIrGenerator::new_with_type_result(
        &type_result,
        ModuleRegistry::with_std(),
        None,
        TypeLevelNamespace::scan_one(&parsed.module),
    );
    let ir = generator.generate_module_ir(&parsed.module).ok()?;
    drop(generator);
    Some((type_result, ir))
}
