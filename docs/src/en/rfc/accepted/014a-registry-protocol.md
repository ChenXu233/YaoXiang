---
title: 'RFC-014a: Registry Protocol Specification'
status: 'Accepted'
author: 'Chenxu'
created: '2026-06-11'
updated: '2026-12-20 (supplementary tracking fields)'
group: 'rfc-014'
issue: '#91, #113'
---

# RFC-014a: Registry Protocol Specification

> This RFC is a sub-RFC of [RFC-014: Package Management System Design](014-package-manager.md).

## 2026-09-15 Review Decision

The following decisions were finalized by the owner on 2026-09-15. The corresponding sections of the
main text are retained as the complete specifications that apply after the official Registry goes
live:

1. **Scope reduction (the most important item in this document)**: The official Registry server,
   authentication (login/logout), and yank are **indefinitely deferred**. The actual Phase 4
   deliverables = GitHub Release/Git adapter layer + finalized Registry trait + `.yxpkg` packaging +
   `publish --github`. Rationale: during ecosystem cold start, only git/GitHub channels are needed
   (as in early Go); operating the Registry server and maintaining account and abuse-governance
   systems are a pure liability before third-party packages exist.
2. **Adding dependencies by bare package name is unavailable**: Before the official Registry goes
   live, `yaoxiang add <bare package name>` returns an error, and dependencies must specify an
   explicit source (`--git` / `--path`). The default lookup chain under “Source Priority” below
   takes effect when the Registry goes live.
3. **Package format normalization**: `.yxpkg` contains only source code
   (`yaoxiang.toml`/`src/`/`build.yx`/`SHA256SUMS`), and the precompiled artifact directory
   `build/native/` is removed; all binary distribution must use external `[binaries]` links in
   RFC-014b (Release/CDN), avoiding package-size and global-cache bloat.
4. **Source dispatch implementation**: The four built-in sources (Local/Git/Registry/GitHub) form a
   closed set, and the implementation layer uses enum dispatch to avoid dyn-async's `Send`
   constraint and the `async-trait` dependency; the `Source` trait definition remains at the
   semantic layer, and future third-party Source implementations will be integrated through trait
   objects.
5. **API versioning**: The URL path is `/api/v1/` + the protocol version is carried in response
   headers; breaking changes increment to v2 and coexist, with no in-place changes.
6. **Rate limiting**: The GitHub adapter layer uses exponential backoff + ETag conditional-request
   caching; the Registry-side rate-limiting policy is deferred along with the official Registry.
7. **Package size cap**: Source packages are limited to 20 MiB initially (adjustable); the GitHub
   channel is managed by the platform itself.

## Summary

Define the Registry protocol for the YaoXiang package management system: open interface design,
official Registry specification, GitHub adapter layer, package publication/yank workflows, and
authentication model.

## Motivation

The RFC-014 general outline defines the overall architecture of the package management system, but
the Registry section is marked only as "reserved." Without a Registry protocol, packages cannot be
distributed—this is like designing a shopping cart without a store.

### Current Issues

- `RegistrySource` is stub code (`source/mod.rs:150-203`); `resolve` directly returns the declared
  version, and `download` returns an empty path
- No HTTP client (no `reqwest` dependency)
- No package publishing mechanism
- No authentication/authorization

## Proposal

### Core Design: Open Protocol + Adapter Layer

```
┌──────────────────────────────────────────┐
│         yaoxiang publish/install         │  ← CLI 层
└──────────────────┬───────────────────────┘
                   │
                   ▼
┌──────────────────────────────────────────┐
│          Registry Trait                  │  ← 协议层（开放接口）
│  ┌─────────┬──────────┬────────────┐    │
│  │ .publish│ .search  │ .download  │    │
│  │ .yank   │ .info    │ .versions  │    │
│  └─────────┴──────────┴────────────┘    │
└──────────────────┬───────────────────────┘
                   │
        ┌──────────┼──────────┐
        ▼          ▼          ▼
   ┌─────────┐ ┌────────┐ ┌────────┐
   │ 官方    │ │ GitHub │ │ 自定义 │
   │ Registry│ │ 适配   │ │ Registry│
   └─────────┘ └────────┘ └────────┘
```

### Async Architecture Decision

The `Source` trait is uniformly changed to async, fully embracing tokio:

```rust
// Existing (synchronous) → changed to (asynchronous)
#[async_trait]
pub trait Source: Send + Sync {
    fn name(&self) -> &str;
    fn kind(&self) -> SourceKind;

    async fn resolve(&self, spec: &DependencySpec) -> PackageResult<String>;
    async fn download(&self, spec: &DependencySpec, dest: &Path) -> PackageResult<ResolvedPackage>;
}
```

All implementations (`LocalSource`, `GitSource`, `RegistrySource`) are uniformly changed to async.
The CLI entry point is driven through `#[tokio::main]` or `Runtime::block_on`.

**Rationale:**

- Registry requires HTTP requests, and blocking would stall the entire installation process
- Parallel dependency downloads (`join_all`) significantly improve installation speed
- Git clone is also an I/O operation, so async is more natural
- tokio is already a project dependency

### Registry Trait

```rust
#[async_trait]
trait Registry: Send + Sync {
    /// Publish a package
    async fn publish(&self, package: &PackageManifest, artifact: &Path) -> PackageResult<()>;

    /// Delete a published version (irrecoverable; the version number is locked)
    async fn yank(&self, name: &str, version: &Version) -> PackageResult<()>;

    /// Query package information
    async fn info(&self, name: &str) -> PackageResult<PackageInfo>;

    /// Query the list of available versions
    async fn versions(&self, name: &str) -> PackageResult<Vec<Version>>;

    /// Search for packages
    async fn search(&self, query: &str) -> PackageResult<Vec<PackageSummary>>;

    /// Download a specified version
    async fn download(&self, name: &str, version: &Version) -> PackageResult<PathBuf>;

    /// Authenticate
    async fn authenticate(&self, credentials: &Credentials) -> PackageResult<()>;
}
```

### Source Priority (Default Lookup Chain)

The default lookup order for `yaoxiang add foo` (without a flag):

| Priority | Lookup            | Description                                                              |
| -------- | ----------------- | ------------------------------------------------------------------------ |
| 1        | Global cache      | `~/.yaoxiang/cache/registry/foo-<ver>/`                                  |
| 2        | Official Registry | Query versions → Download                                                |
| 3        | Failure           | Report an error and prompt the user to check the package name or network |

**Explicit overrides (do not use the default chain):**

| Flag               | Behavior                                                                                      |
| ------------------ | --------------------------------------------------------------------------------------------- |
| `--git <url>`      | Bypass Registry and clone directly with Git (prefer Release assets → fall back to tag/branch) |
| `--path <dir>`     | Bypass Registry and use the local path directly                                               |
| `--registry <url>` | Bypass the official Registry and use the specified Registry                                   |

### Official Registry

The official Registry is similar to crates.io and is the primary channel for package distribution.

**API endpoints:**

| Endpoint                                 | Method | Description               |
| ---------------------------------------- | ------ | ------------------------- |
| `/api/v1/packages/{name}`                | GET    | Query package information |
| `/api/v1/packages/{name}/versions`       | GET    | Query the version list    |
| `/api/v1/packages/{name}/{version}`      | GET    | Download a package        |
| `/api/v1/packages`                       | PUT    | Publish a package         |
| `/api/v1/packages/{name}/{version}/yank` | DELETE | Yank a version            |
| `/api/v1/search?q={query}`               | GET    | Search for packages       |
| `/api/v1/login`                          | POST   | Authenticate              |

### GitHub Integration

When GitHub is used as a package source, a strategy in the style of Go modules is adopted:

1. **Prefer Release assets**: Check the GitHub Release page for a precompiled artifact matching the
   platform
2. **Fall back to the `main` branch**: If there is no Release, clone with git

```toml
[dependencies]
# Basic git dependency
foo = { git = "https://github.com/user/foo" }

# Specify a version (matching tag)
bar = { git = "https://github.com/user/bar", version = "^1.0.0" }

# Specify a branch
baz = { git = "https://github.com/user/baz", branch = "main" }

# Specify a commit
qux = { git = "https://github.com/user/qux", rev = "abc123" }

# Private repository (use the GitHub token in credentials.toml)
private = { git = "https://github.com/my-org/private-lib" }
```

### Package Format (.yxpkg)

> 2026-09-15 decision: source code only; the `build/` precompiled artifacts are removed—binary
> artifacts are always distributed via external links in RFC-014b `[binaries]`.

```
foo-1.2.3.yxpkg (tar.gz)
├── yaoxiang.toml          # Package metadata
├── src/                   # Source code
├── build.yx               # Build script (if any)
└── SHA256SUMS             # Checksums
```

### Publish Process

