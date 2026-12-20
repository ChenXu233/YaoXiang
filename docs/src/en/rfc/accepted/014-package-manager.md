---
title: 'RFC-014: Package Management System Design'
status: 'Accepted'
author: 'Chenxu'
created: '2026-02-12'
updated: '2026-10-03'
group: 'rfc-014' # 本 RFC 是包管理系统的总纲，子 RFC：014a/014b/014c
issue: '#88'
impl: '100%'
impl_status: 'complete'
---

# RFC-014: Package Management System Design (Overview)

> **Sub-RFCs:**
>
> - [RFC-014a: Registry Protocol Specification](014a-registry-protocol.md)
> - [RFC-014b: Build System and Binary Distribution](014b-build-system.md)
> - [RFC-014c: Workspace Support](014c-workspace.md)

## Abstract

Design a package management system for the YaoXiang language, supporting semantic versioning, local
and GitHub dependencies, a unified import syntax, the `yaoxiang.toml` configuration file, and the
`yaoxiang.lock` lockfile.

## Motivation

### Why is this feature/change needed?

Package management is foundational infrastructure in modern programming language ecosystems. The
YaoXiang language currently lacks:

- A dependency declaration mechanism
- Version management capabilities
- Standard distribution channels

### Current Problems

```
my-project/
├── src/
│   └── main.yx          # Code depends on other modules
├── lib/                  # Manually copied modules
│   ├── foo.yx
│   └── bar.yx
└── ???                   # No standard dependency management
```

## Proposal

### Core Design

**Layered Architecture**:

```
┌─────────────────────────────────────────────┐
│           Resolution Engine                  │ ← 依赖解析
└─────────────────┬───────────────────────────┘
                  │
                  ▼
┌─────────────────────────────────────────────┐
│            Global Cache                      │ ← ~/.yaoxiang/cache/
└─────────────────┬───────────────────────────┘
                  │
                  ▼
┌─────────────────────────────────────────────┐
│              Source Trait                    │ ← 可扩展源
├──────────┬──────────┬──────────┬────────────┤
│  Local   │   Git    │ Registry │   GitHub   │
│  (本地)  │  (VCS)   │  (开放)  │ (Release)  │
└──────────┴──────────┴──────────┴────────────┘
                  │
                  ▼
┌─────────────────────────────────────────────┐
│           Vendor Directory                   │ ← .yaoxiang/vendor/
└─────────────────────────────────────────────┘
```

**Extension Mechanism**: Adding a new Source type only requires implementing the trait, with no need
to modify the resolution engine.

### Example

```bash
# 1. Create the project
yaoxiang init my-project

# 2. Edit yaoxiang.toml to add dependencies
[dependencies]
foo = "^1.0.0"
bar = { git = "https://github.com/user/bar", version = "0.5.0" }

# 3. Install dependencies
yaoxiang add foo

# 4. Use in code
use foo;
use bar.baz;
```

### Project Structure

```
my-project/
├── yaoxiang.toml        # Package configuration
├── yaoxiang.lock        # Lockfile (automatically generated)
├── src/
│   └── main.yx
└── .yaoxiang/
    └── vendor/              # Local dependencies
        ├── foo-1.2.3/
        └── bar-0.5.0/
```

## Detailed Design

### Configuration File Format

**yaoxiang.toml**:

```toml
[package]
name = "my-package"
version = "0.1.0"
description = "A short description"
license = "MIT"
authors = ["Your Name <you@example.com>"]
repository = "https://github.com/you/my-package"
keywords = ["cli", "utility"]

[dependencies]
foo = "1.2.3"           # Exact version
bar = "^1.0.0"          # Compatible version
baz = "~1.2.0"          # Patch version
qux = { git = "...", version = "0.5.0" }
local_pkg = { path = "./local-module" }

[dev-dependencies]
test-utils = "0.1.0"

[build]
strategy = "none"       # none | cargo | cmake | custom

[binaries]
"linux-x86_64" = { url = "...", sha256 = "..." }

[workspace.members]     # Workspace root only
core = "packages/core/yaoxiang.toml"
```

**yaoxiang.lock**:

```toml
version = 1

[[package]]
name = "foo"
version = "1.2.3"
source = "git"
resolved = "https://github.com/user/foo?tag=v1.2.3"
integrity = "sha256-xxxx"
```

### Module Resolution Order

