---
title: 'Test Authoring Standards'
description:
  Mandatory test authoring standards for the YaoXiang project, defining the requirements for unit
  tests, integration tests, benchmarks, documentation tests, and property tests
---

# Test Authoring Standards

This document defines the mandatory test authoring standards for the YaoXiang project. All
contributors must comply with the following rules. Violations will be required to be corrected
during Code Review.

---

## Table of Contents

- [General Rules](#general-rules)
- [yx Corpus and Library Test Layers](#yx-corpus-and-library-test-layers)
- [Unit Test Standards](#unit-test-standards)
- [Integration Test Standards](#integration-test-standards)
- [Benchmark Test Standards](#benchmark-test-standards)
- [Documentation Test Standards](#documentation-test-standards)
- [Property Test Standards](#property-test-standards)
- [Coverage Requirements](#coverage-requirements-1)
- [Appendix](#appendix)

---

## General Rules

### Scope

This specification applies to all Rust test code in the YaoXiang project, including:

| Test type          | Location              | Framework                  |
| ------------------ | --------------------- | -------------------------- |
| Unit test          | `src/<module>/tests/` | `#[test]` + `#[cfg(test)]` |
| Integration test   | `tests/`              | `#[test]`                  |
| Benchmark test     | `benches/`            | Criterion.rs               |
| Documentation test | API documentation     | `cargo test --doc`         |
| Property test      | Any test location     | proptest / quickcheck      |

### Core Principles

**Principle 0: The authoritative source for tests is the specification, not the code.** This is the
most important principle in this document. Tests verify that the code conforms to the specification,
not merely that it "passes with the current implementation." When a test finds that the code
behavior differs from the specification, **fix the code; never fix the test**.

The specification files are located at:

- `docs/src/reference/language-spec/` — the core language specification
- `docs/rfc/accepted/` — accepted RFC design documents

Every test file must declare the corresponding specification section at the top of the file (see
Rule 2.1). Any developer should be able to compare the tests against the specification and verify
the correctness of the implementation. Conversely, if a piece of code has no corresponding
specification, it should not exist, much less be tested.

```rust
// 🟢 Good—tests directly cite the specification and verify that the code follows it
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

// 🔴 Garbage—the test accommodates the current implementation instead of verifying the specification
#[test]
fn test_literal_1() {
    // No idea which section of the specification this code corresponds to
    // If parse_literal returns an incorrect value, this test will "pass with a green light"
    // because it only verifies that the function does not panic
    let result = parse_literal("42");
    assert!(result.is_ok());
}
```

**Scenario**: You write a test and find that the code behavior differs from the specification. You
have two choices:

| Wrong approach                                           | Correct approach                                                   |
| -------------------------------------------------------- | ------------------------------------------------------------------ |
| Modify the test so it "passes"                           | Modify the code so that its behavior conforms to the specification |
| Add `#[ignore]` to the test                              | Fix the code implementation immediately                            |
| Add special conditional branches to accommodate the code | Remove the branch so that the test directly exposes the problem    |

Remember: **A red test means the code is wrong, not that the test is wrong.** (Unless the test
itself has a bug, which is a separate issue.)

**Principle 1: Tests are documentation.** Any developer should be able to understand the behavior of
the code under test by reading the tests, without needing additional comments or external
documentation.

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

**Principle 3: Each test tests exactly one thing.** If the test name needs to connect multiple
behaviors with "and," split it into multiple tests.

```rust
// 🟢 Good—each test verifies exactly one scenario
#[test]
fn test_parse_int_positive() { /* ... */ }
#[test]
fn test_parse_int_zero() { /* ... */ }

// 🔴 Garbage—one test contains too many unrelated concerns
#[test]
fn test_parser() {
    // Test tokenize, test parse, test typecheck, test codegen...
}
```

**Principle 4: Test behavior, not implementation.** Refactoring the internal implementation should
not cause tests to fail. If changing one line of implementation code causes 10 tests to fail, the
tests are written incorrectly.

There is, however, a critical distinction here: **the definition of "behavior" comes from the
specification, not from the current behavior of the code.** If the code changes its behavior—that
is, adopts new behavior that does not conform to the specification—the test must fail. If you cannot
achieve this, your test is a "test that accommodates the code"—it allows bugs to proliferate.

```
规范（language-spec.md / RFC）  ──定义──►  期望行为  ──驱动──►  测试
                                           │
当前代码  ──实现──►  实际行为  ──对比──►  测试结果

如果实际行为 ≠ 期望行为：
  测试必须失败（红灯）  ──►  修正代码  ──►  测试通过（绿灯）

如果实际行为 = 期望行为（但实现很烂）：
  测试通过  ──►  重构实现  ──►  测试仍然通过  ← 这才是原则 4 的含义
```

**Principle 5: Do not write fallback, compatibility, or special-mode-activation test code.** The
test environment is one you can fully control. If you need to use `#[cfg(not(ci))]` to skip a test,
that test has a fundamental design problem.

### Definitions

| Term               | Definition                                                                                 |
| ------------------ | ------------------------------------------------------------------------------------------ |
| Unit test          | Tests the behavior of an individual function or module without relying on external systems |
| Integration test   | Tests how multiple modules work together through public APIs or command-line entry points  |
| Benchmark test     | Measures code performance and detects performance regressions                              |
| Documentation test | Executable code examples embedded in documentation comments                                |
| Property test      | Tests invariants (properties) using random inputs                                          |

### Relationship to Commit Conventions

All test-related commits must use the `:white_check_mark: test:` type. See the
[Commit Conventions](commit-convention.md).

```
:white_check_mark: test(parser): 添加 Pratt 解析器中缀表达式测试
:white_check_mark: test(codegen): 补全 switch 语句 IR 生成测试
```

---

## yx Corpus and Library Test Layers

This specification governs **Rust-side test code**. The tests of the YaoXiang language itself (`.yx`
corpus and library tests) are divided into two layers according to the subject under test. The
architecture design and adjudication contract are defined by RFC-036 (§7 Suite Collection / §8
Negative Three Layers / §9 Test Architecture Layering), while corpus-authoring details are defined
in `tests/yaoxiang/TEST_STANDARDS.md`:

- **Language usability corpus** (`tests/yaoxiang/`)—the subject under test is the language itself;
  std is used only as an assertion tool. Within the corpus, results are adjudicated into three
  categories according to the layer at which the failure occurs: behavior tests / compile-time
  rejection tests / runtime failure tests
- **Library tests** (shipped with the library)—the subject under test is the public API contract of
  the library; std's yx-level tests are located in `src/std/tests/`, and tests for future user
  packages are discovered within each package through `[tool.test]`

The file-header format for `.yx` tests, header directives (`// expect:` / `// skip:` / `// mode:`,
RFC-036 §8.2), and assertion conventions are defined in TEST_STANDARDS.md. Adjudication parsing is
implemented by `src/util/test_markers.rs`, which is shared by the two runners (on the Rust side and
therefore governed by this specification).

---

## Unit Test Standards

### File Organization

**Rule 1.1**: A unit test's `tests/` directory must be at the same level as the module's `mod.rs`.
`tests/` directories must not aggregate upward or summarize tests across module levels.

```
src/frontend/core/parser/
├── mod.rs              # #[cfg(test)] mod tests; — declares the sibling tests/ directory
├── ast.rs
├── pratt/
│   ├── mod.rs          # #[cfg(test)] mod tests; — pratt's own tests
│   └── tests/
│       ├── mod.rs
│       ├── led.rs
│       ├── nud.rs
│       └── precedence.rs
└── tests/              # parser module-level tests (excluding the contents of the pratt submodule)
    ├── mod.rs
    ├── ast.rs
    ├── expressions.rs
    ├── error_recovery.rs
    └── parser_state.rs
```

The key criterion is: **wherever the `tests/` directory is placed, that directory's `mod.rs` must
declare it using `#[cfg(test)] mod tests;`.**

**Rule 1.1 Supplement: Upward aggregation is prohibited.** Tests for a submodule must be placed in
that submodule's own `tests/` directory and must not be aggregated into a parent `tests/` directory.

| Module type                     | Test location                 | Example                                      |
| ------------------------------- | ----------------------------- | -------------------------------------------- |
| Directory module (has `mod.rs`) | `tests/` under that directory | `emitter/tests/`, `codes/tests/`             |
| Single-file module (only `.rs`) | Parent's `tests/`             | `session.rs` → `diagnostic/tests/session.rs` |

```text
# ✅ Correct: each directory module's tests are independent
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

# ❌ Error: aggregate the emitter and codes tests into diagnostic/tests/
src/util/diagnostic/
└── tests/
    ├── mod.rs              # ❌ forced to declare mod emitter; mod codes;
    ├── emitter/            # ❌ should be in emitter/tests/
    └── codes/              # ❌ should be in codes/tests/
```

#### Test Placement Rules for Single-File and Directory Modules

**The core distinction**: The organization of a module determines where its tests are placed.

| Module type            | Determining factor                              | Test location                 | Example                                       |
| ---------------------- | ----------------------------------------------- | ----------------------------- | --------------------------------------------- |
| **Directory module**   | Has its own directory and `mod.rs`              | `tests/` under that directory | `inference/tests/`                            |
| **Single-file module** | Has only a `.rs` file and no separate directory | Parent module's `tests/`      | `overload.rs` → `typecheck/tests/overload.rs` |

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
├── tests/                          # ✅ typecheck's test directory
│   ├── mod.rs                      # declares the tests for single-file modules
│   ├── checker.rs                  # tests for checker.rs
│   ├── environment.rs              # tests for environment.rs
│   ├── overload.rs                 # tests for overload.rs (tests for a single-file module go here)
│   ├── type_eval.rs                # tests for type_eval.rs
│   ├── dead_code.rs                # tests for dead_code.rs
│   ├── spawn_placement.rs          # tests for spawn_placement.rs
│   ├── signature.rs                # tests for signature.rs
│   └── types.rs                    # tests for types.rs
│
├── inference/                      # directory module (has mod.rs)
│   ├── mod.rs                      # #[cfg(test)] mod tests; — declares the sibling tests/ directory
│   ├── expressions.rs
│   ├── statements.rs
│   ├── patterns.rs
│   ├── bounds.rs
│   ├── subtyping.rs
│   ├── generics.rs
│   ├── compatibility.rs
│   ├── scope.rs
│   ├── assignment.rs
│   └── tests/                      # ✅ inference's test directory
│       ├── mod.rs
│       ├── expressions.rs          # tests for expressions.rs
│       ├── statements.rs           # tests for statements.rs
│       └── ...
│
└── traits/                         # deleted (logic merged into types/trait_data.rs)
```

**Why are tests for single-file modules placed in the parent `tests/` directory?**

A single-file module, such as `overload.rs`, has no `mod.rs` of its own and therefore cannot declare
`#[cfg(test)] mod tests;`. Under Rust's module system, a test file must be declared by some `mod.rs`
before it can compile. Consequently, tests for a single-file module can only be declared by the
parent module's `mod.rs` and placed in the parent's `tests/` directory.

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
# ❌ Error 1: create an independent tests/ directory for a single-file module
src/frontend/core/typecheck/
├── overload.rs
└── overload/                       # ❌ a directory should not be created for a single-file module
    └── tests/
        └── overload.rs

# ❌ Error 2: declare #[cfg(test)] mod tests; inside a single-file module
# overload.rs
#[cfg(test)]                        # ❌ a single-file module cannot declare this
mod tests;                          # because there is no overload/tests/ directory

# ✅ Correct: place the tests in the parent tests/
src/frontend/core/typecheck/
├── overload.rs                     # source file
└── tests/
    └── overload.rs                 # test file, declared by typecheck/mod.rs
```

⚠️ **Anti-pattern—do not do this:**

```
# ❌ Error: submodule tests centralized in the parent
src/frontend/core/types/
├── mod.rs              # should only declare base and computation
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
# ✅ Correct: each module's tests are independent
src/frontend/core/types/
├── mod.rs              # only declares pub mod base; pub mod computation;
├── base/
│   ├── mod.rs          # #[cfg(test)] mod tests; — declares the sibling tests/ directory
│   ├── var.rs
│   └── tests/
│       ├── mod.rs
│       └── var.rs
└── computation/
    ├── mod.rs          # #[cfg(test)] mod tests; — declares the sibling tests/ directory
    ├── operations.rs
    └── tests/
        ├── mod.rs
        └── operations.rs
```

**Why is upward aggregation prohibited?** Rust's module system requires `#[cfg(test)] mod tests;` to
determine where the test files are compiled at the declaration site. If `types/mod.rs` declares
`mod tests;`, then the contents of `types/tests/` are private to the `types` module and should not
reach into the territory of `base` or `computation`. Each module's tests should be internal
implementation details of that module, not of the parent module. This rule also applies during
module refactoring: when `types` is split into `base` and `computation`, the tests should follow the
split modules instead of remaining in place. **Test directories do not mirror the source tree; they
follow module boundaries.**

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
modules must not be mixed into a single file.

**Rule 1.4**: Test declarations must use the file form `mod tests;` (with a semicolon), pointing to
the sibling `tests/` directory. The inline form `mod tests { ... }`, which embeds test code directly
in a source file, is **strictly prohibited**.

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

**Why is the inline form prohibited?**

1. Single responsibility for source files: source files contain only implementation, and test files
   contain only tests. Mixing them means scrolling to the bottom of a file to change tests and
   skipping past tests to change implementation.
2. Clear module boundaries: the `tests/` directory provides a physical boundary that makes it
   immediately apparent which modules have tests and which do not.
3. Refactoring safety: the `tests/` directory moves with the module when it is split; inline tests
   must be manually extracted from source files.
4. Code review: source changes and test changes appear in separate files in the PR diff and are not
   mixed together.

### Module Declaration Standards

**Rule 2.1**: Every test file must have a module-level documentation comment `//!` at the top,
stating the specification sources covered by the tests (a language specification section number +
RFC number). If a test does not cite any specification section, that code has no specification basis
and should not exist.

```rust
//! Literal tests — based on Language Specification §2.6
//!
//! §2.6.1: Integers: Decimal, Octal(0o), Hex(0x), Binary(0b)
//! §2.6.2: Floating-point numbers (with a decimal point and exponent)
//! §2.6.3: Strings (escape sequences \\nrt'"\\, \\x, \\u{})
//! RFC-012: F-String interpolation
```

**Why must tests cite the specification?** A test's expected values come from the specification, not
from the "current output of the code." If the code's output changes one day and the test is updated
accordingly, the test protects nothing. Only specification-anchored tests can distinguish an
intentional breaking change from an unintended regression.

**Rule 2.2**: `use` imports in test modules must be precise, naming specific types and functions.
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

**Rule 3.2**: Test function names must be self-explanatory. After reading the function name, a
developer should know what is tested and what is expected. Numeric sequence names are prohibited.

```rust
// 🟢 Good
fn test_skip_semicolon_success() { /* ... */ }
fn test_skip_semicolon_failure_when_identifier() { /* ... */ }

// 🔴 Garbage—completely unclear what is being tested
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

**Rule 4.1**: Every test function must follow a three-part structure: Arrange → Act → Assert, with
the three parts separated by blank lines.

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
must not exceed five lines of logical code. A test exceeding five lines must explicitly mark all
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

**Rule 5.2**: An `unwrap()` / `expect()` in a helper function must print sufficient context when it
panics. A test function body (`#[test] fn ...`) may call `unwrap()` directly—Rust automatically
prints the line number on failure; however, when a helper function fails, the line number points to
the helper's definition and does not show the context of the call site.

```rust
// 🟢 Good—print the source contents when the helper fails
fn run_ok(source: &str) {
    run(source).unwrap_or_else(|e| panic!("Execution failed:\nSource:\n{}\nError:\n{:?}", source, e));
}

// 🔴 Garbage—you cannot see which source file caused the problem
fn run_ok(source: &str) {
    run(source).unwrap();
}
```

**Rule 5.3**: Helper functions should be placed at the top of the test file, immediately after the
`use` imports. If shared by multiple test modules, place them in `tests/mod.rs` and export them with
`pub(crate)`.

### Assertion Style

**Rule 6.1**: Enum variant matching should preferentially use `assert!(matches!(...))`. The
`if let` + `panic!` pattern is prohibited.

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
Replacing `assert_eq!(a, b)` with `assert!(a == b)` is prohibited.

**Rule 6.3**: Every assertion must include a custom error message unless the assertion itself fully
describes the reason for failure.

```rust
// 🟢 Good—makes failures easy to locate quickly
assert!(
    state.infix_info().is_some(),
    "infix_info should handle '{op}'"
);

// 🟢 Good—assert_eq! automatically prints the value diff, so no extra message is needed
assert_eq!(error_count, 0);

// 🔴 Garbage—you only know that "assertion failed"
assert!(state.infix_info().is_some());
```

**Rule 6.4**: Assertions must use the order `assert_eq!(actual, expected)`, with the actual value
first and the expected value second.

### Anti-Pattern Checklist

The following prohibited patterns and their alternatives are:

| Anti-Pattern                                            | Problem                                                                      | Alternative                                                                                    |
| ------------------------------------------------------- | ---------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Inline test `#[cfg(test)] mod tests { ... }`            | Bloats source files, obscures module boundaries, makes refactoring difficult | Put test code in a separate `tests/` directory and declare it with `mod tests;` (see Rule 1.4) |
| Tests accommodate incorrect code behavior               | Hide specification deviations and legitimize bugs                            | Correct the code against the specification and keep the tests unchanged                        |
| Test expectations are inferred from code output         | Turn the test into a "recording of the current implementation"               | Derive expected values from the specification                                                  |
| Permanent `#[ignore]` markers                           | Hide rotting tests                                                           | Fix or delete them                                                                             |
| `println!` debug output                                 | Pollutes test output                                                         | Use explicit assertions with `assert!`                                                         |
| `thread::sleep`                                         | Flaky tests + slow execution                                                 | Use synchronization mechanisms or mocks                                                        |
| Manipulating the real file system in tests              | Slow and non-repeatable                                                      | Use `tempfile`                                                                                 |
| Dependence on test execution order                      | Flaky tests                                                                  | Set up each test independently                                                                 |
| A test function with more than 30 lines of logic        | Nobody can understand it                                                     | Split the test or use a helper function                                                        |
| An `unwrap()` in a helper without context               | Difficult to diagnose                                                        | Use `expect("why")` or a custom panic (see Rule 5.2)                                           |
| Identical setup copied and pasted more than three times | High modification cost                                                       | Extract a helper function                                                                      |

---

## Integration Test Standards

### Test Organization

**Rule 7.1**: Integration tests must be placed in the project root's `tests/` directory. The entry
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

**Rule 7.2**: Each file under `tests/integration/*.rs` must correspond to one test topic (compiler
backends, code generation, executors, etc.) and must not mix topics.

**Rule 7.3**: Integration tests must exercise the project through its public APIs. Directly
referencing internal `crate::` modules from integration tests is prohibited. Use the public
`yaoxiang::` paths.

```rust
// 🟢 Good—through the public API
use yaoxiang::run;

// 🔴 Garbage—bypasses the public API boundary
use yaoxiang::middle::codegen::bytecode::BytecodeFile;
```

### Test Data Management

**Rule 8.1**: Integration tests should preferentially use inline source strings. External fixture
files (placed in `tests/fixtures/`) should only be used when the source exceeds 30 lines.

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

**Rule 8.2**: Fixture files must use the `.yx` extension, and their filenames must describe the
test's intent.

### E2E Coverage Principles

**Rule 9.1**: The integration test for every language feature must cover three paths:

| Path       | Description                                                                     |
| ---------- | ------------------------------------------------------------------------------- |
| Happy path | Valid input produces the expected output                                        |
| Error path | Invalid input produces a clear error message, not a panic                       |
| Boundary   | Boundary values, such as empty input, maximum values, and maximum nesting depth |

**Rule 9.2**: Integration tests must not depend on the network, system environment variables, or
external services.

**Rule 9.3**: After the corpus in `tests/yaoxiang/`, `src/std/tests/`, and
`tests/yaoxiang-multifile/` exits with `check` status 0, `run` must not report errors from the same
families as compile-time errors: E0 lexical/syntax, E1 type, E2 semantic, E3 code generation, E4
generics, or E5 modules. The authoritative mapping from error family to category is `ErrorCategory`
in `src/util/diagnostic/codes/mod.rs`; reporting only E6–E8 (runtime / I/O / internal) from `run`
does not constitute a violation.

The criterion is enforced by `python scripts/ci/check-soundness.py`. It was made blocking on
2026-11-06: when the staging area contains corpus `.yx` files, `pre-commit` runs it with `--strict`;
CI's Test job also runs it on every push; any divergence results in exit 1. `--report-only` is
retained solely as a **manual troubleshooting** mode (it always exits with status 0) and is not part
of any gate. After gating was enabled, any temporary exception must use Part Five of the coding
rules (`// reason:` plus an exemption count in the gate report); **do not** revert the hook to
report-only. The gating criteria (all three known divergence classes reduced to zero + mutation
self-verification + time budget) and the measured figures are documented in the script header
comments.

The criterion surface consists of the three corpus locations above and is derived from the same
source as the recorded set used for the corpus differential baseline. The three E3 criterion
surfaces (`e3005-mono-max-depth`, `e3020-missing-main-binding`, and `e3022-entry-signature` under
`tests/yaoxiang-multifile/`) are recorded with `// expect: compile-error E30XX`: the corresponding
implementation defects were fixed on 2026-11-06 (E3005: `[mono]` is now propagated through the check
chain; E3020 / E3022: entry-contract determination has been added to check). For these three cases,
"success" means compilation failure, so recording them as compile-time rejections is a recording
contract, not a recorded violation. The regression guard has two parts: if the check-side criterion
is rolled back, the expect criterion in `yx_multifile_runner` turns red, while the probe
simultaneously records that `run` still reports the same code as one instance of “check passed ⇒ run
reports E0–E5.”

---

## Benchmark Test Standards

### Criterion.rs Usage Standards

**Rule 10.1**: Benchmark tests must be placed uniformly in the `benches/` directory, with
`benches/lib.rs` as the entry file. Separate files must be used for each test topic.

```
benches/
├── lib.rs              # entry point; defines criterion_group/criterion_main
├── lang_compare/
│   └── fibonacci.rs    # cross-language comparison benchmark
├── parser.rs           # parser benchmark
└── codegen.rs          # code generation benchmark
```

**Rule 10.2**: Every benchmark function must include a module-level documentation comment `//!`
describing the test's purpose and the metric being measured.

```rust
//! YaoXiang interpreter performance benchmark
//!
//! Metric: elapsed time per iteration (wall time)
//! Baseline: native Rust implementation
```

### Preventing Compiler Optimization

**Rule 11.1**: The output of every benchmark must be passed through `criterion::black_box` to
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

**Rule 11.2**: Benchmark input data must be `const` or `lazy_static` and must not be generated
dynamically inside the `iter` closure—otherwise, the measurement includes both data generation and
the logic under test.

### Benchmark Grouping and Naming

**Rule 12.1**: Benchmark test names must follow the format `<module_under_test>_<scenario>`, using
lowercase words separated by underscores. This is consistent with the unit test naming rules.

**Rule 12.2**: Related benchmarks must be logically grouped with `criterion_group!`. Placing every
benchmark in a single group is prohibited.

```rust
criterion_group!(parser, bench_parse_expr, bench_parse_stmt);
criterion_group!(codegen, bench_codegen_module, bench_codegen_switch);
criterion_main!(parser, codegen);
```

---

## Documentation Test Standards

### Use Cases

**Rule 13.1**: Every `pub` function, type, and method must include at least one runnable code
example in its documentation comment. The example is executed by `cargo test --doc`.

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

**Rule 13.2**: Documentation test examples must compile successfully and their assertions must
succeed. Examples with the `ignore` marker are prohibited unless the example demonstrates a
compile-time error.

````rust
/// ```ignore
/// // Shows a compile-time error—can be ignored
/// let x: int = "string";
/// ```
````

### Coverage Requirements

**Rule 14.1**: Documentation tests only need to cover the API's happy path. Edge cases and error
paths are covered by unit tests.

**Rule 14.2**: Example code in documentation tests must be concise—no more than 10 lines. If an
example requires more context, the API design is at fault.

---

## Property Test Standards

### Use Cases

**Rule 15.1**: The following scenarios must use property tests (proptest or quickcheck) instead of
manually written tests for multiple boundary values:

| Scenario                                        | Example                                |
| ----------------------------------------------- | -------------------------------------- |
| Parser round-trip                               | `parse(pretty_print(ast)) == ast`      |
| Serialization/deserialization                   | `deserialize(serialize(data)) == data` |
| Mathematical operation identities               | `a + b == b + a`                       |
| Compiler optimization does not change semantics | `eval(code) == eval(optimize(code))`   |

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
failing input to the `proptest-regressions/` directory. Do not replace it with a manually written
ordinary test.

---

## Coverage Requirements

### Coverage Targets for New Code

**Rule 17.1**: Test coverage requirements for new code are:

| Code type                                        | Line coverage | Branch coverage |
| ------------------------------------------------ | ------------- | --------------- |
| Core compiler modules (frontend/middle/backends) | ≥ 85%         | ≥ 80%           |
| Utility/helper modules (util)                    | ≥ 75%         | ≥ 70%           |
| Runtime modules (vm/runtime)                     | ≥ 80%         | ≥ 75%           |
| Standard library (std)                           | ≥ 75%         | ≥ 70%           |
| Error handling and diagnostics                   | ≥ 90%         | ≥ 85%           |

**Rule 17.2**: Error-handling paths (all `Err` branches) must have 100% coverage. Every user-visible
error message must be verified by a test.

### PR Review Checklist

**Rule 18.1**: Before submitting a PR, the author must check the following items:

- [ ] `python scripts/dev/testsuite.py run fast` passes—before committing, the self-check runs
      `--lib` (src/ unit tests) and the four integration-side targets (`integration` /
      `formatter_integration` / `yx_runner` / `yx_multifile_runner`); the first stage of
      `pre-commit` is this command, and the second runs `cargo test --all --quiet` to block the
      commit
- [ ] `cargo test --doc` passes—doctests are not covered by `run fast` and are backstopped by CI's
      test job
- [ ] `cargo bench` shows no performance regressions (if hot-path code was changed)
- [ ] New code meets the coverage targets
- [ ] Test names comply with the naming standards
- [ ] Every test file declares the corresponding specification section (Rule 2.1)
- [ ] Test expected values come from the specification, not from the "current output of the code"
- [ ] There are no `#[ignore]` markers (unless accompanied by an explicit issue number comment)
- [ ] There are no unnecessary `unwrap()` calls (use `expect` or a custom panic message)
- [ ] The commit message uses the `:white_check_mark: test:` type
- [ ] **No test expectations were changed because "the code behavior differs from the
      specification"—change the code, not the tests**
- [ ] **There are no inline tests** (`#[cfg(test)] mod tests { ... }` must be changed to
      `mod tests;` plus a separate file; see Rule 1.4)

**Rule 18.2**: The reviewer must reject a PR that contains any of the following issues:

- Only happy-path tests, with no error-path coverage
- `thread::sleep` or dependence on execution order in tests
- Test code copied and pasted more than three times without extracting a helper function
- Test names that do not comply with the naming standards
- A permanent `#[ignore]` marker
- **Tests that accommodate incorrect code behavior** (the test is modified instead of the code when
  the code does not conform to the specification)
- **Tests that do not declare the corresponding specification section** (see Rule 2.1)
- **Test expected values derived from code output rather than the specification** (an inferred test
  is effectively no test)
- **Inline tests** (`#[cfg(test)] mod tests { ... }` instead of `mod tests;` plus a separate file;
  see Rule 1.4)
- Tests that only verify that something "does not panic" without asserting specific behavior
- A failing test that exposed a code bug was deleted instead of fixing the code and then seeing the
  test turn green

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

# Show test output (stdout is hidden by default)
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
├── mod.rs          # module declarations + shared helper functions
└── <subject>.rs    # test file corresponding to the source file under test

# Add integration tests under tests/
tests/
├── integration.rs   # Update: add the #[path] declaration
└── integration/
    └── <topic>.rs   # new test file
```

### D. References

- [YaoXiang language specification](../reference/language-spec/index.md) — **the authoritative
  source for tests**
- [Accepted RFCs](../rfc/index.md) — **the authoritative source for design decisions**
- [Rust testing documentation](https://doc.rust-lang.org/book/ch11-00-testing.html)
- [Criterion.rs user guide](https://bheisler.github.io/criterion.rs/book/)
- [proptest documentation](https://docs.rs/proptest/latest/proptest/)
- [Project commit conventions](commit-convention.md)
- [Project contributing guide](contributing.md)

---

> 💡 **Remember**: Tests do not verify whether your code "can run"—they verify whether your code
> conforms to the specification. When the specification changes, the tests change with it. If the
> code is wrong, fix the code; do not fix the test. **Code serves the specification, and tests
> safeguard it. The moment tests accommodate the code, you lose all protection.**
