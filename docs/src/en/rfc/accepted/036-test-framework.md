---
title: 'RFC-036: std.test Test Framework and the yaoxiang test Command'
status: 'Accepted'
author: 'Chen Xu'
created: '2026-07-26'
updated: '2026-09-02'
accepted: '2026-08-02'
issue: '#94, #95, #221, #319'
---

# RFC-036: std.test Test Framework and the yaoxiang test Command

## Summary

This RFC introduces the standard `std.test` module and the `yaoxiang test` CLI subcommand for
YaoXiang. Test files are ordinary `.yx` files, with overall pass/fail status determined by the
subprocess exit code; each file may contain multiple test functions—assertion failures are
represented as `Err` values (value semantics), and the suite collects per-test verdicts (§7). The
`std.test` module is implemented entirely in YaoXiang and is the first dogfooding library.
`yaoxiang test` is a CLI tool, not a compiler feature—it requires no changes to the parser, IR,
bytecode, or executor.

## Motivation

### Why Is a Test Framework Needed?

YaoXiang's current test coverage relies on Rust-side `#[test]` functions and `tests/` integration
tests. This means:

1. Unit tests for the standard library (`std.math / std.list / std.dict / std.convert / std.io`)
   cannot be written in YaoXiang
2. Unit-test coverage for each standard-library module is blocked because no usable test
   infrastructure exists
3. Regression tests for language features (such as the RFC-032 changes to spawn semantics) lack
   automation

### Key Constraints

- **17-keyword iron rule**: Do not introduce any new keywords or syntactic constructs
- **Zero compiler changes**: Do not touch the parser, IR, bytecode, or executor
- **Dogfooding first**: The test library is written in YaoXiang and is the first dogfooding library

## Architecture

```
┌──────────────────────────────────────────────────────────────┐
│                    yaoxiang test                              │
│                                                              │
│  CLI 层:  yaoxiang test [--filter --fail-fast --json ...]    │
│              │                                               │
│  发现层:    读取 yaoxiang.toml → [tool.test] patterns         │
│              默认: tests/**/*.yx                              │
│              │                                               │
│  执行层:    对每个文件: yaoxiang run <file>                    │
│              检查 exit code → 串行执行                        │
│              │                                               │
│  报告层:    PASS/FAIL → 汇总                                  │
│              支持 --json / --verbose / --fail-fast            │
│                                                              │
│  断言层:    std.test (纯 YaoXiang，自举)                      │
│              底层: std.assert.assert                          │
│              诊断: f"Expected {expected}, got {actual}"       │
└──────────────────────────────────────────────────────────────┘
```

### Core Principles

1. **The test framework is not a compiler feature; it is a CLI tool**—`yaoxiang run` can already
   "execute tests"; `yaoxiang test` simply runs all files and presents a report
2. **Zero compiler changes**—no `@test` annotation scanning, bytecode metadata sections, or special
   executor entry points
3. **Dogfooding**—the `std.test` module is implemented entirely in YaoXiang, with lower-level
   capabilities provided by `std.assert` / `std.result`
4. **Test files are ordinary `.yx` files**—each file runs as a subprocess, with its exit code
   determining overall pass/fail status
5. **Assertion failures are values, not process events**—test functions return `Result`, assertion
   failures are represented as `Err`, and the suite collects per-test verdicts (§7); process-level
   abort is reserved for runtime guards and is not used for test assertions

## Detailed Design

### 1. CLI Design

```
yaoxiang test [OPTIONS] [PATHS]

Arguments:
  [PATHS]...      指定测试文件或目录（默认: 从 yaoxiang.toml 读取，否则 tests/）

Options:
  --filter <NAME>     只跑文件名包含 <NAME> 的测试
  --fail-fast         遇到第一个失败就停止
  --verbose, -v       显示每个测试的详细 stdout/stderr
  --list              只列出测试文件，不跑
  --no-progress       不显示进度输出（表头与 PASS 行）；FAIL 明细与汇总保留（CI 场景）
  --json              输出 JSON 格式结果（CI 集成用）
  --parallel          并行执行（每核一个 worker；与 [tool.test].parallel 取或）
```

#### Output Format

**Default output** (per-test verdicts are collected by the in-file suite; see §7):

```
Running 3 test files...

tests/math_test.yx ........................ PASS (0.002s)
tests/list_test.yx ........................ FAIL (0.003s)
  `-- [FAIL] push_grows_len: Expected 3, got 2
  `-- [ ok ] pop_returns_last
Results: 2 files passed, 1 file failed, 0 skipped (0.006s)
Categories: 2 behavior, 0 compile-error, 0 runtime-error
```