> **2026-09-15 Decision: mutually exclusive semantics for core package sources (Python venv / Node
> node_modules style).** Retire the original “5-layer lookup chain” description—vendor and global
> are **mutually exclusive** as the sole core package source; std is embedded in the core source,
> and local modules can override everything else.

**Core Package Source Determination (mutually exclusive; never mixed)**:

- If the project contains `.yaoxiang/vendor/` → **vendor is the sole core package source**. All
  non-local `use` statements are resolved only from vendor. If vendor lacks a package, an error is
  raised immediately with a suggestion to run `yaoxiang install`; there is **no global fallback**.
- Otherwise → **the global source is the core package source** (installation-directory std + global
  cache).

There is no per-package fallback of “if vendor does not have it, fall back to the global
cache”—mixing the two sources is precisely what causes version drift and “it works on my machine”
problems.

#### Project Mode (with yaoxiang.toml)

```
use foo.bar.baz;

查找顺序:
1. ./src/foo/bar/baz.yx     本地模块 —— 最高优先级，可覆盖核心源中的同名模块
2. <核心包源>/foo/bar/baz.yx
   · vendor 模式: .yaoxiang/vendor/<pkg>-<ver>/src/foo/bar/baz.yx
   · 全局模式:   <install-dir>/yx/<ver>/std/foo/bar/baz.yx + ~/.yaoxiang/cache/...
3. std.* 专属兜底: 嵌入二进制（仅 std.* 命名空间）
4. 报错（模块不存在）；vendor 模式下缺包提示 `yaoxiang install`
```

**Project Mode Rules**:

- If vendor exists but is inconsistent with `yaoxiang.lock`, `run`/`build` reports an error and
  suggests `yaoxiang install` (Node semantics: no silent automatic installation).
- By default, when a local module shadows a module with the same name in the core source, a W-level
  shadowing diagnostic is emitted (`--deny-shadowing` can escalate it to an error).
- A `path` dependency is treated as an extension of a local module and is resolved directly by path,
  without going through the core package source.

**std is released with the same version as the toolchain.** std is embedded in the compiler binary;
`std.*` is a reserved namespace and is not shadowed by local modules. `yaoxiang add std@<ver>` is
not provided. RFC-037's `.yaoxiang/vendor/std/` stores interface files for LSP lookup and source
viewing.

#### Single-File Mode (without yaoxiang.toml)

```
use foo.bar.baz;

查找顺序:
1. ./src/foo/bar/baz.yx     本地模块
2. 全局核心包源: <install-dir>/yx/<version>/std/foo/bar/baz.yx
3. 嵌入二进制 std 兜底
4. $YXPATH/foo/bar/baz.yx   （全局路径，预留）
```

**Single-File Mode Rules**:

- There is no concept of project-level dependencies; std comes directly from the global source. The
  global standard library path is tied to the compiler version: `<install-dir>/yx/<version>/std/`.
- Single-file mode never reads `.yaoxiang/` (there is no vendor concept).

### Standard Library Installation Directory Structure

#### Global Standard Library

```
<yaoxiang-install-dir>/
├── yx/                          # YaoXiang language directory
│   ├── 1.0.1/                   # Version directory
│   │   ├── std/
│   │   │   ├── test.yx          # Pure YaoXiang standard library module
│   │   │   ├── math.yx          # Future self-hosted module
│   │   │   └── ...
│   │   └── ...
│   └── 1.1.0/
│       └── std/
│           └── ...
└── bin/
    └── yaoxiang                 # Compiler binary
```

#### Project-Level Standard Library

Projects do not install a separate std package. std is released with the compiler;
`.yaoxiang/vendor/std/` is the interface file directory defined by RFC-037.

```
my-project/
├── yaoxiang.toml
├── yaoxiang.lock
├── .yaoxiang/
│   └── vendor/
│       └── foo-1.2.3/
├── src/
│   └── main.yx
```

**Design Highlights**:

- std is released with the toolchain and uses the same version as the compiler
- Third-party dependencies are managed through add/lock/vendor
- `.yaoxiang/vendor/std/` is used only for LSP lookup and source viewing

### Core Data Structures

