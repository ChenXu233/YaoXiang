---
title: 'Test Writing Standards'
description:
  Mandatory test-writing standards for the YaoXiang project, defining the standards for unit,
  integration, benchmark, documentation, and property tests
---

# Test Writing Standards

This document defines the mandatory test-writing standards for the YaoXiang project. All
contributors must comply with the following rules; violations will be required to be corrected
during Code Review.

---

## Table of Contents

- [General Rules](#general-rules)
- [yx Corpus and Library Test Hierarchy](#yx-corpus-and-library-test-hierarchy)
- [Unit Test Standards](#unit-test-standards)
- [Integration Test Standards](#integration-test-standards)
- [Benchmark Test Standards](#benchmark-test-standards)
- [Documentation Test Standards](#documentation-test-standards)
- [Property Test Standards](#property-test-standards)
- [Coverage Requirements](#coverage-requirements-1)
- [Test Resource Profiles and Budget Channels](#test-resource-profiles-and-budget-channels)
- [Appendix](#appendix)

---

## General Rules

### Scope

These standards apply to all Rust test code in the YaoXiang project, including:

| Test Type          | Location                   | Framework                  |
| ------------------ | -------------------------- | -------------------------- |
| Unit test          | `src/<module>/tests/`      | `#[test]` + `#[cfg(test)]` |
| Integration test   | `tests/`                   | `#[test]`                  |
| Benchmark test     | `benches/`                 | Criterion.rs               |
| Documentation test | API documentation comments | `cargo test --doc`         |
| Property test      | Any test location          | proptest / quickcheck      |

### Core Principles

**Principle 0: The authoritative source of tests is the specification, not the code.** This is the
most important principle in this document. Tests verify whether the code conforms to the
specification, not whether the code "happens to pass in the current implementation." When a test
finds that the code behavior differs from the specification, **fix the code, never the test**.

The specification files are located at:

- `docs/src/reference/language-spec/` — core language specifications
- `docs/src/rfc/accepted/` — accepted RFC design documents

Every test file must declare the corresponding specification section at the top (see Rule 2.1). Any
developer should be able to use the specification document to compare against the tests and verify
the correctness of the implementation. Conversely, if a piece of code has no corresponding
specification, it should not exist, much less be tested.

```rust
// 🟢 Good — the test directly cites the specification and verifies that the code follows it
//! Literal tests — based on Language Specification §2.6
//!
//! §2.6.1: Integers: Decimal, Octal(0o), Hex(0x), Binary(0b)
//! §2.6.2: Floating-point numbers (with a decimal point and exponent)
//! §2.6.3: Strings (escape sequences \\nrt'"\\, \\x, \\u{})
//! RFC-012: F-String interpolation

#[test]
fn test_decimal_literal_parsing() {
    // Specification §2.6.1: Decimal ::= [0-9][0-9_]*
    let result = parse_literal("42").unwrap();
    assert_eq!(result, Literal::Int(42));
}

// 🔴 Garbage — the test accommodates the current implementation instead of verifying the specification
#[test]
fn test_literal_1() {
    // I do not know which section of the specification this corresponds to
    // If parse_literal returns an incorrect value, this test will "pass with a green light"
    // Because it only verifies that the function does not panic
    let result = parse_literal("42");
    assert!(result.is_ok());
}
```

**Scenario**: You write a test and discover that the code behavior differs from the specification.
You have two choices:

| Wrong Approach                                           | Correct Approach                                                   |
| -------------------------------------------------------- | ------------------------------------------------------------------ |
| Modify the test to make it "pass"                        | Modify the code so that its behavior conforms to the specification |
| Add `#[ignore]` to the test                              | Fix the implementation immediately                                 |
| Add a special conditional branch to accommodate the code | Remove the branch so that the test directly exposes the problem    |

Remember: **Red means the code is wrong, not the test.** (Unless the test itself has a bug, which is
a separate issue.)

**Principle 1: Tests are documentation.** Any developer should be able to understand the behavior of
the code under test by reading its tests, without additional comments or external documentation.

```rust
// 🟢 Good — the name says what is being tested and what is expected
#[test]
fn test_tokenize_empty_input_returns_eof() {
    let tokens = tokenize("").unwrap();
    assert_eq!(tokens.len(), 1);
    assert!(matches!(tokens[0].kind, TokenKind::Eof));
}

// 🔴 Garbage — nobody knows what this tests
#[test]
fn test_tokenize_1() {
    let tokens = tokenize("").unwrap();
    assert!(tokens.len() > 0);
}
```

**Principle 2: Zero tolerance for flaky tests.** Tests must be repeatable in any environment. Tests
that depend on random numbers, system time, or thread scheduling order must use a fixed seed or
replace those dependencies with mocks.

**Principle 3: One test verifies one thing.** If the test name needs to connect multiple behaviors
with "and," split it into multiple tests.

```rust
// 🟢 Good — each test verifies only one scenario
#[test]
fn test_parse_int_positive() { /* ... */ }
#[test]
fn test_parse_int_zero() { /* ... */ }

// 🔴 Garbage — one test contains too much unrelated content
#[test]
fn test_parser() {
    // Test tokenize, parse, typecheck, codegen...
}
```

**Principle 4: Test behavior, not implementation.** Refactoring the internal implementation should
not cause tests to fail. If changing one line of implementation code causes 10 tests to fail, the
tests are written incorrectly.

However, there is an important distinction here: **the definition of "behavior" comes from the
specification, not from the current behavior of the code.** If the code changes behavior—that is,
adopts new behavior that does not conform to the specification—the test must fail. If this cannot be
achieved, the test is a "test that accommodates the code" and lets bugs take root.

```
规范（language-spec.md / RFC）  ──定义──►  期望行为  ──驱动──►  测试
                                           │
当前代码  ──实现──►  实际行为  ──对比──►  测试结果

如果实际行为 ≠ 期望行为：
  测试必须失败（红灯）  ──►  修正代码  ──►  测试通过（绿灯）

如果实际行为 = 期望行为（但实现很烂）：
  测试通过  ──►  重构实现  ──►  测试仍然通过  ← 这才是原则 4 的含义
```

**Principle 5: Do not write fallback, compatibility, or mode-specific test code.** The test
environment is one you can fully control. If you need `#[cfg(not(ci))]` to skip a test, the test has
a fundamental design problem.

### Terminology

| Term               | Definition                                                                                   |
| ------------------ | -------------------------------------------------------------------------------------------- |
| Unit test          | Tests the behavior of an individual function or module without depending on external systems |
| Integration test   | Tests the collaboration of multiple modules through a public API or command-line entry point |
| Benchmark test     | Measures code performance and detects performance regressions                                |
| Documentation test | An executable code example embedded in documentation comments                                |
| Property test      | A test that verifies invariants using random inputs                                          |

### Relationship to Commit Standards

All test-related commits must use the `:white_check_mark: test:` type, as described in the
[Commit Standards](commit-convention.md).

```
:white_check_mark: test(parser): 添加 Pratt 解析器中缀表达式测试
:white_check_mark: test(codegen): 补全 switch 语句 IR 生成测试
```

---

## yx Corpus and Library Test Hierarchy

These standards govern **Rust-side test code**. Tests of the YaoXiang language itself (`.yx` corpus
and library tests) are divided into two layers according to the object under test. The architecture
and adjudication contract are defined by RFC-036 (§7 Suite Collection / §8 Negative Three-Layer
Model / §9 Test Hierarchy), while corpus-authoring details are defined in
`tests/yaoxiang/TEST_STANDARDS.md`:

- **Language-usability corpus** (`tests/yaoxiang/`)—the object under test is the language itself;
  std is used only as an assertion tool. Within the corpus, verdicts are categorized by the layer at
  which the failure occurs: behavior test / compile-time rejection test / runtime failure test
- **Library tests** (shipped with the library)—the object under test is the public API contract of
  the library; std's yx-level tests are located in `src/std/tests/`, and tests for future user
  packages are discovered within the package through `[tool.test]`

The `.yx` test file-header format, header directives (`// expect:` / `// skip:` / `// mode:`,
RFC-036 §8.2), and assertion conventions are governed by TEST_STANDARDS.md. Verdict parsing is
implemented by `src/util/test_markers.rs`, which is shared by both runners and is subject to these
standards on the Rust side.

---

## Unit Test Standards

### File Organization

**Rule 1.1**: A unit test's `tests/` directory must be at the same level as the `mod.rs` of the
module under test. `tests/` must not aggregate upward or summarize across levels.

```
src/frontend/core/parser/
├── mod.rs              # #[cfg(test)] mod tests; — declares the sibling tests/
├── ast.rs
├── pratt/
│   ├── mod.rs          # #[cfg(test)] mod tests; — pratt's own tests
│   └── tests/
│       ├── mod.rs
│       ├── led.rs
│       ├── nud.rs
│       └── precedence.rs
└── tests/              # parser module-level tests (do not include the pratt submodule's contents)
    ├── mod.rs
    ├── ast.rs
    ├── expressions.rs
    ├── error_recovery.rs
    └── parser_state.rs
```

The key criterion is: **wherever the `tests/` directory is placed, that directory's `mod.rs` must
declare it using `#[cfg(test)] mod tests;`.**

**Rule 1.1 Addendum: Upward aggregation is prohibited.** Tests for a submodule must be placed in
that submodule's own `tests/` directory and must not be aggregated into the parent `tests/`
directory.

| Module Type                     | Test Location                 | Example                                      |
| ------------------------------- | ----------------------------- | -------------------------------------------- |
| Directory module (has `mod.rs`) | `tests/` under that directory | `emitter/tests/`, `codes/tests/`             |
| Single-file module (only `.rs`) | Parent's `tests/`             | `session.rs` → `diagnostic/tests/session.rs` |

```text
# ✅ Correct: each directory module has independent tests
src/util/diagnostic/
├── codes/
│   ├── mod.rs              # #[cfg(test)] mod tests;
│   └── tests/              # ✅ codes' own tests
│       ├── mod.rs
│       └── codes.rs
├── emitter/
│   ├── mod.rs              # #[cfg(test)] mod tests;
│   └── tests/              # ✅ emitter's own tests
│       ├── mod.rs
│       ├── text.rs
│       └── ansi.rs
└── tests/                  # ✅ diagnostic level (single-file modules)
    ├── mod.rs
    ├── session.rs
    ├── suggest.rs
    └── collect.rs

# ❌ Wrong: aggregate the emitter and codes tests into diagnostic/tests/
src/util/diagnostic/
└── tests/
    ├── mod.rs              # ❌ Forced to declare mod emitter; mod codes;
    ├── emitter/            # ❌ Should be in emitter/tests/
    └── codes/              # ❌ Should be in codes/tests/
```

#### Single-File Modules vs. Directory Modules: Test Placement Rules

**Core distinction**: The organizational form of a module determines where its tests are placed.

| Module Type            | Identification                                     | Test Location                 | Example                                       |
| ---------------------- | -------------------------------------------------- | ----------------------------- | --------------------------------------------- |
| **Directory module**   | Has its own directory and `mod.rs`                 | `tests/` under that directory | `inference/tests/`                            |
| **Single-file module** | Has only an `.rs` file and no directory of its own | Parent module's `tests/`      | `overload.rs` → `typecheck/tests/overload.rs` |

**Detailed description**:

```
src/frontend/core/typecheck/
├── mod.rs                          # mod.rs for the typecheck module
├── checker.rs                      # Single-file module
├── environment.rs                  # Single-file module
├── overload.rs                     # Single-file module
├── type_eval.rs                    # Single-file module
├── dead_code.rs                    # Single-file module
├── spawn_placement.rs              # Single-file module
├── signature.rs                    # Single-file module
├── types.rs                        # Single-file module
│
├── tests/                          # ✅ typecheck's test directory
│   ├── mod.rs                      # Declares tests for single-file modules
│   ├── checker.rs                  # checker.rs tests
│   ├── environment.rs              # environment.rs tests
│   ├── overload.rs                 # overload.rs tests (single-file module tests go here)
│   ├── type_eval.rs                # type_eval.rs tests
│   ├── dead_code.rs                # dead_code.rs tests
│   ├── spawn_placement.rs          # spawn_placement.rs tests
│   ├── signature.rs                # signature.rs tests
│   └── types.rs                    # types.rs tests
│
├── inference/                      # Directory module (has mod.rs)
│   ├── mod.rs                      # #[cfg(test)] mod tests; — declares the sibling tests/
│   ├── expressions.rs
│   ├── statements.rs
│   ├── bounds.rs
│   ├── subtyping.rs
│   ├── generics.rs
│   ├── compatibility.rs
│   ├── scope.rs
│   ├── assignment.rs
│   └── tests/                      # ✅ inference's test directory
│       ├── mod.rs
│       ├── expressions.rs          # expressions.rs tests
│       ├── statements.rs           # statements.rs tests
│       └── ...
│
└── traits/                         # Removed (logic merged into types/trait_data.rs)
```

**Why are single-file module tests placed in the parent `tests/` directory?**

Because a single-file module, such as `overload.rs`, has no `mod.rs` of its own and therefore cannot
declare `#[cfg(test)] mod tests;`. Under Rust's module system, test files must be declared by some
`mod.rs` before they can compile. Therefore, tests for a single-file module can only be declared by
the parent module's `mod.rs` and must be placed in the parent `tests/` directory.

**Decision process**:

```
遇到一个模块，判断测试放哪里？
│
├── 该模块是目录（有 mod.rs）？
│   └── 是 → 在该目录下创建 tests/，由该目录的 mod.rs 声明
│
├── 该模块是单文件（只有 .rs）？
│   └── 是 → 测试放在父级的 tests/ 目录，由父级的 mod.rs 声明
│
└── 不确定？
    └── 检查是否有独立目录和 mod.rs
```

**Common mistakes**:

```
# ❌ Error 1: Create a separate tests/ directory for a single-file module
src/frontend/core/typecheck/
├── overload.rs
└── overload/                       # ❌ A single-file module should not have a directory like this
    └── tests/
        └── overload.rs

# ❌ Error 2: Declare #[cfg(test)] mod tests; inside a single-file module
# overload.rs
#[cfg(test)]                        # ❌ A single-file module cannot declare it this way
mod tests;                          # Because there is no overload/tests/ directory

# ✅ Correct approach: put tests in the parent's tests/
src/frontend/core/typecheck/
├── overload.rs                     # Source file
└── tests/
    └── overload.rs                 # Test file, declared by typecheck/mod.rs
```

⚠️ **Anti-pattern—do not do this:**

```
# ❌ Wrong: concentrate a submodule's tests in the parent
src/frontend/core/types/
├── mod.rs              # Should declare only base and computation
├── base/
│   ├── mod.rs
│   └── var.rs
└── tests/              # ❌ The parent's tests/ contains submodule tests
    ├── mod.rs          # ❌ Forced to declare mod base; mod computation;
    ├── base/           # ❌ This part should be in base/tests/
    │   └── var.rs
    └── computation/    # ❌ This part should be in computation/tests/
        └── ...
```

```
# ✅ Correct approach: each module has independent tests
src/frontend/core/types/
├── mod.rs              # Declares only pub mod base; pub mod computation;
├── base/
│   ├── mod.rs          # #[cfg(test)] mod tests; — declares the sibling tests/
│   ├── var.rs
│   └── tests/
│       ├── mod.rs
│       └── var.rs
└── computation/
    ├── mod.rs          # #[cfg(test)] mod tests; — declares the sibling tests/
    ├── operations.rs
    └── tests/
        ├── mod.rs
        └── operations.rs
```

**Why is upward aggregation prohibited?** Rust's module system requires `#[cfg(test)] mod tests;` to
determine how test files are compiled at the declaration site. If `types/mod.rs` declares
`mod tests;`, then the contents of `types/tests/` are private contents of the `types` module and
must not reach into the territory of `base` or `computation`. Each module's tests should be internal
implementation details of that module, rather than of its parent. The same rule applies during
module refactoring: when `types` is split into `base` and `computation`, the tests should move with
the refactored modules rather than remain in place. **Test directories do not mirror the source
structure; they follow module boundaries.**

**Rule 1.2**: `tests/mod.rs` is responsible only for module declarations and re-exports; it must not
contain test functions.

```rust
//! Parser core tests — mirrors src/frontend/core/parser/
//!
//! Tests for ast.rs, parser_state.rs, and expression/integration parsing.

mod ast;
mod error_recovery;
mod expressions;
mod integration;
mod parser_state;
```

**Rule 1.3**: Each test file must correspond to exactly one source file. Tests for multiple source
modules must not be mixed into one file.

**Rule 1.4**: Test declarations must use the file form `mod tests;` (with a semicolon), pointing to
the sibling `tests/` directory. The inline form `mod tests { ... }`, which writes test code directly
in a source file, is **strictly prohibited**.

```rust
// ✅ Correct — file-based declaration, with test code in separate files
// src/frontend/core/parser/mod.rs
#[cfg(test)]
mod tests;

// 🔴 Forbidden — inline form, with test code embedded in the source file
// src/frontend/core/parser/mod.rs
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_something() {
        // Test code should not appear in source files
    }
}
```

**Why is the inline form prohibited?**

1. Single responsibility for source files: source files contain only implementations, and test files
   contain only tests. When mixed together, modifying a test requires scrolling to the bottom of the
   file, while modifying an implementation requires skipping over the tests.
2. Clear module boundaries: the `tests/` directory is a physical boundary that makes it immediately
   apparent which modules have tests and which do not.
3. Refactoring safety: the `tests/` directory moves with the module during a split; inline tests
   must be manually extracted from source files.
4. Code review: changes to source code and changes to tests appear in separate files in the PR diff
   and are not mixed together.

### Module Declaration Standards

**Rule 2.1**: Every test file must have a module-level documentation comment `//!` at the top,
explaining the source of the specification covered by the tests (language specification section
number + RFC number). If a test does not cite any specification section, the code has no
specification basis and should not exist.

```rust
//! Literal tests — based on Language Specification §2.6
//!
//! §2.6.1: Integers: Decimal, Octal(0o), Hex(0x), Binary(0b)
//! §2.6.2: Floating-point numbers (with a decimal point and exponent)
//! §2.6.3: Strings (escape sequences \\nrt'"\\, \\x, \\u{})
//! RFC-012: F-String interpolation
```

**Why must the specification be cited?** Because a test's expected values come from the
specification, not from the "current output of the code." If the code's output changes one day and
the test is updated to match, the test protects nothing. Only specification-anchored tests can
distinguish an intentional breaking change from an unintended regression.

**Rule 2.2**: A test module's `use` imports must be precise down to the specific type or function.
Glob imports such as `use super::*` are prohibited.

```rust
// 🟢 Good — precise imports
use crate::frontend::core::lexer::{tokenize, TokenKind};
use crate::frontend::core::parser::{ParserState, ParseError};

// 🔴 Garbage — nobody knows what you are testing
use super::*;
```

### Naming Standards

**Rule 3.1**: Test function names must follow the format `test_<what>_<scenario>`, using lowercase
words separated by underscores.

```rust
#[test]
fn test_tokenize_empty_string() { /* ... */ }
#[test]
fn test_parse_int_overflow() { /* ... */ }
#[test]
fn test_typecheck_fn_return_mismatch() { /* ... */ }
```

**Rule 3.2**: Test function names must be self-explanatory. After reading the function name, a
developer should know what is being tested and what is expected. Numeric sequence names are
prohibited.

```rust
// 🟢 Good
fn test_skip_semicolon_success() { /* ... */ }
fn test_skip_semicolon_failure_when_identifier() { /* ... */ }

// 🔴 Garbage — nobody knows what is being tested
fn test_skip_1() { /* ... */ }
fn test_skip_2() { /* ... */ }
```

**Rule 3.3**: Helper functions do not need a `test_` prefix; use a verb or noun that describes their
purpose.

```rust
fn parse_expr(source: &str) -> Expr { /* ... */ }
fn tokenize_single(source: &str) -> Token { /* ... */ }
fn setup_parser_with_tokens(tokens: &[Token]) -> ParserState { /* ... */ }
```

### Test Structure Standards (Arrange-Act-Assert)

**Rule 4.1**: Every test function must follow a three-stage structure: Arrange → Act → Assert, with
blank lines separating the stages.

```rust
#[test]
fn test_parse_binary_addition() {
    // Arrange
    let source = "1 + 2";

    // Act
    let expr = parse_expr(source);

    // Assert
    assert!(matches!(expr, Expr::Binary { op: BinOp::Add, .. }));
}
```

**Rule 4.2**: Simple tests (a single call and a single assertion) may omit the stage comments, but
must not exceed 5 lines of logical code. Tests longer than 5 lines must explicitly mark all three
stages.

### Helper Function Standards

**Rule 5.1**: Setup logic that occurs three or more times must be extracted into a helper function.

```rust
// 🟢 Good — extract common setup
fn with_state<F>(source: &str, mut f: F)
where
    F: FnMut(&mut ParserState<'_>),
{
    let tokens = tokenize(source).unwrap();
    let mut state = ParserState::new(&tokens);
    f(&mut state);
}

#[test]
fn test_current_returns_first_token() {
    with_state("42", |state| {
        let tok = state.current();
        assert_eq!(&tok.unwrap().kind, &TokenKind::IntLiteral(42));
    });
}
```

**Rule 5.2**: An `unwrap()` / `expect()` in a helper function must print sufficient context when it
panics. A `unwrap()` may be used directly in a test function body (`#[test] fn ...`); when it fails,
Rust automatically prints the line number. When a helper function fails, however, the line number
points to the helper's definition and does not show the context of the call site.

```rust
// 🟢 Good — print the source content when the helper fails
fn run_ok(source: &str) {
    run(source).unwrap_or_else(|e| panic!("Execution failed:\nSource:\n{}\nError:\n{:?}", source, e));
}

// 🔴 Garbage — when it fails, you cannot tell which source file caused the problem
fn run_ok(source: &str) {
    run(source).unwrap();
}
```

**Rule 5.3**: Helper functions should be placed at the top of the test file, immediately after the
`use` imports. If shared by multiple test modules, place them in `tests/mod.rs` and export them with
`pub(crate)`.

### Assertion Style

**Rule 6.1**: Enum variant matching should prefer `assert!(matches!(...))`; `if let` + `panic!` must
not be used.

```rust
// 🟢 Good
assert!(matches!(tokens[0].kind, TokenKind::IntLiteral(42)));

// 🔴 Garbage
if let TokenKind::IntLiteral(v) = tokens[0].kind {
    assert_eq!(v, 42);
} else {
    panic!("Expected IntLiteral");
}
```

**Rule 6.2**: Use `assert_eq!` for exact-value comparisons and `assert!` for Boolean assertions.
Using `assert!(a == b)` in place of `assert_eq!(a, b)` is prohibited.

**Rule 6.3**: Every assertion must have a custom error message, unless the assertion itself fully
describes the reason for failure.

```rust
// 🟢 Good — quickly locate the problem when the assertion fails
assert!(
    state.infix_info().is_some(),
    "infix_info should handle '{op}'"
);

// 🟢 Good — assert_eq! automatically prints the value difference when it fails, so no extra message is needed
assert_eq!(error_count, 0);

// 🔴 Garbage — all you know is "assertion failed"
assert!(state.infix_info().is_some());
```

**Rule 6.4**: Assertions must use the order `assert_eq!(actual, expected)`, with the actual value
first and the expected value second.

### Anti-Pattern Checklist

The following practices are prohibited, along with their alternatives:

| Anti-Pattern                                        | Problem                                                                          | Alternative                                                                                    |
| --------------------------------------------------- | -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Inline tests using `#[cfg(test)] mod tests { ... }` | Bloats source files, obscures module boundaries, and makes refactoring difficult | Put test code in a separate `tests/` directory and declare it with `mod tests;` (see Rule 1.4) |
| Tests that accommodate incorrect code behavior      | Hide specification deviations and legitimize bugs                                | Correct the code against the specification and leave the test unchanged                        |
| Deriving test expectations from code output         | Turns the test into a "recording of the current implementation"                  | Derive expected values from the specification                                                  |
| Permanently marking tests with `#[ignore]`          | Hides rotting tests                                                              | Fix or delete them                                                                             |
| Debug output with `println!`                        | Pollutes test output                                                             | Use `assert!` to make the assertion explicit                                                   |
| `thread::sleep`                                     | Causes flaky tests and is slow                                                   | Use synchronization mechanisms or mocks                                                        |
| Manipulating the real file system in tests          | Slow and not repeatable                                                          | Use `tempfile`                                                                                 |
| Depending on test execution order                   | Causes flaky tests                                                               | Set up every test independently                                                                |
| A test function longer than 30 logical lines        | Nobody can understand it                                                         | Split the test or use a helper function                                                        |
| An `unwrap()` in a helper function without context  | Makes failures difficult to locate                                               | Use `expect("why")` or a custom panic message (see Rule 5.2)                                   |
| More than three copies of the same setup            | Expensive to maintain                                                            | Extract a helper function                                                                      |

---

## Integration Test Standards

### Test Organization

**Rule 7.1**: Integration tests belong in the project root's `tests/` directory. The entry file,
`tests/integration.rs`, uses the `#[path]` attribute to include submodules.

```rust
// tests/integration.rs
#[path = "integration/backends.rs"]
mod backends;
#[path = "integration/codegen.rs"]
mod codegen;
#[path = "integration/execution.rs"]
mod execution;
```

**Rule 7.2**: Each `tests/integration/*.rs` file must correspond to one test topic (compiler
backend, code generation, executor, etc.); topics must not be mixed.

**Rule 7.3**: Integration tests must be performed through the project's public API. Directly
referencing internal `crate::` modules in integration tests is prohibited. Use the public
`yaoxiang::` path.

```rust
// 🟢 Good — through the public API
use yaoxiang::run;

// 🔴 Garbage — bypasses the public API boundary
use yaoxiang::middle::codegen::bytecode::BytecodeFile;
```

### Test Data Management

**Rule 8.1**: Integration tests should prefer inline source strings. Use an external fixture file
only when the source exceeds 30 lines; place fixtures in `tests/fixtures/`.

```rust
#[test]
fn test_fibonacci() {
    run_ok(
        r#"
        // 内联源码以 Script 模式运行：顶层语句即程序主体（SPEC syntax §3.11）。
        // 带型 main 若不显式调用只是惰性 lambda——循环体永远不会执行。
        main: () -> Void = {
            mut a = 0
            mut b = 1
            while a < 100 {
                mut next = a + b
                a = b
                b = next
            }
        }
        main()
        "#,
    );
}
```

**Rule 8.2**: Fixture files must end in the `.yx` extension, and the filename must describe the
test's intent.

### E2E Coverage Principles

**Rule 9.1**: The integration test for every language feature must cover three paths:

| Path       | Description                                                         |
| ---------- | ------------------------------------------------------------------- |
| Happy path | Valid input produces the expected output                            |
| Error path | Invalid input produces a clear error message rather than a panic    |
| Boundary   | Boundary values (empty input, maximum value, maximum nesting depth) |

**Rule 9.2**: Integration tests must not depend on the network, system environment variables, or
external services.

**Rule 9.3**: After `check` exits with 0 for the corpora (`tests/yaoxiang/`, `src/std/tests/`,
`tests/yaoxiang-multifile/`), `run` must not report an error from the same family as a compile-time
error: E0 lexical/syntax, E1 type, E2 semantic, E3 code generation, E4 generics, or E5 modules. The
authoritative source for the family-to-category mapping is `ErrorCategory` in
`src/util/diagnostic/codes/mod.rs`; `run` reporting only E6–E8 (runtime / I/O / internal) does not
constitute a violation.

The criteria are enforced by `python scripts/ci/check-soundness.py`. It was **gated (blocking)** on
2026-11-06: `pre-commit` runs it with `--strict` when the staging area contains corpus `.yx` files,
the CI Test job runs it on every push, and any divergence results in exit 1. `--report-only` remains
solely for **manual troubleshooting** (it always exits with 0) and is not part of any gate; after
gating, temporary exceptions must follow part five of the coding rules (`// reason:` plus an
exemption count in the gate report), and **the hook must not** be changed back to report-only. The
gate-enabling criteria (zero divergence in the three known categories + mutation self-verification +
runtime budget) and measured figures are documented in the script's header comments.

After the corpus-diff step, CI consumes the same JSONL generated by that step through `--from-probe`
and does not execute check/run again. The probe records the check result for every corpus entry;
records whose check passes must also have a run and structured diagnostics. Missing fields,
duplicate files, or file-set drift are rejected as input errors. pre-commit still executes the
corpus independently because newly staged corpus files have not yet entered the generated JSONL.

The enforcement surface consists of the three corpus locations listed above and is sourced from the
same record set as the corpus-diff baseline. The three E3 enforcement cases (`e3005-mono-max-depth`,
`e3020-missing-main-binding`, and `e3022-entry-signature` under `tests/yaoxiang-multifile/`) are
checked in with `// expect: compile-error E30XX`: the corresponding implementation defects were
fixed on 2026-11-06 (E3005: `[mono]` was propagated through the check chain; E3020 / E3022:
entry-contract adjudication was added to check), so their successful outcome is compilation failure.
Writing them as compile-time rejections therefore records the contract rather than a violation.
There are two regression guards: if the check-side criterion regresses, the `yx_multifile_runner`
expect criterion turns red, while the probe simultaneously records the run still reporting the same
code as a divergence of "check passed ⇒ run reports E0–E5."

---

## Benchmark Test Standards

### Criterion.rs Usage Standards

**Rule 10.1**: Benchmark tests belong in the `benches/` directory, with `benches/lib.rs` as the
entry file. Organize them into files by test topic.

```
benches/
├── lib.rs              # Entry point; defines criterion_group/criterion_main
├── lang_compare/
│   └── fibonacci.rs    # Cross-language comparison benchmark
├── parser.rs           # Parser benchmark
└── codegen.rs          # Code-generation benchmark
```

**Rule 10.2**: Every benchmark function must include a module documentation comment `//!` explaining
the test's purpose and measurement metric.

```rust
//! YaoXiang interpreter performance benchmarks
//!
//! Measurement metric: elapsed time per iteration (wall time)
//! Baseline: native Rust implementation
```

### Preventing Compiler Optimizations

**Rule 11.1**: The output of every benchmark test must be passed through `criterion::black_box` to
prevent the compiler from optimizing it away.

```rust
use criterion::{black_box, Criterion};

fn bench_parse(c: &mut Criterion) {
    c.bench_function("parse_fib", |b| {
        b.iter(|| {
            let result = parse(black_box(FIB_SOURCE));
            black_box(result)
        })
    });
}
```

**Rule 11.2**: Benchmark input data must be `const` or `lazy_static` and must not be generated
dynamically inside the `iter` closure; otherwise, the measurement includes both data generation and
the logic under test.

### Benchmark Grouping and Naming

**Rule 12.1**: Benchmark names must follow the format `<module-under-test>_<scenario>`, using
lowercase words separated by underscores. This is consistent with the unit test naming rules.

**Rule 12.2**: Use `criterion_group!` to logically group related benchmarks. Putting all benchmarks
into one group is prohibited.

```rust
criterion_group!(parser, bench_parse_expr, bench_parse_stmt);
criterion_group!(codegen, bench_codegen_module, bench_codegen_switch);
criterion_main!(parser, codegen);
```

---

## Documentation Test Standards

### Use Cases

**Rule 13.1**: Every `pub` function, type, and method must include at least one runnable code
example in its documentation comments. The example is executed through `cargo test --doc`.

````rust
/// Tokenizes a source string into a sequence of Tokens.
///
/// ```
/// use yaoxiang::frontend::core::lexer::tokenize;
///
/// let tokens = tokenize("42").unwrap();
/// assert_eq!(tokens.len(), 2); // IntLiteral + Eof
/// ```
pub fn tokenize(source: &str) -> Result<Vec<Token>, LexError> {
    // ...
}
````

**Rule 13.2**: Code examples in documentation tests must compile and their assertions must succeed.
Examples must not contain an `ignore` marker unless the example demonstrates a compile-time error.

````rust
/// ```ignore
/// // Demonstrates a compile-time error — may be ignored
/// let x: int = "string";
/// ```
````

### Coverage Requirements

**Rule 14.1**: Documentation tests only need to cover an API's happy path. Boundary cases and error
paths are covered by unit tests.

**Rule 14.2**: Example code in documentation tests must be concise—no more than 10 lines. If an
example needs more context, the API design is at fault.

---

## Property Test Standards

### Use Cases

**Rule 15.1**: The following scenarios must use property tests (proptest or quickcheck) rather than
hand-written tests for multiple boundary values:

| Scenario                                  | Example                                |
| ----------------------------------------- | -------------------------------------- |
| Parser round-trip                         | `parse(pretty_print(ast)) == ast`      |
| Serialization/deserialization             | `deserialize(serialize(data)) == data` |
| Mathematical identities                   | `a + b == b + a`                       |
| Compiler optimizations preserve semantics | `eval(code) == eval(optimize(code))`   |

**Rule 15.2**: Property tests use `proptest` as the primary property-testing framework (already
declared in `Cargo.toml` under `dev-dependencies`).

```rust
use proptest::prelude::*;

proptest! {
    #[test]
    fn test_roundtrip_serialize_deserialize(value: i64) {
        let serialized = serialize(&value);
        let deserialized: i64 = deserialize(&serialized).unwrap();
        prop_assert_eq!(deserialized, value);
    }
}
```

### Property Definition Principles

**Rule 16.1**: Every property test must have an explicit property declaration—a comment stating the
invariant being verified.

```rust
// Property: any integer literal produces the same value after tokenize → tokens_to_string
proptest! {
    #[test]
    fn test_int_literal_roundtrip(n in any::<i64>()) {
        let source = n.to_string();
        let tokens = tokenize(&source).unwrap();
        // ...
    }
}
```

**Rule 16.2**: If a property test finds a failure, use `proptest`'s regression mechanism—add the
failing input to the `proptest-regressions/` directory. Do not replace it with a hand-written
ordinary test.

---

## Coverage Requirements

### Coverage Targets for New Code

**Rule 17.1**: New code must meet the following test-coverage requirements:

| Code Type                                        | Line Coverage | Branch Coverage |
| ------------------------------------------------ | ------------- | --------------- |
| Core compiler modules (frontend/middle/backends) | ≥ 85%         | ≥ 80%           |
| Utility/helper modules (util)                    | ≥ 75%         | ≥ 70%           |
| Runtime modules (vm/runtime)                     | ≥ 80%         | ≥ 75%           |
| Standard library (std)                           | ≥ 75%         | ≥ 70%           |
| Error handling and diagnostics                   | ≥ 90%         | ≥ 85%           |

**Rule 17.2**: Error-handling paths (all `Err` branches) must have 100% coverage. Error messages
visible to users must be verified by tests.

### PR Review Checklist

**Rule 18.1**: Before submitting a PR, the author must check the following items:

- [ ] `python scripts/dev/testsuite.py run fast` passes—the pre-submission self-check runs `--lib`
      (unit tests under src/) and four integration-side targets (`integration` /
      `formatter_integration` / `yx_runner` / `yx_multifile_runner`). The first stage of
      `pre-commit` is this command; the second stage runs `cargo test --all --quiet` to block the
      commit
- [ ] `cargo test --doc` passes—doctests are not covered by `run fast` and are handled by the CI
      test job
- [ ] `cargo bench` shows no performance regressions (if hot-path code was changed)
- [ ] New code meets the coverage targets
- [ ] Test names follow the naming standards
- [ ] Every test file declares its corresponding specification section (Rule 2.1)
- [ ] Test expectations come from specification definitions rather than "the current output of the
      code"
- [ ] There are no tests marked with `#[ignore]` (unless accompanied by an explicit issue-number
      comment)
- [ ] There are no unnecessary `unwrap()` calls (use `expect` or a custom panic message instead)
- [ ] The commit message uses the `:white_check_mark: test:` type
- [ ] **No test expectations were modified because "the code behavior differs from the
      specification"—the code is changed, not the test**
- [ ] **There are no inline tests** (`#[cfg(test)] mod tests { ... }` must be replaced with
      `mod tests;` plus separate files; see Rule 1.4)

**Rule 18.2**: Reviewers must reject a PR that contains any of the following problems:

- Only happy-path tests, with no error-path coverage
- `thread::sleep` in tests or a dependency on execution order
- More than three copies of pasted test code without extracting a helper function
- Test names that do not follow the naming standards
- A permanently `#[ignore]`d test
- **Tests that accommodate incorrect code behavior** (the test is modified instead of the code when
  the code differs from the specification)
- **Tests that do not declare their corresponding specification section** (see Rule 2.1)
- **Test expectations derived from code output rather than specification definitions** (a test
  derived in reverse is no test at all)
- **Inline tests** (`#[cfg(test)] mod tests { ... }` rather than `mod tests;` plus separate files;
  see Rule 1.4)
- Tests that only verify "does not panic" without asserting specific behavior
- A failed test that exposed a code bug was deleted instead of fixing the code and then seeing it
  turn green

---

## Test Resource Profiles and Budget Channels

Test peak memory and elapsed time are **declared in place** (`cost:` markers); no central manifest
is created—the boundary approved by RFC-036 on 2026-09-06 is that central manifests inevitably
become stale. The only consumer is `scripts/dev/testsuite.py`: `markers` performs two-way checks,
`plan` prints budget bin-packing, and `run fast|full` executes by channel.

**Rule 19.1**: Every `#[ignore]` test must include a `cost:` marker. Unmarked tests are estimated at
`YX_TEST_DEFAULT_PEAK` per thread (default: 128 MiB) and participate in bin-packing. The marker must
be in a comment block immediately above `#[test]`, on a single line, with arbitrary key order and
whitespace separation:

```text
// cost: peak=<integer><B|KiB|MiB|GiB>  time=<integer or decimal>s  mode=shared|exclusive|manual  source=...
/// cost: ...   # The documentation-comment form is also accepted
```

Unknown keys, unknown units, an unknown `mode`, or an unknown `source` form are hard errors
(`python scripts/dev/testsuite.py markers --check`).

**Rule 19.2**: `mode` has three tiers, with semantics fixed by the consumer:

| Tier        | Semantics                                                                                                                                                                                                                                                     |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `shared`    | Default tier; executed concurrently according to budget bin-packing                                                                                                                                                                                           |
| `exclusive` | Runs in an exclusive wave (not concurrently with other tests); the test body must call `crate::util::test_support::exclusive_lock("<测试名>")`, with the argument exactly matching the test name; a missing call or mismatched argument is a marker violation |
| `manual`    | Permanently `#[ignore]`d and never run implicitly; running the full suite with bare `cargo test -- --ignored` is prohibited (it would execute this tier and snapshot regeneration); execute only by explicit test name                                        |

**Rule 19.3**: `source` answers "where did this number come from": `measured@YYYY-MM-DD` (measured)
or `extrapolated@<无空格依据标识>` (extrapolated); a missing `source` for `exclusive` / `manual` is
a hard error. New or modified markers must be measured. Extrapolation is permitted only when
measurement is impractical and must state the basis; the calibration round changes extrapolated
values to measured values.

**Rule 19.4**: Channels and exit codes:

- `run fast`: pre-submission self-check (the first stage of pre-commit); exclusive waves that do not
  fit are listed individually as "skipped N tests," rather than being silently skipped;
- `run full`: pre-push and CI baseline; insufficient budget results in exit 2 and a list of the
  gaps;
- Marker violations or test failures result in exit 1; environment errors result in exit 3.

The channel definitions are reconciled across `scripts/ci/check-test-channel.py`, pre-commit, CI,
and HOWTO.

**Rule 19.5**: The default wait limit for an exclusive lock is 600 s; `YX_TEST_LOCK_TIMEOUT` (whole
seconds) overrides it. A timeout panics (with the lock path in the message); it must not silently
skip or degrade to defer. The lock file is placed in the shared `target/test-budget/<测试名>.lock`
and provides cross-process mutual exclusion; the first lock collision prints `blocked on <路径>`.

---

## Appendix

### A. Test Command Quick Reference

```bash
# Run all tests
cargo test

# Run only unit tests
cargo test --lib

# Run only integration tests
cargo test --test integration

# Run only documentation tests
cargo test --doc

# Run a specific test (filter by name)
cargo test test_parse_expr

# Run benchmarks
cargo bench

# Display test output (stdout is hidden by default)
cargo test -- --nocapture

# Run single-threaded (troubleshooting concurrency issues)
cargo test -- --test-threads=1

# Generate a coverage report (requires cargo-llvm-cov)
cargo llvm-cov --html
```

### B. Commit Message Template

Test-related commits must follow this template:

```
:white_check_mark: test(<scope>): <简短描述>

<可选：覆盖的场景列表>
```

Example:

```
:white_check_mark: test(parser): 添加 Pratt 解析器中缀运算符测试

覆盖场景：
- 算术运算符优先级（+, -, *, /, %）
- 比较运算符链接（1 < x < 10）
- 逻辑运算符短路
- 赋值运算符右结合
```

### C. New Test File Checklist

When creating a new test module, ensure that it contains the following files:

```text
# Add tests under src/<module>/
src/<module>/tests/
├── mod.rs          # Module declarations + shared helper functions
└── <subject>.rs    # Test file, named after the source file under test

# Add integration tests under tests/
tests/
├── integration.rs   # Update: add #[path] declaration
└── integration/
    └── <topic>.rs   # New test file
```

### D. References

- [YaoXiang Language Specification](../reference/language-spec/index.md) — **the authoritative
  source for tests**
- [Accepted RFCs](../rfc/index.md) — **the authoritative source for design decisions**
- [Rust Testing Documentation](https://doc.rust-lang.org/book/ch11-00-testing.html)
- [Criterion.rs User Guide](https://bheisler.github.io/criterion.rs/book/)
- [proptest Documentation](https://docs.rs/proptest/latest/proptest/)
- [Project Commit Standards](commit-convention.md)
- [Project Contribution Guide](contributing.md)

---

> 💡 **Remember**: Tests do not verify whether your code "runs"—they verify whether your code
> conforms to the specification. When the specification changes, the tests change with it. If the
> code is wrong, fix the code, not the test. **Code serves the specification, and tests safeguard
> the specification. The moment tests accommodate the code, you lose all protection.**
