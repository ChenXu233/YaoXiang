---
title: 'Test Authoring Standards'
description:
  Mandatory test authoring standards for the YaoXiang project, defining the standards for unit
  tests, integration tests, benchmarks, documentation tests, and property tests
---

# Test Authoring Standards

This document defines the mandatory test authoring standards for the YaoXiang project. All
contributors must comply with the following rules; violations will be required to be corrected
during Code Review.

---

## Table of Contents

- [General Rules](#general-rules)
- [yx Corpus and Library Test Hierarchy](#yx-corpus-and-library-test-hierarchy)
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

| Test Type          | Location                   | Framework                  |
| ------------------ | -------------------------- | -------------------------- |
| Unit test          | `src/<module>/tests/`      | `#[test]` + `#[cfg(test)]` |
| Integration test   | `tests/`                   | `#[test]`                  |
| Benchmark          | `benches/`                 | Criterion.rs               |
| Documentation test | API documentation comments | `cargo test --doc`         |
| Property test      | Any test location          | proptest / quickcheck      |

### Core Principles

**Principle 0: The authoritative source of a test is the specification, not the code.** This is the
most important principle in this document. A test verifies that the code conforms to the
specification, not that the code "happens to pass in its current implementation." When a test finds
behavior that differs from the specification, **fix the code; never fix the test**.

The specification files are located at:

- `docs/src/reference/language-spec/` — core language specification
- `docs/src/rfc/accepted/` — accepted RFC design documents

Every test file must declare the corresponding specification section at the top (see Rule 2.1). Any
developer should be able to compare the specification against the tests and verify the correctness
of the implementation. Conversely—if a piece of code has no corresponding specification description,
it should not exist, and even less should it be tested.

```rust
// 🟢 Good—the test directly references the specification and verifies whether the code complies with it
//! Literal tests — based on the language specification §2.6
//!
//! §2.6.1: Integers Decimal, Octal(0o), Hex(0x), Binary(0b)
//! §2.6.2: Floating-point numbers (with a decimal point and exponent)
//! §2.6.3: Strings (escape sequences \\nrt'"\\, \\x, \\u{})
//! RFC-012: F-String interpolation

#[test]
fn test_decimal_literal_parsing() {
    // Specification §2.6.1: Decimal ::= [0-9][0-9_]*
    let result = parse_literal("42").unwrap();
    assert_eq!(result, Literal::Int(42));
}

// 🔴 Junk—the test accommodates the current implementation's behavior instead of verifying the specification
#[test]
fn test_literal_1() {
    // I don't know which specification section this corresponds to
    // If parse_literal returns an incorrect value, this test will "pass with a green light"
    // because it only verifies that the function does not panic
    let result = parse_literal("42");
    assert!(result.is_ok());
}
```

**Scenario**: You write a test and find that the code's behavior differs from the specification. You
have two options:

| Incorrect Approach                                       | Correct Approach                                              |
| -------------------------------------------------------- | ------------------------------------------------------------- |
| Modify the test so it "passes"                           | Modify the code so its behavior conforms to the specification |
| Add `#[ignore]` to the test                              | Immediately fix the implementation                            |
| Add special conditional branches to accommodate the code | Remove the branch so the test directly exposes the problem    |

Remember: **a red light means the code is wrong, not the test.** (Unless the test itself has a bug,
which is a separate issue.)

**Principle 1: Tests are documentation.** Any developer should be able to understand the behavior of
the code under test by reading the tests, without requiring additional comments or external
documentation.

```rust
// 🟢 Good—the test name states what is tested and what is expected
#[test]
fn test_tokenize_empty_input_returns_eof() {
    let tokens = tokenize("").unwrap();
    assert_eq!(tokens.len(), 1);
    assert!(matches!(tokens[0].kind, TokenKind::Eof));
}

// 🔴 Junk—nobody knows what this tests
#[test]
fn test_tokenize_1() {
    let tokens = tokenize("").unwrap();
    assert!(tokens.len() > 0);
}
```

**Principle 2: Zero tolerance for flaky tests.** Tests must be repeatable in any environment. Tests
that depend on random numbers, the system time, or thread scheduling order must use a fixed seed or
replace the dependency with a mock.

**Principle 3: One test verifies one thing.** If the test name needs to connect multiple behaviors
with "and," split it into multiple tests.

```rust
// 🟢 Good—each test verifies only one scenario
#[test]
fn test_parse_int_positive() { /* ... */ }
#[test]
fn test_parse_int_zero() { /* ... */ }

// 🔴 Junk—one test contains too much unrelated content
#[test]
fn test_parser() {
    // Test tokenize, parse, typecheck, codegen...
}
```

**Principle 4: Test behavior, not implementation.** Refactoring the internal implementation should
not cause tests to fail. If changing one line of implementation makes 10 tests fail, the tests are
written incorrectly.

However, there is a critical distinction here: **the definition of "behavior" comes from the
specification, not from the current behavior of the code.** If the code's behavior changes—that is,
if it adopts new behavior that does not conform to the specification—the tests must fail. If you
cannot accomplish this, your test is a "test that accommodates the code"—it lets bugs run rampant.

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
environment is one you can fully control. If you need to use `#[cfg(not(ci))]` to skip a test, the
test has a fundamental design problem.

### Terminology

| Term               | Definition                                                                                   |
| ------------------ | -------------------------------------------------------------------------------------------- |
| Unit test          | Tests the behavior of an individual function or module without depending on external systems |
| Integration test   | Tests how multiple modules work together through public APIs or command-line entry points    |
| Benchmark          | Measures code performance and detects performance regressions                                |
| Documentation test | Executable code examples embedded in documentation comments                                  |
| Property test      | Verifies invariants (properties) using random input                                          |

### Relationship to Commit Standards

All test-related commits must use the `:white_check_mark: test:` type. See the
[Commit Standards](commit-convention.md).

```
:white_check_mark: test(parser): 添加 Pratt 解析器中缀表达式测试
:white_check_mark: test(codegen): 补全 switch 语句 IR 生成测试
```

---

## yx Corpus and Library Test Hierarchy

This specification constrains **Rust-side test code**. Tests of the YaoXiang language itself (`.yx`
corpus and library tests) are divided into two layers according to the object under test. The system
design and adjudication contract are governed by RFC-036 (§7 suite collection / §8 three-layer
negative model / §9 test system layering), while corpus authoring details are governed by
`tests/yaoxiang/TEST_STANDARDS.md`:

- **Language availability corpus** (`tests/yaoxiang/`) — the object under test is the language
  itself; std is used only as an assertion tool. Judgments within the corpus are classified into
  three categories according to the layer where the failure occurs: behavioral tests / compile-time
  rejection tests / runtime failure tests
- **Library tests** (shipped with the library) — the object under test is the library's public API
  contract; std's yx-level tests are located in `src/std/tests/`, while tests for future user
  packages are discovered within the package via `[tool.test]`

The file-header format, header directives (`// expect:` / `// skip:` / `// mode:`, RFC-036 §8.2),
and assertion conventions for `.yx` tests are governed by TEST_STANDARDS.md; judgment parsing is
implemented by the dual runner's shared `src/util/test_markers.rs` implementation (Rust side,
governed by this specification).

---

## Unit Test Standards

### File Organization

**Rule 1.1**: A unit test's `tests/` directory must be a sibling of the tested module's `mod.rs`.
`tests/` must not aggregate upward or summarize across levels.

```
src/frontend/core/parser/
├── mod.rs              # #[cfg(test)] mod tests; ——declares the sibling tests/
├── ast.rs
├── pratt/
│   ├── mod.rs          # #[cfg(test)] mod tests; ——pratt's own tests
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

**Rule 1.1 Supplement: Upward aggregation is prohibited.** Tests for a submodule must be placed in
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
└── tests/                  # ✅ diagnostic-level (single-file modules)
    ├── mod.rs
    ├── session.rs
    ├── suggest.rs
    └── collect.rs

# ❌ Error: emitter and codes tests are aggregated into diagnostic/tests/
src/util/diagnostic/
└── tests/
    ├── mod.rs              # ❌ forced to declare mod emitter; mod codes;
    ├── emitter/            # ❌ should be in emitter/tests/
    └── codes/              # ❌ should be in codes/tests/
```

#### Test Placement Rules for Single-File vs. Directory Modules

**Core distinction**: The organization of a module determines where its tests are placed.

| Module Type            | Criterion                                           | Test Location                 | Example                                       |
| ---------------------- | --------------------------------------------------- | ----------------------------- | --------------------------------------------- |
| **Directory module**   | Has an independent directory and `mod.rs`           | `tests/` under that directory | `inference/tests/`                            |
| **Single-file module** | Has only an `.rs` file and no independent directory | Parent module's `tests/`      | `overload.rs` → `typecheck/tests/overload.rs` |

**Detailed explanation**:

```
src/frontend/core/typecheck/
├── mod.rs                          # the typecheck module's mod.rs
├── checker.rs                      # single-file module
├── environment.rs                  # single-file module
├── overload.rs                     # single-file module
├── type_eval.rs                    # single-file module
├── dead_code.rs                    # single-file module
├── spawn_placement.rs              # single-file module
├── signature.rs                    # single-file module
├── types.rs                        # single-file module
│
├── tests/                          # ✅ typecheck's tests directory
│   ├── mod.rs                      # declares tests for single-file modules
│   ├── checker.rs                  # checker.rs tests
│   ├── environment.rs              # environment.rs tests
│   ├── overload.rs                 # overload.rs tests (single-file module tests go here)
│   ├── type_eval.rs                # type_eval.rs tests
│   ├── dead_code.rs                # dead_code.rs tests
│   ├── spawn_placement.rs          # spawn_placement.rs tests
│   ├── signature.rs                # signature.rs tests
│   └── types.rs                    # types.rs tests
│
├── inference/                      # directory module (has mod.rs)
│   ├── mod.rs                      # #[cfg(test)] mod tests; ——declares the sibling tests/
│   ├── expressions.rs
│   ├── statements.rs
│   ├── bounds.rs
│   ├── subtyping.rs
│   ├── generics.rs
│   ├── compatibility.rs
│   ├── scope.rs
│   ├── assignment.rs
│   └── tests/                      # ✅ inference's tests directory
│       ├── mod.rs
│       ├── expressions.rs          # expressions.rs tests
│       ├── statements.rs           # statements.rs tests
│       └── ...
│
└── traits/                         # deleted (logic merged into types/trait_data.rs)
```

**Why are tests for single-file modules placed in the parent `tests/` directory?**

Because a single-file module such as `overload.rs` has no `mod.rs` of its own, so it cannot declare
`#[cfg(test)] mod tests;`. Under Rust's module system, a test file must be declared by some `mod.rs`
to compile. Therefore, tests for a single-file module can only be declared by the parent module's
`mod.rs` and placed in the parent's `tests/` directory.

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

**Common errors**:

```
# ❌ Error 1: creating an independent tests/ directory for a single-file module
src/frontend/core/typecheck/
├── overload.rs
└── overload/                       # ❌ a single-file module should not have a directory created for it
    └── tests/
        └── overload.rs

# ❌ Error 2: declaring #[cfg(test)] mod tests; inside a single-file module
# overload.rs
#[cfg(test)]                        # ❌ a single-file module cannot declare it this way
mod tests;                          # because there is no overload/tests/ directory

# ✅ Correct approach: place the tests in the parent tests/
src/frontend/core/typecheck/
├── overload.rs                     # source file
└── tests/
    └── overload.rs                 # test file, declared by typecheck/mod.rs
```

⚠️ **Anti-pattern—do not do this:**

```
# ❌ Error: submodule tests centralized in the parent
src/frontend/core/types/
├── mod.rs              # should declare only base and computation
├── base/
│   ├── mod.rs
│   └── var.rs
└── tests/              # ❌ the parent tests/ contains submodule tests
    ├── mod.rs          # ❌ forced to declare mod base; mod computation;
    ├── base/           # ❌ this part should be in base/tests/
    │   └── var.rs
    └── computation/    # ❌ this part should be in computation/tests/
        └── ...
```

```
# ✅ Correct approach: each module's tests are independent
src/frontend/core/types/
├── mod.rs              # declares only pub mod base; pub mod computation;
├── base/
│   ├── mod.rs          # #[cfg(test)] mod tests; ——declares the sibling tests/
│   ├── var.rs
│   └── tests/
│       ├── mod.rs
│       └── var.rs
└── computation/
    ├── mod.rs          # #[cfg(test)] mod tests; ——declares the sibling tests/
    ├── operations.rs
    └── tests/
        ├── mod.rs
        └── operations.rs
```

**Why is upward aggregation prohibited?** Rust's module system requires `#[cfg(test)] mod tests;` to
determine how the test files are compiled at the point of declaration. If `types/mod.rs` declares
`mod tests;`, then the contents of `types/tests/` are private to the `types` module—they should not
reach into the territory of `base` or `computation`. Each module's tests should be an internal
implementation detail of that module, rather than of the parent module. This rule also applies to
module refactoring: when you split `types` into `base` and `computation`, the tests should follow
the refactored modules rather than remain in place. **The test directory does not mirror the source
tree; it follows module boundaries.**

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
the sibling `tests/` directory. **The inline form `mod tests { ... }` is prohibited; test code must
not be written directly in source files.**

```rust
// ✅ Correct—file-form declaration, with test code in separate files
// src/frontend/core/parser/mod.rs
#[cfg(test)]
mod tests;

// 🔴 Forbidden—inline form, with test code embedded in the source file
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

**Why is inline form prohibited?**

1. Single responsibility for source files: source files contain only implementation, while test
   files contain only tests. When mixed together, modifying a test requires scrolling to the bottom
   of the file, and modifying the implementation requires skipping over the tests.
2. Clear module boundaries: the `tests/` directory is a physical boundary that makes it immediately
   obvious which modules have tests and which do not.
3. Refactoring safety: when a module is split, the `tests/` directory moves with it; inline tests
   must be manually extracted from source files.
4. Code review: source changes and test changes appear in separate files in the PR diff and do not
   get mixed together.

### Module Declaration Standards

**Rule 2.1**: Every test file must begin with a module-level documentation comment `//!` describing
the source of the specification covered by the test (language specification section number + RFC
number). If a test does not reference any specification section, the code has no specification
basis—it should not exist.

```rust
//! Literal tests — based on the language specification §2.6
//!
//! §2.6.1: Integers Decimal, Octal(0o), Hex(0x), Binary(0b)
//! §2.6.2: Floating-point numbers (with a decimal point and exponent)
//! §2.6.3: Strings (escape sequences \\nrt'"\\, \\x, \\u{})
//! RFC-012: F-String interpolation
```

**Why must the specification be referenced?** Because a test's expected values come from the
specification, not from the "current output of the code." If one day the code changes its output and
the test is updated accordingly, the test protects nothing. Only tests anchored to the specification
can distinguish an intentional breaking change from an unintentional regression.

**Rule 2.2**: A test module's `use` imports must be precise about the specific types/functions; glob
imports such as `use super::*` are prohibited.

```rust
// 🟢 Good—precise imports
use crate::frontend::core::lexer::{tokenize, TokenKind};
use crate::frontend::core::parser::{ParserState, ParseError};

// 🔴 Junk—others cannot tell what you are testing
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

**Rule 3.2**: Test function names must be self-explanatory. After reading the function name, one
should know what is tested and what is expected. Numeric sequence names are prohibited.

```rust
// 🟢 Good
fn test_skip_semicolon_success() { /* ... */ }
fn test_skip_semicolon_failure_when_identifier() { /* ... */ }

// 🔴 Junk—completely unclear what is being tested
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

**Rule 4.1**: Every test function must follow the three-stage structure: Arrange → Act → Assert,
with blank lines separating the stages.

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

**Rule 4.2**: Simple tests (a single call + a single assertion) may omit the stage comments, but
must not exceed 5 lines of logical code. Tests longer than 5 lines must explicitly identify all
three stages.

### Helper Function Standards

**Rule 5.1**: Setup logic that appears three or more times must be extracted into a helper function.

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

**Rule 5.2**: An `unwrap()` / `expect()` in a helper function must print sufficient context when it
panics. A `unwrap()` may be used directly in a test function body (`#[test] fn ...`)—Rust
automatically prints the line number when it fails; however, when a helper function fails, the line
number points to the helper's definition, and the context of the call is not visible.

```rust
// 🟢 Good—prints the source content when the helper fails
fn run_ok(source: &str) {
    run(source).unwrap_or_else(|e| panic!("Execution failed:\nSource:\n{}\nError:\n{:?}", source, e));
}

// 🔴 Junk—you cannot tell which source file caused the problem when it fails
fn run_ok(source: &str) {
    run(source).unwrap();
}
```

**Rule 5.3**: Helper functions should be placed at the top of the test file, immediately after the
`use` imports. If shared by multiple test modules, place them in `tests/mod.rs` and export them with
`pub(crate)`.

### Assertion Style

**Rule 6.1**: Enum variant matching should preferentially use `assert!(matches!(...))`; `if let` +
`panic!` is prohibited.

```rust
// 🟢 Good
assert!(matches!(tokens[0].kind, TokenKind::IntLiteral(42)));

// 🔴 Junk
if let TokenKind::IntLiteral(v) = tokens[0].kind {
    assert_eq!(v, 42);
} else {
    panic!("Expected IntLiteral");
}
```

**Rule 6.2**: Use `assert_eq!` for exact-value comparisons and `assert!` for boolean assertions.
Using `assert!(a == b)` in place of `assert_eq!(a, b)` is prohibited.

**Rule 6.3**: Every assertion must include a custom error message unless the assertion itself fully
describes the reason for failure.

```rust
// 🟢 Good—failures can be located quickly
assert!(
    state.infix_info().is_some(),
    "infix_info should handle '{op}'"
);

// 🟢 Good—assert_eq! automatically prints the value differences, so no additional message is needed
assert_eq!(error_count, 0);

// 🔴 Junk—you only know that an "assertion failed" occurred
assert!(state.infix_info().is_some());
```

**Rule 6.4**: Assertions must follow the order `assert_eq!(actual, expected)`, with the actual value
first and the expected value second.

### Anti-Pattern Checklist

The following prohibited patterns and their alternatives are listed below:

| Anti-Pattern                                        | Problem                                                                          | Alternative                                                                                      |
| --------------------------------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| Inline tests using `#[cfg(test)] mod tests { ... }` | Bloats source files, obscures module boundaries, and makes refactoring difficult | Place test code in a separate `tests/` directory and declare it with `mod tests;` (see Rule 1.4) |
| Tests that accommodate incorrect code behavior      | Conceals specification deviations and legitimizes bugs                           | Correct the code against the specification and leave the tests unchanged                         |
| Deriving test expectations from code output         | Turns the test into a "recording of the current implementation"                  | Derive expected values from the specification                                                    |
| Permanent `#[ignore]` markers                       | Hides rotting tests                                                              | Fix or delete them                                                                               |
| `println!` debug output                             | Pollutes test output                                                             | Use `assert!` to make assertions explicit                                                        |
| `thread::sleep`                                     | Flaky and slow                                                                   | Use synchronization mechanisms or mocks                                                          |
| Manipulating the real file system in tests          | Slow and non-repeatable                                                          | Use `tempfile`                                                                                   |
| Depending on test execution order                   | Flaky                                                                            | Set up every test independently                                                                  |
| A test function exceeding 30 lines of logic         | Incomprehensible                                                                 | Split the test or use a helper function                                                          |
| `unwrap()` in a helper function without context     | Difficult to locate                                                              | Use `expect("why")` or a custom panic (see Rule 5.2)                                             |
| Identical setup copy-pasted three or more times     | Expensive to maintain                                                            | Extract a helper function                                                                        |

---

## Integration Test Standards

### Test Organization

**Rule 7.1**: Integration tests are placed in the `tests/` directory at the project root. The entry
file `tests/integration.rs` uses the `#[path]` attribute to include submodules.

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
backend, code generation, executor, etc.) and must not mix topics.

