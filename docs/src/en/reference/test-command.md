# yx test

Run YaoXiang test files. A test file is an ordinary `.yx` source file that declares assertions and
expectations through the `std.test` standard test module.

## Usage

```
yx test [OPTIONS] [PATH]...
```

## Test Discovery

When `PATH` is not specified, the test scope is determined in the following order:

1. The `patterns` configuration under `[tool.test]` in `./yaoxiang.toml`
2. When no configuration is present, discover `tests/**/*.yx` by default

When `PATH` is specified, only the explicitly provided paths are run (without reading the `patterns`
configuration). The configured exclude patterns and `--filter` are still applied afterward.

Each test file is classified into one of four categories based on its declared expectations (the
schema is stable and intended for consumption by CI):

| Category        | Determination method                                                                                                                       |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| `behavior`      | The file runs successfully and exits with code 0                                                                                           |
| `compile-error` | `check` exits with a nonzero code, and all declared error codes appear (the file is not run)                                               |
| `runtime-error` | `check` must pass, execution must fail, and all declared error codes appear                                                                |
| `invalid`       | The file declaration is invalid (for example, the expected error code contradicts the category); it counts as neither a pass nor a failure |

See [RFC-036](../rfc/accepted/036-test-framework.md) for the expectation declaration grammar.

## Options

| Option            | Description                                                                                   | Default |
| ----------------- | --------------------------------------------------------------------------------------------- | ------- |
| `--filter <NAME>` | Run only test files whose filename contains the substring                                     | None    |
| `--fail-fast`     | Stop after the first failing test file has finished running                                   | No      |
| `-v`, `--verbose` | Show captured stdout/stderr for each test file                                                | No      |
| `--list`          | Only list discovered test files without running them                                          | No      |
| `--no-progress`   | Suppress progress output (headings and PASS lines); failures and the summary are always shown | No      |
| `--json`          | Output a JSON report instead of human-readable text                                           | No      |
| `--parallel`      | Run test files in parallel (one worker per CPU core)                                          | No      |

## Exit Codes

| Exit code | Description                                        |
| --------- | -------------------------------------------------- |
| `0`       | All tests passed (or no test files were found)     |
| `1`       | Failures exist, or an error occurred while running |

## JSON Output Format

When `--json` is used, the output format is:

```json
{
  "summary": {
    "total": 3,
    "passed": 2,
    "failed": 1,
    "skipped": 0,
    "by_kind": { "behavior": 2, "compile-error": 0, "runtime-error": 1, "invalid": 0 },
    "time_secs": 0.512
  },
  "files": [
    {
      "file": "tests/div_zero_err.yx",
      "kind": "runtime-error",
      "passed": false,
      "time_secs": 0.103,
      "exit_code": 1,
      "stderr": "..."
    }
  ]
}
```

- Failed files include `exit_code` and `stderr` (for CI evidence); with `--verbose`, all files
  include `stdout`/`stderr`
- `files` is sorted by path, producing stable output
- `by_kind` always contains the same four keys (`behavior` / `compile-error` / `runtime-error` /
  `invalid`), even when their counts are zero

## Examples

```bash
# Run all project tests
yx test

# Run the specified directory
yx test tests/yaoxiang/

# Run only test files whose filename contains parser
yx test --filter parser

# Stop after the first failure and show captured output
yx test --fail-fast -v

# Only list discovered test files
yx test --list

# CI mode: parallel execution with no progress output
yx test --parallel --no-progress

# Output a JSON report
yx test --json > report.json
```

## CI Integration

```yaml
# GitHub Actions
- name: Test
  run: yx test --parallel --no-progress
```

See the [CI Integration Guide](../guide/ci-integration.md) for detailed CI configuration.

## See Also

- [`yx check`](check-command.md) -- Static checking
- [`yx format`](format-command.md) -- Code formatting
- [RFC-036: std.test Test Framework](../rfc/accepted/036-test-framework.md) -- Test framework design
- [CI Integration Guide](../guide/ci-integration.md) -- CI/CD integration
