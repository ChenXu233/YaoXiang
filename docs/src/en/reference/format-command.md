# yx format

Format YaoXiang source code and standardize code style.

## Usage

```
yx format [OPTIONS] <PATH>
```

## Arguments

| Argument | Description                        |
| -------- | ---------------------------------- |
| `PATH`   | Source file or directory to format |

## Options

| Option             | Description                                                                 | Default          |
| ------------------ | --------------------------------------------------------------------------- | ---------------- |
| `-n`, `--dry-run`  | Dry run: show formatting differences without writing them back              | No               |
| `-w`, `--write`    | Write formatted results back in place                                       | No               |
| `--stdout`         | Output to standard output (default when neither `-n` nor `-w` is specified) | `--`             |
| `--no-verify`      | Skip post-format validation (performance optimization)                      | No               |
| `--indent <N>`     | Override the indentation width                                              | Configured value |
| `--line-width <N>` | Override the maximum line width                                             | Configured value |
| `--use-tabs`       | Use tabs for indentation                                                    | Configured value |
| `--single-quote`   | Use single quotes for strings                                               | Configured value |

## Configuration Precedence

Formatting options take effect in the following order of precedence (highest first):

1. Command-line flags
2. Formatting configuration in the project configuration file `yaoxiang.toml`
3. User-level configuration file

For configuration options and default values, see the
[Formatting Configuration Design](../dev/design/formatter/configuration.md).

## Exit Codes

| Exit code | Description                                                                         |
| --------- | ----------------------------------------------------------------------------------- |
| `0`       | Success (including when no formatting is needed)                                    |
| `2`       | Files requiring formatting were found under `--dry-run`, or no `.yx` file was found |
| `1`       | Other errors                                                                        |

## Examples

```bash
# Format and output to standard output (default)
yx format src/main.yx

# Write formatted results back in place
yx format -w src/

# CI check: exit with code 2 when files require formatting
yx format -n .

# Temporarily override indentation and line width
yx format --indent 4 --line-width 100 main.yx
```

## CI Integration

```yaml
# GitHub Actions
- name: Format check
  run: yx format --dry-run .
```

Exit code `2` indicates that files requiring formatting were found. See the
[CI Integration Guide](../guide/ci-integration.md) for detailed CI configuration.

## See Also

- [`yx check`](check-command.md) -- Static analysis
- [`yx test`](test-command.md) -- Run tests
- [Formatting Rules Overview](../dev/design/formatter/formatting-rules/index.md) -- Individual
  formatting rules
- [CI Integration Guide](../guide/ci-integration.md) -- CI/CD integration