**Rule 7.3**: Integration tests must be tested through the project's public APIs. Directly
referencing internal `crate::` modules in integration tests is prohibited. Use the public
`yaoxiang::` path.

```rust
// 🟢 Good—through the public API
use yaoxiang::run;

// 🔴 Junk—bypasses the public API boundary
use yaoxiang::middle::codegen::bytecode::BytecodeFile;
```

### Test Data Management

**Rule 8.1**: Integration tests should preferentially use inline source strings. Use an external
fixture file only when the source exceeds 30 lines (place it in `tests/fixtures/`).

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

**Rule 8.2**: Fixture files must use the `.yx` extension, and the filename must describe the test's
intent.

### E2E Coverage Principles

**Rule 9.1**: The integration test for every language feature must cover three paths:

| Path       | Description                                                          |
| ---------- | -------------------------------------------------------------------- |
| Happy path | Valid input produces the expected output                             |
| Error path | Invalid input produces a clear error message (no panic)              |
| Boundary   | Boundary values (empty input, maximum values, maximum nesting depth) |

**Rule 9.2**: Integration tests must not depend on the network, system environment variables, or
external services.

**Rule 9.3**: After the `check` command for corpora (`tests/yaoxiang/`, `src/std/tests/`,
`tests/yaoxiang-multifile/`) exits with 0, `run` must not report an error from the same family as a
compile-time error: E0 lexical/syntactic, E1 type, E2 semantic, E3 code generation, E4 generics, E5
modules. The authoritative source for family-to-category mapping is `ErrorCategory` in
`src/util/diagnostic/codes/mod.rs`; `run` reporting only E6–E8 (runtime / I/O / internal) is not a
violation.