**JSON output** (`--json`):

```json
{
  "summary": {
    "total": 3,
    "passed": 2,
    "failed": 1,
    "skipped": 0,
    "by_kind": { "behavior": 3, "compile-error": 0, "runtime-error": 0, "invalid": 0 },
    "time_secs": 0.006
  },
  "files": [
    { "file": "tests/math_test.yx", "kind": "behavior", "passed": true, "time_secs": 0.002 },
    {
      "file": "tests/list_test.yx",
      "kind": "behavior",
      "passed": false,
      "time_secs": 0.003,
      "exit_code": 1,
      "stderr": "error [E1024]: one is not two",
      "tests": [
        { "name": "push_grows_len", "passed": false, "error": "Expected 3, got 2" },
        { "name": "pop_returns_last", "passed": true }
      ]
    }
  ]
}
```

- Failed files additionally carry `exit_code` and `stderr` (child-process diagnostics with ANSI
  sequences stripped, for CI evidence); when `--verbose` and `--json` are combined, all files carry
  `stdout` / `stderr`
- `--no-progress` suppresses only progress output (the header and PASS lines)—FAIL details and the
  summary are always output, and failures must never be silent; `--list` outputs one test-file path
  per line without executing anything
- Each file carries a `kind` (behavior / compile-error / runtime-error / invalid, §8.2), and the
  summary carries `by_kind` execution counts (four fixed keys, excluding skipped); the
  human-readable summary also includes a `Categories:` distribution line
- Under `--parallel`, human-readable progress lines are streamed in **completion order** (with whole
  blocks remaining uninterleaved), while JSON `files` are sorted by `file` path to ensure stable
  output (friendly to CI diffs)
- The per-file `tests` array comes from suite collection under §7 and takes effect as the
  value-based model is rolled out
- The official CI (`.github/workflows/ci.yml` test job) consumes this format as follows: the Cargo
  side runs `--test integration` (CLI integration) and `--test yx_runner` (dual-root corpus guard),
  followed by stratified execution with `yaoxiang test --json --parallel`—the default mode (language
  corpus) and explicit `src/std/tests` (library layer) each produce a report. The summary table
  (total / passed / failed / skipped / time_secs and by_kind) is written to the job summary, failed
  files print `kind` / `exit_code` / `stderr` as evidence, and any suite exiting nonzero causes the
  job to fail

### 2. yaoxiang.toml Configuration

Configuration is placed under `[tool.test]`, following RFC-015's `[tool.*]` convention for
third-party extensions:

```toml
[project]
name = "my-project"

[tool.test]
patterns = ["tests/**/*.yx"]
exclude = ["tests/fixtures/**"]   # Matches are removed from the discovered set (also excluded by --list)
parallel = true                   # Run in parallel (ORed with the --parallel flag)
```

- The default is `patterns = ["tests/**/*.yx"]`—users can use the framework immediately with zero
  configuration
- `exclude` has the same form as `patterns` (literal paths or `root/**…`, always matched by path
  prefix); an excluded file is not a test, and fixtures that require runtime-behavior verification
  should be run directly with `yaoxiang run`
- **Single-file mode (`yaoxiang test foo.yx`) runs directly without reading configuration**—with
  explicit paths, neither the `exclude` nor `parallel` configuration keys apply (except when
  supplied as a flag)
- The test framework may eventually be split into a separate repository (the `[tool.test]` location
  remains unchanged)

### 3. std.test Module (Pure YaoXiang)

```yaoxiang
// std/test.yx — Pure YaoXiang test assertion library (standard value-semantics form, implemented)
// The first dogfooding library: YaoXiang's test library is written in YaoXiang.

use std.result

assert_eq: (a: Any, b: Any) -> Result(Void, String) = (a, b) => {
    if a == b { return result.ok(void) }
    return result.err(f"Expected {b}, got {a}")
}

assert_ne: (a: Any, b: Any) -> Result(Void, String) = (a, b) => {
    if a != b { return result.ok(void) }
    return result.err(f"Expected not equal to {b}, got {a}")
}

assert_true: (cond: Bool) -> Result(Void, String) = (cond) => {
    if cond { return result.ok(void) }
    return result.err(f"Expected true, got {cond}")
}

// assert_not uses the same implementation as assert_false; see §8.1 for assert_err / assert_err_code
```