```rust
// Dependency source (extensible)
enum Source {
    Local { path: PathBuf },
    Git { url: Url, version: Option<VersionConstraint> },
    Registry { registry: String, namespace: Option<String> },
    GitHub { owner: String, repo: String, ref_: GitRef },  // GitHub native
}

enum GitRef {
    Tag(String),
    Branch(String),
    Rev(String),
    DefaultBranch,
}

// Dependency declaration
enum DependencySpec {
    Version(VersionConstraint),
    Git { url: Url, version: Option<VersionConstraint> },
    Local { path: PathBuf },
    Workspace { member: String },  // Workspace member reference
}

// Resolved dependency (2026-09-15 decision: integrity uses only a single integrity field, in the format "sha256-<hex>"; no duplicate checksum field is provided)
struct ResolvedDependency {
    name: String,
    version: Version,
    source: Source,
    integrity: Option<String>,
}

// Build strategy
enum BuildStrategy {
    None,          // Pure .yx package
    Cargo,         // Invoke cargo build
    Cmake,         // Invoke cmake
    Custom,        // Execute the build.yx script
    Precompiled,   // Use precompiled artifacts directly
}
```

### CLI Command Design

Use a unified approach that integrates the compiler, package manager, and REPL into a single CLI
tool:

#### Single-File Mode vs Project Mode

| Command                   | Single-File | Project Mode | Description              |
| ------------------------- | ----------- | ------------ | ------------------------ |
| `yaoxiang run <file>`     | ✅          | ✅           | Run a file/project entry |
| `yaoxiang build`          | ❌          | ✅           | Build the project        |
| `yaoxiang build <file>`   | ✅          | ✅           | Build a single file      |
| `yaoxiang init <name>`    | ❌          | ✅           | Create a project         |
| `yaoxiang add <dep>`      | ❌          | ✅           | Add a dependency         |
| `yaoxiang update`         | ❌          | ✅           | Update dependencies      |
| `yaoxiang fmt`            | ✅          | ✅           | Format                   |
| `yaoxiang check`          | ✅          | ✅           | Type check               |
| `yaoxiang` (no arguments) | ✅          | ✅           | Enter the REPL directly  |

#### Command Details

| Command                            | Function                                                     | Example                                                                                                 |
| ---------------------------------- | ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------- |
| `yaoxiang`                         | Enter the REPL directly                                      | `yaoxiang`                                                                                              |
| `yaoxiang run <file>`              | Run a single file/project                                    | `yaoxiang run main.yx`                                                                                  |
| `yaoxiang init <name>`             | Create a new project                                         | `yaoxiang init my-app`                                                                                  |
| `yaoxiang build`                   | Build the project                                            | `yaoxiang build`                                                                                        |
| `yaoxiang build <file>`            | Build a single file                                          | `yaoxiang build foo.yx`                                                                                 |
| `yaoxiang add <dep>`               | Add a dependency                                             | `yaoxiang add foo`                                                                                      |
| `yaoxiang add -D <dep>`            | Add a development dependency                                 | `yaoxiang add -D test`                                                                                  |
| `yaoxiang rm <dep>`                | Remove a dependency                                          | `yaoxiang rm foo`                                                                                       |
| `yaoxiang update`                  | Update all dependencies                                      | `yaoxiang update`                                                                                       |
| `yaoxiang update foo`              | Update a specified dependency                                | `yaoxiang update foo`                                                                                   |
| `yaoxiang install`                 | Install all dependencies                                     | `yaoxiang install`                                                                                      |
| `yaoxiang list`                    | List dependencies                                            | `yaoxiang list`                                                                                         |
| `yaoxiang outdated`                | Check for outdated dependencies                              | `yaoxiang outdated`                                                                                     |
| `yaoxiang fmt`                     | Format code                                                  | `yaoxiang fmt`                                                                                          |
| `yaoxiang check`                   | Type check                                                   | `yaoxiang check`                                                                                        |
| `yaoxiang clean`                   | Clean build artifacts                                        | `yaoxiang clean`                                                                                        |
| `yaoxiang task <name>`             | Run a custom task                                            | `yaoxiang task lint`                                                                                    |
| `yaoxiang publish`                 | Publish a package to the Registry                            | Postponed: the official Registry is indefinitely postponed; bare publish reports an error with guidance |
| `yaoxiang publish --dry-run`       | Validate + package `.yxpkg` into `target/yxpkg/`             | `yaoxiang publish --dry-run`                                                                            |
| `yaoxiang publish --github`        | Publish as a GitHub Release (`.yxpkg` asset; tag must exist) | `yaoxiang publish --github`                                                                             |
| `yaoxiang yank <pkg>@<ver>`        | Delete a published version (irreversible)                    | Postponed: with the official Registry                                                                   |
| `yaoxiang login --registry <url>`  | Registry authentication                                      | Postponed: with the official Registry (GitHub currently uses `$YX_GITHUB_TOKEN`)                        |
| `yaoxiang login --github`          | GitHub authentication                                        | Postponed: as above                                                                                     |
| `yaoxiang logout --registry <url>` | Log out                                                      | Postponed: as above                                                                                     |
| `yaoxiang cache clean`             | Clean the global cache                                       | `yaoxiang cache clean`                                                                                  |
| `yaoxiang workspace <cmd>`         | Workspace operations                                         | `yaoxiang workspace list`                                                                               |

