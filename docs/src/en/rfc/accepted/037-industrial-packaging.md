---
title:
  'RFC-037: Industrial-Grade Distribution Plan — Compiler/Toolchain Packaging Based on cargo-dist'
author: 'ChenXu233'
created: '2026-07-26'
updated: '2026-09-10'
accepted: '2026-09-09'
issue: '#230'
status: 'Accepted'
---

# RFC-037: Industrial-Grade Distribution Plan — Compiler/Toolchain Packaging Based on cargo-dist

> This RFC complements [RFC-014b: Build System and Binary Distribution](014b-build-system.md).
> RFC-014b defines how the **YaoXiang package manager** builds and distributes third-party packages;
> this RFC defines how the **YaoXiang compiler/toolchain itself** is packaged and distributed.

## Summary

Use `cargo-dist` (a binary distribution tool for the Rust ecosystem) to handle cross-platform build
orchestration, while in-house scripts own the release package layout. There are two core
commitments: release packages **physically include the standard library source directory** (so users
can read it directly, just like Python's `Lib/`), and the Z3 shared library, dynamically linked on
every platform, ships with the package. The command model features a **front-door/engine split**:
the common command `yx` is a small front door with built-in version management (the counterpart to
rustup/Go GOTOOLCHAIN), while the engine `yaoxiang-rs` is the renamed monolithic `yaoxiang`. This
avoids the ecosystem fragmentation in which Python/Node later resort to ad hoc additions such as
nvm/pdm. Installation has two tiers: standard channels align with Go/Zig—**the release package is
the product**, extract it and add it to PATH; foolproof channels install with a one-line command
(Linux `apt` / `curl | sh`, Windows `irm | iex` / Inno exe wizard). This solves the missing
`libz3.dll`, the standard library being invisible to users, redundant CI script maintenance, and
related issues.

## Motivation

### Why is this feature needed?

Users who download YaoXiang should be able to **use it out of the box**, without any additional
steps; the standard library should be **directly readable** by users, rather than hidden as a black
box inside a binary.

### Current Problems

#### Problem 1: Windows users cannot run the downloaded executable

The current Release only uploads `yaoxiang.exe`, without packaging `libz3.dll`. Users who
double-click it on Windows receive the following error:

```
The code execution cannot proceed because libz3.dll was not found.
```

This is a **blocking bug**—users cannot even get past the first step.

#### Problem 2: Release artifacts contain only a single executable, and the standard library is invisible to users

The current situation has three separate disconnects:

- Release artifacts contain only the bare binary; the standard library is not shipped with the
  release
- The LSP interface-file lookup chain is almost entirely disconnected: calls to
  `find_std_interface_file` do not pass a project directory (it checks only the global
  `~/.yaoxiang/std/`, which no process populates); `package init` writes to `.yaoxiang/std`, which
  is not on the lookup chain
- Standard library source code (`.yx` layer) and the interface view (native layer) are entirely
  opaque to users

The industrial-grade approach is for users to open the standard library directory and read the
source directly, just as they do with Python's `Lib/`. **Physically including the std directory in
release packages is a hard requirement of this design** (already ruled on).

#### Problem 3: Hand-written CI scripts require duplicate maintenance

We currently maintain multiple build pipelines:

| File                      | Responsibility        | Lines          |
| ------------------------- | --------------------- | -------------- |
| `_build-platforms.yml`    | Cross-platform builds | ~255 lines     |
| `release.yml`             | Version releases      | ~189 lines     |
| `nightly.yml`             | Daily builds          | ~173 lines     |
| `scripts/build/setup.iss` | Inno Setup installer  | ~250 lines     |
| **Total**                 |                       | **~870 lines** |

Most of this work is repetitive (install Rust → cache → build → rename → upload), and it must be
written once for every platform.

#### Problem 4: The Inno Setup version number is hard-coded

`setup.iss` hard-codes `MyAppVersion` as `0.7.0`, relying on `sed` replacement during the build.
This is bound to fail eventually.

#### Problem 5: The boundary with RFC-014b is unclear

RFC-014b defines the "mechanism for building and distributing YaoXiang packages" (that is, the
`[build]` and `[binaries]` configuration in `yaoxiang.toml`), but **does not cover how the YaoXiang
compiler itself should be released**. This RFC fills that gap.

## Proposal

### Core Design

cargo-dist handles only the **build orchestration layer**; the package layout and installers are
entirely in-house. Responsibilities:

```
cargo-dist 职责（构建编排层）:
  ├── 跨平台编译（5 个 target）
  └── 生成压缩包与 checksum
  （原生安装器与 npm wrapper 弃用——其扁平二进制假设与 bin/+lib/ 结构冲突）

build.rs 继续负责:
  └── Z3 下载/链接（全平台动态 + rpath）

YaoXiang 自有脚本:
  ├── package-dist.sh — 重组包结构（bin/ + lib/）、附带共享库、
  │   填充 std 目录（仓库预生成接口视图 + .yx 层源码）、重算 checksum
  └── Inno Setup — Windows 安装向导（既有资产；铺设完整目录结构）

命令模型（前门/引擎分离）:
  ├── yx — 前门（新小 crate）：版本解析 + 派发；保留动词仅 toolchain/self，其余透传
  └── yaoxiang-rs — 引擎（现 yaoxiang 单体改名）：编译/运行/包管理/fmt/lsp 子命令

安装方式（双层）:
  ├── 标准渠道（Go/Zig 模式）: 发行包即产品，解压 + PATH
  └── 傻瓜渠道（Rust 模式）: 一行命令安装 + 版本管理（内建于 yx 前门）
      ├── Linux: apt（自建 deb 仓库，系统级平装）/ curl … | sh（一键装整包）
      ├── Windows: irm … | iex（一键装整包）/ Inno Setup 向导（既有资产，系统级平装）
      └── macOS: curl … | sh（brew 留待 homebrew-core 社区）
```

Installation = extract into any directory + add `bin/` to PATH (the Go `/usr/local/go/bin` model;
extracting into `~/.yaoxiang/` is a common choice). On Windows, the Inno Setup wizard does the same
thing (Program Files by default). During portable extraction, the `yx` front door has no
`~/.yaoxiang` state, so it falls back to the adjacent `yaoxiang-rs`—consistent with managed
installation behavior; the engine's rpath and exe-relative std lookup are unchanged by the presence
of the front door.

### Release Directory Layout (Ruled: Physically Include the Standard Library Source)

Users must be able to read the standard library directly, just as they do with Python's `Lib/`.
Carrying the std directory in release packages is a hard requirement, not a packaging detail. The
same applies to Z3: as an external system, the natural form of distribution is a directory-based
shared library—putting the `.so` inside the exe and dynamically linking it to an external file are
equivalent in terms of "both must ship with the release package," while the latter retains
replaceability.

For each platform, `package-dist.sh` reorganizes the cargo-dist build output into the following
release package:

```
yaoxiang-{version}-{target}.tar.gz / .zip     （便携即用：解压后 bin/ 内直接运行）
├── bin/
│   ├── yx                            # Front door (or yx.exe)
│   ├── yaoxiang-rs                   # Engine (or yaoxiang-rs.exe)
│   └── libz3.so / libz3.dylib / libz3.dll
├── lib/
│   └── yaoxiang/
│       └── std/                      # Directly readable by users (Python Lib/ model)
│           ├── io.yx                 # Native module: repository-pregenerated interface view
│           ├── math.yx
│           ├── test.yx               # .yx layer: actual source copied verbatim from the repository
│           └── ...
├── README.md
└── LICENSE
```

Installation = extract into any directory + add `bin/` to PATH (the Go `/usr/local/go/bin` model;
extracting into `~/.yaoxiang/` is a common choice). On Windows, the Inno Setup wizard does the same
thing (Program Files by default). During portable extraction, the `yx` front door has no
`~/.yaoxiang` state, so it falls back to the adjacent `yaoxiang-rs`—consistent with managed
installation behavior; the engine's rpath and exe-relative std lookup are unchanged by the presence
of the front door.

### Platform Support

| Platform       | Target triple               | Description          |
| -------------- | --------------------------- | -------------------- |
| Linux x86_64   | `x86_64-unknown-linux-gnu`  | Primary platform     |
| Linux ARM64    | `aarch64-unknown-linux-gnu` | Cross-compiled in CI |
| macOS x86_64   | `x86_64-apple-darwin`       | Intel Mac            |
| macOS ARM64    | `aarch64-apple-darwin`      | Apple Silicon        |
| Windows x86_64 | `x86_64-pc-windows-msvc`    | Primary platform     |

There are 5 targets in total. Windows ARM64 is not supported for now (Z3 provides no official
prebuilt ARM64 package).

### Z3 Distribution Strategy

**Dynamic linking on all platforms** (reconfirmed and retained):

| Platform | Change                        | Artifact      |
| -------- | ----------------------------- | ------------- |
| Linux    | **Static → dynamic**          | `libz3.so`    |
| macOS    | **Static → dynamic**          | `libz3.dylib` |
| Windows  | No change                     | `libz3.dll`   |
| wasm32   | No change (statically linked) | Embedded `.a` |

Reasons:

- **Consistency**—all three platforms behave uniformly, with no platform-specific exceptions
- **This is an external library and should be distributed as a shared library**. Python
  (`python3.dll` + `DLLs/lib*.dll`) and Node (`node` + `lib/`) both do this
- **Users can upgrade Z3 without waiting for a compiler release**—replacing the
  `.so`/`.dylib`/`.dll` is sufficient
- **Smaller binaries**—Z3 is not small, and static linking would inflate the exe by several MB

Dynamic linking has one **necessary companion**: the dynamic linker on Linux/macOS does not search
the binary's directory by default, so rpath must be injected; otherwise, "extract and run" is
impossible (Windows searches the exe's directory by default and requires no additional handling).
The corresponding `build.rs` change is:

```rust
// Unified dynamic linking + rpath
fn link_z3(z3_dir: &Path) {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    // Z3 release package layouts vary; probe both the lib and bin directories
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    // RFC-037: Dynamic linking on all platforms. The shared library is distributed in the release package's bin/ directory, and users can replace and upgrade Z3 as a whole
    if target_os == "windows" {
        // The MSVC import library is named libz3.lib
        println!("cargo:rustc-link-lib=libz3");
    } else {
        println!("cargo:rustc-link-lib=z3");
        // The dynamic loader does not search the binary's directory by default, so rpath must be injected for "extract and run" to work
        // (The exe and libz3 are both in bin/ in the release package; Windows searches the exe's directory by default, so no handling is needed)
        match target_os.as_str() {
            "linux" => println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN"),
            "macos" => println!("cargo:rustc-link-arg=-Wl,-rpath,@loader_path"),
            _ => {}
        }
        let cxx = if target_os == "macos" {
            "c++".to_string()
        } else {
            env::var("CXXSTDLIB").unwrap_or_else(|_| "stdc++".into())
        };
        println!("cargo:rustc-link-lib={}", cxx);
    }
}
```

**"Static linking on all platforms" is not a goal.** This does not eliminate special cases; it
eliminates a legitimate scenario in the wrong way. A shared library is the normal way to distribute
an external library.

### Installer Support

The following comparison examines how mainstream language toolchains are distributed (research from
2026-09):

| Language | Official artifact            | Official installation method                        | Installer maintainer                     |
| -------- | ---------------------------- | --------------------------------------------------- | ---------------------------------------- |
| Go       | `go/{bin,src,pkg}` tarball   | Official documentation: "download → extract → PATH" | None (brew/apt are community-maintained) |
| Zig      | `zig/{bin,lib/std}` tarball  | Same; no official installation script               | None (homebrew-core community)           |
| Node     | `{bin,lib,include}` tarball  | tar + official pkg/msi                              | Team-written                             |
| Rust     | Multi-component tarball      | rustup                                              | Team-written                             |
| Crystal  | `{bin,src,embedded}` tarball | deb/rpm/tar                                         | Team + brew community                    |
| Deno/Bun | Single-binary zip            | Official curl script                                | Team-written (very small script)         |
| Gleam    | cargo-dist single binary     | Script generated by cargo-dist                      | cargo-dist                               |

Three patterns emerge:

- **Not one multi-file toolchain uses a third-party generator for its installer**—cargo-dist's
  installer only supports single-binary scenarios (Gleam can use it precisely because it is a single
  Rust binary with no external dependencies)
- The simplest model is the **Go/Zig "release package is the product"** approach: the official
  installation instructions are simply extract + PATH, with zero installer code; release packages
  carrying readable std source (Go's `src/`, Zig's `lib/std/`, Crystal's `src/`) are the norm
- Those that offer one-line curl installation (Deno/Bun/rustup) all use **custom-written scripts**
  that rarely evolve; brew formulae are always maintained by the community in homebrew-core, and
  language teams do not establish their own taps (the Crystal team explicitly states that formulae
  belong to the community)

YaoXiang adopts a two-tier model:

| Channel                                             | Tier      | Status | Description                                                                                                                                   |
| --------------------------------------------------- | --------- | ------ | --------------------------------------------------------------------------------------------------------------------------------------------- |
| zip / tar.gz                                        | Standard  | ✅     | Ready to run after extraction (rpath + shared library in the same directory); extract + PATH is the official guide                            |
| `yx` (front door with built-in version management)  | Foolproof | ✅     | The counterpart to rustup/Go GOTOOLCHAIN: multi-version installation/switching/updating + project pinning                                     |
| `curl ... \| sh` (`install.sh`)                     | Foolproof | ✅     | Linux / macOS: download and reorganize the package into `versions/`, install `bin/yx` at the installation root, and write the default version |
| `irm ... \| iex` (`install.ps1`)                    | Foolproof | ✅     | Windows: the same logic                                                                                                                       |
| `apt install yaoxiang`                              | Foolproof | ✅     | `.deb` (amd64/arm64) + a static GitHub Pages apt repository; system-wide flat installation, with versions tracked by `apt upgrade`            |
| Inno Setup exe                                      | Foolproof | ✅     | Windows wizard (existing asset); system-wide flat installation that lays out the complete bin/+lib/ structure                                 |
| winget / `.rpm` / homebrew-core / npm               | —         | ⏸      | Optional follow-up: both winget and brew-core are community-maintained, while rpm and deb are structurally equivalent                         |
| MSI / cargo-dist native installer / custom brew tap | —         | ❌     | See "Alternatives"                                                                                                                            |

**Foolproof channels follow Rust, with version management built into the front door.** Rust's
decomposition is "bootstrap script (`sh.rustup.rs`) → rustup → toolchain package"; rustup controlled
multi-version management, switching, and updates from the outset. The official Python/Node
installers did not provide this layer, so their ecosystems later grew separate pyenv/nvm/pdm
solutions. YaoXiang adopts a **front-door/engine split** (an isomorphic form of Go's `go` front
door + GOTOOLCHAIN and rustup's proxy dispatch): the common command is `yx`, and the engine is
`yaoxiang-rs`—

```
~/.yaoxiang/
├── bin/yx                  # Front door: small binary, version resolution + dispatch (project pin > default > adjacent engine)
├── settings.toml           # Default version, mirror source
└── versions/               # Versions are the primary concept; <ver>/ is the extraction root for that release package
    └── 0.7.14/
        ├── bin/
        │   ├── yaoxiang-rs      # Engine: compile/run/package management/fmt/lsp subcommands
        │   └── libz3.so
        └── lib/yaoxiang/std/
```

- The installation root `~/.yaoxiang/` aligns with industry conventions (pyenv `~/.pyenv`, nvm
  `~/.nvm`, deno `~/.deno`, bun `~/.bun`, and volta `~/.volta` all use a single root; rustup's dual
  roots, `~/.cargo` + `~/.rustup`, are historical baggage from cargo predating rustup, so we do not
  imitate them), and `~/.yaoxiang` is already the codebase's existing namespace (the global std
  fallback slot); the `YAOXIANG_HOME` environment variable can override it (following the precedents
  of RUSTUP_HOME / DENO_INSTALL, serving CI and container environments); on Windows it is
  `%USERPROFILE%\.yaoxiang`
- **The version directory is the release package extraction root**: `versions/<ver>/` has exactly
  the same structure as portable extraction and the deb installation tree; installing a version
  means extracting a release package—there are zero structural forks across the three channels
- Command surface (the counterpart to rustup):
  `yx toolchain install / default / update / list / uninstall`, including `yx self update`; all
  other verbs pass through to the engine unchanged
- **Version locking is a structural guarantee**: tools such as fmt evolve together with the syntax
  (an old fmt does not understand new syntax), and version resolution is completed once at the front
  door before the entire tool set is switched—there is no possible combination of "new engine with
  old fmt"; if fmt/LSP are split into separate binaries in the future, they will also live in the
  same version's `bin/`
- Project-level pinning: `yx-toolchain.toml` (following the precedent of rust-toolchain.toml and
  matching the command name; it does not go in `yaoxiang.toml`—a package manifest should not impose
  a toolchain version on library users)
- The bootstrap entry point (`curl | sh` / `irm | iex`) installs the latest stable complete package
  in one operation: extract it into `versions/`, install `bin/yx` at the installation root, and
  write the default version to `settings.toml` (the equivalent convergence of rustup's "bootstrap
  installs the manager" decomposition—the front door and engine ship in the same package, so no
  second step is needed)
- Mirror sources are configurable (`settings.toml`), continuing to account for users in China (the
  same networking concerns as Z3 downloads)
- **Version management does not break the self-contained invariant**: each version is a complete
  release tree, with rpath and exe-relative std lookup internally consistent within that tree; the
  front door only dispatches and does not alter the structure

`.deb` and Inno are **system-wide flat-installation channels** (a single version under root /
Program Files, updated through `apt upgrade` / the Control Panel), serving servers, CI, and complete
beginners. They coexist with the manager through PATH ordering (precedent: apt's rustc coexisting
with rustup). All channels share the same artifact tree.

The `.deb` layout reuses the same directory tree: `/usr/lib/yaoxiang/` (the complete release tree:
`bin/{yx,yaoxiang-rs,libz3.so}` + `lib/yaoxiang/std/`) + a `/usr/bin/yx` symlink pointing to
`/usr/lib/yaoxiang/bin/yx`—`$ORIGIN` is calculated from the resolved **real path**, so the symlink
still resolves to `libz3.so` in the same directory, making it structurally equivalent to the
extracted package layout. The full brand name remains in the package and product names
(`apt install yaoxiang`, Inno product name YaoXiang), while the command surface is unified as
`yx`—the same approach as Go: package name `golang-go`, command `go`. The apt repository is
statically hosted on GitHub Pages (Packages/Release/InRelease metadata with GPG signatures,
published by the release CI); in the long term, official Debian/Ubuntu inclusion may be requested
(the cycle is long and versions lag, so this is not the primary path).

### Standard Library Directory

All content under `lib/yaoxiang/std/` comes from static repository files. Packaging is a **pure
copy**, with no runtime generation entry point:

| Layer                                  | Source                                                               | Nature                                                        |
| -------------------------------------- | -------------------------------------------------------------------- | ------------------------------------------------------------- |
| Native modules (io/math/…)             | Repository-pregenerated interface views at `src/std/interfaces/*.yx` | Interface signature views (implementations are in the binary) |
| .yx layer modules (test/… and growing) | Actual source copied verbatim from `src/std/*.yx`                    | Actual source code                                            |

The pregenerated views are derived from `StdModule::exports()` (`generate_all_interfaces()` in
`src/std/gen_interfaces.rs`). **No runtime generation subcommand is provided** (2026-09-10 ruling:
once packaging is mature, a subcommand is a redundant interface surface). We also adopt the "commit
generated artifacts + enforce with a test gate" model (the same as the RFC-013 codepoint table):
`test_committed_interface_files_match_generation` compares the pregenerated files byte-for-byte with
the current output, and any drift fails the gate; the remedy is the bless entry
`cargo test update_committed_interface_files -- --ignored`. The generation logic depends on the
crate-internal `StdModule` implementation and cannot be moved into build.rs, so the gate belongs in
tests rather than in the build phase.

**Runtime lookup chain**—`find_std_interface_file` gains an additional exe-relative lookup level:

1. Project `.yaoxiang/vendor/std/<name>.yx` (project override, current behavior)
2. **The exe's directory `../lib/yaoxiang/std/<name>.yx` (new)**: portable extraction, managed
   installation (`versions/<ver>/`), and deb flat installation all resolve to the same location
3. `~/.yaoxiang/std/<name>.yx` (global fallback, retained as a manual override location)

This chain is currently almost entirely disconnected (LSP calls do not pass a project directory, and
the `.yaoxiang/std` written by `package init` is not on the chain). This change connects it and
standardizes `package init` output to `.yaoxiang/vendor/std` (consistent with the package manager's
vendor directory).

**Compilation authority does not change**: the `.yx` layer remains embedded through `include_str!`
(the RFC-036 "std version is strictly bound to the binary" invariant is retained). The distribution
directory is a **readable view + LSP parsing source**, not a compilation input—user edits to `.yx`
files in the distribution directory are not used by the compiler (whether to support Python-style
"edit `Lib/` and take effect" semantics is discussed under Open Questions).

### Wasm Build

**Keep it independent; do not move it into cargo-dist.**

cargo-dist is responsible for "shipping the compiler to users," whereas wasm is for "embedding an
online playground in the documentation website"—two completely different deliverables.

| Aspect             | Approach                                                                 |
| ------------------ | ------------------------------------------------------------------------ |
| Build tool         | Continue using `wasm-pack build`                                         |
| CI workflow        | Retain `_build-wasm.yml` as an independent job                           |
| Trigger timing     | The same tag push as the release, running as an independent parallel job |
| Publication target | `docs/public/wasm/` → GitHub Pages                                       |

### npm Publication

| Package                | Content                                 | Status                                                                                                                                                                                                                                                                    |
| ---------------------- | --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `@yaoxiang/cli`        | Wrapper that downloads release packages | Deferred: cargo-dist's npm wrapper is also based on the flat-artifact assumption and is abandoned along with the installers; if an npm channel is needed, write a custom wrapper (download and extract the reorganized package using the same logic as direct extraction) |
| `@yaoxiang/playground` | wasm library (JS + .wasm)               | Optional; currently published only in docs                                                                                                                                                                                                                                |

The two do not conflict, and neither do their names.

### Integration with the Existing Release Process

The current `release.yml` flow is: push main → check-version (it proceeds only if the `v{version}`
tag does not exist) → four parallel lanes: build / build-wasm / security / test → release job
(create and push a tag + generate a body containing @mentions with `generate-commit-list.ts` +
upload artifacts).

The cargo-dist-generated pipeline is tag-driven, includes announce/publish behavior, and lacks
fmt/clippy/test/audit gates; its release notes format also cannot carry a merge commit changelog.
**Replacing the existing pipeline wholesale would break the established release ritual** (PR → all
CI checks green → bump → merge commit as changelog).

Integration principle: **keep the existing triggers and gates, delegate builds to
`cargo dist build`, and retain the existing publication process.**

1. Move check-version / security / test, together with tag creation, into the `gate` / `security` /
   `test` / `tag` jobs in `dist-release.yml`, retaining the push main trigger (**a tag-driven
   approach is infeasible**: a tag pushed by a workflow using `GITHUB_TOKEN` does not trigger other
   workflows; the old `release.yml` could therefore only publish flat binaries and has now been
   deleted along with `_build-platforms.yml`, making this file the single release point)
2. Build only after the tag is generated: the `plan` job uses dist to calculate the runner/system
   dependency matrix → `cargo dist build` (5 targets) → `package-dist.sh` reorganizes each target →
   Inno Setup job (consumes the reorganized Windows package to build the wizard, injecting the
   version through `/DMyAppVersion=` without recompiling) → `_build-wasm.yml` (parallel job)
3. Publish job: `generate-commit-list.ts` generates the body (reusing the existing script) → upload
   the reorganized packages + `.sha256` + `.deb` + wasm + Setup exe; `action-gh-release` creates the
   Release; an independent `publish-apt` job publishes the GitHub Pages apt repository metadata (it
   is automatically skipped when `secrets.APT_GPG_KEY` is not configured, without affecting the
   other channels)
4. Re-release/rebuild: `workflow_dispatch` specifies an existing tag (`gate` skips the tag-creation
   step accordingly)

### Nightly Publication

cargo-dist has no native nightly support
([axodotdev#1143](https://github.com/axodotdev/cargo-dist/issues/1143), still an open feature
request).

Retain the existing cron + tag override approach, replacing the build portion of
`_build-platforms.yml` with `cargo dist build`—it is fundamentally a cargo command and can be called
directly in nightly.yml. Do not reuse the workflow (the envisioned `uses: ./release.yml` is
infeasible: the reused workflow requires a `workflow_call` trigger, and the cargo-dist workflow is
tag-driven with coupled build and publication):

```yaml
# nightly.yml（迁移后）
on:
  schedule:
    - cron: '17 22 * * *'
jobs:
  changes: # Duplicate detection: if the default branch HEAD matches the previously built commit (where the nightly tag points), skip this entire round
  build: # cargo dist build + package-dist.sh（same pipeline as the stable release）
  publish: # Retain existing behavior: create/move the nightly tag → overwrite the GitHub Pre-release
```

The `changes` job blocks the entire build round when the default branch has no new commits: nightly
builds the default branch, and after each successful nightly `publish`, the `nightly` tag is placed
on the commit from the previous build; if HEAD and that tag are identical, there are "no updates,"
so all remaining jobs are skipped and the run ends successfully. If the tag does not exist or the
previous `publish` was unsuccessful, the build proceeds normally. A manually triggered
`workflow_dispatch` does not perform duplicate detection and always builds.

### cargo-dist Configuration (Implemented in dist-workspace.toml)

```toml
[workspace]
members = ["cargo:.", "cargo:tools/yx"]

# Configuration for 'dist'
[dist]
# Lock the dist version (Cargo.toml SemVer syntax)
cargo-dist-version = "0.32.0"
ci = "github"
# All installers are ours; cargo-dist only handles building + archives + checksums
installers = []
targets = ["aarch64-apple-darwin", "aarch64-unknown-linux-gnu", "x86_64-apple-darwin", "x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"]
# The generated workflow has been deliberately modified (package-dist.sh reorganization + in-house publishing section, RFC-037),
# and does not refuse to build merely because it has drifted from the generate template
allow-dirty = ["ci"]

# GitHub retired macOS 14 on 2026-11-02; explicitly use a supported Apple Silicon image.
[dist.github-custom-runners]
aarch64-apple-darwin = "macos-15"
```

The above is the actual configuration vendored into the repository (generated by `cargo dist init`
and revised as needed). `cargo-dist-version` is locked to 0.32.0, and the generated workflow is
vendored into the repository for review rather than fetched at runtime. The build profile is
injected by init into the root Cargo.toml's `[profile.dist]` (inherits release, lto=thin), with the
two binaries written to `target/<triple>/dist/` for the reorganization script to consume.

### package-dist.sh (Implemented)

The repository's `scripts/release/package-dist.sh` is authoritative. Its key points are:

- The two binaries are taken directly from the build output directory of `cargo dist build`,
  `target/<triple>/dist/` (profile=dist)—cargo-dist's own flat single-binary archives are not
  deliverables; the reorganized packages of the same name directly overwrite them in
  `target/distrib/`
- The Z3 shared library is also taken from the build output directory—build.rs has already selected
  and copied the appropriate platform shared library during linking (`copy_shared_lib`). This is the
  **single source**: the packaging script neither knows nor needs to know the Z3 version or platform
  directory naming; the Z3 license text ships with the library and is included by packaging (the MIT
  distribution obligation); on macOS, the packaging phase normalizes the dylib's install_name to
  `@rpath` and ad-hoc re-signs the binary
- The std directory is a pure copy: `src/std/interfaces/*.yx` (pregenerated interface views) +
  `src/std/*.yx` (actual .yx layer source)
- README/LICENSE are included; packages are rebuilt (Windows zip / tar.gz elsewhere; on Git Bash
  without zip, the fallback chain is zip → System32 bsdtar → PowerShell) and `.sha256` is
  recalculated
- On Linux, when `dpkg-deb` is available, `build-deb.sh` is also invoked to produce a `.deb` (a
  `/usr/lib/yaoxiang` flat-installation tree + a `/usr/bin/yx` symlink)

### Retirement of the Hand-Written CI

After migration completes, adjust the following files:

| File                                     | Lines          | Disposition                                                                                 |
| ---------------------------------------- | -------------- | ------------------------------------------------------------------------------------------- |
| `.github/workflows/_build-platforms.yml` | 254            | Delete (replaced by the cargo-dist build matrix)                                            |
| `.github/workflows/release.yml`          | 189            | Delete (gates and tag creation move into dist-release.yml, creating a single release point) |
| `.github/workflows/nightly.yml`          | 173            | Replace the build section with `cargo dist build`; retain the publication logic             |
| `scripts/build/setup.iss`                | ~250           | **Retain and promote to an official artifact** (Windows wizard)                             |
| **Total reduction**                      | **~600 lines** |                                                                                             |

Retained:

- `ci.yml` (routine fmt + clippy + test + MSRV; not part of the release process)
- `_build-wasm.yml` (independent build pipeline, wired into dist-release.yml as a parallel job)
- `_build-z3-wasm.yml` (wasm-specific Z3)
- `docs-deploy.yml` (documentation deployment)

### Acceptance Criteria

"Out of the box" is testable. Completion of the migration is not determined by whether the old and
new artifacts are identical, but by whether all of the following pass:

- On a clean machine (no Rust / no Z3 / no `~/.yaoxiang`), extract the archive for any platform and
  directly execute `bin/yaoxiang-rs --version` successfully—without setting `LD_LIBRARY_PATH` (rpath
  takes effect)
- Every `lib/yaoxiang/std/*.yx` file in the extracted directory is readable: native modules are
  signed interface views, and the `.yx` layer contains actual source code
- Start the LSP on a sample project under the extracted directory; std member completion /
  go-to-definition works (exe-relative lookup takes effect)
- After extracting to `/usr/local` (or `~/.yaoxiang`) according to the official instructions and
  adding it to PATH, `yx --version` succeeds from any directory
- After `apt install yaoxiang` (from the in-house repository), the tool runs and `apt upgrade` can
  track versions; under the `/usr/bin/yx` symlink, the engine's `$ORIGIN` (resolved from the real
  path) finds `bin/libz3.so`
- After running `curl ... | sh` or `irm ... | iex` in a clean environment, `yx` runs and PATH is
  configured
- `yx toolchain install <ver>` / `default` / `update` work: multiple versions coexist, the
  `yx-toolchain.toml` project pin takes precedence over the default version, and the front door
  dispatches to the correct version (rpath and std lookup are internally consistent within the
  version tree, with no "new engine paired with old fmt" combination)
- After portable extraction, `yx` falls back to the adjacent `yaoxiang-rs`, with behavior consistent
  with managed installation
- After installation through Inno Setup, the directory structure is complete, PATH takes effect, and
  the installation can be uninstalled
- Release assets are complete: reorganized packages for 5 platforms + `.sha256` files that match the
  actual contents
- The Release body is the output of `generate-commit-list.ts` (with a complete merge commit
  changelog)
- Nightly artifacts are published as a Pre-release and do not affect the latest stable tag

## Trade-offs

### Advantages

- **Out of the box**—portable extraction is immediately usable (rpath + shared library in the same
  directory), and installers lay out the complete directory structure
- **Readable standard library**—users can read std directly, just like Python's `Lib/` (the hard
  requirement is met)
- **Lower maintenance cost**—~600 lines of hand-written build YAML are replaced by cargo-dist + ~80
  lines of in-house scripts
- **Cross-platform consistency**—dynamic linking on all platforms + shared library in the same
  directory, with no exceptions
- **Two-tier installation**—the standard channel requires no new code (the Go/Zig model); foolproof
  channels follow Rust, with the apt / curl / iex / exe entry points sharing the same artifact
  structure
- **Built-in version management**—the `yx` front door is the counterpart to rustup/Go GOTOOLCHAIN,
  avoiding the ecosystem fragmentation in which Python/Node later resort to pyenv/nvm/pdm; tool
  version locking is a structural guarantee rather than a convention

### Disadvantages and Risks

- **Foolproof channel maintenance surface**—`install.sh` / `install.ps1` (one-command scripts that
  rarely evolve) + `.deb` and apt repository metadata publication (automated by release CI) + the
  `yx` front-door crate
- **Engine rename affects many areas**—`yaoxiang` → `yaoxiang-rs` requires a one-time migration of
  CI artifact names, Inno, tests, and documentation (completed in phase five)
- **Learning cost**—the team must learn cargo-dist configuration
- **cargo-dist upstream risk**—the project stalled with Axo in mid-2025, but its original author
  revived it in September of that year and has continued releasing versions (0.29 → 0.32+); the risk
  is mitigated by locking `dist-version` and vendoring generated artifacts into the repository for
  review
- **cargo-dist has no native nightly support**—nightly publication still requires hand-written code

### Relationship to RFC-014b

|                         | RFC-014b                                       | RFC-037                                        |
| ----------------------- | ---------------------------------------------- | ---------------------------------------------- |
| **Scope**               | Building and distributing third-party packages | Packaging and distributing the compiler itself |
| **Tools**               | `yaoxiang build` / `yaoxiang publish`          | `cargo-dist` + in-house scripts                |
| **Artifacts**           | Third-party package FFI libraries              | Compiler + standard library + toolchain        |
| **Mutually exclusive?** | No, complementary                              | No, complementary                              |

## Alternatives

| Alternative                                     | Why it was not selected                                                                                                                                                                                                                                                         |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Continue hand-writing CI**                    | We have already hand-written ~870 lines of repetitive work, which is error-prone and easily misses DLLs                                                                                                                                                                         |
| **Write our own packaging tool**                | No need to reinvent the wheel; cargo-dist is already mature                                                                                                                                                                                                                     |
| **Use only tar.gz, with no installer**          | The sole official channel is extraction + PATH; Inno serves only Windows users' wizard habit (retained for Chinese users by prior ruling)                                                                                                                                       |
| **Docker distribution**                         | Compilers and language toolchains require native binaries and are not a container use case                                                                                                                                                                                      |
| **Create our own Homebrew tap**                 | Taps are always community-maintained (homebrew-core), making a custom tap premature; the foolproof macOS entry point is a curl script                                                                                                                                           |
| **Standalone `yaoxiangup` manager binary**      | The rustup precedent makes this feasible, but it introduces a second user-facing verb and raises the symmetric question of whether the package manager/fmt should also be independent—the front-door/engine split resolves this as well (rejected in the 2026-09-09 discussion) |
| **Self-update only, without multiple versions** | Single-version self-update cannot address projects pinning different versions; Python/Node lacked official version management, forcing their ecosystems to grow pyenv/nvm/pdm—built in by prior ruling (2026-09-09)                                                             |
| **Fully static linking for Z3**                 | Rejected by prior ruling—directory-based shared library distribution is the natural form for an external system; placing it inside the exe and keeping it external are equivalent in terms of "both must ship with the package," while the latter retains replaceability        |
| **Abandon Inno Setup**                          | Rejected by prior ruling—retain it as the Windows wizard (an additional channel)                                                                                                                                                                                                |
| **cargo-dist native installer**                 | The flat-binary assumption conflicts with the bin/+lib/ structure, resulting in missing libraries after installation                                                                                                                                                            |
| **Maintain WiX/MSI ourselves**                  | Without the cargo-dist generator, the cost exceeds the value already provided by Inno                                                                                                                                                                                           |

## Implementation Strategy

### Phase One: Language-Side Changes (P0)

1. `build.rs`: unified dynamic linking + rpath link-arg on all platforms; expand `copy_dll()` into
   `copy_shared_lib()` (so/dylib/dll)
2. Pregenerate native interface views in the repository (`src/std/interfaces/`), with a test gate
   enforcing synchronization with `StdModule::exports()` (the gen-std subcommand has been ruled out)
3. Add an exe-relative lookup branch to `find_std_interface_file`; standardize the `package init`
   output path to `.yaoxiang/vendor/std`

### Phase Two: cargo-dist Integration (P0)

1. Run `cargo dist init` to generate the initial configuration (`installers = []`, lock
   dist-version)
2. Write `package-dist.sh` (reorganization + .yx source copying + checksum recalculation)
3. Have `dist-release.yml` handle everything: push main trigger → version gate → gates (audit / fmt
   / clippy / test) → create tag → dist build → reorganize → parallel wasm → in-house publish + apt;
   delete `release.yml` and `_build-platforms.yml`
4. Run the old and new pipelines in parallel and verify each acceptance criterion

### Phase Three: Retirement of the Old CI (P1)

1. Delete `_build-platforms.yml` and `release.yml` together (single release point:
   `dist-release.yml`)
2. Replace the build section of `nightly.yml` with `cargo dist build`
3. Integrate `setup.iss` with the new artifact structure (make Inno official; inject the version
   from Cargo.toml, eliminating sed replacement)

### Phase Four: Foolproof Channels (P2)

1. `install.sh` / `install.ps1` (detect platform → download the latest reorganized package → extract
   into `versions/` → install `bin/yx` at the installation root → write the default version to
   `settings.toml` → prompt for/write PATH; land in the same round as phase five, reaching the final
   state in one step)
2. `.deb` packaging (reusing the same directory tree as `package-dist.sh` + a `/usr/bin` symlink) +
   a GitHub Pages static apt repository (metadata with GPG signatures, published by release CI)

### Phase Five: yx Front Door and Engine Rename (P2)

1. Rename the current monolith to `yaoxiang-rs` (review every CI artifact name, Inno, test, and
   document for a one-time migration)
2. Add the new small front-door crate `yx` (a workspace member): version resolution, release
   artifact downloading, tar/zip extraction, settings.toml, and dispatch (reserved verbs are only
   toolchain/self; all others pass through; hand-written distribution avoids clap to guarantee
   verbatim argument forwarding); version metadata comes from the GitHub Releases latest API (with
   the mirror source implemented as a ghproxy-style prefix); a collision check has been performed
   for the `yx` command name (no mainstream distribution or Homebrew commonly uses the name; only a
   small niche tool uses it as an alias)
3. `yx toolchain install/default/update/list/uninstall` + `yx-toolchain.toml` project pinning +
   mirror sources + `yx self update`
4. Bootstrap scripts: `curl | sh` / `irm | iex` → download the reorganized package and install the
   front door plus the default stable version in one operation (landed in the same round as phase
   four, reaching the final state)

### Phase Six: Optional Follow-Up (None Are Blocking)

1. Submit a winget package (pointing to the Inno exe; community-maintained, mirroring the
   homebrew-core model)
2. `.rpm` (for dnf users; structurally equivalent to `.deb`)
3. Homebrew: community submission once YaoXiang reaches the homebrew-core admission threshold
4. npm `@yaoxiang/cli` custom wrapper (the name is currently unregistered)

## Open Questions

### Unresolved

- **Should the .yx layer provide Python-style semantics where "editing the distribution directory
  changes what is compiled"?** The default is no—compilation authority remains embedded per RFC-036
  (the std version is strictly bound to the binary), and the distribution directory is a readable
  view + LSP parsing source. If this is opened in the future, the version-binding invariant must be
  reconsidered.

### Closed

The following questions were resolved during design discussions:

- ~~Feasibility of statically linking Z3 on Windows?~~ → **No static linking; dynamic linking on all
  platforms** (reconfirmed 2026-09-09)
- ~~Naming of the gen-std-interfaces subcommand?~~ → **No subcommand** (2026-09-10 ruling: once
  normal packaging is mature, a subcommand surface is redundant; native interface views are instead
  pregenerated in the repository at `src/std/interfaces/` + synchronized through a test gate, making
  packaging a pure copy)
- ~~Retain Inno Setup?~~ → **Retain it as the Windows wizard (an additional channel)**
- ~~Should release packages physically include the standard library source?~~ → **Required** (user
  readability aligned with Python's `Lib/`, 2026-09-09 ruling)
- ~~cargo-dist native installers (shell/powershell/homebrew/msi/npm)?~~ → **All abandoned**; use
  in-house installers (the flat assumption conflicts with bin/+lib/)
- ~~Installer strategy?~~ → **Two tiers** (final decision on 2026-09-09): standard channel = release
  package is the product (the Go/Zig model, extract + PATH); foolproof channels follow Rust's
  one-line installation model—Linux `apt` (an in-house deb repository) / `curl | sh`, Windows
  `irm | iex` / Inno exe. Not included: MSI, cargo-dist native installers, or a custom brew tap
- ~~Should the version manager be included?~~ → **Required, as part of the installer system**
  (2026-09-09 ruling, overturning the earlier same-day boundary that deferred it to a separate
  future RFC): the motivation is the ecosystem fragmentation caused by Python/Node lacking official
  version management and later relying on pyenv/nvm/pdm
- ~~Version manager form: standalone binary or subcommand?~~ → **Front-door/engine split** (final
  decision on 2026-09-09, converging over three rounds from A→C→the naming reversal): the common
  command `yx` = front door (small binary with built-in toolchain/self verbs), and the engine
  `yaoxiang-rs` = the renamed monolithic `yaoxiang`; the directory structure is
  `versions/<ver>/`—versions are the primary concept, and a version directory is the release package
  extraction root, with all tools locked together by version (old fmt does not understand new
  syntax; the previously envisioned inner `toolchains/` directory was canceled as redundant).
  Precedents: Go's `go` front door + GOTOOLCHAIN and rustup's proxy dispatch
- ~~Conditional execution of cargo-dist extra-artifacts?~~ → **Use the `package-dist.sh` script with
  shell case branches**
- ~~Standard library interface version compatibility?~~ → **Published together with the compiler
  version, within the same archive**

## References

- [cargo-dist official documentation](https://axodotdev.github.io/cargo-dist/)
- [cargo-dist GitHub](https://github.com/axodotdev/cargo-dist)
- [RFC-014b: Build System and Binary Distribution](014b-build-system.md)
- [cargo-dist nightly feature request](https://github.com/axodotdev/cargo-dist/issues/1143)
- [Z3 build configuration — CMakeLists.txt](https://github.com/Z3Prover/z3/blob/master/src/CMakeLists.txt)