- Assertion functions use **value semantics**: they return `Result(Void, String)`, express failures
  as `Err(diagnostic information)`, and do not abort the process—the §7 suite uses this to collect
  per-test verdicts. The process-level abort semantics of `std.assert.assert` remain available for
  runtime guards and are excluded from the test-assertion path. The Ok payload is `Void`
  (`type-system.md` specifies unit; `()` is an empty Tuple, and the two are not mixed—this is
  finalized)
- **Seven-function family (delivered; the abort transition version was removed)**: the value-based
  `assert_eq` / `assert_ne` / `assert_true` / `assert_false` + `assert_not` (the same implementation
  as `assert_false`, reserved for a future `!assert` form) + `assert_err` (§8.1)
  - `assert_err_code` (§8.1 error-code assertions)
  - `assert_approx_eq(a: Float, b: Float, eps: Float)` (Phase 3): decides using `|a - b| <= eps`,
    with `eps` always **explicitly supplied by the caller**—tolerance is part of the test contract
    and has no hidden default; a negative `eps` produces `Err` at the declaration site, and NaN
    always produces `Err`
- `assert_eq` / `assert_ne` use **explicitly annotated `Any` parameters**—`==`/`!=` and f-string
  interpolation work correctly on `Any` and do not depend on the generics system. Parameters **must
  be explicitly annotated**: unannotated parameters fail the native generic `&Result(T, E)` call
  check (confirmed by the R1 probe)
- `assert_false` / `assert_not` express negation as `cond == false` (the unary `not` syntax is not
  yet implemented and may be adopted after stabilization; the unary `!assert` form has the same
  dependency)
- Block body + explicit `return` form: the type of the then arm of an if expression is discarded
  during checking, making an if expression whose two arms are `Result` values a type-checking blind
  spot; the implementation avoids this form
- `std.test` depends on no native code and is implemented entirely in YaoXiang

### 4. Standard-Library Loading Mechanism (Key Design)

**Phase 1: Embedded in the Binary**

`std/test.yx` (and all future standard-library modules written in YaoXiang) is embedded in the
binary at build time:

```rust
// build.rs or a build script, automatically generated
pub const STD_YX_FILES: &[(&str, &str)] = &[
    ("std/test.yx", r#"..."#),  // Source text
    // More in the future
];
```

The module system (RFC-029) provides the integration point: the Registry holds both native modules
and source modules, while the orchestrator handles multi-file orchestration. The resolution order
for `use std.test` is:

1. First, look for a Rust native module (the existing mechanism, such as `std.assert`)
2. If no match is found, search the embedded `STD_YX_FILES`—on a match, use a **virtual path** (such
   as `<std>/test.yx`) as the seed module, inject it into the orchestrator, and run it through the
   normal frontend pipeline (parse → typecheck → IR)
3. If no match is found, use filesystem discovery (user modules)

A `use std.assert` inside an embedded source module is resolved normally by the resolver to the
native registry—native and source modules coexist in the Registry, so cross-kind dependencies work
naturally. Embedded modules are **compiled on demand**: they enter the pipeline only when imported.

Advantages:

- `use std.test` works in single-file mode as well
- The standard-library version is strictly bound to the binary, preventing version mismatches
- Users do not need to configure a standard-library path

**Future: Filesystem-Based Standard Library**

Once the YaoXiang project model matures, the standard library will move to a filesystem-based form.
See the update to RFC-014.

### 5. Discovery and Execution

**Precondition (review decision)**: the CLI's `run` command must be integrated with the
orchestrator. The current CLI `run` path uses the single-file pipeline (`run_file_with_diagnostics`)
and cannot resolve user-module imports; the subprocess model of `yaoxiang test` inherits CLI
capabilities, and importing project modules from test files is a core use case. Therefore, Phase 1
first delegates the CLI `Run` source branch to `run_project` (the orchestrator, with recursive
directory discovery); on-demand discovery along `use` imports is layered on later as a pure
performance optimization. Single files without imports behave equivalently through the orchestrator,
and the bytecode path remains unchanged.

**Discovery phase**:

1. If `[PATHS]` are specified, use those paths directly
2. Otherwise, read `[tool.test].patterns` from `yaoxiang.toml`
3. If no configuration exists, default to `tests/**/*.yx`
4. Apply `--filter` filtering (the filename must contain the filter)
5. The discovery scope defines the test tier (§9): default patterns cover only the
   language-availability corpus; the library-test tier (such as `src/std/tests/`) is discovered
   through explicit paths or package configuration and is not mixed into the default scan
