---
title: 'RFC-014b: Build System and Binary Distribution'
status: 'Accepted'
author: 'Chenxu'
created: '2026-06-11'
updated: '2026-10-03'
group: 'rfc-014'
issue: '#113'
impl: '100%'
impl_status: 'complete'
---

# RFC-014b: Build System and Binary Distribution

> This RFC is a sub-RFC of [RFC-014: Package Management Design](014-package-manager.md).

## 2026-09-15 Review Decision

The owner finalized the following decisions on 2026-09-15:

1. **build.yx trust gate (implementation of the open “sandbox” issue)**: The `custom` strategy's
   execution of arbitrary code is the package manager's largest supply-chain attack surface—using
   `yaoxiang add` with a malicious package amounts to handing over full access to `std.os`. The
   minimum mandatory baseline is:
   - Interactive confirmation is required before executing a package's `build.yx` for the first
     time;
   - `yaoxiang add --trust <pkg>` / `install --trust` persist the trust record to
     `~/.yaoxiang/config.toml` (`[trust] build-scripts = ["name@version"]`);
   - Non-interactive environments (CI) reject `custom` builds by default unless `--trust` is
     explicitly specified;
   - A complete sandbox mechanism remains an open research topic, but the trust gate is an
     indispensable minimum.
2. **Phase reordering**:
   `5a → 5b → 5c (cargo) → 5d ([binaries]) → 5f (bindgen, depends on RFC-026b) → 5e (custom last, with a trust gate)`.
   The declarative path (cargo) comes first, and arbitrary code execution comes last.
3. **Binary distribution standardization**: `[binaries]` is the only binary distribution mechanism
   (corresponding to RFC-014a Decision 3—`.yxpkg` contains source code only).
4. **Cross-compilation**: Not supported initially; multi-platform artifacts are produced by CI on
   multiple hosts (aligned with the RFC-037 cargo-dist approach).
5. **Build artifact size**: No upper limit is imposed; distribution channels manage this themselves.
6. **Cargo version incompatibility**: Use `[build.requirements]` for preflight validation and error
   reporting, along with installation guidance (already defined in the main text, with no additional
   mechanism).

## Summary

Define the build mechanism of the YaoXiang package management system: declarative build
configuration, build strategies (cargo/cmake/custom/none), precompiled binary distribution, and
system dependency checks.

## Motivation

Some packages consist entirely of `.yx` code and require no build. Others need compiled FFI bindings
(invoking Cargo, CMake, etc.). A unified mechanism is needed to let package authors declare build
requirements and allow the package manager to handle them automatically.

### Current Problems

- No build configuration declaration (there is no `[build]` section in `yaoxiang.toml`)
- No mechanism for distributing precompiled binaries
- Building FFI packages relies entirely on manual user action
- No system dependency checks

## Proposal

### Core Design: Declarative Builds + Precompiled-First

Package authors declare build requirements in `yaoxiang.toml`, and the package manager makes
decisions automatically based on those declarations.

### Build Strategies

```rust
enum BuildStrategy {
    None,          // Pure .yx package; no build required
    Cargo,         // Invoke cargo build and read the [build.cargo] configuration
    Cmake,         // Invoke cmake
    Custom,        // Execute the build.yx script
}
```

Note: The `Precompiled` variant has been removed. The presence of `[binaries]` automatically
triggers precompiled-first behavior, with no explicit declaration of `strategy` required.

### Build Declaration in yaoxiang.toml

```toml
[package]
name = "native-foo"
version = "1.0.0"

[build]
strategy = "cargo"              # Build strategy
headers = ["include/sqlite3.h"] # Optional: C headers automatically handled by yx-bindgen

[build.cargo]
features = ["ffi"]             # cargo build --features ffi
target = "release"             # cargo build --release

[build.requirements]
cargo = ">= 1.70"              # Tool required during the build
cmake = ">= 3.20"

[build.platforms]              # Platform-specific overrides
"x86_64-unknown-linux-gnu" = { cargo-features = ["linux-ffi"] }
"x86_64-pc-windows-msvc" = { cargo-features = ["win-ffi"] }
"aarch64-apple-darwin" = { cargo-features = ["mac-ffi"] }
```

### Installation Decision Tree

