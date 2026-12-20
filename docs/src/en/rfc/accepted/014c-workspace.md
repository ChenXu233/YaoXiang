---
title: 'RFC-014c: Workspace Support'
status: 'Accepted'
author: 'Chenxu'
created: '2026-06-11'
updated: '2026-09-29'
group: 'rfc-014'
issue: '#113'
---

# RFC-014c: Workspace Support

> This RFC is a sub-RFC of [RFC-014: Package Manager Design](014-package-manager.md).

## 2026-09-15 Review Decision

The following decisions were finalized by the owner on 2026-09-15:

1. **Implementation order moved up**: The workspace does not depend on the network or the build
   system (`{ workspace = "key" }` path resolution + shared lockfile is purely local), so its
   schedule has been moved ahead of RFC-014b (the overall execution order is adjusted to
   `3 → 3.5 → 6 → 4 → 5`). The compiler repository itself (compiler + VS Code extension + WASM +
   docs) is the first user.
2. **Workspace-level `[build]`**: Not supported. We adhere to the principle that “the root only
   coordinates; members are self-contained”; build declarations are written only in member TOML
   files.
3. **Members' own lockfiles**: Not allowed; the root `yaoxiang.lock` is the only one.
4. **Nested workspaces**: Not supported initially.

## Summary

Define YaoXiang's workspace mechanism: dependency sharing, path references, lockfile unification,
and integration with Cargo workspace when developing multiple related packages together.

## Motivation

As a project grows, its code needs to be split into multiple packages. These packages need to:

- Reference each other (path dependencies)
- Share external dependency versions (avoiding version drift)
- Use a unified lockfile (ensuring build consistency)
- Collaborate with Cargo workspace (FFI parts)

### Current Problems

- Each project manages its dependencies independently, making sharing impossible
- There is no automatic replacement mechanism for path dependencies when publishing
- There is no integration with Cargo workspace

## Proposal

### Core Design: Coordination Layer + Self-Contained Members

The root workspace only coordinates; each member is fully self-contained.

### Root yaoxiang.toml

```toml
# Root yaoxiang.toml
[workspace.members]
core = "packages/core/yaoxiang.toml"
utils = "packages/utils/yaoxiang.toml"
app = "packages/app/yaoxiang.toml"

[workspace.dependencies]        # Authoritative shared dependency versions
regex = "^1.0"
json = "^2.0"
```

**The root TOML does only four things:**

1. Declare the member list (dictionary form, where the key is the member name and the value is the
   TOML path)
2. Provide the shared lockfile (`yaoxiang.lock`)
3. Provide the shared vendor directory (`.yaoxiang/vendor/`)
4. Declare shared dependency versions (`[workspace.dependencies]`)

The workspace root may declare shared dependency versions in `[workspace.dependencies]`, which
members inherit individually with `{ workspace = true }`. To reference a sibling member, a member
writes `{ workspace = "<key>" }`.

During merged resolution, all members' deps and dev-deps are merged into the shared lockfile.
Packages with the same name require a version intersection; an empty intersection is reported as a
conflict, with the source members listed. Inconsistent git dependency base URLs are also treated as
conflicts.

### Member yaoxiang.toml

```toml
# packages/core/yaoxiang.toml
[package]
name = "core"
version = "0.1.0"

[dependencies]
json = "^2.0.0"
utils = { workspace = "utils" }    # Reference a workspace member
regex = "^1.0.0"
```

```toml
# packages/utils/yaoxiang.toml
[package]
name = "utils"
version = "0.2.0"

[dependencies]
regex = "^1.0.0"
```

### Workspace Structure

```
my-workspace/
├── yaoxiang.toml              # Workspace root configuration
├── yaoxiang.lock              # Shared lockfile
├── .yaoxiang/
│   └── vendor/                # Shared vendor directory
├── packages/
│   ├── core/
│   │   ├── yaoxiang.toml      # Member package configuration
│   │   └── src/lib.yx
│   ├── utils/
│   │   ├── yaoxiang.toml
│   │   └── src/lib.yx
│   └── app/
│       ├── yaoxiang.toml
│       └── src/main.yx
└── Cargo.toml                 # Optional: shared Cargo workspace (FFI)
```