6. **A project directory is not a loose collection of tests**: when recursive discovery encounters a
   directory containing `yaoxiang.toml`, that directory is a **project** (the manifest is the
   project identity marker and the basis for determining the Bin role), and only its conventional
   entrypoint `main.yx` is included in discovery—there is no recursion and no collection of the
   other `.yx` files in the same directory (they are project modules imported by `use`). The
   rationale is that module files have no `main` by definition, so running one independently
   necessarily reports a "missing main binding"; placing non-test `.yx` files (fixtures or library
   modules) under `tests/` is also a **valid layout**. Discovery must not rely on the invalid
   assumption that every `.yx` file under `tests/**` can run independently. If a project directory
   has no entrypoint, no files are discovered (a project is not a loose test set), and this does not
   constitute an error boundary
7. **A `.yx` file that does not belong to any project directory is treated as a test target**—this
   is the definition of the default rule. If a non-test helper `.yx` file must be placed there, put
   it in a project directory or exclude it through `[tool.test].exclude` (the existing Phase 3
   mechanism)

**Execution phase**:

1. Route each file for execution according to its header directives (the directive grammar is
   described in §8.2 and parsed through `src/util/test_markers.rs`, shared with yx_runner):
   - Behavior tests: `yaoxiang run <file>` subprocess (runtime errors include the source location
     and stack frame by default—debug_map is generated by default, and stack traces output
     `file:line:col`); a `// mode:` declaration selects the subprocess `--runtime` mode
   - Compile-time rejection tests: a single `yaoxiang check <file>` step
   - Runtime-failure tests: two steps, `check` (must pass) followed by `run` (must fail)
2. A file with `// skip: <reason>` is not executed and is counted as skipped in the report
3. Verdicts and expected codes are compared according to the §8.2 verdict matrix; a directive
   parsing failure prevents execution and results in an immediate FAIL (construction-time rejection)
4. Capture stdout/stderr for reporting
5. Execution is serial by default; `--parallel` (or `[tool.test].parallel`) starts a worker pool
   sized to the number of available cores, with each file still running as an independent
   subprocess—skip/invalid entries are handled first in discovery order, execution results are
   streamed in completion order, and JSON is sorted by path (Phase 3)
6. If `--fail-fast` is specified, stop scheduling new files immediately after the first FAIL; in
   parallel mode, files already in flight are allowed to finish and are included in the results

### 6. Test Isolation

Test isolation is naturally provided by process-level boundaries:

- Each test file runs in an independent subprocess
- Each subprocess has an independent Heap, Frame, and NativeContext
- A panic in one test file cannot affect other test files
- No additional mechanism for an isolated Heap context is required
- **Parallel execution (Phase 3) does not extend the isolation boundary**: subprocesses share the
  current working directory (CWD), so parallel tests must not use files at the same path within the
  CWD—file-I/O tests should use unique filenames and clean them up when finished

### 7. Suites and Multiple Tests (Value-Based Model)

A test file may contain multiple tests. The in-file organization method (implemented) is:

```yaoxiang
// tests/list_test.yx
use std.list
use std.result
use std.test

push_grows_len: () -> Result(Void, String) = () => {
    xs = [1]
    extended = list.push(xs, 2)
    test.assert_eq(list.len(extended), 2)
}

pop_returns_last: () -> Result(Void, String) = () => {
    mut xs = [1, 2]
    last = list.pop(xs)
    test.assert_eq(last, 2)
}

main: () -> Void = {
    test.suite([
        ("push_grows_len", () => push_grows_len()),
        ("pop_returns_last", () => pop_returns_last()),
    ])
}
```

- Each test is a zero-argument function returning `Result(Void, String)`; assertion failures are
  expressed as `Err` (§3 value-semantic assertion family) and do not interrupt the
  process—subsequent tests continue to run
- `test.suite` invokes each test and collects the results: a non-Ok result records the test name and
  diagnostic, while Ok is silent; after all tests have run, any Err causes an abort through
  `std.assert.assert`, with failure details attached (`N of M test(s) failed` plus one
  `[FAIL] name: diagnostic` entry per failure)—the file exit code is nonzero (§5 verdict rules
  remain unchanged). This abort is a runtime guard in the test binary, not part of the assertion
  path; when all tests are Ok, the process exits silently with code 0
- Top-level test functions are registered **in closure form** (`("name", () => test_fn())`):
  referencing a top-level function name as a value is not yet supported (an IR-level limitation,
  `E3006`)—calling a global function from within the closure is unaffected
- The runner sees only the file and performs no function-level scanning: per-test verdicts come
  entirely from collection within the suite, and the file's internal structure is transparent to the
  runner—the zero-compiler-change principle remains intact
