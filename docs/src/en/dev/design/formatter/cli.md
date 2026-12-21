---
title: 'yaoxiang format Command-Line Usage'
description: 'Command-line arguments and usage of the formatting tool'
---

# Command-Line Usage

---

## A. Command-Line Usage

```bash
# Format the file (output to stdout)
yaoxiang format file.yx

# Check whether the file is formatted
yaoxiang format --dry-run file.yx

# Format and write to the file
yaoxiang format -w file.yx

# Format all .yx files in the directory
yaoxiang format -w src/
```

---

## B. CLI Arguments

| Argument         | Description                       | Default |
| ---------------- | --------------------------------- | ------- |
| `--dry-run`      | Check mode; does not modify files | false   |
| `-w`, `--write`  | Write mode; modifies files        | false   |
| `--stdout`       | Output to stdout                  | false   |
| `--indent-width` | Indentation width                 | 4       |
| `--line-width`   | Maximum line width                | 120     |
| `--use-tabs`     | Use tab indentation               | false   |
| `--single-quote` | Use single quotes                 | false   |

---

## C. References

- [Issue #13: Implement the yaoxiang format code formatter](https://github.com/ChenXu233/YaoXiang/issues/13)
- [Rustfmt Style Guide](https://rust-lang.github.io/rustfmt/)
- [Test Writing Specification](../../test-specification.md)