```bash
# Publish to the official Registry
yaoxiang publish

# Publish to a specified Registry
yaoxiang publish --registry my-company

# Also create a GitHub Release
yaoxiang publish --github

# Dry run
yaoxiang publish --dry-run
```

Pre-publication validation:

1. `yaoxiang.toml` must contain `name`, `version`, and `description`
2. The version number must not already exist
3. Run tests (optional; skip with `--no-test`)
4. Compute the SHA-256 checksum of all files
5. Package as `.yxpkg` (tar.gz)
6. Upload to the Registry

### Yank Semantics

```bash
yaoxiang yank foo@1.2.3
```

**Deletion + version number lock:**

- The package is permanently deleted and cannot be recovered
- The version number is permanently occupied and cannot be used to republish the same version
- A project whose existing lockfile references that version will report an error and must upgrade to
  another version
- **Security purpose**: prevent npm-style supply chain attacks. Attackers have previously squatted
  on deleted package version numbers to inject malicious code; yank's version-number lock completely
  closes this avenue.

### Authentication Model

```toml
# ~/.yaoxiang/credentials.toml
[github]
token = "ghp_xxxx"

[registries.my-company]
url = "https://yxreg.my-company.com"
token = "xxx"
```

**Mapping rule:** `yaoxiang login --registry <url>` matches the `url` field in `[registries.*]` by
URL. If there is no match, a new entry is created (with an automatically generated name such as
`reg-1`).

**Priority:** Environment variable > Configuration file

| Environment variable | Purpose                                            |
| -------------------- | -------------------------------------------------- |
| `$YX_GITHUB_TOKEN`   | GitHub authentication                              |
| `$YX_REGISTRY_TOKEN` | Registry authentication (for the default Registry) |
| `$YX_REGISTRY_URL`   | Default Registry address                           |

**CLI commands:**

```bash
yaoxiang login --registry https://yxreg.example.com   # Match by URL or create a new entry
yaoxiang login --github                                # GitHub OAuth or token
yaoxiang logout --registry https://yxreg.example.com   # Delete the matching entry
```

**Security constraints:**

- Tokens are never written to `yaoxiang.toml` or `yaoxiang.lock`
- `credentials.toml` file permissions are 600
- Use environment variables in CI and a file during development

## Detailed Design

### RegistrySource Implementation

Replace the existing stub code (`source/mod.rs:150-203`):

```rust
pub struct RegistrySource {
    client: reqwest::Client,
    base_url: String,
}

#[async_trait]
impl Source for RegistrySource {
    fn name(&self) -> &str { "registry" }
    fn kind(&self) -> SourceKind { SourceKind::Registry }

    async fn resolve(&self, spec: &DependencySpec) -> PackageResult<String> {
        let url = format!("{}/api/v1/packages/{}/versions", self.base_url, spec.name);
        let versions: Vec<Version> = self.client.get(&url).send().await?.json().await?;
        let req = parse_version_req(&spec.version)?;
        select_best(&req, &versions)
            .map(|v| v.to_string())
            .ok_or(PackageError::DependencyNotFound(spec.name.clone()))
    }

    async fn download(&self, spec: &DependencySpec, dest: &Path) -> PackageResult<ResolvedPackage> {
        let version = self.resolve(spec).await?;
        let url = format!("{}/api/v1/packages/{}/{}/download", self.base_url, spec.name, version);
        let bytes = self.client.get(&url).send().await?.bytes().await?;

        // SHA-256 verification
        let actual_hash = sha256_hex(&bytes);
        // ... Extract to dest ...

        Ok(ResolvedPackage {
            name: spec.name.clone(),
            version,
            source_kind: SourceKind::Registry,
            source_url: self.base_url.clone(),
            local_path: dest.to_path_buf(),
            checksum: Some(actual_hash),
        })
    }
}
```

### Dependencies

| Crate             | Purpose                                                                                                 |
| ----------------- | ------------------------------------------------------------------------------------------------------- |
| `reqwest`         | HTTP client                                                                                             |
| `sha2`            | SHA-256 verification                                                                                    |
| `flate2` + `tar`  | Package format handling                                                                                 |
| ~~`async-trait`~~ | Deprecated—Decision 4 adopts enum dispatch + native async fn in trait, with no dependency on this crate |

### Error Types