The criterion is enforced by `python scripts/ci/check-soundness.py`. It was switched to **blocking
mode** on 2026-11-06: when the staging area contains corpus `.yx` files, `pre-commit` runs it with
`--strict`; CI's Test job also runs it on every push, and any divergence exits with 1.
`--report-only` remains in **manual troubleshooting** mode (always exits with 0) and is not part of
any gate; after the gate is enabled, temporary exceptions may only use part five of the coding rules
(`// reason:` + exemption count in the gate report), and the hook **must not** be switched back to
report-only. The gate criteria (three categories of known divergence reaching zero + mutation
self-verification + time budget) and the measured figures are recorded in the script's header
comments.

After the corpus diff step, CI consumes the same JSONL generated by that step with `--from-probe`,
without repeating check/run. The probe records the check result for every corpus entry; entries that
pass check must also have run and structured diagnostics, and missing fields, duplicate files, or
file-set drift are rejected as input errors. pre-commit still executes the corpus independently
because newly staged corpus files have not yet entered the generated JSONL.

The criterion surface consists of the three corpora listed above and is sourced from the same record
set as the corpus diff baseline. The three E3 criterion surfaces (`e3005-mono-max-depth`,
`e3020-missing-main-binding`, and `e3022-entry-signature` under `tests/yaoxiang-multifile/`) are
registered with `// expect: compile-error E30XX`: the corresponding implementation defects were
fixed on 2026-11-06 (E3005: `[mono]` now flows through the check chain; E3020 / E3022:
entry-contract determination was added to check), so their "success" form is compilation failure.
Writing them as compile-time rejections is therefore a recording contract, not a recorded violation.
There are two regression guards: when a check-side criterion is rolled back, the expect criterion in
`yx_multifile_runner` turns red, while the probe simultaneously records run still reporting the same
code as one divergence of "check passes ⇒ run reports E0–E5".

