---
title: 'Test Authoring Guidelines'
description:
  Mandatory test authoring standards for the YaoXiang project, defining the standards for unit
  tests, integration tests, benchmarks, documentation tests, and property tests
---

# Test Authoring Guidelines

This document defines the mandatory test authoring standards for the YaoXiang project. All
contributors must comply with the following rules. Violations will be required to be corrected
during code review.

---

## Table of Contents

- [General Rules](#general-rules)
- [yx Corpus and Library Test Layers](#yx-corpus-and-library-test-layers)
- [Unit Test Standards](#unit-test-standards)
- [Integration Test Standards](#integration-test-standards)
- [Benchmark Standards](#benchmark-standards)
- [Documentation Test Standards](#documentation-test-standards)
- [Property Test Standards](#property-test-standards)
- [Coverage Requirements](#coverage-requirements-1)
- [Test Resource Profiles and Budget Channels](#test-resource-profiles-and-budget-channels)
- [Appendix](#appendix)

---

## General Rules

### Scope

This specification applies to all Rust test code in the YaoXiang project, including:

| Test Type           | Location                   | Framework                  |
| ------------------- | -------------------------- | -------------------------- |
| Unit tests          | `src/<module>/tests/`      | `#[test]` + `#[cfg(test)]` |
| Integration tests   | `tests/`                   | `#[test]`                  |
| Benchmarks          | `benches/`                 | Criterion.rs               |
| Documentation tests | API documentation comments | `cargo test --doc`         |
| Property tests      | Any test location          | proptest / quickcheck      |

### Core Principles

**Principle 0: The authoritative source of a test is the specification, not the code.** This is the
most important principle in this document. Tests verify whether the code conforms to the
specification, not whether the code “happens to pass with the current implementation.” When a test
finds that the code's behavior does not conform to the specification, **fix the code; never fix the
test**.

The specification files are located at:

- `docs/src/reference/language-spec/` — the core language specification
- `docs/src/rfc/accepted/` — accepted RFC design documents

Every test file must declare the corresponding specification section at the top (see Rule 2.1). Any
developer should be able to compare the test against the specification and verify the correctness of
the implementation. Conversely, if a piece of code has no corresponding specification, it should not
exist and, much less, be tested.

```rust
// 🟢 Good—the test directly references the specification and verifies whether the code follows it
//! Literal tests — based on the Language Specification §2.6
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

// 🔴 Garbage—the test accommodates the current implementation instead of verifying the specification
#[test]
fn test_literal_1() {
    // I don't know which section of the specification this code corresponds to
    // If parse_literal returns an incorrect value, this test will "pass"
    // because it only verifies that the function does not panic
    let result = parse_literal("42");
    assert!(result.is_ok());
}
```

**Scenario**: You write a test and discover that the code's behavior does not conform to the
specification. You have two choices:

| Incorrect Approach                                                   | Correct Approach                                              |
| -------------------------------------------------------------------- | ------------------------------------------------------------- |
| Modify the test so it “passes”                                       | Modify the code so its behavior conforms to the specification |
| Add `#[ignore]` to the test                                          | Immediately fix the implementation                            |
| Add special conditional branches to the test to accommodate the code | Remove the branches so the test directly exposes the problem  |

Remember: **A red test means the code is wrong, not the test.** (Unless the test itself has a bug,
which is a separate issue.)

**Principle 1: Tests are documentation.** Any developer should be able to understand the behavior of
the code under test by reading the tests, without additional comments or external documentation.

```rust
// 🟢 Good—the test name states what is tested and what is expected
#[test]
fn test_tokenize_empty_input_returns_eof() {
    let tokens = tokenize("").unwrap();
    assert_eq!(tokens.len(), 1);
    assert!(matches!(tokens[0].kind, TokenKind::Eof));
}

// 🔴 Garbage—nobody knows what this tests
#[test]
fn test_tokenize_1() {
    let tokens = tokenize("").unwrap();
    assert!(tokens.len() > 0);
}
```

**Principle 2: Zero tolerance for flaky tests.** Tests must be repeatable in any environment. Tests
that depend on random numbers, the system time, or thread scheduling order must use fixed seeds or
replace those dependencies with mocks.

**Principle 3: Each test must test only one thing.** If a test name needs multiple behaviors joined
by “and,” split it into multiple tests.

```rust
// 🟢 Good—each test verifies only one scenario
#[test]
fn test_parse_int_positive() { /* ... */ }
#[test]
fn test_parse_int_zero() { /* ... */ }

// 🔴 Garbage—one test contains too much unrelated content
#[test]
fn test_parser() {
    // Test tokenize, parse, typecheck, codegen...
}
```

**Principle 4: Test behavior, not implementation.** Refactoring the internal implementation should
not cause tests to fail. If changing one line of implementation code causes 10 tests to fail, your
tests are wrong.

However, there is one critical distinction: **the definition of “behavior” comes from the
specification, not from the current code's behavior.** If the code changes its behavior—that is,
adopts new behavior that does not conform to the specification—the tests must fail. If you cannot
achieve this, your test is a “test that accommodates the code”—it lets bugs ride in unopposed.

```
规范（language-spec.md / RFC）  ──定义──►  期望行为  ──驱动──►  测试
                                           │
当前代码  ──实现──►  实际行为  ──对比──►  测试结果

如果实际行为 ≠ 期望行为：
  测试必须失败（红灯）  ──►  修正代码  ──►  测试通过（绿灯）

如果实际行为 = 期望行为（但实现很烂）：
  测试通过  ──►  重构实现  ──►  测试仍然通过  ← 这才是原则 4 的含义
```

**Principle 5: Do not write test code with fallbacks, compatibility behavior, or behavior that only
applies in specific modes.** The test environment is one you can fully control. If you need
`#[cfg(not(ci))]` to skip a test, the test has a fundamental design problem.

### Terminology

| Term               | Definition                                                                                |
| ------------------ | ----------------------------------------------------------------------------------------- |
| Unit test          | Tests the behavior of a single function or module without depending on external systems   |
| Integration test   | Tests how multiple modules work together through public APIs or command-line entry points |
| Benchmark          | Measures code performance and detects performance regressions                             |
| Documentation test | An executable code example embedded in documentation comments                             |
| Property test      | A test that verifies invariants (properties) using random inputs                          |

### Relationship to Commit Conventions

All test-related commits must use the `:white_check_mark: test:` type. See the
[Commit Conventions](commit-convention.md).

```
:white_check_mark: test(parser): 添加 Pratt 解析器中缀表达式测试
:white_check_mark: test(codegen): 补全 switch 语句 IR 生成测试
```

---

## yx Corpus and Library Test Layers

This specification governs **Rust-side test code**. Tests of the YaoXiang language itself (`.yx`
corpora and library tests) are divided into two layers according to the object under test. The
system design and adjudication contract are defined by RFC-036 (§7 Suite Collection / §8 Negative
Three-Layer Model / §9 Test System Layering), while corpus authoring details are defined in
`tests/yaoxiang/TEST_STANDARDS.md`:

- **Language usability corpora** (`tests/yaoxiang/`) — the object under test is the language itself;
  std is used only as an assertion tool. Within each corpus, results are classified into three
  categories according to the layer at which the failure occurs: behavior tests / compile-time
  rejection tests / runtime failure tests
- **Library tests** (shipped with the library) — the object under test is the library's public API
  contract; std's yx-level tests are located in `src/std/tests/`, while tests for future user
  packages will be discovered within the package according to `[tool.test]`

The `.yx` test file header format, header directives (`// expect:` / `// skip:` / `// mode:`,
RFC-036 §8.2), and assertion conventions are defined by TEST_STANDARDS.md. Result adjudication is
implemented by `src/util/test_markers.rs`, which is shared by both runners (Rust side, governed by
this specification).

---

## Unit Test Standards

### File Organization

**Rule 1.1**: A unit test's `tests/` directory must be at the same level as the `mod.rs` of the
module under test. `tests/` directories must not aggregate upward or across module levels.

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
└── tests/              # parser module-level tests (does not include pratt submodule content)
    ├── mod.rs
    ├── ast.rs
    ├── expressions.rs
    ├── error_recovery.rs
    └── parser_state.rs
```

The key criterion is: **wherever the `tests/` directory is placed, that directory's `mod.rs` must
declare it using `#[cfg(test)] mod tests;`.**

**Rule 1.1 Supplement: Upward aggregation is prohibited.** A submodule's tests must be placed in
that submodule's own `tests/` directory and must not be aggregated into a parent `tests/` directory.

| Module Type                     | Test Location                               | Example                                      |
| ------------------------------- | ------------------------------------------- | -------------------------------------------- |
| Directory module (has `mod.rs`) | The `tests/` directory under that directory | `emitter/tests/`, `codes/tests/`             |
| Single-file module (only `.rs`) | The parent module's `tests/` directory      | `session.rs` → `diagnostic/tests/session.rs` |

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

# ❌ Incorrect: aggregating emitter and codes tests into diagnostic/tests/
src/util/diagnostic/
└── tests/
    ├── mod.rs              # ❌ Forced to declare mod emitter; mod codes;
    ├── emitter/            # ❌ Should be in emitter/tests/
    └── codes/              # ❌ Should be in codes/tests/
```

#### Test Placement Rules for Single-File and Directory Modules

**Core distinction**: The module's organization determines where its tests are placed.

| Module Type            | Criterion                                          | Test Location                               | Example                                       |
| ---------------------- | -------------------------------------------------- | ------------------------------------------- | --------------------------------------------- |
| **Directory module**   | Has an independent directory and `mod.rs`          | The `tests/` directory under that directory | `inference/tests/`                            |
| **Single-file module** | Has only a `.rs` file and no independent directory | The parent module's `tests/` directory      | `overload.rs` → `typecheck/tests/overload.rs` |

**Detailed explanation**:

```
src/frontend/core/typecheck/
├── mod.rs                          # typecheck module's mod.rs
├── checker.rs                      # Single-file module
├── environment.rs                  # Single-file module
├── overload.rs                     # Single-file module
├── type_eval.rs                    # Single-file module
├── dead_code.rs                    # Single-file module
├── spawn_placement.rs              # Single-file module
├── signature.rs                    # Single-file module
├── types.rs                        # Single-file module
│
├── tests/                          # ✅ typecheck test directory
│   ├── mod.rs                      # Declares tests for single-file modules
│   ├── checker.rs                  # Tests for checker.rs
│   ├── environment.rs              # Tests for environment.rs
│   ├── overload.rs                 # Tests for overload.rs (tests for a single-file module go here)
│   ├── type_eval.rs                # Tests for type_eval.rs
│   ├── dead_code.rs                # Tests for dead_code.rs
│   ├── spawn_placement.rs          # Tests for spawn_placement.rs
│   ├── signature.rs                # Tests for signature.rs
│   └── types.rs                    # Tests for types.rs
│
├── inference/                      # Directory module (has mod.rs)
│   ├── mod.rs                      # #[cfg(test)] mod tests; — declares the sibling tests/
│   ├── expressions.rs
│   ├── statements.rs
│   ├── patterns.rs
│   ├── bounds.rs
│   ├── subtyping.rs
│   ├── generics.rs
│   ├── compatibility.rs
│   ├── scope.rs
│   ├── assignment.rs
│   └── tests/                      # ✅ inference test directory
│       ├── mod.rs
│       ├── expressions.rs          # Tests for expressions.rs
│       ├── statements.rs           # Tests for statements.rs
│       └── ...
│
└── traits/                         # Removed (logic merged into types/trait_data.rs)
```

**Why are tests for single-file modules placed in the parent `tests/` directory?**

Because a single-file module (such as `overload.rs`) has no `mod.rs` of its own and therefore cannot
declare `#[cfg(test)] mod tests;`. Under Rust's module system, a test file must be declared by some
`mod.rs` to compile. Therefore, tests for a single-file module can only be declared by the parent
module's `mod.rs` and placed in the parent module's `tests/` directory.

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
# ❌ Error 1: creating an independent tests/ directory for a single-file module
src/frontend/core/typecheck/
├── overload.rs
└── overload/                       # ❌ Do not create a directory for a single-file module
    └── tests/
        └── overload.rs

# ❌ Error 2: declaring #[cfg(test)] mod tests; inside a single-file module
# overload.rs
#[cfg(test)]                        # ❌ A single-file module cannot declare this
mod tests;                          # Because there is no overload/tests/ directory

# ✅ Correct approach: place tests in the parent tests/
src/frontend/core/typecheck/
├── overload.rs                     # Source file
└── tests/
    └── overload.rs                 # Test file, declared by typecheck/mod.rs
```

⚠️ **Anti-pattern—do not do this:**

```
# ❌ Incorrect: concentrating submodule tests in the parent
src/frontend/core/types/
├── mod.rs              # Should declare only base and computation
├── base/
│   ├── mod.rs
│   └── var.rs
└── tests/              # ❌ Parent tests/ contains submodule tests
    ├── mod.rs          # ❌ Forced to declare mod base; mod computation;
    ├── base/           # ❌ This belongs in base/tests/
    │   └── var.rs
    └── computation/    # ❌ This belongs in computation/tests/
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
determine the compilation of test files at the point of declaration. If `types/mod.rs` declares
`mod tests;`, then the contents of `types/tests/` are private to the `types` module and should not
cross into the territory of `base` or `computation`. Each module's tests should be internal
implementation details of that module, not of its parent. The same rule applies during module
refactoring: when you split `types` into `base` and `computation`, the tests should follow the
refactored module boundaries instead of remaining in place. **Test directories do not mirror the
source tree; they follow module boundaries.**

**Rule 1.2**: `tests/mod.rs` is responsible only for module declarations and re-exports. It must not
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
the sibling `tests/` directory. Inline declarations of the form `mod tests { ... }`, which place
test code directly in a source file, are **prohibited**.

```rust
// ✅ Correct—file-form declaration, with test code in separate files
// src/frontend/core/parser/mod.rs
#[cfg(test)]
mod tests;

// 🔴 Prohibited—inline declaration, with test code embedded in the source file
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

**Why are inline declarations prohibited?**

1. Single responsibility for source files: source files contain only implementations, and test files
   contain only tests. When mixed together, modifying a test requires scrolling to the end of the
   file, while modifying an implementation requires skipping over the tests.
2. Clear module boundaries: the `tests/` directory provides a physical boundary that makes it
   immediately obvious which modules have tests and which do not.
3. Refactoring safety: the `tests/` directory follows the module during a split, whereas inline
   tests must be manually extracted from source files.
4. Code review: source changes and test changes appear in separate files in the PR diff and are not
   mixed together.

### Module Declaration Standards

**Rule 2.1**: Every test file must have module-level documentation comments (`//!`) at the top,
explaining the source of the specification covered by the test (Language Specification section
number + RFC number). If a test does not reference any specification section, the code has no
specification basis and should not exist.

```rust
//! Literal tests — based on the Language Specification §2.6
//!
//! §2.6.1: Integers: Decimal, Octal(0o), Hex(0x), Binary(0b)
//! §2.6.2: Floating-point numbers (with a decimal point and exponent)
//! §2.6.3: Strings (escape sequences \\nrt'"\\, \\x, \\u{})
//! RFC-012: F-String interpolation
```

**Why must the specification be referenced?** Because a test's expected values must come from the
specification, not from the “current code's output.” If the code's output changes one day and the
test is updated accordingly, the test protects nothing. Only tests anchored to the specification can
distinguish an “intentional breaking change” from an “unintentional regression.”

**Rule 2.2**: A test module's `use` imports must be precise and refer to specific types/functions.
Glob imports such as `use super::*` are prohibited.

```rust
// 🟢 Good—precise imports
use crate::frontend::core::lexer::{tokenize, TokenKind};
use crate::frontend::core::parser::{ParserState, ParseError};

// 🔴 Garbage—others cannot tell what you are testing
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

**Rule 3.2**: Test function names must be self-explanatory. After reading the name, one should know
what is tested and what is expected. Numeric sequence names are prohibited.

```rust
// 🟢 Good
fn test_skip_semicolon_success() { /* ... */ }
fn test_skip_semicolon_failure_when_identifier() { /* ... */ }

// 🔴 Garbage—completely unclear what is tested
fn test_skip_1() { /* ... */ }
fn test_skip_2() { /* ... */ }
```

**Rule 3.3**: Helper functions do not need the `test_` prefix. Use a verb or noun that describes
their purpose.

```rust
fn parse_expr(source: &str) -> Expr { /* ... */ }
fn tokenize_single(source: &str) -> Token { /* ... */ }
fn setup_parser_with_tokens(tokens: &[Token]) -> ParserState { /* ... */ }
```

### Test Structure Standards (Arrange-Act-Assert)

**Rule 4.1**: Every test function must follow a three-part structure: Arrange → Act → Assert, with
blank lines separating the three parts.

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

**Rule 4.2**: Simple tests (a single call + a single assertion) may omit the section comments, but
must not exceed 5 lines of logical code. Tests longer than 5 lines must explicitly identify all
three sections.

### Helper Function Standards

**Rule 5.1**: Setup logic that occurs three or more times must be extracted into a helper function.

```rust
// 🟢 Good—extract common setup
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

**Rule 5.2**: `unwrap()` / `expect()` in helper functions must print sufficient context when
panicking. A `unwrap()` may be used directly inside a test function body (`#[test] fn ...`) because
Rust automatically prints the line number on failure. However, when a helper function fails, the
line number points to the helper's definition, and the context at the call site is not visible.

```rust
// 🟢 Good—prints the source when the helper fails
fn run_ok(source: &str) {
    run(source).unwrap_or_else(|e| panic!("Execution failed:\nSource:\n{}\nError:\n{:?}", source, e));
}

// 🔴 Garbage—you cannot tell which source file caused the failure
fn run_ok(source: &str) {
    run(source).unwrap();
}
```

**Rule 5.3**: Helper functions should be placed at the top of the test file, immediately after the
`use` imports. If shared by multiple test modules, place them in `tests/mod.rs` and export them with
`pub(crate)`.

### Assertion Style

**Rule 6.1**: Enum variant matching should prefer `assert!(matches!(...))`. Using `if let` +
`panic!` is prohibited.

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

**Rule 6.2**: Use `assert_eq!` for exact value comparisons and `assert!` for boolean assertions.
Using `assert!(a == b)` in place of `assert_eq!(a, b)` is prohibited.

**Rule 6.3**: Every assertion must have a custom failure message unless the assertion itself fully
describes the reason for failure.

```rust
// 🟢 Good—failure can be located quickly
assert!(
    state.infix_info().is_some(),
    "infix_info should handle '{op}'"
);

// 🟢 Good—assert_eq! automatically prints the value difference, so no extra message is needed
assert_eq!(error_count, 0);

// 🔴 Garbage—you only know that an "assertion failed"
assert!(state.infix_info().is_some());
```

**Rule 6.4**: Assertions must use the order `assert_eq!(actual, expected)`, with the actual value
first and the expected value second.

### Anti-Pattern Checklist

The following practices are prohibited, along with their alternatives:

| Anti-Pattern                                    | Problem                                                                          | Alternative                                                                                      |
| ----------------------------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| `#[cfg(test)] mod tests { ... }` inline tests   | Bloats source files, obscures module boundaries, and makes refactoring difficult | Place test code in a separate `tests/` directory and declare it with `mod tests;` (see Rule 1.4) |
| Tests accommodate incorrect code behavior       | Conceals specification deviations and legitimizes bugs                           | Correct the code against the specification and leave the test unchanged                          |
| Test expectations are inferred from code output | The test becomes a “recording of the current implementation”                     | Derive expected values from the specification                                                    |
| Permanent `#[ignore]` markers                   | Hides rotting tests                                                              | Fix or delete them                                                                               |
| `println!` debug output                         | Pollutes test output                                                             | Use explicit `assert!` assertions                                                                |
| `thread::sleep`                                 | Random failures + slow execution                                                 | Use synchronization mechanisms or mocks                                                          |
| Manipulating the real file system in tests      | Slow and non-repeatable                                                          | Use `tempfile`                                                                                   |
| Depending on test execution order               | Random failures                                                                  | Set up each test independently                                                                   |
| A test function exceeds 30 lines of logic       | Nobody can understand it                                                         | Split the test or use a helper function                                                          |
| `unwrap()` in a helper function without context | Difficult to diagnose                                                            | Use `expect("why")` or a custom panic message (see Rule 5.2)                                     |
| Copy-pasting the same setup three or more times | High maintenance cost                                                            | Extract a helper function                                                                        |

---

## Integration Test Standards

### Test Organization

**Rule 7.1**: Integration tests are placed in the project root's `tests/` directory. The entry file,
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
backend, code generation, executor, etc.). Different topics must not be mixed together.

**Rule 7.3**: Integration tests must be tested through the project's public APIs. Directly
referencing internal `crate::` modules in integration tests is prohibited. Use the public
`yaoxiang::` path.

```rust
// 🟢 Good—through the public API
use yaoxiang::run;

// 🔴 Garbage—bypasses the public API boundary
use yaoxiang::middle::codegen::bytecode::BytecodeFile;
```

### Test Data Management

**Rule 8.1**: Integration tests should preferentially use inline source strings. External fixture
files, placed in `tests/fixtures/`, should be used only when the source exceeds 30 lines.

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

**Rule 8.2**: Fixture files must end with the `.yx` extension, and their filenames must describe the
test's intent.

### E2E Coverage Principles

**Rule 9.1**: The integration test for every language feature must cover three paths:

| Path       | Description                                                          |
| ---------- | -------------------------------------------------------------------- |
| Happy path | Valid input produces the expected output                             |
| Error path | Invalid input produces a clear error message (not a panic)           |
| Boundary   | Boundary values (empty input, maximum values, maximum nesting depth) |

**Rule 9.2**: Integration tests must not depend on the network, system environment variables, or
external services.

**Rule 9.3**: After `check` exits with 0 for corpora (`tests/yaoxiang/`, `src/std/tests/`,
`tests/yaoxiang-multifile/`), `run` must not report errors from the same families as compile-time
errors: E0 lexical/syntactic, E1 type, E2 semantic, E3 code generation, E4 generics, or E5 modules.
The authoritative source for family-to-category mappings is `ErrorCategory` in
`src/util/diagnostic/codes/mod.rs`; `run` reporting only E6–E8 (runtime / I/O / internal) does not
constitute a violation.

The criterion is enforced by `python scripts/ci/check-soundness.py`. It was activated as blocking on
2026-11-06: `pre-commit` runs it with `--strict` whenever the staging area contains corpus `.yx`
files, and the CI Test job runs it on every push. Any divergence results in exit 1. `--report-only`
remains a **manual troubleshooting** mode (always exits 0) and is not part of any gate. After
activation, temporary exceptions may only be granted through Part Five of the coding rules
(`// reason:` + exemption count in the gate report); the hook **must not** be changed back to
report-only. The activation criteria (three known divergence categories reaching zero +
mutation-based self-verification + time budget) and measured figures are documented in the script's
header comment.

The criterion surface comprises the three corpus locations listed above and is drawn from the same
recorded set as the corpus differential baseline. Three E3 criterion surfaces
(`e3005-mono-max-depth`, `e3020-missing-main-binding`, and `e3022-entry-signature` under
`tests/yaoxiang-multifile/`) are recorded with `// expect: compile-error E30XX`: the corresponding
implementation defects were fixed on 2026-11-06 (E3005: `[mono]` is now propagated through the check
chain; E3020 / E3022: entry-contract determination has been added to check). For these three cases,
the “successful” outcome is a compilation failure, so compile-time rejection records the contract
rather than a violation. There are two regression guards: if the check-side criterion regresses, the
`yx_multifile_runner` expect criterion turns red; at the same time, the probe records the fact that
`run` still reports the same code as one instance of the divergence “check passed ⇒ run reports
E0–E5.”

---

## Benchmark Standards

### Criterion.rs Usage Standards

**Rule 10.1**: Benchmarks are placed uniformly in the `benches/` directory, with `benches/lib.rs` as
the entry file. Divide them into files by test topic.

```
benches/
├── lib.rs              # Entry point; defines criterion_group/criterion_main
├── lang_compare/
│   └── fibonacci.rs    # Cross-language comparison benchmark
├── parser.rs           # Parser benchmark
└── codegen.rs          # Code generation benchmark
```

**Rule 10.2**: Every benchmark function must contain module documentation comments (`//!`)
explaining the test's purpose and measurement metric.

```rust
//! YaoXiang interpreter performance benchmark
//!
//! Measurement metric: time per iteration (wall time)
//! Baseline: native Rust implementation
```

### Preventing Compiler Optimizations

**Rule 11.1**: The output under test in every benchmark must be passed through
`criterion::black_box` to prevent compiler optimizations from eliminating it.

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

**Rule 11.2**: A benchmark's input data must be `const` or use `lazy_static`. It must not be
generated dynamically inside the `iter` closure; otherwise, the measurement includes both data
generation and the logic under test.

### Benchmark Grouping and Naming

**Rule 12.1**: Benchmark names must follow the format `<module under test>_<scenario>`, using
lowercase words separated by underscores. This is consistent with the unit test naming rules.

**Rule 12.2**: `criterion_group!` must be used to logically group related benchmarks. Putting all
benchmarks into one group is prohibited.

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
Examples with the `ignore` marker are prohibited unless the example demonstrates a compile-time
error.

````rust
/// ```ignore
/// // Demonstrates a compile-time error—may be ignored
/// let x: int = "string";
/// ```
````

### Coverage Requirements

**Rule 14.1**: Documentation tests only need to cover the API's happy path. Boundary cases and error
paths are covered by unit tests.

**Rule 14.2**: Example code in documentation tests must be concise—no more than 10 lines. If an
example requires more context, the API design has a problem.

---

## Property Test Standards

### Use Cases

**Rule 15.1**: The following scenarios must use property tests (proptest or quickcheck) rather than
manually written cases for multiple boundary values:

| Scenario                                       | Example                                |
| ---------------------------------------------- | -------------------------------------- |
| Parser round-trip                              | `parse(pretty_print(ast)) == ast`      |
| Serialization/deserialization                  | `deserialize(serialize(data)) == data` |
| Mathematical identities                        | `a + b == b + a`                       |
| Compiler optimizations do not change semantics | `eval(code) == eval(optimize(code))`   |

**Rule 15.2**: Property tests use `proptest` as the primary property testing framework (already
declared in `Cargo.toml`'s `dev-dependencies`).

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

**Rule 16.1**: Every property test must have an explicit property declaration in a comment, stating
the invariant being verified.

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
failing input to the `proptest-regressions/` directory. Do not replace it with a manually written
ordinary test.

---

## Coverage Requirements

### Coverage Targets for New Code

**Rule 17.1**: New code must meet the following test coverage requirements:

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

- [ ] `python scripts/dev/testsuite.py run fast` passes—before submission, the self-check runs
      `--lib` (unit tests in src/) and the four integration targets (`integration` /
      `formatter_integration` / `yx_runner` / `yx_multifile_runner`); the first stage of
      `pre-commit` runs this command, and the second stage runs `cargo test --all --quiet` to block
      the commit
- [ ] `cargo test --doc` passes—doctests are not covered by `run fast` and are handled by the CI
      test job
- [ ] `cargo bench` shows no performance regressions (if hot-path changes are involved)
- [ ] New code meets the coverage targets
- [ ] Test names comply with the naming standards
- [ ] Every test file declares the corresponding specification section (Rule 2.1)
- [ ] Test expectations come from specification definitions, not from “the current code's output”
- [ ] There are no tests marked with `#[ignore]` (unless accompanied by an explicit issue-number
      comment)
- [ ] There are no unnecessary `unwrap()` calls (use `expect` or a custom panic message instead)
- [ ] The commit message uses the `:white_check_mark: test:` type
- [ ] **No test expectations were changed because “the code's behavior did not conform to the
      specification”—the code should be changed, not the test**
- [ ] **There are no inline tests** (`#[cfg(test)] mod tests { ... }` must be replaced with
      `mod tests;` + separate files; see Rule 1.4)

**Rule 18.2**: A reviewer must reject a PR that contains any of the following issues:

- Only happy-path tests, with no error-path coverage
- `thread::sleep` in tests or a dependency on execution order
- Copy-pasted test code appearing more than three times without extraction into a helper function
- Test names that do not comply with the naming standards
- A permanently `#[ignore]`d test
- **Tests that accommodate incorrect code behavior** (when the code does not conform to the
  specification, the test is modified instead of the code)
- **Tests that do not declare the corresponding specification section** (see Rule 2.1)
- **Test expectations derived from code output rather than specification definitions** (an inferred
  test is effectively no test at all)
- **Inline tests** (`#[cfg(test)] mod tests { ... }` rather than `mod tests;` + separate files; see
  Rule 1.4)
- Tests that only verify “does not panic” without asserting specific behavior
- A failed test that exposed a code bug was deleted instead of fixing the code and seeing the test
  turn green

---

## Test Resource Profiles and Budget Channels

A test's peak memory and elapsed time are **declared in place** (with a `cost:` marker), without a
central registry—the boundary approved by RFC-036 on 2026-09-06: central registries inevitably rot.
The sole consumer is `scripts/dev/testsuite.py`: `markers` provides bidirectional guards, `plan`
prints budget packing, and `run fast|full` executes by channel.

**Rule 19.1**: Every `#[ignore]` test must have a `cost:` marker. Unmarked tests are assumed to use
`YX_TEST_DEFAULT_PEAK` per thread (default: 128 MiB) when calculating packing. The marker must be in
a single-line comment block immediately above `#[test]`; key order is irrelevant, and keys are
separated by spaces:

```text
// cost: peak=<integer><B|KiB|MiB|GiB>  time=<integer-or-decimal>s  mode=shared|exclusive|manual  source=...
/// cost: ...   # Documentation-comment form is also accepted
```

Unknown keys, unknown units, an unknown `mode`, or an unknown `source` form are hard errors
(`python scripts/dev/testsuite.py markers --check`).

**Rule 19.2**: `mode` has three tiers, whose semantics are fixed by the consumer:

| Tier        | Semantics                                                                                                                                                                                                                                                          |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `shared`    | The default tier; packed according to the budget and executed concurrently                                                                                                                                                                                         |
| `exclusive` | Runs in an exclusive wave (not concurrently with other tests); the test body must call `crate::util::test_support::exclusive_lock("<test name>")`, with the parameter exactly matching the test name; a missing call or mismatched parameter is a marker violation |
| `manual`    | Permanently `#[ignore]`d and never executed implicitly; running the entire suite via `cargo test -- --ignored` is prohibited (it would execute this tier and snapshot regeneration), so tests must be executed explicitly by name                                  |

**Rule 19.3**: `source` answers the question “where did this number come from?”:
`measured@YYYY-MM-DD` (measured) or `extrapolated@<non-whitespace basis identifier>` (extrapolated);
a missing `source` for `exclusive` / `manual` is a hard error. New or modified markers must be
measured. Extrapolation is permitted only when measurement is impractical and must state its basis;
the calibration round converts extrapolated values to measured values.

**Rule 19.4**: Channels and exit codes:

- `run fast`: pre-submission self-check (the first stage of `pre-commit`); exclusive waves that do
  not fit are listed individually as “skip N tests,” and are never skipped silently;
- `run full`: pre-push and CI behavior; insufficient budget results in exit 2 and a list of the
  gaps;
- Marker violations or test failures result in exit 1; environment errors result in exit 3.

The channel behavior is reconciled across `scripts/ci/check-test-channel.py`, pre-commit, CI, and
HOWTO.

**Rule 19.5**: The exclusive lock's default wait limit is 600 s, and `YX_TEST_LOCK_TIMEOUT` (whole
seconds) overrides it. A timeout causes a panic (the message includes the lock path), with no silent
skipping or fallback to defer. Lock files are placed in the shared
`target/test-budget/<test name>.lock` directory for cross-process mutual exclusion; the first
collision prints `blocked on <path>`.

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

# Run a specific test (filtered by name)
cargo test test_parse_expr

# Run benchmarks
cargo bench

# Display test output (stdout is hidden by default)
cargo test -- --nocapture

# Run single-threaded (for diagnosing concurrency issues)
cargo test -- --test-threads=1

# Generate a coverage report (requires cargo-llvm-cov)
cargo llvm-cov --html
```

### B. Commit Message Template

Test-related commits must follow the following template:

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

### C. Checklist for New Test Files

When creating a new test module, ensure that it contains the following files:

```text
# Add tests under src/<module>/
src/<module>/tests/
├── mod.rs          # Module declarations + shared helpers
└── <subject>.rs    # Test file, named after the source file under test

# Add integration tests under tests/
tests/
├── integration.rs   # Update: add a #[path] declaration
└── integration/
    └── <topic>.rs   # New test file
```

### D. References

- [YaoXiang Language Specification](../reference/language-spec/index.md) — **The authoritative
  source for tests**
- [Accepted RFCs](../rfc/index.md) — **The authoritative source for design decisions**
- [Rust Test Documentation](https://doc.rust-lang.org/book/ch11-00-testing.html)
- [Criterion.rs User Guide](https://bheisler.github.io/criterion.rs/book/)
- [proptest Documentation](https://docs.rs/proptest/latest/proptest/)
- [Project Commit Conventions](commit-convention.md)
- [Project Contribution Guide](contributing.md)

---

> 💡 **Remember**: Tests do not verify whether your code “can run”—they verify whether your code
> conforms to the specification. When the specification changes, the tests change with it. If the
> code is wrong, fix the code; do not fix the test. **The code serves the specification, and tests
> safeguard the specification. The moment tests accommodate the code, you lose all protection.**
