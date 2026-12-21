---
title: 'CI Integration Guide'
description: 'Integrate yx check and yx format into CI/CD pipelines'
---

# CI Integration Guide

Integrate YaoXiang's static analysis and formatting tools into your CI/CD pipeline to ensure code
quality.

## GitHub Actions

```yaml
name: YaoXiang CI

on:
  push:
    branches: [main, dev]
  pull_request:
    branches: [main]

jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - name: Install YaoXiang
        run: |
          curl -fsSL https://raw.githubusercontent.com/ChenXu233/YaoXiang/main/scripts/install/install.sh | sh
          echo "$HOME/.yaoxiang/bin" >> $GITHUB_PATH

      - name: Type check
        run: yx check --color never --no-progress

      - name: Format check
        run: yx format --dry-run .
```

## GitLab CI

```yaml
yaoxiang-check:
  image: rust:latest
  script:
    - curl -fsSL
      https://raw.githubusercontent.com/ChenXu233/YaoXiang/main/scripts/install/install.sh | sh
    - export PATH="$HOME/.yaoxiang/bin:$PATH"
    - yx check --color never --no-progress
    - yx format --dry-run .
  rules:
    - if: $CI_MERGE_REQUEST_IID
    - if: $CI_COMMIT_BRANCH == "main"
    - if: $CI_COMMIT_BRANCH == "dev"
```

## Exit Codes

| Exit Code | Meaning                                                                          | CI Behavior              |
| --------- | -------------------------------------------------------------------------------- | ------------------------ |
| `0`       | No errors                                                                        | Pass                     |
| `1`       | Errors found during checking; or warnings present when `--deny-warnings` is used | Fail                     |
| `2`       | No `.yx` files found                                                             | Depends on configuration |

## JSON Output Parsing

Use `--json` to obtain machine-readable output:

```bash
yx check --json | jq '.error_count'
```

## Best Practices

1. **Path arguments**: `yx check` checks the current directory by default, but you can specify a
   path: `yx check src/`
2. **Separate checking and formatting**: Run `check` and `format --dry-run` separately to make it
   easier to identify issues
3. **Use `--no-progress`**: Progress bars are unnecessary in CI environments
4. **Use `--color never`**: Avoid contaminating logs with ANSI color codes
5. **Strict mode**: Append `--deny-warnings` so that warnings also cause CI to fail
6. **Cache dependencies**: Use CI caching mechanisms to speed up builds