### Dependency Resolution

- Each member reads its own `[dependencies]`
- During resolution, all members' dependencies are merged to generate a shared lockfile
- Version conflicts cause an error when the lockfile is generated
- The same package must resolve to the same version in different members

### Workspace Dependency References

`{ workspace = "member-name" }` references the **key** in `[workspace.members]` (not the member's
`[package].name`).

```toml
# Root yaoxiang.toml
[workspace.members]
utils = "packages/utils/yaoxiang.toml"    # key = "utils"
```

```toml
# packages/app/yaoxiang.toml
[package]
name = "app"

[dependencies]
utils = { workspace = "utils" }   # ✅ Reference key "utils"
# Even if packages/utils/yaoxiang.toml declares name = "my-utils"
```

**Why use a key rather than a name:**

- The key is controlled by the workspace, making it stable and unique
- `[package].name` is the public name and may change when published
- The key is a BTreeMap key and is therefore inherently unique
- At publication, workspace references are replaced with version dependencies, so the key does not
  leak into the public API

### Path Dependencies and Publishing

During development, use workspace references:

```toml
[dependencies]
utils = { workspace = "utils" }
```

At publication, they are automatically replaced with version dependencies:

```toml
[dependencies]
utils = "^0.2.0"
```

**Version source:** Read the referenced member's `[package].version` and add the `^` prefix. The
Registry is not checked—the authoritative source of the version is the member's `yaoxiang.toml`; the
Registry is only a distribution channel.

The package manager automatically performs this replacement during `yaoxiang publish`.

### Integration with Cargo Workspace

If the workspace contains FFI packages, a Cargo workspace can be defined at the same time:

```toml
# Root Cargo.toml
[workspace]
members = ["packages/core/native", "packages/utils/native"]
```

```
my-workspace/
├── yaoxiang.toml          # YaoXiang workspace
├── Cargo.toml             # Cargo workspace (FFI section)
├── packages/
│   ├── core/
│   │   ├── src/lib.yx     # YaoXiang code
│   │   └── native/
│   │       ├── Cargo.toml # Rust FFI code
│   │       └── src/lib.rs
│   └── utils/
│       ├── src/lib.yx
│       └── native/
│           ├── Cargo.toml
│           └── src/lib.rs
```

`yaoxiang build` automatically detects it and invokes `cargo build` to compile the native portion.

### CLI Commands

| Command                            | Function                                                                                                        |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| `yaoxiang workspace list`          | List workspace members                                                                                          |
| `yaoxiang workspace add <path>`    | Add a member (the key uses [package].name; `--as` can override it; ✅ Implemented)                              |
| `yaoxiang workspace remove <name>` | Remove a member (only unregister it; do not delete the directory; prompt when still referenced; ✅ Implemented) |
| `yaoxiang build`                   | Build all members (in dependency topological order)                                                             |
| `yaoxiang build core`              | Build the specified member                                                                                      |
| `yaoxiang test`                    | Run all members' tests                                                                                          |

**`yaoxiang build` behavior:** Build all members in dependency topological order. If core → utils →
app, the build order is core → utils → app.

## Detailed Design

### WorkspaceManifest Structure

The root TOML uses a separate `WorkspaceManifest` type and does not reuse `PackageManifest`:

```rust
struct WorkspaceManifest {
    workspace: WorkspaceConfig,
}

struct WorkspaceConfig {
    members: BTreeMap<String, String>,  // key -> TOML path
}

struct Workspace {
    root: PathBuf,
    manifest: WorkspaceManifest,
    members: Vec<WorkspaceMember>,
    lock: LockFile,
}

struct WorkspaceMember {
    name: String,           // key in [workspace.members]
    root: PathBuf,
    manifest: PackageManifest,
}
```