```rust
#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("包 '{0}' 不存在")]
    PackageNotFound(String),

    #[error("版本 '{0}' 不存在")]
    VersionNotFound(String),

    #[error("版本 '{0}' 已被占用")]
    VersionAlreadyExists(String),

    #[error("认证失败: {0}")]
    AuthFailed(String),

    #[error("网络错误: {0}")]
    NetworkError(#[from] reqwest::Error),

    #[error("SHA-256 校验失败: 期望 {expected}, 实际 {actual}")]
    ChecksumMismatch { expected: String, actual: String },

    #[error("权限不足: {0}")]
    Forbidden(String),
}
```

## Trade-offs

### Advantages

- An open protocol that does not tie users to a specific server
- GitHub as a lightweight distribution channel lowers the barrier to entry
- A security model that locks version numbers
- A prebuilt-first installation strategy

### Disadvantages

- The official Registry requires independent operations
- The GitHub API has rate limits
- Locking version numbers may lead to wasted version numbers

## Alternatives

| Approach                      | Why it was not chosen                                                      |
| ----------------------------- | -------------------------------------------------------------------------- |
| GitHub only                   | Constrained to the GitHub ecosystem; cannot operate a self-hosted Registry |
| Cargo-style crates.io         | Too complex; not needed in the early YaoXiang ecosystem                    |
| npm-style yank (marking only) | Security risk; known supply chain attack cases                             |

## Implementation Strategy

### Phases

| Phase     | Contents                                                                                                                                                                                                                                                                               | Status                                                         |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| Phase 3.5 | Convert Source dispatch to an enum (Decision 4) + native async fn in trait + migrate all implementations                                                                                                                                                                               | ✅ Completed                                                   |
| Phase 4a  | GitHub adapter layer (the original "Registry trait + reqwest + local mock" reduced per Decision 1: route github.com git dependencies to `GitHubSource`, API parsing + `.yxpkg` asset download + git fallback; implement exponential backoff + ETag conditional caching for Decision 6) | ✅ Completed                                                   |
| Phase 4b  | `.yxpkg` package format (tar.gz + SHA256SUMS + 20 MiB cap, Decisions 3/7; deterministic packaging, mandatory checksum verification during unpacking)                                                                                                                                   | ✅ Completed                                                   |
| Phase 4c  | publish command (`--dry-run` local full chain; `--github` duplicate check → tag verification → Release → asset upload; 6d workspace reference replacement materialized during packaging)                                                                                               | ✅ Completed                                                   |
| Phase 4d  | Authentication (login/logout/credentials.toml) + yank                                                                                                                                                                                                                                  | Indefinitely deferred (with the official Registry, Decision 1) |

**Implementation notes (2026-09-29):**

- HTTP stack: reqwest (rustls, avoiding OpenSSL cross-compilation) + the package manager's own tokio
  current_thread runtime (`package::runtime::drive`); POST requests (creating a Release/uploading
  assets) are not automatically retried—because they are non-idempotent, resending after a 5xx may
  create duplicates.
- publish target repository resolution: `[package].repository` takes precedence, falling back to
  `git remote origin`; the tag must already exist (Cargo-style semantics: publish does not create a
  tag).
- Pre-publication test execution (step 3 in the validation checklist above) has been wired up
  (2026-09-30, along with RFC-014b): by default, it runs tests discovered by `[tool.test]`; a
  failure aborts the publication, and `--no-test` skips it.
- `credentials.toml` and the `login`/`logout`/`yank` commands are deferred until the official
  Registry; currently, authentication uses only the `$YX_GITHUB_TOKEN` environment variable
  (priority rules unchanged: environment variable > configuration file).

### Dependency Relationships

- Depends on RFC-014 Phase 3 (global cache, semver replacement)
- Depends on RFC-014b (build system, used for `build/` directory handling)

## Open Questions

- [x] Does the Registry API need versioning (`/api/v1/` vs `/api/v2/`)? → URL `/api/v1/` + version
      response header; breaking changes increment to v2 and coexist (2026-09-15)
- [x] Do package names support namespaces (such as `@org/pkg`)? → Not initially; flat package names
      are used (2026-09-15, see the general outline)
- [x] Rate-limiting policy? → Backoff + caching in the GitHub adapter layer; the Registry side is
      deferred with the official Registry (2026-09-15)
- [x] Package size cap? → Initial source-package cap of 20 MiB (2026-09-15, adjustable)

---

## References

- [crates.io API](https://crates.io/)
- [Go Module Proxy Protocol](https://go.dev/ref/mod#module-proxy)
- [npm Registry API](https://github.com/npm/registry/blob/main/docs/REGISTRY-API.md)
- [GitHub Packages](https://docs.github.com/en/packages)
