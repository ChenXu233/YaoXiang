---
title: 'yaoxiang.toml Format'
description: 'Description of the project configuration file format'
---

# yaoxiang.toml Format

`yaoxiang.toml` is the YaoXiang project's manifest file, declaring project metadata, dependencies,
and the entry point.

## File Structure

```toml
[package]
name = "项目名称"
version = "0.1.0"
description = "项目描述"
authors = ["作者名"]
license = "MIT"
repository = "https://github.com/org/repo"

[dependencies]
# Runtime dependencies

[dev-dependencies]
# Development dependencies
```

## [package]

| Field         | Type   | Required | Description                                                                    |
| ------------- | ------ | -------- | ------------------------------------------------------------------------------ |
| `name`        | string | Yes      | Project name                                                                   |
| `version`     | string | Yes      | Semantic version number                                                        |
| `description` | string | No       | Project description; **required when `publish` is run**                        |
| `authors`     | array  | No       | List of authors                                                                |
| `license`     | string | No       | License identifier                                                             |
| `repository`  | string | No       | Repository URL; one of the sources for resolving the `publish --github` target |

## Dependency Declarations

### Available Sources

| Source            | Syntax                    | Status                                                   |
| ----------------- | ------------------------- | -------------------------------------------------------- |
| Workspace member  | `{ workspace = "key" }`   | ✅ Available                                             |
| Git repository    | `{ git = "https://..." }` | ✅ Available                                             |
| Official registry | `some-lib = "1.0.0"`      | ⛔ Not yet implemented (RFC-014a indefinitely postponed) |
| Local path        | `{ path = "../lib" }`     | ⚠️ Known issue: cannot `use` after installation          |

### Example

```toml
[dependencies]
# Git dependency (currently the only channel for cross-repository distribution)
some-lib = { git = "https://github.com/example/some-lib", version = "^0.1.0" }

# Workspace member
utils = { workspace = "mylib" }

# Development dependency
test-utils = { git = "https://github.com/example/test-utils" }
```

### Dependency Fields

| Field       | Type           | Description                                                  |
| ----------- | -------------- | ------------------------------------------------------------ |
| `version`   | string         | Version number or version range                              |
| `git`       | string         | Git repository URL                                           |
| `path`      | string         | Local relative path (see the known issue above)              |
| `workspace` | string \| bool | Reference a workspace member or inherit the root declaration |

::: warning The `branch` field is currently ineffective The dependency fields do **not** include
`branch`. Writing `branch = "main"` does not report an error, but it also has no effect—the
dependency is still resolved from the default branch.

When you need to pin a branch, tag, or commit, put the ref in the **query string of the Git URL**:

```toml
[dependencies]
pinned-dev = { git = "https://github.com/example/lib?branch=dev" }
at-tag    = { git = "https://github.com/example/lib?tag=v1.0.0" }
at-rev    = { git = "https://github.com/example/lib?rev=abc1234" }
```

Dependencies pinned in this way are reported as `pinned` by `yx outdated` and do not participate in
version comparisons. :::

## Version Number Syntax

| Syntax              | Description                                     | Example             |
| ------------------- | ----------------------------------------------- | ------------------- |
| `1.0.0`             | **Exact match** (not caret)                     | `"1.0.0"`           |
| `*`                 | Any version                                     | `"*"`               |
| `^1.0.0`            | Caret; allows upgrades within the minor version | `"^1.0.0"`          |
| `~1.0.0`            | Allows patch-version upgrades                   | `"~1.0.0"`          |
| `>=1.0.0`, `<2.0.0` | Lower and upper bounds                          | `">=1.0.0"`         |
| `>=1.0.0, <2.0.0`   | Comma-separated combination                     | `">=1.0.0, <2.0.0"` |
| `1.*`               | Segment-level wildcard                          | `"1.*"`             |

`1.2` and `1` are automatically expanded to `1.2.0` and `1.0.0`, respectively.

## [workspace]

The `yaoxiang.toml` file in the **workspace root directory** uses the `[workspace]` section and does
not contain `[package]`:

```toml
[workspace.members]
app = "app/yaoxiang.toml"
mylib = "mylib/yaoxiang.toml"

[workspace.dependencies]
# Pin versions centrally at the root; members inherit them with { workspace = true }
```

The values of `members` must be **manifest file paths**, not directories. To reference a sibling
member, write `{ workspace = "<key>" }`, where `key` is the name used during registration.

::: warning Difference between the root directory and member directories The workspace root does not
have a `[package]` section, so `list`, `outdated`, and `update` report `missing field package` in
the root directory; run them in a member directory instead. `install`, `workspace`, `publish`,
`cache`, and `clean` are available in the root directory. :::

## Other Sections

| Section      | Description                                                                              |
| ------------ | ---------------------------------------------------------------------------------------- |
| `[lib]`      | Library entry file (relative to the manifest directory)                                  |
| `[[bin]]`    | Binary target entry                                                                      |
| `[run]`      | Default entry point and arguments                                                        |
| `[exports]`  | Mapping from use path prefixes → file paths (cross-package export surface, RFC-015/029f) |
| `[build]`    | Build declarations: strategy, C headers, and tool version requirements (RFC-014b)        |
| `[binaries]` | Prebuilt artifact declarations, platform triple → artifact                               |
| `[i18n]`     | Project-level language configuration                                                     |

## Complete Example

```toml
[package]
name = "web-server"
version = "0.1.0"
description = "一个简单的 Web 服务器"
authors = ["开发者 <dev@example.com>"]
license = "MIT"
repository = "https://github.com/org/web-server"

[dependencies]
some-lib = { git = "https://github.com/example/some-lib", version = "^0.1.0" }
mylib = { workspace = "mylib" }

[dev-dependencies]
test-utils = { git = "https://github.com/example/test-utils" }
```