#### Command Constraints

```bash
# Single-file mode: yaoxiang.toml is not required
yaoxiang run hello.yx   # ✅ works normally
yaoxiang add foo        # ❌ error: not a project directory

# Project mode: yaoxiang.toml is required
cd my-project
yaoxiang run main.yx    # ✅ run the entry file
yaoxiang build          # ✅ build the project
yaoxiang add foo        # ✅ add a dependency
```

### Backward Compatibility

- ✅ The existing `use` syntax is fully preserved
- ✅ The existing module resolution logic remains unchanged
- ✅ Adding the .yaoxiang/vendor directory does not affect existing projects

### Global Cache

All downloaded dependencies are cached in `~/.yaoxiang/cache/`, and project vendor directories are
copied from the cache.

```
~/.yaoxiang/
├── cache/
│   ├── registry/
│   │   └── foo-1.2.3/
│   ├── git/
│   │   └── github.com-user-bar-abc123/
│   └── binaries/
│       └── foo-1.2.3-linux-x86_64.tar.gz
├── credentials.toml
└── config.toml
```

```toml
# ~/.yaoxiang/config.toml
[cache]
dir = "~/.yaoxiang/cache"
max_size = "2GB"
ttl = "30d"
```

Cache invalidation rules:

- Registry packages: version numbers are immutable and never expire
- Git dependencies: cached by tag/rev and do not expire while the tag remains unchanged
- Manually cleaned with `yaoxiang cache clean`

### Authentication

```toml
# ~/.yaoxiang/credentials.toml
[github]
token = "ghp_xxxx"

[registries.my-company]
url = "https://yxreg.my-company.com"
token = "xxx"
```

- Environment variables take precedence: `$YX_GITHUB_TOKEN`, `$YX_REGISTRY_TOKEN`
- Tokens are never written to `yaoxiang.toml` or `yaoxiang.lock`
- File permissions are 600

### Yank Semantics

`yaoxiang yank foo@1.2.3` performs **deletion + permanent version lockout**:

- The package is completely deleted and cannot be recovered
- The version number is permanently occupied and cannot be republished
- Projects whose existing lockfile references that version report an error and must be upgraded
- **Security purpose**: prevent npm-style supply-chain attacks, where an attacker races to claim a
  deleted version number and inject malicious code

### Registry Protocol

See [RFC-014a: Registry Protocol Specification](014a-registry-protocol.md).

Core design: an open protocol + an adapter layer. The official Registry is the primary channel,
GitHub Release/main branches are supplementary, and custom Registries are supported.

### Build System

See [RFC-014b: Build System and Binary Distribution](014b-build-system.md).

Core design: declarative `[build]` configuration, precompiled-first/source fallback, and support for
cargo/cmake/custom strategies.

### Workspaces

See [RFC-014c: Workspace Support](014c-workspace.md).

Core design: dictionary-style members declaration, a shared lockfile, path dependencies, and Cargo
workspace integration.

## Trade-offs

### Advantages

- Unified import syntax; users do not need to care about dependency sources
- Deterministic builds; the lock file guarantees build consistency
- Offline support; development can continue offline after dependencies are downloaded
- The Source trait facilitates future extensions

### Disadvantages

- Additional storage space is required (the .yaoxiang/vendor directory)
- Version conflicts must be resolved manually by users

## Alternatives

| Alternative                    | Why It Was Not Selected                                |
| ------------------------------ | ------------------------------------------------------ |
| Live GitHub access             | Security and cache reuse are difficult to guarantee    |
| Global cache ($HOME/.yaoxiang) | Poor isolation and complex version conflicts           |
| Registry-only support          | GitHub is the current mainstream code hosting platform |

## Implementation Strategy

### Phase Breakdown