```
yaoxiang install foo
    │
    ├─ 1. [binaries] 有当前平台条目？
    │     → 有：下载，校验 SHA-256，直接安装（跳过构建）
    │     → 无：继续
    │
    ├─ 2. 下载源码包
    │
    ├─ 3. [build].headers 有值？
    │     → 有：自动运行 yx-bindgen 生成绑定文件
    │
    ├─ 4. 读 [build].strategy
    │     → "none"：直接安装
    │     → "cargo"：读 [build.cargo] 配置，拼 cargo build 命令
    │     → "cmake"：调用 cmake
    │     → "custom"：执行 build.yx 脚本
    │
    └─ 5. 安装到 vendor/
```

**Precompiled first, with source as the fallback.** The presence of `[binaries]` automatically
triggers the precompiled check, with no explicit `strategy` required.

### Detailed Explanation of the Cargo Strategy

When `strategy = "cargo"`, the `[build.cargo]` configuration is read to assemble the command:

```toml
[build]
strategy = "cargo"

[build.cargo]
features = ["ffi"]             # → cargo build --features ffi
target = "release"             # → cargo build --release

[build.platforms]              # Platform overrides
"x86_64-unknown-linux-gnu" = { cargo-features = ["linux-ffi"] }
"x86_64-pc-windows-msvc" = { cargo-features = ["win-ffi"] }
"aarch64-apple-darwin" = { cargo-features = ["mac-ffi"] }
```

The command actually executed is:

```bash
# Basic
cargo build --release --features ffi

# With a platform override (using Linux as an example)
cargo build --release --features ffi,linux-ffi
```

### Precompiled Binary Declarations

```toml
# yaoxiang.toml
[binaries]
"x86_64-unknown-linux-gnu" = { url = "releases/download/v1.0.0/foo-linux-x86_64.tar.gz", sha256 = "abc123" }
"x86_64-pc-windows-msvc" = { url = "https://example.com/foo-win-x86_64.tar.gz", sha256 = "def456" }
"aarch64-apple-darwin" = { url = "releases/download/v1.0.0/foo-macos-aarch64.tar.gz", sha256 = "ghi789" }
```

**URL format:** Both absolute URLs and relative paths are supported. Relative paths are resolved
against the package's repository address (a GitHub repo URL or the Registry root URL).

**Conditions for skipping the build:**

1. `[binaries]` contains an entry for the current platform
2. SHA-256 validation succeeds
3. The download succeeds

All three conditions are met → skip the build. Otherwise → fall back to a source build.

### build.yx Build Script

`build.yx` is executed when `strategy = "custom"`.

**Execution model (minimum specification):**

- The script is ordinary `.yx` code with full access to `std`
- **Trust gate (mandatory under the 2026-09-15 decision)**: Interactive confirmation is required
  before the first execution; non-interactive environments reject it by default (see Decision 1
  above)
- Working directory: the package root (`vendor/<pkg>-<ver>/`)
- Success: exit code 0
- Failure: a nonzero exit code aborts the installation
- The package manager does not constrain the script's behavior; it checks only the exit code

```yx
# build.yx — package build script
use std.os
use std.io

fn main() {
    let platform = os.platform()
    let arch = os.arch()

    if os.file_exists("Cargo.toml") {
        io.println("Building native extension via Cargo...")
        let result = os.exec("cargo build --release")
        if result.exit_code != 0 {
            io.println("Build failed!")
            os.exit(1)
        }
    }

    io.println("Build complete!")
}
```

### System Dependency Checks

All `[build.requirements]` are checked automatically before installation. If any are unsatisfied, an
error is reported:

```
Error: Build requirement not satisfied
  cargo >= 1.70 required, but cargo is not installed
  Install: https://rustup.rs
```

### yx-bindgen Integration (headers Field)

`[build].headers` declares the C header files to be processed by yx-bindgen. The build system
automatically runs yx-bindgen to generate `.yx` binding files.

```toml
[build]
strategy = "cargo"
headers = ["include/sqlite3.h", "include/json.h"]
```

Build flow:

```
1. [binaries] 有预编译？→ 跳过全部构建
2. [build].headers 有值？→ yx-bindgen 自动生成绑定
3. 执行 [build].strategy（cargo/cmake/custom）
4. 安装
```

