---
title: 'Command-Line Interface'
description: 'Detailed description of all package manager commands'
---

# Command-Line Interface

This page lists the exact arguments for each command. For workflows and scenario selection, see the
[Package Management Guide](../../guide/packaging).

## yx init

Initialize a new YaoXiang project.

### Usage

```bash
yx init [NAME] [--lib]
```

### Arguments

| Argument | Type   | Description                                                     |
| -------- | ------ | --------------------------------------------------------------- |
| `NAME`   | string | Project name; **the current directory name is used if omitted** |

### Options

| Option  | Description                               |
| ------- | ----------------------------------------- |
| `--lib` | Generate a library project (`src/lib.yx`) |

### Artifacts

`yaoxiang.toml`, `yaoxiang.lock`, `.gitignore`, `tests/`, `src/main.yx`, `.yaoxiang/vendor/std/`.

If a parent directory contains `[workspace]`, `init` will **automatically register the new package
as a workspace member** and print:

```bash
✓ Registered to workspace (key 'mylib')
```

::: warning `--lib` produces an empty shell `src/lib.yx` contains only comments and no code, so you
must provide the implementation yourself. :::

---

## yx add

Add a dependency to the project.

### Usage

```bash
yx add <DEP> [--git <GIT> | --path <PATH>] [-v <VERSION>] [-D]
```

### Arguments

| Argument | Type   | Description     |
| -------- | ------ | --------------- |
| `DEP`    | string | Dependency name |

### Options

| Option          | Description                                                                |
| --------------- | -------------------------------------------------------------------------- |
| `--git <URL>`   | Git source; **cross-repository dependencies must specify this explicitly** |
| `--path <PATH>` | Local path (see [Known Issues](../../guide/packaging#能力现状))            |
| `-v, --version` | Version specification; see the table below                                 |
| `-D, --dev`     | Write to `dev-dependencies`                                                |
| `--trust`       | Trust this package's `build.yx`                                            |

### Version Syntax

The version is an **option**, not a positional argument. `yx add foo 1.0.0` reports
`unexpected argument`.

| Syntax              | Meaning                     |
| ------------------- | --------------------------- |
| `1.0.0`             | Exact match (**not** caret) |
| `*`                 | Any version                 |
| `^1.0.0`            | caret                       |
| `~1.0.0`            | Allows patch upgrades       |
| `>=1.0.0`, `<2.0.0` | Lower and upper bounds      |
| `1.*`               | Segment-level wildcard      |
| `>=1.2.3, <2.0.0`   | Comma-separated combination |

`1.2`, `1` are automatically completed to `1.2.0`, `1.0.0`.

### Examples

```bash
# Git source (recommended)
yx add some-lib --git https://github.com/example/some-lib
yx add some-lib --git https://github.com/example/some-lib --version "^0.1.0"

# Development dependency
yx add test-utils --git https://github.com/example/test-utils --dev
```

::: danger Do not omit the source option Without `--git` / `--path`, dependencies fall back to the
official registry source, which has not yet been implemented, so `yx install` will fail. :::

---

## yx rm

Remove a dependency from the project.

### Usage

```bash
yx rm <DEP> [-D]
```

### Options

| Option      | Description                    |
| ----------- | ------------------------------ |
| `-D, --dev` | Remove from `dev-dependencies` |

---

## yx install

Install the project dependencies.

### Usage

```bash
yx install [--trust]
```

### Behavior

1. Resolve the dependencies in `yaoxiang.toml`
2. Download them to `.yaoxiang/vendor/`
3. Generate or update `yaoxiang.lock`
4. Verify that vendor and the lock file are consistent

### Example

```bash
$ yx install
✓ Resolved 1 dependencies:
  some-lib (0.1.0) [Installed]

Updated yaoxiang.lock
```

When `install` is run at the workspace root, dependencies from all members are merged and written to
the root lock file and root vendor directory.

---

## yx update

Update dependencies.

### Usage

```bash
yx update [PKG] [--trust]
```

| Argument | Description                                                  |
| -------- | ------------------------------------------------------------ |
| `PKG`    | Package name to update; if omitted, all packages are updated |

---

## yx list

List the project dependencies and their sources.

### Usage

```bash
yx list
```

### Example

```bash
$ yx list
app v0.1.0

[dependencies]
  mylib = "*"
```

::: warning Unavailable at the workspace root The workspace root manifest has no `[package]`
section, so running the command in the root directory reports `missing field package`. Run it inside
a member directory. :::

---

## yx outdated

Check whether dependencies have newer versions.

### Usage

```bash
yx outdated
```

### Description

- The default branch of Git sources is checked
- path / workspace sources are skipped
- Dependencies pinned to a tag / branch / rev are reported as pinned

```bash
$ yx outdated
All dependencies are up to date.
```

---

## yx clean

Clean build artifacts and packages in vendor that are not referenced by the lock file.

### Usage

```bash
yx clean
```

---

## yx cache clean

Clear the global package cache.

### Usage

```bash
yx cache clean
```

```bash
$ yx cache clean
Cache cleaned (freed 29.70 KB)
```

`cache` currently has only one subcommand, `clean`.

---

## yx workspace

Manage workspace members.

### Usage

```bash
yx workspace list
yx workspace add <PATH> [--as <KEY>]
yx workspace remove <KEY>
```

### Description

- By default, `add` uses the member's `[package].name` as the key; `--as` can specify it explicitly
- `remove` only deregisters the member; the directory is retained
- To reference a sibling member, write `{ workspace = "<key>" }`

### `[workspace]` Section

```toml
[workspace.members]
app = "app/yaoxiang.toml"
mylib = "mylib/yaoxiang.toml"

[workspace.dependencies]
```

::: warning The `members` value is a manifest file path Specifying a directory (such as `"app"`)
results in the misleading `nested workspace is not supported` error. :::

---

## yx publish

Package and publish. The currently available channel is GitHub Release; the official registry has
not yet been implemented.

### Usage

```bash
yx publish --dry-run          # Local validation + packaging; does not publish
yx publish --github           # Publish as a GitHub Release
yx publish --github --no-test # Skip pre-publish tests
```

### Options

| Option      | Description                                                            |
| ----------- | ---------------------------------------------------------------------- |
| `--dry-run` | Validate locally and generate `.yxpkg`, with **zero network requests** |
| `--github`  | Publish as a GitHub Release                                            |
| `--no-test` | Skip pre-publish tests                                                 |

### Prerequisites

`[package].description` is required; otherwise, the command reports
`发布要求 [package] 提供 description`.

### --dry-run

Workflow: run `[tool.test]` → materialize workspace references as `^version` → package → calculate
SHA-256.

```bash
$ yx publish --dry-run
Running pre-publish tests…
No tests found.
✓ Packed mylib/target/yxpkg/mylib-0.1.0.yxpkg (SHA-256 47a2c83…)
```

### --github

Requires the `YX_GITHUB_TOKEN` environment variable. The target repository is determined by
`[package].repository` first, falling back to `git remote origin`.

**`publish` does not create the tag for you**; push it yourself first:

```bash
git tag v0.1.0
git push origin v0.1.0
export YX_GITHUB_TOKEN=<token>
yx publish --github
```

If a Release with the same name already exists, the operation is rejected.

### Not Yet Available

`yx publish` (with no options), `yx login` / `logout`, `yank`, and `--registry <url>` all belong to
the official registry, which has not yet been implemented.