---

## Benchmark Standards

### Criterion.rs Usage Standards

**Rule 10.1**: Benchmarks are uniformly placed in the `benches/` directory, with `benches/lib.rs` as
the entry file. Organize them into files by test topic.

```
benches/
├── lib.rs              # entry point, defines criterion_group/criterion_main
├── lang_compare/
│   └── fibonacci.rs    # cross-language comparison benchmark
├── parser.rs           # parser benchmark
└── codegen.rs          # code generation benchmark
```

**Rule 10.2**: Every benchmark function must contain a module documentation comment `//!` describing
the test's purpose and measurement metric.

```rust
//! YaoXiang interpreter performance benchmark
//!
//! Measurement metric: elapsed time per iteration (wall time)
//! Baseline: native Rust implementation
```

### Preventing Compiler Optimizations

**Rule 11.1**: The output of every benchmark under test must pass through `criterion::black_box` to
prevent the compiler from eliminating it through optimization.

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

**Rule 11.2**: A benchmark's input data must be `const` or use `lazy_static`, and must not be
generated dynamically inside the `iter` closure—otherwise, the measurement includes both data
generation and the logic under test.

### Benchmark Grouping and Naming

**Rule 12.1**: Benchmark names must follow the format `<module under test>_<scenario>`, using
lowercase words separated by underscores. This is consistent with the unit test naming rules.