yx-bindgen parses function signatures and type definitions from C header files (`.h`) and
automatically generates `.yx` binding declarations. Users do not need to run it manually—the build
system handles it automatically when it detects the `headers` configuration.

**Relationship to RFC-026:** RFC-026 defines the language-level semantics of `yx-bindgen` (the
`native("symbol")` syntax and unsafe types). RFC-014b defines how it is integrated into the build
workflow (the `headers` configuration). The two are complementary.

### Integration with Cargo Workspaces

If a package contains FFI code, it can also define a Cargo workspace:

```
my-package/
├── yaoxiang.toml          # YaoXiang 包配置
├── Cargo.toml             # Cargo workspace（FFI 部分）
├── src/
│   └── lib.yx             # YaoXiang 代码
└── native/
    ├── Cargo.toml          # Rust FFI 代码
    └── src/
        └── lib.rs
```

`yaoxiang build` automatically detects and invokes `cargo build` to compile the native portion.

## Detailed Design

### Platform Identification

Use the Rust target triple format (`arch-vendor-os-env`):

| Platform               | Identifier                  |
| ---------------------- | --------------------------- |
| Linux x86_64 (glibc)   | `x86_64-unknown-linux-gnu`  |
| Linux x86_64 (musl)    | `x86_64-unknown-linux-musl` |
| Linux ARM64            | `aarch64-unknown-linux-gnu` |
| Windows x86_64 (MSVC)  | `x86_64-pc-windows-msvc`    |
| Windows x86_64 (MinGW) | `x86_64-pc-windows-gnu`     |
| macOS ARM64            | `aarch64-apple-darwin`      |
| macOS x86_64           | `x86_64-apple-darwin`       |

The Rust target triple is used instead of a simplified format because:

1. It distinguishes different ABIs on the same OS (gnu vs musl, msvc vs gnu)
2. It aligns with the Rust/Cargo ecosystem and reduces mapping errors
3. It allows future extensions without changing the format

### Build Artifact Directory Structure

```
build/
└── native/
    ├── x86_64-unknown-linux-gnu/
    │   └── libfoo.so
    ├── x86_64-pc-windows-msvc/
    │   └── foo.dll
    └── aarch64-apple-darwin/
        └── libfoo.dylib
```

### Complete Lifecycle of a Precompiled Package

```
开发者：
  1. 写 .yx 代码 + FFI 绑定
  2. 在 yaoxiang.toml 声明 [build] + [binaries]
  3. yaoxiang publish
     → 自动在 CI 上构建多平台二进制
     → 上传源码 + 预编译产物

用户：
  yaoxiang add native-foo
    → 检测到有预编译产物 → 直接下载（秒级）
    → 没有预编译产物 → 下载源码 + 执行构建（分钟级）
```

## Trade-offs

### Advantages

- Declarative configuration; users do not need to understand build details
- Precompiled-first approach provides extremely fast installation
- Multi-platform support with automatic selection
- Seamless integration with the Cargo ecosystem

### Disadvantages

- Precompiled artifacts require CI support
- Multi-platform builds increase publishing complexity
- build.yx scripts require a secure sandbox mechanism

## Alternatives

| Alternative                              | Why It Was Not Selected                                           |
| ---------------------------------------- | ----------------------------------------------------------------- |
| Source-only distribution                 | Users must install build toolchains, raising the barrier to entry |
| A binary format similar to Python wheels | Too complex and unnecessary in the early YaoXiang ecosystem       |
| No support for FFI builds                | Limits the extensibility of the language                          |

## Implementation Strategy

### Phase Breakdown

| Phase    | Content                                                                                                                           | Status                                                    |
| -------- | --------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| Phase 5a | `[build]` configuration parsing + `BuildStrategy` enum (including `[binaries]` declarations and platform triples)                 | ✅ Completed                                              |
| Phase 5b | System dependency checks (`<tool> --version` probing + comparator operand completion + installation guidance)                     | ✅ Completed                                              |
| Phase 5c | Cargo build integration (reading `[build.cargo]` to assemble commands + merging platform overrides + scratch isolation)           | ✅ Completed                                              |
| Phase 5d | Precompiled binary download + verification (whole-archive SHA-256 + safe extraction + fallback semantics)                         | ✅ Completed                                              |
| Phase 5f | yx-bindgen integration (`headers` field configuration pipeline; RFC-026b remains a draft, so execution reports an explicit error) | ✅ Configuration pipeline completed (generator with 026b) |
| Phase 5e | build.yx script execution (**implemented last**, with a trust gate)                                                               | ✅ Completed                                              |