- Explicitly not adopted: an in-process catch boundary (17-keyword iron rule); runner-level
  per-function entry invocation (limited to internal scenarios such as §8.2 compilation failures)
- The API shape is finalized: `suite(tests: List((String, () -> Result(Void, String)))) -> Void`;
  duplicate names are not detected (names are used only for reporting); `--filter` filters by
  filename and is unaware of test names within a suite

### 8. Negative Tests (Expected Failures): A Three-Layer Design

Negative tests are divided by the layer at which the failure occurs, with each layer assigned to the
appropriate place:

#### 8.1 Value-Level Negatives (General-Purpose and User-Facing)

The operation under test returns a `Result`, and the test expresses the expected failure with an
ordinary assertion:

```yaoxiang
r = range.iter(invalid_range)
test.assert_err(r)
e = result.unwrap_err(r)
test.assert_eq(result.code(e), "E6009")
// Or use the one-call form (the code exists only on the std Error carrier, with E fixed to Error):
test.assert_err_code(r, "E6009")
```

- `assert_not` / `assert_err` / `assert_err_code` have been delivered with the value-semantic family
  (§3); the unary `!assert` form will be provided after the `not` syntax is implemented (under the
  same constraint as `assert_false`'s `cond == false`)
- Error-code assertions depend on the `Error` value carrying a machine-readable `code`
  field—implemented as `Error = { code, message }` (native `error_new(code, message)`). It is read
  by obtaining the carrier with `result.unwrap_err(r)` and then using the `result.code(e)` /
  `result.message(e)` accessors (the design-stage estimates `error_new_with_code` naming, exported
  code constants, and `err.code` field access were not adopted—the language has no Struct field
  access, and code constants are not exported)
- As Result migration proceeds, fallible operations gradually return `Result`, and file-level
  negative markers in the corpus are gradually migrated to in-file assertions

#### 8.2 File-Level Negative Directives (For Language Designers Only)

Compilation is all-or-nothing for an entire file, so "this line should not compile" cannot be
expressed within a file; runtime failures likewise require file-level expression (for example, when
a suite contains a test that must fail). The expected result is declared through **structured
directives** in the file header, and the runner applies **routed verdicts** based on the expected
category (routing and the directive grammar are finalized).

Header directive grammar (`// key: value`, within the first 16 lines, with strict token matching):

```text
// expect: compile-error E1002 [E1003 ...]   Compile-time rejection test
// expect: runtime-error E6003 [...]         Runtime failure test
// skip: <reason>                              Skip execution; count as skipped
// mode: embedded|standard|full              Subprocess --runtime mode (consumed only by the run step)
```

- No `expect:` directive means a behavior test. `expect:` is the **sole declaration of
  expectations**—the `[test:error]` boolean marker and Chinese `预期:` prose code extraction are
  deprecated: a boolean marker and an expectation line are two loosely coupled facts that will
  inevitably drift if maintained only through discipline; a strict English token grammar lets the
  runner parse mechanically (the kind and code are fixed tokens, and any extra token after the code
  is a parsing failure). A parsing failure means no execution and an immediate FAIL—there is no
  silent degradation path for an incorrectly declared directive (construction-time rejection)
- **Compile-error category**: a single `check` step—it must fail and its output must contain every
  `[EXXXX]`; successful compilation is a FAIL (the expected error did not occur), and rejection with
  a mismatched code is also a FAIL. Syntax errors (the E1xxx parser stage) and semantic errors
  (E2xxx and above) do not have separate categories—the expected code itself pins the stage
- **Runtime-error category**: a two-step verdict—`check` must **succeed** (the compiler is not at
  fault), and `run` must fail with output containing every `[EXXXX]`. A compilation-stage failure is
  a FAIL (the opposite of the compile-error category; this prevents the "compilation unexpectedly
  passed but execution happened to fail" case from escaping detection)
- This is isomorphic to industry practice: Rust compiletest `//~ ERROR`, Go `// ERROR "regexp"`, GCC
  `dg-error`, and Clang `expected-error` all declare expectations in fixture comments and have the
  harness compare them bidirectionally. They use line-level anchoring because a multi-diagnostic
  compiler must distinguish multiple expectations in the same file; this compiler stops at the first
  error and produces one diagnostic per file, so file-level expectations are isomorphic to the
  compiler's actual behavior—line-anchored forms may be added to the grammar after error recovery is
  implemented (Cranelift filetests combine file-header directives with function-level expectations
  in a similar hybrid form)
- Known rendering debt: parse-time diagnostics are currently emitted in Debug form (`code: "E0012"`
  rather than `[E0012]`), and the code scanner accepts both forms; strict form will be restored
  after diagnostic rendering is unified
- **This mechanism serves only the corpus in this repository and is not part of the user-facing test
  framework**; the dual-runner verdict convention has been consolidated: yx_runner (`cargo test`)
  and `yaoxiang test` share the header-directive parser at `src/util/test_markers.rs`, and the
  06-compile-errors directory convention has been removed. The reporting layer provides category
  counts: the human-readable summary includes a `Categories:` line, the JSON summary includes
  `by_kind` (behavior / compile-error / runtime-error / invalid, with skipped counted separately),
  and each file includes `kind`

#### 8.3 Runtime Hard Failures (Folded into Result Migration)

There is no dedicated mechanism—operations that can fail return `Result` following the language's
direction, and tests consistently use §8.1. Process-level aborts (such as assertion violations or
runtime argument mismatches) gradually converge to values as Result migration proceeds, and the test
framework provides no dedicated semantics for them. Note that the "runtime-error category" marker in
§8.2 is a file-level verification channel in the runner for operations that cannot yet be migrated
to Result; this does not contradict this section's semantic direction—the former is the migration
channel, while the latter is the endpoint.

### 9. Test-System Tiers: Language Corpus and Library Tests (Finalized)

Tests are divided into two tiers by **the object under test**, each with its own ownership and
maintainer; the marker system (§8.2) and assertion library (§3) are shared by both tiers:

**First tier: Language-availability corpus (`tests/yaoxiang/`)**

- The object under test is **the language itself**—the parser, type system, modules, concurrency,
  ownership, compile-time rejection, and runtime semantics; directories are organized according to
  language-specification chapters
- std is used in the corpus only as an **assertion tool** (`std.assert` / `std.test`) and is never
  tested—library API behavior does not belong to language availability
- The corpus is divided into behavior tests / compile-time rejection tests / runtime-failure tests
  according to §8

**Two forms of the first tier**: single-file corpus items (one `.yx` file is one independently
runnable program) and **project fixtures** (one directory per fixture, containing `yaoxiang.toml`,
an entrypoint `main.yx`, and module files, such as `tests/yaoxiang-multifile/`; see the multifile
corpus location for the project-level contract). Project-fixture module files are not test
targets—default discovery selects only their entrypoint (§5 item 6), while the project semantics of
the entire fixture are verified by a dedicated runner (`cargo test --test yx_multifile_runner`).

**Second tier: Library tests (distributed with the library)**

- The object under test is the **public API contract of a library** (such as `list.push` behavior or
  `result.code` semantics)
- Tests are written in the library's own package: the std package is `src/std/`, and its YX-level
  tests belong in `src/std/tests/` (colocated with the implementation; this directory coexists with
  Rust unit tests, but the file types do not overlap); the tests for `std.test` itself are also
  located there (testing std.test with std.test, completing the dogfooding loop)
- Future user packages follow the same convention: tests live inside the package and are discovered
  through that package's `[tool.test]` configuration (previewing the test layout described by the
  RFC-014 package manager)
- The library-test tier is not included in the default patterns (the default `tests/**/*.yx` covers
  only the language tier): it is discovered through an explicit path (`yaoxiang test src/std/tests`)
  or package configuration; CI runs the tiers separately

`src/std/tests/` houses the library tests: all 19 original files from `tests/yaoxiang/07-std/` are
library tests (the objects under test are the API contracts of std modules; `?` propagation,
automatic borrowing, and generic instantiation serve only as carriers there). yx_runner uses
dual-root discovery (`tests/yaoxiang/` + `src/std/tests/`), while the default patterns cover only
the language tier and integration tests codify the library-layer contracts; the language corpus
retains only language-feature tests.

## Relationship to Existing Systems

| Item                                                 | Relationship                                                                                                                        |
| ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| Rust `#[test]`                                       | Unchanged; compiler-internal tests continue to use Rust                                                                             |
| Existing `.yx` integration tests (`tests/yaoxiang/`) | Discovered and executed by `yaoxiang test`                                                                                          |
| `std.assert.assert(cond)`                            | Retained for runtime guards; the value-semantic `std.test` assertion family is based on `std.result` (§3, §7)                       |
| Module system (RFC-029)                              | Embedded source modules are integrated through Registry/orchestrator; integrating CLI `run` with the orchestrator is a prerequisite |
| Corpus refactoring (`io.println` → `assert.assert`)  | Fully aligned with the direction of `yaoxiang test`                                                                                 |
| `@` annotations                                      | Not used; no `@test` is introduced                                                                                                  |

## Implementation Strategy

### Phase 1: Core Functionality

Scope of changes:

- `src/util/diagnostic/mod.rs` / `src/main.rs` — delegate the CLI `Run` source branch to
  `run_project` (prerequisite for multi-file execution)
- `src/main.rs` — add the `Test` subcommand
- `src/std/test.yx` — add the pure YaoXiang module
- `build.rs` — embed `std/*.yx` in the binary
- orchestrator / Registry — support loading `.yx` modules from embedded sources through virtual
  paths
- RFC-015 configuration parsing — the `[tool.test]` section
- Subprocess execution and reporting

Deliverables:

- `yaoxiang test` is fundamentally usable
- 4 assertion functions in `std.test`
- Default `tests/**/*.yx` discovery
- Serial execution and the default output format

### Phase 2: Refinement

- `--filter` / `--fail-fast` / `--verbose` arguments
- `--json` output (CI integration)
- `--list` option
- `--no-progress` option

### Phase 3: Advanced Features (Delivered)

- `--parallel` parallel execution (worker pool with an independent subprocess per file; the
  `[tool.test].parallel` configuration key has the same effect)
- `[tool.test].exclude` configuration (prefix-based removal; `--list` applies the same exclusions)
- `assert_approx_eq` (Float assertion with an explicit `eps`, §3)

## Risks and Mitigations

| Risk                                                                          | Probability | Mitigation                                                                                                                                                                                                    |
| ----------------------------------------------------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| f-string interpolation fails on `Any`                                         | None        | Verified (both Int and String work correctly)                                                                                                                                                                 |
| `yaoxiang.toml` configuration parsing is not currently available in the CLI   | Low         | A simple extension with no impact on core functionality                                                                                                                                                       |
| Integrating CLI `run` with the orchestrator introduces behavioral regressions | Low         | The single-file path without imports is equivalent; integration tests cover the orchestrator                                                                                                                  |
| Embedding `.yx` source files in the binary increases binary size              | Low         | The `.yx` source files are extremely small and negligible                                                                                                                                                     |
| Test-loop execution time grows with the corpus                                | High        | The main cost is full compilation per file (185 files measured at 11.3s), not subprocess startup; `--parallel` only alleviates the process-side cost, while compilation cost requires test-loop cache slicing |

## Open Questions

- [x] Can the `use std.assert` reference in `std/test.yx` be resolved correctly?—**Resolved**. After
      the module system (RFC-029) is implemented, native and source modules coexist in the Registry,
      the resolver resolves both uniformly, and cross-kind dependencies work naturally
- [x] Does generic `to_string` in f-strings in test output introduce new type
      constraints?—**Resolved**. Empirically, `==`/`!=` and f-string interpolation both work on
      unannotated parameters (Any), as verified with Int and String, and introduce no new
      constraints
- [x] Is the `?` generic parameter feasible?—**Resolved**: the `?` type syntax does not currently
      exist (and would be silently swallowed; a separate issue tracks it), so the Phase 1 assertion
      functions use unannotated parameters and do not depend on the generics system

## Design Decision Record

| Decision                                                | Decision                                                                                                                                                                                                                                                                                                                                                                                                          | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Test marking method                                     | Do not use `@test` annotations; test files are ordinary `.yx` files                                                                                                                                                                                                                                                                                                                                               | Zero compiler changes, with subprocess isolation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| Assertion approach                                      | The `std.test` module consists entirely of YaoXiang functions                                                                                                                                                                                                                                                                                                                                                     | Dogfooding, with no native code                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Test execution model                                    | Subprocess `yaoxiang run <file>` + exit code                                                                                                                                                                                                                                                                                                                                                                      | Process-level isolation with zero compiler changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Standard-library loading                                | Embedded in the binary for now; filesystem-based in the future                                                                                                                                                                                                                                                                                                                                                    | Version binding and single-file availability                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| Assertion parameter types                               | Unannotated parameters (Any), with no dependency on the generics system                                                                                                                                                                                                                                                                                                                                           | The `?` type syntax does not exist; Any is empirically comparable and interpolatable                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| Multi-file execution                                    | CLI `run` delegates to `run_project` (the orchestrator) as a prerequisite                                                                                                                                                                                                                                                                                                                                         | The subprocess model inherits CLI capabilities; on-demand discovery along `use` imports degrades into a pure performance optimization                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Reporting source locations                              | Runtime errors include source locations by default                                                                                                                                                                                                                                                                                                                                                                | debug_map is generated by default, and stack traces output `file:line:col`; frame attribution through an embedded module (std.test) is not guaranteed and belongs to RFC-034                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| Negative-test layering                                  | General-purpose value-level negatives / structured runner markers for compilation failures (internal only) / hard failures folded into Result migration                                                                                                                                                                                                                                                           | The value-based model is finalized; it replaces the implicit [test:error] convention                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| Multiple tests within a file                            | Standard value-based model: test functions return Result, and the suite collects per-test verdicts                                                                                                                                                                                                                                                                                                                | No catch and no entry-point invocation (entry-point invocation is limited to internal scenarios)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| Error code                                              | Error gains a machine-readable `code` field                                                                                                                                                                                                                                                                                                                                                                       | Supports error-code assertions; compile-time codes are compared by the runner                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| Assertion-library shape                                 | A value-semantic family of 7 functions with a `Result(Void, String)` contract; the abort transition version was removed                                                                                                                                                                                                                                                                                           | Void is the specified unit (`()` is an empty Tuple and the two are not mixed); nested positions are rigidly typed as Any, and unannotated parameters fail native generic checks—parameters must be explicitly annotated (confirmed by the R1 probe)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Test-system tiers                                       | Language corpus (`tests/yaoxiang/`) and library tests (distributed with the library, std → `src/std/tests/`) form two tiers; std is used in the corpus only as an assertion tool                                                                                                                                                                                                                                  | Ownership and maintenance are determined by the object under test; colocating library tests with packages previews RFC-014                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| Discovery semantics: project directory ≠ loose test set | When recursive discovery encounters a directory containing `yaoxiang.toml`, it selects only its conventional entrypoint `main.yx`; the other `.yx` files in the same directory are project modules, not independent test targets. A `.yx` file that does not belong to any project directory is treated as a test target (remaining issue: §5 item 7)                                                             | The original determination of "this is a test" was merely extension matching (`util/test_runner.rs`'s `collect_yx_recursive`), which is invalid: placing non-test `.yx` files (fixtures or library modules) under `tests/` is a valid layout. The same rule forced two escapes (the library-test tier was moved out of `tests/`, and the project-fixture tier was bypassed by giving CI explicit paths); under D3, the rule should be changed rather than bypassed again. Industry practice points in the same direction (Cargo treats only top-level `.rs` files in `tests/` as integration-test targets, while pytest collects files according to the `test_*.py` naming convention). Red then green: `yaoxiang test` without path arguments went from 321 passed / 10 failed → 321 passed / 0 failed, while `tests/yaoxiang` (the CI baseline) remained at 311/0 |
| Negative-marker routing and verdicts                    | Route by expected category: compile-error tests must fail `check`, while runtime-error tests must pass `check` and fail `run`; the report includes category counts                                                                                                                                                                                                                                                | Mixing categories would allow the "compilation unexpectedly passed but execution happened to fail" case to escape detection; the expected code pins the stage, and syntax errors do not receive a separate category                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Header directive grammar                                | Expectations are declared through English structured directives (`// expect:` / `// skip:` / `// mode:`, with a strict token grammar and immediate FAIL on parsing failure); the `[test:error]` boolean marker and Chinese `预期:` prose extraction are abandoned                                                                                                                                                 | Expectations are properties of fixture content, and in-fixture declarations are isomorphic to industry practice (compiletest / Go / GCC / Clang); a central list inevitably becomes stale. Coupling a boolean marker and an expectation line through discipline is a source of defects; a structured grammar lets the runner determine verdicts mechanically without human intervention                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Parallel execution model                                | `--parallel` starts a worker pool with one worker per core (each file still runs in an independent subprocess); skip/invalid entries are processed first in discovery order, execution results are streamed in completion order, and JSON is sorted by path; `--fail-fast` stops scheduling new files (in-flight files finish and are counted); the CWD remains shared and the isolation boundary is not extended | Under the subprocess model, parallelism means OS-thread scheduling and spawning, with no yx-level concurrency; the main execution cost is full compilation per file (see the risk table), so parallelism only alleviates the process-side cost—test-loop cache slicing is the primary mitigation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |

## References

- [RFC-014: Package Management System Design](014-package-manager.md) — Standard-library directory
  structure
- [RFC-015: Configuration System](015-configuration-system.md) — `[tool.test]` configuration section
- [RFC-030: Assert Assertion Mechanism](030-assert-mechanism.md) — Lower-level dependency
- [Rust `#[test]` Mechanism](https://doc.rust-lang.org/book/ch11-01-writing-tests.html) — Reference
  design