**Rule 12.2**: `criterion_group!` must be used to logically group related benchmarks. Placing all
benchmarks in a single group is prohibited.

```rust
criterion_group!(parser, bench_parse_expr, bench_parse_stmt);
criterion_group!(codegen, bench_codegen_module, bench_codegen_switch);
criterion_main!(parser, codegen);
```

---

## Documentation Test Standards

### Use Cases

**Rule 13.1**: Every `pub` function, type, and method must include at least one runnable code
example in its documentation comments. The example is executed by `cargo test --doc`.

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
Examples marked with `ignore` are prohibited unless the example demonstrates a compile-time error.

````rust
/// ```ignore
/// // Demonstrates a compile-time error—can be ignored
/// let x: int = "string";
/// ```
````

### Coverage Requirements

**Rule 14.1**: Documentation tests only need to cover an API's happy path. Boundary cases and error
paths are covered by unit tests.

**Rule 14.2**: Example code in documentation tests must be concise—no more than 10 lines. If an
example requires more context, the API design is at fault.

---

## Property Test Standards

### Use Cases

**Rule 15.1**: The following scenarios must use property tests (proptest or quickcheck) instead of
hand-written multiple boundary-value cases:

| Scenario                                   | Example                                |
| ------------------------------------------ | -------------------------------------- |
| Parser round-trip                          | `parse(pretty_print(ast)) == ast`      |
| Serialization/deserialization              | `deserialize(serialize(data)) == data` |
| Mathematical operation identities          | `a + b == b + a`                       |
| Compiler optimization preserving semantics | `eval(code) == eval(optimize(code))`   |

