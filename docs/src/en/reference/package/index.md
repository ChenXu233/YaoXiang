---
title: 'Package Manager'
description: 'YaoXiang Package Manager Reference Documentation'
---

# Package Manager

YaoXiang includes a built-in package manager that supports project initialization, dependency
management, version locking, and workspaces.

For the complete user-facing workflow, including ready-to-copy repository creation steps, see the
[Package Manager Guide](../../guide/packaging). This page is a reference index.

## Design Principles

- **Declarative dependencies**: Declare required dependencies in `yaoxiang.toml`
- **Deterministic builds**: Lock versions through `yaoxiang.lock` to ensure reproducible builds
- **Local cache**: Download dependencies to `.yaoxiang/vendor/` for offline reuse

## Current Dependency Sources

| Source            | Manifest Syntax         | Status                                                  |
| ----------------- | ----------------------- | ------------------------------------------------------- |
| Workspace member  | `{ workspace = "key" }` | ✅ Available                                            |
| Git repository    | `{ git = "<url>" }`     | ✅ Available                                            |
| Official registry | `name = "1.0.0"`        | ⛔ Not yet implemented (RFC-014a deferred indefinitely) |
| Local path        | `{ path = "../lib" }`   | ⚠️ Known issue; see the guide                           |

When `yx add` is run without `--git` or `--path`, it falls back to the registry source that has not
yet been implemented, and `yx install` subsequently fails.

## Project Structure

The actual output of `yx init` is:

```
my-project/
├── yaoxiang.toml            # Project manifest
├── yaoxiang.lock            # Dependency lock file
├── .gitignore               # Already includes .yaoxiang/
├── tests/                   # Test directory
├── src/
│   └── main.yx              # Entry-point file (lib.yx when using --lib)
└── .yaoxiang/
    └── vendor/
        ├── std/              # Standard library interface file
        └── <package>-<version>/    # Third-party dependency
```

## Command Overview

`yx` provides 21 subcommands, 11 of which are related to package management:

| Command                                     | Description                                         |
| ------------------------------------------- | --------------------------------------------------- |
| [`yx init`](commands#yx-init)               | Initialize a project; supports `--lib`              |
| [`yx add`](commands#yx-add)                 | Add dependencies                                    |
| [`yx install`](commands#yx-install)         | Install dependencies                                |
| [`yx update`](commands#yx-update)           | Update dependencies                                 |
| [`yx list`](commands#yx-list)               | List dependencies and their sources                 |
| [`yx rm`](commands#yx-rm)                   | Remove dependencies                                 |
| [`yx outdated`](commands#yx-outdated)       | Check for upgradable dependencies                   |
| [`yx clean`](commands#yx-clean)             | Clean build artifacts and redundant vendor packages |
| [`yx cache clean`](commands#yx-cache-clean) | Clear the global cache                              |
| [`yx workspace`](commands#yx-workspace)     | Manage workspace members                            |
| [`yx publish`](commands#yx-publish)         | Package and publish                                 |

The remaining subcommands (`run`, `check`, `test`, `build`, `format`, `lsp`, `repl`, `eval`,
`explain`, `dump`) are unrelated to package management.

## Documentation Index

- [Command-Line Interface](commands) - Detailed descriptions of all package management commands
- [yaoxiang.toml Format](manifest) - Project configuration file format
- [yaoxiang.lock Format](lock) - Lock file format
- [Error Codes](error-codes) - Package management errors and how to handle them
- [Package Manager Guide](../../guide/packaging) - Complete user-facing workflow
