---
title:
  'RFC-037: Industrial-Grade Distribution Strategy — Compiler/Toolchain Packaging with cargo-dist'
author: 'ChenXu233'
created: '2026-07-26'
updated: '2026-09-10'
accepted: '2026-09-09'
issue: '#230'
status: 'Accepted'
---

# RFC-037: Industrial-Grade Distribution Strategy — Compiler/Toolchain Packaging with cargo-dist

> This RFC complements [RFC-014b: Build System and Binary Distribution](014b-build-system.md).
> RFC-014b defines how the **YaoXiang package manager** builds and distributes third-party packages;
> this RFC defines how the **YaoXiang compiler/toolchain itself** is packaged and distributed.

## Abstract

Use `cargo-dist` (the Rust ecosystem's binary distribution tool) for cross-platform build
orchestration, with in-house scripts responsible for the release package layout. There are two core
commitments: release packages **physically carry the standard library source directory** (users can
read it directly, just like Python's `Lib/`), and the Z3 shared library, dynamically linked on every
platform, is distributed with the package. The command model uses a **front-door/engine split**: the
common command `yx` (a small front door with built-in version management—the counterpart to
rustup/Go GOTOOLCHAIN) and the `yaoxiang-rs` engine (renamed from the current monolithic
`yaoxiang`), avoiding the ecosystem fragmentation that Python/Node later patched with nvm/pdm.
Installation has two layers: standard channels aligned with Go/Zig—**the release package is the
product**, extraction plus PATH; and zero-configuration channels with one-command installation
(Linux `apt` / `curl | sh`, Windows `irm | iex` / Inno Setup wizard). This resolves the missing
`libz3.dll`, the invisibility of the standard library to users, and the duplication of CI scripts.

## Motivation

### Why is this feature needed?

Users who download YaoXiang should be able to **use it out of the box** without any additional
steps; the standard library should be **directly readable by users**, rather than hidden inside the
binary as a black box.

### Current Problems

#### Problem 1: Windows users cannot run the downloaded executable

The current Release only uploads `yaoxiang.exe`, but `libz3.dll` is not packaged with it. Users who
double-click the executable on Windows receive the following error:

```
The code execution cannot proceed because libz3.dll was not found.
```

This is a **blocking bug**—users cannot even complete the first step.

#### Problem 2: Release artifacts consist only of a single executable, and the standard library is invisible to users

The current state has three distinct disconnections:

- Release artifacts contain only the bare executable; the standard library is not shipped with the
  release
- The LSP interface-file lookup chain is almost disconnected: calls to `find_std_interface_file` do
  not pass a project directory, so only the global `~/.yaoxiang/std/` is searched, and nothing
  populates it; `package init` writes to `.yaoxiang/std`, which is not part of the lookup chain
- The standard library source (`.yx` layer) and interface views (native layer) are completely opaque
  to users

The industrial-grade approach is to let users open the standard library directory and read the
source directly, just like Python's `Lib/`—**physically including the std directory in the release
package is a hard requirement** of this design (adjudicated).

#### Problem 3: Handwritten CI scripts are repeatedly maintained

Multiple build pipelines are currently maintained:

| File                      | Responsibility        | Lines          |
| ------------------------- | --------------------- | -------------- |
| `_build-platforms.yml`    | Cross-platform builds | ~255 lines     |
| `release.yml`             | Version releases      | ~189 lines     |
| `nightly.yml`             | Daily builds          | ~173 lines     |
| `scripts/build/setup.iss` | Inno Setup installer  | ~250 lines     |
| **Total**                 |                       | **~870 lines** |

Most of this is duplicated work (install Rust → cache → build → rename → upload), and it has to be
written once for every platform.

#### Problem 4: The Inno Setup version number is hardcoded

`MyAppVersion` is hardcoded to `0.7.0` in `setup.iss` and replaced with `sed` during the build. This
is bound to fail eventually.

#### Problem 5: The boundary with RFC-014b is unclear

RFC-014b defines the "build and distribution mechanism for YaoXiang packages" (that is, the
`[build]` and `[binaries]` configuration in `yaoxiang.toml`), but it **does not cover how the
YaoXiang compiler itself should be released**. This RFC fills that gap.

## Proposal

### Core Design

cargo-dist handles only the **build orchestration layer**; the package layout and installers remain
entirely in-house. The responsibilities are divided as follows:

```
cargo-dist responsibilities (build orchestration layer):
  ├── Cross-platform compilation (5 targets)
  └── Archive and checksum generation
  (Native installers and the npm wrapper are deprecated—their flat-binary assumptions conflict with the bin/+lib/ structure)

build.rs continues to handle:
  └── Z3 download/linking (dynamic linking on all platforms + rpath)

YaoXiang's own scripts:
  ├── package-dist.sh — Restructure the package layout (bin/ + lib/), include the shared library,
  │   populate the std directory (repository-pregenerated interface views + .yx-layer source), and recalculate checksums
  └── Inno Setup — Windows installation wizard (existing asset; lays out the complete directory structure)

Command model (front-door/engine split):
  ├── yx — Front door (new small crate): version resolution + dispatch; only toolchain/self are reserved verbs, and everything else is passed through
  └── yaoxiang-rs — Engine (renamed from the current monolithic yaoxiang): compile/run/package management/fmt/lsp subcommands

Installation methods (two layers):
  ├── Standard channel (Go/Zig model): the release package is the product; extraction + PATH
  └── Zero-configuration channel (Rust model): one-command installation + version management (built into the yx front door)
      ├── Linux: apt (self-hosted deb repository, system-wide single-version install) / curl … | sh (one-click installation of the complete package)
      ├── Windows: irm … | iex (one-click installation of the complete package) / Inno Setup wizard (existing asset, system-wide single-version install)
      └── macOS: curl … | sh (brew is deferred to the homebrew-core community)
```

### Release Directory Layout (Adjudicated: Physically Carry the Standard Library Source)

Users must be able to read the standard library directly, just like Python's `Lib/`—having the
release package include the std directory is a hard requirement, not a packaging detail. The same
applies to Z3: as an external system, directory-based shared-library distribution is its natural
form—stuffing the `.so` into the executable and placing it outside for dynamic linking are
equivalent in that both must ship with the release package, while the latter preserves
replaceability.

For each platform, `package-dist.sh` reorganizes the release package after the cargo-dist build:

```
yaoxiang-{version}-{target}.tar.gz / .zip     (portable and ready to use: run directly from bin/ after extraction)
├── bin/
│   ├── yx                            # Front door (or yx.exe)
│   ├── yaoxiang-rs                   # Engine (or yaoxiang-rs.exe)
│   └── libz3.so / libz3.dylib / libz3.dll
├── lib/
│   └── yaoxiang/
│       └── std/                      # Directly readable by users (Python Lib/ model)
│           ├── io.yx                 # native module: repository-pregenerated interface view
│           ├── math.yx
│           ├── test.yx               # .yx layer: verbatim copy of the actual source from the repository
│           └── ...
├── README.md
└── LICENSE
```

Installation means extracting to any directory and adding `bin/` to PATH (following Go's
`/usr/local/go/bin` model; extracting to `~/.yaoxiang/` is a common choice). On Windows, the Inno
Setup wizard does the same thing (defaulting to Program Files). During portable extraction, the `yx`
front door has no `~/.yaoxiang` state and falls back to the adjacent `yaoxiang-rs`—consistent with
managed-installation behavior; the engine's rpath and executable-relative std lookup are unaffected
by the presence of the front door.

### Platform Support

| Platform       | Target triple               | Description          |
| -------------- | --------------------------- | -------------------- |
| Linux x86_64   | `x86_64-unknown-linux-gnu`  | Primary platform     |
| Linux ARM64    | `aarch64-unknown-linux-gnu` | Cross-compiled in CI |
| macOS x86_64   | `x86_64-apple-darwin`       | Intel Mac            |
| macOS ARM64    | `aarch64-apple-darwin`      | Apple Silicon        |
| Windows x86_64 | `x86_64-pc-windows-msvc`    | Primary platform     |

There are 5 targets in total. Windows ARM64 is not supported for now because Z3 does not provide an
official precompiled ARM64 package.

### Z3 Distribution Strategy

**Dynamic linking on all platforms** (reviewed and upheld):

| Platform | Change                       | Artifact      |
| -------- | ---------------------------- | ------------- |
| Linux    | **Static → dynamic linking** | `libz3.so`    |
| macOS    | **Static → dynamic linking** | `libz3.dylib` |
| Windows  | No change                    | `libz3.dll`   |
| wasm32   | No change (static linking)   | Embedded `.a` |

Reasons:

- **Consistency**—all three platforms behave identically, with no platform-specific exceptions
- **This is an external library and should be distributed as a shared library**. Python
  (`python3.dll` + `DLLs/lib*.dll`) and Node (`node` + `lib/`) both do this
- **Users can upgrade Z3 without waiting for a compiler release**—replacing the
  `.so`/`.dylib`/`.dll` is sufficient
- **Smaller binaries**—Z3 is substantial, and static linking would increase the executable size by
  several MB

Dynamic linking has one **necessary companion**: the Linux/macOS dynamic linker does not search the
binary's directory by default, so rpath must be injected; otherwise, "extract and run" would not
work. Windows already searches the executable's directory by default and requires no equivalent
handling. The corresponding `build.rs` change is:

```rust
// Unify dynamic linking + rpath
fn link_z3(z3_dir: &Path) {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    // Z3 release package layouts are inconsistent; probe both the lib and bin directories
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    // RFC-037: dynamic linking on all platforms. The shared library is distributed in the release package's bin/, and users can replace it wholesale to upgrade Z3
    if target_os == "windows" {
        // MSVC import libraries are named libz3.lib
        println!("cargo:rustc-link-lib=libz3");
    } else {
        println!("cargo:rustc-link-lib=z3");
        // The dynamic linker does not search the binary's directory by default, so rpath must be injected for "extract and run" to work
        // (The exe and libz3 are colocated in bin/ in the release package; Windows searches the exe directory by default, so no handling is needed)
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

**"Static linking on all platforms" is not a goal.** This does not eliminate a special case; it
eliminates a legitimate case in the wrong way. A shared library is the normal way to distribute an
external library.

### Installer Support

Comparison with mainstream language toolchain distribution methods (surveyed in 2026-09):

| Language | Official Artifact            | Official Installation Method                        | Installer Maintainer                     |
| -------- | ---------------------------- | --------------------------------------------------- | ---------------------------------------- |
| Go       | `go/{bin,src,pkg}` tarball   | Official documentation: "download → extract → PATH" | None (brew/apt are community-maintained) |
| Zig      | `zig/{bin,lib/std}` tarball  | Same; no official installation script               | None (homebrew-core community)           |
| Node     | `{bin,lib,include}` tarball  | tar + official pkg/msi                              | Team-written                             |
| Rust     | Multi-component tarball      | rustup                                              | Team-written                             |
| Crystal  | `{bin,src,embedded}` tarball | deb/rpm/tar                                         | Team + brew community                    |
| Deno/Bun | Single-binary zip            | Official curl script                                | Team-written (tiny script)               |
| Gleam    | cargo-dist single binary     | Script generated by cargo-dist                      | cargo-dist                               |

Three patterns emerge:

- **Not one multi-file toolchain uses a third-party generator for its installer**—cargo-dist's
  installer only suits single-binary scenarios; Gleam can use it precisely because it is a single
  Rust binary with no external dependencies
- The simplest model is **Go/Zig's "the release package is the product"**: the official installation
  instructions are extraction plus PATH, with zero installer code; release packages that include
  readable standard-library source (Go's `src/`, Zig's `lib/std/`, Crystal's `src/`) are normal
- Everything offering one-click curl installation (Deno/Bun/rustup) uses a **custom-written script**
  that barely evolves; brew formulas are always maintained by the community in homebrew-core, and
  language teams do not create their own taps—the Crystal team explicitly states that the formula is
  community-maintained

YaoXiang adopts a two-layer model:

| Channel                                                  | Layer              | Status | Description                                                                                                                              |
| -------------------------------------------------------- | ------------------ | ------ | ---------------------------------------------------------------------------------------------------------------------------------------- |
| zip / tar.gz                                             | Standard           | ✅     | Ready to use after extraction (rpath + colocated shared library); extraction + PATH is the official procedure                            |
| `yx` (front door with built-in version management)       | Zero-configuration | ✅     | rustup/Go GOTOOLCHAIN counterpart: multi-version installation/switching/updating + project pinning                                       |
| `curl ... \| sh` (`install.sh`)                          | Zero-configuration | ✅     | Linux / macOS: download the reorganized package into `versions/`, place `bin/yx` at the installation root, and write the default version |
| `irm ... \| iex` (`install.ps1`)                         | Zero-configuration | ✅     | Windows: same logic                                                                                                                      |
| `apt install yaoxiang`                                   | Zero-configuration | ✅     | `.deb` (amd64/arm64) + static GitHub Pages apt repository; system-wide single-version install, with versions tracked by `apt upgrade`    |
| Inno Setup exe                                           | Zero-configuration | ✅     | Windows wizard (existing asset), system-wide single-version install, laying out the complete bin/+lib/ structure                         |
| winget / `.rpm` / homebrew-core / npm                    | —                  | ⏸      | Optional follow-up: winget and brew-core are community-maintained, while rpm is structurally equivalent to deb                           |
| MSI / cargo-dist native installer / self-hosted brew tap | —                  | ❌     | See "Alternatives"                                                                                                                       |

**Zero-configuration channels follow Rust, with version management built into the front door.**
Rust's decomposition is "bootstrap script (`sh.rustup.rs`) → rustup → toolchain packages"; rustup
took control of multiple versions, switching, and updates from the outset. The official Python/Node
installers did not provide this layer, so their ecosystems later grew fragmented alternatives such
as pyenv, nvm, and pdm. YaoXiang adopts a **front-door/engine split** (the same topology as Go's
`go` front door plus GOTOOLCHAIN and rustup's proxy dispatch): the common command is `yx`, and the
engine is `yaoxiang-rs`—

```
~/.yaoxiang/
├── bin/yx                  # Front door: small binary, version resolution + dispatch (project pin > default > adjacent engine)
├── settings.toml           # Default version, mirror source
└── versions/               # Versions are a first-class concept; <ver>/ is the extraction root for that release package
    └── 0.7.14/
        ├── bin/
        │   ├── yaoxiang-rs      # Engine: compile/run/package management/fmt/lsp subcommands
        │   └── libz3.so
        └── lib/yaoxiang/std/
```

- The installation root `~/.yaoxiang/` follows industry conventions: pyenv `~/.pyenv`, nvm `~/.nvm`,
  deno `~/.deno`, bun `~/.bun`, and volta `~/.volta` all use a single root; rustup's dual roots of
  `~/.cargo` and `~/.rustup` are historical baggage from cargo predating rustup, and are not copied
  here. `~/.yaoxiang` is also the codebase's existing namespace for the global std fallback. The
  `YAOXIANG_HOME` environment variable can override it, following the precedents of RUSTUP_HOME and
  DENO_INSTALL for CI and container environments; on Windows, it is `%USERPROFILE%\.yaoxiang`
- **The version directory is the release package's extraction root**: `versions/<ver>/` has exactly
  the same structure as a portable extraction or deb installation tree, so installing a version
  means extracting a release package—there is zero structural divergence between the three channels
- The command surface follows rustup: `yx toolchain install / default / update / list / uninstall`,
  including `yx self update`; all other verbs are passed through to the engine unchanged
- **Version locking is a structural guarantee**: tools such as fmt evolve together with the syntax
  (an old fmt does not understand new syntax). Version resolution occurs once at the front door,
  followed by switching the entire group—there is no combination space involving a new engine with
  an old fmt. If fmt and the LSP are split into separate binaries in the future, they will still
  reside in the same versioned `bin/`
- Project-level pinning uses `yx-toolchain.toml`, following the precedent of `rust-toolchain.toml`
  and matching the command name; it is not placed in `yaoxiang.toml`, because a package manifest
  should not impose a toolchain version on library users
- The bootstrap entry point (`curl | sh` / `irm | iex`) installs the latest stable complete package
  in one step: extract it into `versions/`, place `bin/yx` at the installation root, and write the
  default version to `settings.toml`. This is the equivalent convergence of rustup's "bootstrap
  installs the manager" decomposition—the front door and engine are in the same package, so no
  two-step process is needed
- Mirror sources are configurable through `settings.toml`, continuing to account for users in China
  and the same network issues encountered when downloading Z3
- **Version management does not break the self-contained invariant**: each version is a complete
  release tree whose rpath and executable-relative std lookup are internally consistent; the front
  door only dispatches and does not alter the structure

`.deb` and Inno are **system-wide, single-version installation channels** (one version under root /
Program Files, updated by `apt upgrade` or the control panel), serving servers, CI, and complete
beginners. They coexist with the version manager through PATH ordering, following the precedent of
apt's `rustc` coexisting with rustup. All channels share the same artifact tree.

The `.deb` layout reuses the same directory tree: `/usr/lib/yaoxiang/` contains the entire release
tree (`bin/{yx,yaoxiang-rs,libz3.so}` plus `lib/yaoxiang/std/`), and `/usr/bin/yx` is a symbolic
link to `/usr/lib/yaoxiang/bin/yx`. `$ORIGIN` is calculated from the resolved **real path**, so the
link still finds the colocated `libz3.so`, with the same structure as an extracted package. The full
brand name remains in the package and product names (`apt install yaoxiang`, Inno product name
YaoXiang), while the command surface is unified under `yx`—just as with Go: package `golang-go`,
command `go`. The apt repository is statically hosted on GitHub Pages (Packages/Release/InRelease
metadata with GPG signatures, published by the release CI). Official Debian/Ubuntu inclusion may be
pursued in the future, although its long cycle and lagging versions make it unsuitable as the
primary path.

### Standard Library Directory

Everything under `lib/yaoxiang/std/` comes from static files in the repository. Packaging is a
**pure copy**, with no runtime generation entry point:

| Layer                                  | Source                                                                 | Nature                                                        |
| -------------------------------------- | ---------------------------------------------------------------------- | ------------------------------------------------------------- |
| native modules (io/math/…)             | Repository-pregenerated interface views from `src/std/interfaces/*.yx` | Interface-signature views (implementations are in the binary) |
| .yx-layer modules (test/… and growing) | Verbatim copies of `src/std/*.yx` in the repository                    | Actual source code                                            |

The pregenerated views are derived from `StdModule::exports()` (`generate_all_interfaces()` in
`src/std/gen_interfaces.rs`), and **there is no runtime generation subcommand** (2026-09-10
decision: once packaging has settled, a subcommand would be a redundant interface surface). This
follows the same "commit generated artifacts + test gate" model as RFC-013's code tables:
`test_committed_interface_files_match_generation` compares the committed files byte-for-byte with
the current generated output, and any drift turns the gate red; the blessing entry point is
`cargo test update_committed_interface_files -- --ignored`. The generation logic depends on the
crate-internal `StdModule` implementation and cannot be moved down into `build.rs`, so the gate
belongs in tests rather than the build phase.

**Runtime lookup chain**—`find_std_interface_file` gains an executable-relative lookup level:

1. Project `.yaoxiang/vendor/std/<name>.yx` (project override; current behavior)
2. **The executable's directory, `../lib/yaoxiang/std/<name>.yx` (new)**: portable extractions,
   managed installations (`versions/<ver>/`), and deb installations all resolve through it
3. `~/.yaoxiang/std/<name>.yx` (global fallback, retained as a manual override location)

The current chain is almost disconnected: LSP calls do not pass a project directory, and
`package init` writes to `.yaoxiang/std`, which is not part of the chain. This change reconnects it
as a related cleanup and standardizes `package init` output to `.yaoxiang/vendor/std`, consistent
with the package manager's vendor directory.

**Compilation authority does not change**: the `.yx` layer remains embedded with `include_str!`,
preserving RFC-036's invariant that the std version is strictly bound to the binary. The release
directory is a **readable view + LSP parsing source**, not a compilation input—manual edits to `.yx`
files in the release directory are not adopted by the compiler. Whether to offer Python-style
semantics where editing `Lib/` takes effect immediately remains an open question.

### Wasm Build

**Remain independent; do not migrate into cargo-dist.**

cargo-dist is responsible for "distributing the compiler to users," while wasm is for "embedding an
online playground in the documentation website"—two completely different deliverables.

| Aspect             | Approach                                                         |
| ------------------ | ---------------------------------------------------------------- |
| Build tool         | Continue using `wasm-pack build`                                 |
| CI workflow        | Retain `_build-wasm.yml` as an independent job                   |
| Trigger timing     | The same tag push as the release, in an independent parallel job |
| Publication target | `docs/public/wasm/` → GitHub Pages                               |

### npm Publication

| Package                | Contents                                | Status                                                                                                                                                                                                                                                                                        |
| ---------------------- | --------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `@yaoxiang/cli`        | Wrapper that downloads release packages | Deferred: cargo-dist's npm wrapper is likewise based on flat-artifact assumptions and is deprecated along with the installers; if an npm channel is needed, write a custom wrapper that downloads and extracts the reorganized package, using the same logic as extraction-based installation |
| `@yaoxiang/playground` | Wasm library (JS + .wasm)               | Optional; currently published only in docs                                                                                                                                                                                                                                                    |

The two do not conflict, and neither do their names.

### Integration with the Existing Release Process

The current `release.yml` flow is: push main → check-version (allowed only if the `v{version}` tag
does not exist) → four paths: build / build-wasm / security / test → release job (create and push a
tag + generate a body containing @mentions with `generate-commit-list.ts` + upload artifacts).

The cargo-dist-generated pipeline is tag-driven, includes announce/publish, and does not contain
fmt/clippy/test/audit gates. Its release-notes format also cannot carry a merge-commit changelog.
**Replacing the existing process wholesale would break the current release ritual** (PR → all CI
checks green → bump → the merge commit itself serves as the changelog).

The integration principle is: **keep the current triggers and gates, delegate the build to
`cargo dist build`, and keep the current release process.**

1. Move check-version / security / test and tag creation into the `gate` / `security` / `test` /
   `tag` jobs in `dist-release.yml`, retaining the push-main trigger (**a tag-driven trigger is not
   viable**: a tag pushed by a workflow using `GITHUB_TOKEN` does not trigger other workflows; the
   old `release.yml` could therefore only publish flat binaries itself and has now been deleted
   together with `_build-platforms.yml`, making this file the single release point)
2. Build only after the tag exists: the `plan` job uses dist to calculate the runner/system
   dependency matrix → `cargo dist build` (5 targets) → `package-dist.sh` reorganizes each target →
   the Inno Setup job consumes the reorganized Windows package to build the wizard and injects the
   version with `/DMyAppVersion=`, without compiling again → `_build-wasm.yml` runs as a parallel
   job
3. The publish job uses `generate-commit-list.ts` to generate the body (reusing the current script)
   → uploads the reorganized packages + `.sha256` + `.deb` + wasm + Setup exe → `action-gh-release`
   creates the Release; an independent `publish-apt` job publishes the GitHub Pages apt repository
   metadata (it skips automatically when `secrets.APT_GPG_KEY` is not configured, without affecting
   the other channels)
4. For republishing/rebuilding: `workflow_dispatch` specifies an existing tag, and `gate` skips the
   tagging step accordingly

### Nightly Releases

cargo-dist has no native nightly support
([axodotdev#1143](https://github.com/axodotdev/cargo-dist/issues/1143), still an open feature
request).

Retain the current cron + tag-overwrite approach, but replace the build section in
`_build-platforms.yml` with `cargo dist build`. It is fundamentally a Cargo command and can be
called directly in `nightly.yml`. Do not reuse the workflow: the envisioned `uses: ./release.yml` is
not viable because a reusable workflow requires a `workflow_call` trigger, while the cargo-dist
workflow is tag-driven and couples building with publishing.

```yaml
# nightly.yml (after migration)
on:
  schedule:
    - cron: '17 22 * * *'
jobs:
  changes: # Deduplication: if the default branch HEAD is the same as the previously built commit (the one pointed to by the nightly tag), skip the entire run
  build: # cargo dist build + package-dist.sh (the same pipeline as the official release)
  publish: # Preserve the current behavior: create/move the nightly tag → overwrite the GitHub Pre-release
```

The `changes` job stops the entire build when the default branch has no new commits: nightly builds
use the default branch, and after each successful nightly publication, the `nightly` tag points to
the commit from that build. If HEAD and the tag are identical, there is "no update," so all
remaining jobs are skipped and the run ends successfully in green. The build proceeds normally if
the tag does not exist or the previous `publish` job was unsuccessful. A manually triggered
`workflow_dispatch` run does not perform deduplication and always builds.

### cargo-dist Configuration (Implemented in dist-workspace.toml)

```toml
[workspace]
members = ["cargo:.", "cargo:tools/yx"]

# Configuration for 'dist'
# Lock the dist version (Cargo.toml SemVer syntax)
cargo-dist-version = "0.32.0"
ci = "github"
# All installers are in-house; cargo-dist only handles building + archives + checksums
installers = []
targets = ["aarch64-apple-darwin", "aarch64-unknown-linux-gnu", "x86_64-apple-darwin", "x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"]
# The generated workflow has been intentionally modified (package-dist.sh repackaging + an in-house publishing section, RFC-037),
# and does not refuse to build because it has drifted from the generate template
allow-dirty = ["ci"]

# GitHub retired macOS 14 on 2026-11-02; explicitly use a supported Apple Silicon image.
[dist.github-custom-runners]
aarch64-apple-darwin = "macos-15"
```

This is the actual configuration vendored in the repository, generated by `cargo dist init` and
revised as needed. The `cargo-dist-version` is pinned to 0.32.0, and the generated workflow is
vendored into the repository for review rather than fetched at runtime. The init process injects the
build profile into the root Cargo.toml as `[profile.dist]` (inherits `release`, `lto=thin`), and the
two binaries are written to `target/<triple>/dist/` for the repackaging script to consume.

### package-dist.sh (Implemented)

The authoritative implementation is the repository's `scripts/release/package-dist.sh`. Its key
points are:

- Both binaries are taken directly from the `cargo dist build` output directory,
  `target/<triple>/dist/` (profile=dist). cargo-dist's flat single-binary archives are not
  deliverables; the reorganized package with the same name directly overwrites the output in
  `target/distrib/`
- The Z3 shared library is likewise taken from the build output directory—`build.rs` selected the
  appropriate platform's shared library while linking and copied it to the output
  (`copy_shared_lib`), providing a **single source of truth**. The packaging script neither knows
  nor needs to know the Z3 version or platform directory naming. The Z3 license text accompanies the
  library and is included by the package (MIT distribution obligations). On macOS, the packaging
  stage normalizes the dylib's `install_name` to `@rpath` and ad-hoc re-signs the binary
- The std directory is copied verbatim: `src/std/interfaces/*.yx` (pregenerated interface views) +
  `src/std/*.yx` (actual .yx-layer source)
- README/LICENSE files are included; the package is repackaged (zip for Windows, tar.gz for the
  others; if zip is unavailable under Git Bash, the fallback chain is zip → System32 bsdtar →
  PowerShell) and `.sha256` files are recalculated
- On Linux, when `dpkg-deb` is available, `build-deb.sh` is invoked to produce a `.deb` (the
  `/usr/lib/yaoxiang` system-wide installation tree + a `/usr/bin/yx` symbolic link)

### Deprecated Handwritten CI

After migration, the following files are adjusted:

| File                                     | Lines          | Disposition                                                                           |
| ---------------------------------------- | -------------- | ------------------------------------------------------------------------------------- |
| `.github/workflows/_build-platforms.yml` | 254            | Delete (replaced by the cargo-dist build matrix)                                      |
| `.github/workflows/release.yml`          | 189            | Delete (gates and tagging move into dist-release.yml, leaving a single release point) |
| `.github/workflows/nightly.yml`          | 173            | Replace the build section with `cargo dist build`; retain the publishing logic        |
| `scripts/build/setup.iss`                | ~250           | **Retain and promote to an official component** (Windows wizard)                      |
| **Total reduction**                      | **~600 lines** |                                                                                       |

The following are retained:

- `ci.yml` (daily fmt + clippy + test + MSRV; not part of the release process)
- `_build-wasm.yml` (independent build flow, integrated into dist-release.yml as a parallel job)
- `_build-z3-wasm.yml` (wasm-specific Z3)
- `docs-deploy.yml` (documentation deployment)

### Acceptance Criteria

"Out of the box" is testable. Migration is complete not when "the old and new artifacts are
identical," but when all of the following pass:

- On a clean machine (no Rust / no Z3 / no `~/.yaoxiang`), extract an archive for any platform and
  directly execute `bin/yaoxiang-rs --version` successfully—without setting `LD_LIBRARY_PATH` (rpath
  is effective)
- Every `lib/yaoxiang/std/*.yx` file in the extracted directory is readable: native modules are
  signature interface views, and `.yx` modules are actual source code
- Start the LSP in a sample project under the extraction directory; std member completion and
  go-to-definition work (executable-relative lookup is effective)
- After extracting to `/usr/local` (or `~/.yaoxiang`) and adding it to PATH according to the
  official instructions, `yx --version` succeeds from any directory
- After `apt install yaoxiang` from the self-hosted repository, YaoXiang runs and `apt upgrade`
  tracks versions; the engine's `$ORIGIN` under the `/usr/bin/yx` symbolic link (resolved via the
  real path) finds `bin/libz3.so`
- After `curl ... | sh` and `irm ... | iex` are run in a clean environment, `yx` runs and PATH is
  configured
- `yx toolchain install <ver>` / `default` / `update` work: multiple versions coexist, the
  `yx-toolchain.toml` project pin takes precedence over the default version, and the front door
  dispatches to the correct version (rpath and std lookup are self-consistent within the version
  tree, with no "new engine with old fmt" combinations)
- After portable extraction, `yx` falls back to the adjacent `yaoxiang-rs`, with behavior identical
  to a managed installation
- After installation through Inno Setup, the directory structure is complete, PATH is effective, and
  the product can be uninstalled
- All Release assets are present: reorganized packages for 5 platforms + `.sha256` files whose
  contents match the actual artifacts
- The Release body is the output of `generate-commit-list.ts` (with a complete merge-commit
  changelog)
- nightly artifacts are Pre-releases and do not affect the latest official tag

## Trade-offs

### Advantages

- **Out-of-the-box usability**—portable extraction is immediately usable (rpath + colocated shared
  library), and installers lay out the complete directory
- **Readable standard library**—users can read std directly, just like Python's `Lib/` (hard
  requirement met)
- **Lower maintenance cost**—~600 lines of handwritten build YAML are replaced by cargo-dist + ~80
  lines of in-house scripts
- **Cross-platform consistency**—dynamic linking on all platforms + colocated shared library, with
  no exceptions
- **Two-layer installation**—the standard channel requires no new code (Go/Zig model);
  zero-configuration channels follow Rust, with the four entry points apt / curl / iex / exe sharing
  the same artifact structure
- **Built-in version management**—the `yx` front door is the counterpart to rustup/Go GOTOOLCHAIN,
  avoiding the ecosystem fragmentation that Python/Node later patched with pyenv/nvm/pdm; tool
  version locking is a structural guarantee rather than a convention

### Disadvantages and Risks

- **Maintenance surface for zero-configuration channels**—install.sh / install.ps1 (one-click
  scripts that barely evolve) + `.deb` and apt repository metadata publishing (automated by the
  release CI) + the `yx` front-door crate
- **Blast radius of the engine rename**—changing `yaoxiang` to `yaoxiang-rs` requires a one-time
  migration of CI artifact names, Inno, tests, and documentation (completed in Phase Five)
- **Learning cost**—the team must learn the cargo-dist configuration
- **cargo-dist upstream risk**—development stalled in mid-2025 after Axo ceased operations, but the
  original author revived the project in September of that year and continues releasing versions
  (0.29 → 0.32+). Pinning `dist-version` and vendoring generated artifacts into the repository for
  review mitigate this risk
- **No native cargo-dist nightly support**—the nightly publication process must still be handwritten

### Relationship with RFC-014b

|                        | RFC-014b                                       | RFC-037                                        |
| ---------------------- | ---------------------------------------------- | ---------------------------------------------- |
| **Scope**              | Building and distributing third-party packages | Packaging and distributing the compiler itself |
| **Tools**              | `yaoxiang build` / `yaoxiang publish`          | `cargo-dist` + in-house scripts                |
| **Artifacts**          | Third-party package FFI libraries              | Compiler + standard library + toolchain        |
| **Mutually exclusive** | No; complementary                              | No; complementary                              |

## Alternatives

| Alternative                                         | Why it was not selected                                                                                                                                                                                                                                                                                      |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Continue handwritten CI**                         | ~870 lines have already been written manually; the duplicated work makes it easy to miss DLLs                                                                                                                                                                                                                |
| **Write a packaging tool ourselves**                | There is no need to reinvent the wheel; cargo-dist is already mature                                                                                                                                                                                                                                         |
| **Use only tar.gz, without an installer**           | The only official channel would be extraction + PATH; Inno serves only the Windows wizard convention (retained by decision for users in China)                                                                                                                                                               |
| **Docker distribution**                             | Compilers and language toolchains require native binaries and are not a container use case                                                                                                                                                                                                                   |
| **Self-hosted Homebrew tap**                        | Taps are always community-maintained in homebrew-core; creating one is a premature requirement. The zero-configuration macOS entry point is a curl script                                                                                                                                                    |
| **Standalone `yaoxiangup` manager binary**          | rustup is an exact precedent and this would be feasible; however, it introduces a second user-facing verb and raises the symmetric question of whether the package manager/fmt should also be independent. The front-door/engine split resolves all of these at once (rejected in the 2026-09-09 discussion) |
| **Only support self-update, not multiple versions** | Single-version self-update cannot address the need for different versions pinned by different projects; Python/Node lack official version management, forcing their ecosystems to grow pyenv/nvm/pdm. Built-in management was adjudicated (2026-09-09)                                                       |
| **Use fully static linking for Z3**                 | Rejected by decision—directory-based shared-library distribution is the natural form for an external system; stuffing it into the executable and placing it outside are equivalent in that both must ship with the package, while the latter retains replaceability                                          |
| **Remove Inno Setup**                               | Rejected by decision—retain it as the Windows wizard on an additional channel                                                                                                                                                                                                                                |
| **Use cargo-dist's native installer**               | Its flat-binary assumptions conflict with the bin/+lib/ structure, producing installations with missing libraries                                                                                                                                                                                            |
| **Maintain WiX/MSI ourselves**                      | After giving up the cargo-dist generator, the cost is higher than the value already provided by Inno                                                                                                                                                                                                         |

## Implementation Strategy

### Phase One: Language-Side Changes (P0)

1. `build.rs`: unify dynamic linking on all platforms + an rpath link-arg; expand `copy_dll()` into
   `copy_shared_lib()` (so/dylib/dll)
2. Pregenerate native interface views in the repository (`src/std/interfaces/`), with a test gate
   enforcing synchronization with `StdModule::exports()` (the gen-std subcommand was canceled by
   decision)
3. Add an executable-relative lookup branch to `find_std_interface_file`; standardize the
   `package init` output path to `.yaoxiang/vendor/std`

### Phase Two: cargo-dist Integration (P0)

1. Run `cargo dist init` to generate the initial configuration (`installers = []`, pinning the dist
   version)
2. Write `package-dist.sh` (repackaging + .yx source copying + checksum recalculation)
3. Have `dist-release.yml` carry everything: push-main trigger → version gate → gates (audit / fmt /
   clippy / test) → tagging → dist build → repackaging → parallel wasm → in-house publish + apt;
   delete `release.yml` and `_build-platforms.yml`
4. Run the old and new pipelines in parallel and verify each acceptance criterion

### Phase Three: Retire the Old CI (P1)

1. Delete `_build-platforms.yml` and `release.yml` together (single release point:
   `dist-release.yml`)
2. Replace the build section in `nightly.yml` with `cargo dist build`
3. Integrate `setup.iss` with the new artifact structure (promote Inno to an official component;
   inject the version from Cargo.toml and eliminate `sed` replacement)

### Phase Four: Zero-Configuration Channels (P2)

1. `install.sh` / `install.ps1` (detect the platform → download the latest reorganized package →
   extract it into `versions/` → place `bin/yx` at the installation root → write the default version
   to `settings.toml` → prompt for or write PATH; implemented in the same round as Phase Five,
   reaching the final state in one step)
2. `.deb` packaging (reuse the same directory tree as `package-dist.sh` + the `/usr/bin` symbolic
   link) + a static GitHub Pages apt repository (metadata with GPG signatures, published by the
   release CI)

### Phase Five: yx Front Door and Engine Rename (P2)

1. Rename the current monolith to `yaoxiang-rs` (migrate CI artifact names, Inno, tests, and
   documentation in one pass)
2. Add the new small front-door crate `yx` (workspace member): version resolution, release artifact
   downloading, tar/zip extraction, settings.toml, and dispatch (only toolchain/self are reserved
   verbs, and all other arguments are passed through; use hand-written argument forwarding without
   clap to guarantee verbatim forwarding). The version index comes from the GitHub Releases latest
   API, with the mirror constructed by prefixing a ghproxy-style URL. The `yx` command name was
   checked for collisions (no commonly used command with the same name exists in mainstream
   distributions or Homebrew; only a niche tool uses yx as an alias)
3. `yx toolchain install/default/update/list/uninstall` + `yx-toolchain.toml` project pinning +
   mirror sources + `yx self update`
4. Bootstrap scripts: `curl | sh` / `irm | iex` → download the reorganized package and install the
   front door and default stable version in one step (implemented as the final state in the same
   round as Phase Four)

### Phase Six: Optional Follow-Up (None Are Blocking)

1. Submit to winget (pointing to the Inno exe and following the community-maintained,
   homebrew-core-style model)
2. `.rpm` (for dnf users, structurally equivalent to `.deb`)
3. Homebrew: submit through the community once the project reaches the homebrew-core inclusion
   threshold
4. npm `@yaoxiang/cli` with a custom-written wrapper (the name is currently unregistered)

## Open Questions

### Unresolved

- **Should the .yx layer provide Python-style semantics where manually editing the release directory
  changes what the compiler adopts?** The default answer is no—compilation authority remains the
  RFC-036 embedding (the std version is strictly bound to the binary), and the release directory is
  a readable view + LSP parsing source. If this is opened in the future, the version-binding
  invariant must be reconsidered.

### Closed

The following questions were resolved during design discussions:

- ~~Is static linking of Z3 feasible on Windows?~~ → **Do not use static linking; use dynamic
  linking on all platforms** (reviewed and upheld on 2026-09-09)
- ~~What should the gen-std-interfaces subcommand be named?~~ → **Do not provide a subcommand**
  (2026-09-10 decision: once normal packaging has settled, the subcommand surface is redundant;
  native interface views are instead pregenerated in the repository under `src/std/interfaces/` and
  synchronized through a test gate, making packaging a pure copy)
- ~~Should Inno Setup be retained?~~ → **Retain it as the Windows wizard on an additional channel**
- ~~Should the release package physically include the standard library source?~~ → **It must**
  (aligning user readability with Python's `Lib/`; adjudicated on 2026-09-09)
- ~~cargo-dist's native installers (shell/powershell/homebrew/msi/npm)?~~ → **Deprecate all of
  them**; use in-house installers (the flat-binary assumptions conflict with the bin/+lib/
  structure)
- ~~Installer strategy?~~ → **Two layers** (final decision on 2026-09-09): the standard channel is
  "the release package is the product" (Go/Zig model, extraction + PATH); zero-configuration
  channels follow Rust with one-command installation—Linux `apt` (self-hosted deb repository) /
  `curl | sh`, Windows `irm | iex` / Inno Setup exe. Not included: MSI, cargo-dist's native
  installer, or a self-hosted brew tap
- ~~Should a version manager be included?~~ → **Yes, it belongs to the installer system**
  (2026-09-09 decision, overturning the earlier same-day boundary that deferred it to a separate
  future RFC): the motivation is the ecosystem fragmentation caused by Python/Node lacking official
  version management and later growing pyenv/nvm/pdm to fill the gap
- ~~Version manager form: standalone binary or subcommand?~~ → **Front-door/engine split** (final
  decision on 2026-09-09, converging over three rounds from A→C and then reversing the naming): the
  common command `yx` is the front door (a small binary with built-in toolchain/self verbs), and the
  engine `yaoxiang-rs` is the current monolithic `yaoxiang` renamed. The directory structure is
  `versions/<ver>/`—versions are a first-class concept, a version directory is the release package's
  extraction root, and tools are locked as a complete group (an old fmt does not understand new
  syntax; the previously envisioned inner `toolchains/` directory was canceled as redundant).
  Precedents: Go's `go` front door + GOTOOLCHAIN and rustup's proxy dispatch
- ~~Conditional execution for cargo-dist extra-artifacts?~~ → **Handle it with the `package-dist.sh`
  script, using shell `case` branches**
- ~~Standard library interface version compatibility?~~ → **Release it together with the compiler
  version, within the same archive**

## References

- [cargo-dist official documentation](https://axodotdev.github.io/cargo-dist/)
- [cargo-dist GitHub](https://github.com/axodotdev/cargo-dist)
- [RFC-014b: Build System and Binary Distribution](014b-build-system.md)
- [cargo-dist nightly feature request](https://github.com/axodotdev/cargo-dist/issues/1143)
- [Z3 build configuration — CMakeLists.txt](https://github.com/Z3Prover/z3/blob/master/src/CMakeLists.txt)