| Phase         | Content                                                                                                                  | Status                                                    |
| ------------- | ------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------- |
| **Phase 1**   | TOML parsing, local dependencies, lock generation, basic algorithms                                                      | ✅ Completed                                              |
| **Phase 2**   | GitHub support, .yaoxiang/vendor management, download tooling                                                            | ✅ Completed                                              |
| **Phase 3**   | Global cache, replacement of the semver crate, CLI improvements                                                          | ✅ Completed                                              |
| **Phase 3.5** | Conversion of Source dispatch to an enum + native async (Decision 4 of 014a; no async-trait)                             | ✅ Completed                                              |
| **Phase 4**   | GitHub adapter layer, .yxpkg packaging, publish --github (reduced RFC-014a scope; official Registry/auth/yank postponed) | ✅ Completed                                              |
| **Phase 5**   | Build system, precompiled binaries (RFC-014b)                                                                            | ✅ Completed                                              |
| **Phase 6**   | Workspace support (RFC-014c)                                                                                             | ✅ 6a-c + member management + 6d completed (6e postponed) |

**Adjusted Execution Order (2026-09-15)**: `3 → 3.5 → 6 → 4 → 5`.

- Workspaces (Phase 6) are moved ahead of the build system—they do not depend on the network or the
  build system (pure local path resolution + shared lockfile), and provide the most direct benefit
  for multi-package development.
- Phase 4 scope is reduced: the **official Registry server and auth/yank are indefinitely
  postponed**. The GitHub Release/Git adapter layer + `.yxpkg` packaging + `publish --github` are
  delivered first. A cold-start ecosystem only needs git/GitHub channels (as Go did early on); the
  operational and governance costs of a Registry server are a pure liability before the third-party
  package stage.
- Corresponding constraint: before the official Registry launches,
  `yaoxiang add <bare package name>` is unavailable. Adding dependencies requires an explicit source
  (`--git` / `--path`).

**Phase 3 Implementation Notes (2026-09-28)**:

- Phase 3.5 implementation notes (2026-09-29): Source dispatch uses a closed set of four sources,
  `AnySource`, in accordance with Decision 4 (Local/Git/Registry/GitHub, with the latter two serving
  as Phase 4 placeholders); resolve/download in the `Source` trait use native async fn in trait, and
  the command layer is driven by `futures::executor::block_on` (no runtime; Git subprocesses
  continue to use std::process; when Phase 4 adopts reqwest, switching to a real executor is
  sufficient); a new `futures` dependency was added (wasm32 compatible). Parallel install downloads
  are deferred until a real runtime is introduced.