Execution order (2026-09-15 Decision 2): `5a → 5b → 5c → 5d → 5f → 5e`. Declarative builds come
first, and arbitrary code execution comes last.

**Implementation notes (2026-09-30; see the `feat/rfc014` commit):**

- **Two-layer artifact separation**: The cargo scratch directory (`target/`) is directed through
  `CARGO_TARGET_DIR` to the project's `.yaoxiang/build/cargo/<pkg>/` rather than being placed in the
  vendor package directory; otherwise, incremental build artifacts would bloat the directory
  integrity checksum. Library files consumable by FFI (`.so`/`.dll`/`.dylib`/`.a`) are copied into
  the vendor package directory at `build/native/<triple>/`. The vendor integrity checksum semantics
  are thereby clarified as **source tree integrity** (derived artifacts under `build/` are excluded
  from the checksum).
- **`[binaries]` fallback semantics**: If an entry exists for the current platform but any of
  “sha256 is not declared / the download fails / the checksum does not match” occurs → print a
  message to stderr and fall back to a source build (the RFC's “otherwise fallback” behavior),
  cleaning up partial artifacts before the fallback. Once whole-archive validation succeeds, safe
  extraction is performed (path traversal protection + a 512 MiB total extraction size guardrail;
  artifact size has no hard limit—Decision 5).
- **Trust gate implementation (Decision 1)**: Trust records are integrated into the user
  configuration system (`[trust] build-scripts` in `~/.config/yaoxiang/config.toml`; the
  `~/.yaoxiang/config.toml` proposed while drafting the RFC never existed and was merged into the
  same system as `[cache] dir`). There are three allow paths: already recorded / `--trust` for the
  current invocation (**allowing immediately persists the record**, fulfilling the requirement that
  “add/install --trust persists the trust record”) / interactive confirmation (confirmation
  immediately persists the record). Non-interactive environments (stdin is not a terminal) reject by
  default; only `--trust` can pass.
- **build.yx execution model**: An ordinary .yx script in which **top-level statements constitute
  the build logic** (Script/eval semantics; the `fn main()` example above is draft-era pseudocode),
  executed in-process with the working directory temporarily changed to the package root (the global
  lock serializes the switching window). The current std has no exec/exit API—scripts may implement
  generation/file logic, while `os.exec`-style external tool invocation will evolve with std.
- **cmake strategy**: The enum and configuration parsing are ready, but execution has not been
  implemented (an explicit error is reported). The RFC phase table does not list a separate cmake
  phase; it will be scheduled once there is a real package that requires it.
- **Pre-publish testing** (014a check 3) was wired up during this Phase: tests discovered by
  `[tool.test]` are run by default (the RFC-036 mechanism), publication is aborted on failure, and
  `--no-test` skips testing.

### Dependencies

- Depends on RFC-014a (Registry protocol, used to download precompiled artifacts)
- Depends on the `sha2` crate (integrity verification)

## Open Questions

- [x] Does the build.yx script need sandbox isolation? → The trust gate is the mandatory minimum
      (2026-09-15 Decision 1); the complete sandbox remains under study
- [x] Maximum size limit for build artifacts? → No upper limit is imposed; distribution channels
      manage it themselves (2026-09-15 Decision 5)
- [x] Is cross-compilation supported (building Windows artifacts on Linux)? → Not supported
      initially; CI produces artifacts on multiple hosts (2026-09-15 Decision 4)
- [x] How should Cargo version incompatibilities be handled? → Preflight error reporting through
      `[build.requirements]` + installation guidance (2026-09-15 Decision 6)

---

## References

- [Rust build.rs](https://doc.rust-lang.org/cargo/reference/build-scripts.html)
- [Python wheels](https://packaging.python.org/en/latest/guides/distributing-packages-using-setuptools/#wheels)
- [Go build constraints](https://pkg.go.dev/cmd/go#hdr-Build_constraints)