**Detection logic:** When loading the TOML, if it contains a `[workspace]` section, parse it as a
`WorkspaceManifest`; otherwise, parse it as a `PackageManifest`.

### Workspace Dependency References

The semantics of `{ workspace = "member-name" }` are:

- Reference another workspace member in `dependencies`
- Resolve to a local path during development
- Be replaced with a Registry version at publication
- Require the member name to exist in `[workspace.members]`

### Member Visibility (Ratified 2026-09-29: pnpm-Style Strictness)

A member's `use` resolves only from **the dependencies it declares itself** (version dependencies +
path dependencies + workspace references)—packages declared by other members in the shared vendor
directory are **not visible** to that member. If something is not declared, it is simply not
installed; misuse immediately reports “module not found” and suggests adding the declaration.
Phantom dependencies (the notorious pitfall of npm hoisting) are exposed at compile time instead of
becoming a time bomb for consumers after the package is published.

Member references and path dependencies resolve by path to the target package's root `src/` layout
(the same structure as a vendor entry, without a version suffix), and the target's import surface is
applied (RFC-029f). Consistency checks are likewise anchored at the workspace root: merged
dependencies vs. the root lockfile vs. the root vendor.

### Lockfile Sharing

- A workspace has only one `yaoxiang.lock` (in the root directory)
- All members' dependency resolutions are merged into the same lockfile
- Version conflicts cause an error when the lockfile is generated, with information about the
  conflict's source included

## Trade-offs

### Advantages

- Unified management of multi-package projects
- A shared lockfile ensures consistency
- A good development experience for path dependencies
- Seamless integration with Cargo workspace

### Disadvantages

- All members must use the same external dependency versions (which may be overly strict)
- The root TOML cannot have its own dependencies (a design constraint)
- Cargo workspace integration adds complexity

## Alternatives

| Alternative                              | Why it was not chosen                                         |
| ---------------------------------------- | ------------------------------------------------------------- |
| Independent projects + path dependencies | The lockfile is not unified, creating a risk of version drift |
| An approach similar to npm workspaces    | npm workspaces have many problems and are not worth imitating |
| Directly reusing Cargo workspace         | YaoXiang and Cargo are different package ecosystems           |

## Implementation Strategy

### Phase Breakdown

| Phase    | Content                                                                                 | Status                                                                                                                                                                                                                                                      |
| -------- | --------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Phase 6a | `[workspace.members]` parsing + WorkspaceManifest                                       | ✅ Completed                                                                                                                                                                                                                                                |
| Phase 6b | Shared lockfile + merged dependency resolution (`[workspace.dependencies]` inheritance) | ✅ Completed                                                                                                                                                                                                                                                |
| Phase 6c | `{ workspace = "name" }` path dependency references (pnpm-style strict visibility)      | ✅ Completed                                                                                                                                                                                                                                                |
| Phase 6d | Automatic replacement of path dependencies at publication                               | ✅ Completed (with publish: the replacement is **materialized at packaging time** into the manifest within the archive; the on-disk manifest retains the workspace form; `workspace = true` inheritance is likewise materialized into the root declaration) |
| Phase 6e | Cargo workspace integration                                                             | Deferred                                                                                                                                                                                                                                                    |

### Dependencies

- Depends on RFC-014 Phase 3 (global cache)
- Optionally depends on RFC-014b (build system, for native members)

## Open Questions

- [x] Are cyclic dependencies between members allowed? → **No.** Members are independent packages,
      and cycles between packages are compile errors. (RFC-029 decision, 2026-07-30)
- [x] Is workspace-level `[build]` configuration supported? → No; members are self-contained
      (2026-09-15 decision 2)
- [x] Can members have their own lockfile (overriding the root lockfile)? → No; the root lockfile is
      the only one (2026-09-15 decision 3)
- [x] Are nested workspaces supported? → Not supported initially (2026-09-15 decision 4)

---

## References

- [Cargo Workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html)
- [npm Workspaces](https://docs.npmjs.com/cli/using-npm/workspaces)
- [pnpm Workspaces](https://pnpm.io/workspaces)