**Rule 15.2**: Property tests use `proptest` as the primary property-testing framework (already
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

**Rule 16.2**: If a property test fails, use `proptest`'s regression mechanism—add the failing input
to the `proptest-regressions/` directory; do not replace it with a hand-written ordinary test.

---

## Coverage Requirements

### Coverage Targets for New Code

**Rule 17.1**: The test coverage requirements for new code are:

| Code Type                                        | Line Coverage | Branch Coverage |
| ------------------------------------------------ | ------------- | --------------- |
| Core compiler modules (frontend/middle/backends) | ≥ 85%         | ≥ 80%           |
| Utility/helper modules (util)                    | ≥ 75%         | ≥ 70%           |
| Runtime modules (vm/runtime)                     | ≥ 80%         | ≥ 75%           |
| Standard library (std)                           | ≥ 75%         | ≥ 70%           |
| Error handling and diagnostics                   | ≥ 90%         | ≥ 85%           |

**Rule 17.2**: Error-handling paths (all `Err` branches) must have 100% coverage. Every user-visible
error message must be verified by tests.

### PR Review Checklist

**Rule 18.1**: Before submitting a PR, the author must check the following items:

- [ ] `python scripts/dev/testsuite.py run fast` passes—the pre-submit self-check runs `--lib` (src/
      unit tests) and four integration-side targets (`integration` / `formatter_integration` /
      `yx_runner` / `yx_multifile_runner`); the first stage of `pre-commit` is this command, and the
      second runs `cargo test --all --quiet` to block the commit
- [ ] `cargo test --doc` passes—doctests are not covered by `run fast`, so CI's test job provides
      the fallback
- [ ] `cargo bench` shows no performance regressions (if hot-path code was changed)
- [ ] New code meets the coverage targets
- [ ] Test names comply with the naming standards
- [ ] Every test file declares the corresponding specification section (Rule 2.1)
- [ ] Test expectations come from specification definitions, not from "the current code's output"
- [ ] There are no tests marked with `#[ignore]` (unless accompanied by an explicit issue-number
      comment)
- [ ] There are no unnecessary `unwrap()` calls (use `expect` or a custom panic message)
- [ ] The commit message uses the `:white_check_mark: test:` type
- [ ] **No test expectations were changed because "the code's behavior differs from the
      specification"—the code was changed, not the test**
- [ ] **There are no inline tests** (`#[cfg(test)] mod tests { ... }` must be changed to
      `mod tests;` + separate files; see Rule 1.4)

**Rule 18.2**: A Reviewer must reject a PR that contains any of the following problems:

- Only happy-path tests, with no error-path coverage
- `thread::sleep` in tests or dependence on execution order
- Copy-pasted test code appearing more than three times without extraction into a helper function
- Test names that do not comply with the naming standards
- A permanent `#[ignore]` marker
- **Tests that accommodate incorrect code behavior** (when the code differs from the specification,
  the test is modified instead of the code)
- **Tests that do not declare the corresponding specification section** (see Rule 2.1)
- **Test expectations derived from code output instead of specification definitions** (a
  reverse-engineered test is effectively no test at all)
- **Inline tests** (`#[cfg(test)] mod tests { ... }` instead of `mod tests;` + separate files; see
  Rule 1.4)
- Tests that only verify that something "does not panic" without asserting specific behavior
- A failing test that exposed a code bug was deleted (instead of fixing the code and then seeing it
  turn green)

---

## Test Resource Profiles and Budget Channels

Tests declare their peak memory and elapsed time **locally** (`cost:` markers), without a central
manifest—the boundary approved by RFC-036 on 2026-09-06: central lists inevitably rot. The only
consumer is `scripts/dev/testsuite.py`: `markers` provides a bidirectional guard, `plan` prints
budget packing, and `run fast|full` executes according to the channel.

**Rule 19.1**: Every `#[ignore]` test must include a `cost:` marker; unmarked tests are estimated at
`YX_TEST_DEFAULT_PEAK` per thread (default 128 MiB) and participate in packing. The marker must be
in a single-line comment block immediately above `#[test]`, with an arbitrary key order and
space-separated entries:

```text
// cost: peak=<integer><B|KiB|MiB|GiB>  time=<integer or decimal>s  mode=shared|exclusive|manual  source=...
/// cost: ...   # The documentation-comment form is also accepted
```

Unknown keys, unknown units, unknown `mode`, and unknown `source` forms are all hard errors
(`python scripts/dev/testsuite.py markers --check`).

**Rule 19.2**: `mode` has three tiers, whose semantics are fixed by the consumer:

| Tier        | Semantics                                                                                                                                                                                                                                                                 |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `shared`    | Default tier; packed according to the budget and executed concurrently                                                                                                                                                                                                    |
| `exclusive` | Occupies a dedicated wave (does not run concurrently with other tests); the test body must call `crate::util::test_support::exclusive_lock("<test name>")`, with the argument matching the test name exactly; a missing call or mismatched argument is a marker violation |
| `manual`    | Permanently `#[ignore]`d and never executed implicitly; running the entire suite with `cargo test -- --ignored` is prohibited because it executes this tier and snapshot regeneration; execute explicitly by test name only                                               |

**Rule 19.3**: `source` answers the question, "Where did this number come from?":
`measured@YYYY-MM-DD` (measured) or `extrapolated@<no-space basis identifier>` (extrapolated); a
missing `source` for `exclusive` / `manual` is a hard error. New or modified markers must be
measured; extrapolation is allowed only when measurement is infeasible and must state the basis, and
the calibration pass replaces extrapolated values with measured ones.

**Rule 19.4**: Channels and exit codes:

- `run fast`: pre-submit self-check (the first stage of pre-commit); exclusive waves that do not fit
  are listed individually as "Skipped N items" and are never silently skipped;
- `run full`: pre-push and CI criteria; insufficient budget exits with 2 and lists the shortfall;
- A marker violation or test failure exits with 1; an environment error exits with 3.

The channel definitions are reconciled with `scripts/ci/check-test-channel.py`, pre-commit, CI, and
HOWTO.

**Rule 19.5**: The default timeout for waiting for an exclusive lock is 600 s;
`YX_TEST_LOCK_TIMEOUT` (whole seconds) overrides it. A timeout panics (the message includes the lock
path); it must neither silently skip nor fall back to defer. The lock file is located at the shared
`target/test-budget/<test name>.lock` and provides cross-process mutual exclusion; the first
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

# Run single-threaded (to diagnose concurrency issues)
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

When creating a new test module, ensure that it includes the following files:

```
# Add tests under src/<module>/
src/<module>/tests/
├── mod.rs          # Module declarations + shared helper functions
└── <subject>.rs    # Test file, named after the source file under test

# Add integration tests under tests/
tests/
├── integration.rs   # Update: add a #[path] declaration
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
> conforms to the specification. As the specification changes, the tests change with it. If the code
> is wrong, fix the code; do not fix the test. **Code serves the specification, and tests safeguard
> it. The moment tests accommodate the code, you lose all protection.**