- Phase 4 implementation notes (2026-09-29, commits 234dfea5/e1873133/5ffee636):
  - **GitHub adapter layer** (4a): git dependencies for github.com are routed to
    `GitHubSource`—version resolution uses the REST API (the releases endpoint, falling back to tags
    if there are none), and downloads prefer `.yxpkg` assets from Releases (after unpacking and
    verification, they are placed in `cache/github/` and then copied to vendor). If there is no
    asset, the implementation falls back to a git clone (SourceKind accurately reports `Git`). API
    access uses exponential backoff (1s/2s/4s, with Retry-After taking precedence) + **ETag
    conditional request caching** (`cache/github/*.etag|body`; a 304 does not count against the
    GitHub rate quota); a 403 with `x-ratelimit-remaining: 0` is recognized as a primary rate limit
    and is not retried.
  - **`.yxpkg` package format** (4b): tar.gz + a `SHA256SUMS` manifest (coreutils double-space
    format), with deterministic packaging (entry sorting and mtime/uid/gid zeroed); unpacking
    strictly validates the package (a missing or tampered manifest, files not listed in the
    manifest, path traversal, or exceeding the total uncompressed size all result in errors); total
    content is capped at 20 MiB (Decision 7). Exclusions use a blacklist
    (`.git`/`.yaoxiang`/`target`/`node_modules`/`*.yxpkg`, etc.) rather than a whitelist—`[exports]`
    allows files outside src/ into the export surface, and a whitelist would silently omit them.
  - **`publish`** (4c): bare `publish` reports an error with guidance (Registry postponed);
    `--dry-run` completes "validation (description required) → packaging → SHA-256"; `--github` then
    checks for duplicate Releases → validates that the tag exists (the same semantics as Cargo:
    creating the tag is the user's responsibility) → creates the Release → uploads the asset. The
    target repository is obtained from `[package].repository`, falling back to `git remote origin`;
    authentication reads `$YX_GITHUB_TOKEN` (credentials.toml will land with the official Registry).
    The HTTP stack uses reqwest (rustls) + the package manager's own tokio current_thread runtime
    (`package::runtime::drive`), and the `futures` dependency is consequently removed.
  - The pre-publication test run (step 3 of the 014a validation checklist) is wired in with Phase 5
    (03929ffa).
- Phase 5 implementation notes (2026-09-30, feat/rfc014):
  - **Installation decision tree wiring** (across multiple commits around b6a5b98f): after
    `install/update` downloads dependencies, packages with `[build]`/`[binaries]` go through
    `build::run_install_build`—precompiled first (whole-package SHA-256 + safe unpacking) → headers
    (an explicit error before 026b) → strategy execution (cargo actual implementation / cmake
    pending / custom trust gate). Packages with no build declaration pass through with zero
    overhead.
  - **cargo strategy**: `[build.cargo]` command construction + platform override merging; scratch
    builds are isolated via `CARGO_TARGET_DIR` in `.yaoxiang/build/`, and FFI artifacts are copied
    into the vendor `build/native/<triple>/` directory; vendor integrity semantics explicitly refer
    to source tree integrity (`build/` is excluded from the checksum).
  - **Trust gate** (Decision 1 of 014b): trust records are stored in the user configuration at
    `[trust] build-scripts`; `--trust` allows the operation and persists that decision;
    non-interactive environments deny it by default.
  - Pre-publication tests for publish run by default (the RFC-036 discovery mechanism), and
    `--no-test` skips them.
  - cmake execution and the yx-bindgen generator (RFC-026b) are pending; see the 014b implementation
    notes for details.

- The global cache initially covers the **git channel** (`cache/git/<url>-<tag|rev|commit>/`;
  branches are resolved to a commit via `ls-remote`, cached, and accompanied by a pointer file for
  offline fallback); `cache/registry/` and `cache/binaries/` are reserved as directories. Vendor
  copies omit `.git`, and directory names use the actual version detected from the dependency
  manifest (vendor, lock, and cleanup all use the same source).
- The `semver` and `sha2` crates replace the handwritten implementations; `is_compatible` changed
  from 100,000 enumerations to interval intersection.
- The CLI adds `outdated` / `clean` / `cache clean`, and `add` gains `--git` / `--path` for an
  explicit source (implementing the constraint above). In addition to `.yaoxiang/build/`, `clean`
  also removes residual packages in vendor that are not referenced by the lock.
- The `[cache] dir` configuration is integrated into the existing `~/.config/yaoxiang/config.toml`
  user configuration system (`~/.yaoxiang/config.toml` did not exist when the RFC was drafted),
  while the default cache data location remains `~/.yaoxiang/cache`.

### Dependencies

- No prerequisite dependencies
- Integration with `ModuleGraph` (`middle/passes/module/`) is required

### Risks

| Risk                                           | Mitigation                                                     |
| ---------------------------------------------- | -------------------------------------------------------------- |
| The dependency resolution algorithm is complex | Implement simple versioning first, then add conflict detection |
| Git downloads are unstable                     | Retry and caching mechanisms                                   |
| Performance issues                             | Lazy loading, incremental resolution                           |

## Open Questions

- [x] Conditional compilation syntax for `dev-dependencies`? → Handled uniformly by the RFC-014b
      build system
- [x] Integrity verification algorithm (SHA-256 / BLAKE3)? → SHA-256
- [x] Package naming conventions (whether to support namespaces such as `@org/pkg`)? → Flat package
      names initially, with no namespace support; `@org/pkg` is reserved (2026-09-15 Decision)
- [x] Registry API versioning strategy? → URL path `/api/v1/` + protocol version carried in response
      headers; breaking changes move to v2 and coexist (2026-09-15 Decision, see RFC-014a)
- [ ] Should `excludes` exclude specific files from downloading?

---

## Dependencies (to be added to Cargo.toml)

| Purpose             | crate            | Description                      |
| ------------------- | ---------------- | -------------------------------- |
| Semantic versioning | `semver`         | Replace the handwritten parser   |
| HTTP client         | `reqwest`        | Registry communication (Phase 4) |
| SHA-256             | `sha2`           | Integrity verification           |
| Compression         | `flate2` + `tar` | Package format handling          |

---

## References

- [Cargo Dependency Resolution](https://doc.rust-lang.org/cargo/)
- [Go Modules](https://go.dev/ref/mod)
- [PEP 440: Version Identification](https://peps.python.org/pep-0440/)
