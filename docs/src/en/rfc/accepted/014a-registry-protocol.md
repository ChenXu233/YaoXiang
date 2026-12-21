---
title: 'RFC-014a: Registry Protocol Specification'
status: 'Accepted'
author: 'Chenxu'
created: '2026-06-11'
updated: '2026-12-20 (additional tracking fields)'
group: 'rfc-014'
issue: '#91, #113'
---

# RFC-014a: Registry Protocol Specification

> This RFC is a sub-RFC of [RFC-014: Package Manager System Design](014-package-manager.md).

## Review Decision of 2026-09-15

The owner finalized the following decisions on 2026-09-15, and the corresponding sections of the
main text are retained as the complete specification for "after the official Registry goes live":

1. **Reduced scope (the single most important item in this document)**: the official Registry
   server, authentication (login/logout), and yank are **deferred indefinitely**. The actual Phase 4
   deliverables are the GitHub Release/Git adapter layer, the finalized Registry trait, `.yxpkg`
   packaging, and `publish --github`. Rationale: during the ecosystem's cold-start period, only the
   git/GitHub channel is needed, as in Go's early days. The operational, account-system, and
   abuse-governance costs of the Registry server are a pure liability before there is a third-party
   package ecosystem.
2. **Bare package names cannot be used with add**: before the official Registry goes live,
   `yaoxiang add <bare package name>` returns an error, and dependencies must specify an explicit
   source (`--git` / `--path`). The "Source Priority" lookup chain below takes effect when the
   Registry goes live.
3. **Package format normalization**: `.yxpkg` contains source code only
   (`yaoxiang.toml`/`src/`/`build.yx`/`SHA256SUMS`), and the `build/native/` directory of
   precompiled artifacts is removed. Binary distribution always uses RFC-014b's external
   `[binaries]` links (Release/CDN), avoiding package-size and global-cache bloat.
4. **Source dispatch implementation**: the four built-in sources (Local/Git/Registry/GitHub) form a
   closed set, and the implementation layer uses enum dispatch to avoid dyn-async's Send constraint
   and the `async-trait` dependency. The `Source` trait definition is retained at the semantic
   layer; if third-party Sources are opened in the future, they can then be integrated through trait
   objects.
5. **API versioning**: the URL path is `/api/v1/`, and the response header carries the protocol
   version. Breaking changes move to v2 and coexist with v1 rather than changing in place.
6. **Rate limiting**: the GitHub adapter layer uses exponential backoff and ETag conditional-request
   caching. The Registry-side rate-limiting policy is deferred along with the official Registry.
7. **Package size limit**: source packages are limited to 20 MiB initially, and the limit may be
   adjusted. The GitHub channel is managed by the platform itself.

## Summary

Define the Registry protocol for the YaoXiang package management system: open interface design,
official Registry specification, GitHub adapter layer, package publishing/withdrawal process, and
authentication model.

## Motivation

The RFC-014 general outline defines the overall architecture of the package management system, but
the Registry portion is marked only as "reserved." Without a Registry protocol, packages cannot be
distributed—this is like designing a shopping cart without a store.

### Current Problems

- `RegistrySource` is stub code (`source/mod.rs:150-203`); `resolve` directly returns the declared
  version, and `download` returns an empty path
- There is no HTTP client (no `reqwest` dependency)
- There is no package publishing mechanism
- There is no authentication/authorization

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

### Asynchronous Architecture Decision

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

All implementations (`LocalSource`, `GitSource`, and `RegistrySource`) are uniformly converted to
async. The CLI entry point is driven through `#[tokio::main]` or `Runtime::block_on`.

**Rationale:**

- The Registry requires HTTP requests, and blocking would stall the entire installation process
- Parallel downloads for multiple dependencies (`join_all`) significantly improve installation speed
- Git clone is also an I/O operation, so async is more natural
- tokio is already a project dependency

### Registry Trait

```rust
#[async_trait]
trait Registry: Send + Sync {
    /// Publish a package
    async fn publish(&self, package: &PackageManifest, artifact: &Path) -> PackageResult<()>;

    /// Delete a published version (irreversible; the version number is permanently locked)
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

The default lookup order for `yaoxiang add foo` (without a flag) is:

| Priority | Lookup            | Description                                                             |
| -------- | ----------------- | ----------------------------------------------------------------------- |
| 1        | Global cache      | `~/.yaoxiang/cache/registry/foo-<ver>/`                                 |
| 2        | Official Registry | Query versions → download                                               |
| 3        | Failure           | Return an error, advising the user to check the package name or network |

**Explicit overrides (do not use the default chain):**

| flag               | Behavior                                                                                        |
| ------------------ | ----------------------------------------------------------------------------------------------- |
| `--git <url>`      | Skip the Registry and clone directly from Git (prefer Release assets → fall back to tag/branch) |
| `--path <dir>`     | Skip the Registry and use the local path directly                                               |
| `--registry <url>` | Skip the official Registry and use the specified Registry                                       |

### Official Registry

The official Registry is similar to crates.io and is the primary channel for package distribution.

**API endpoints:**

| Endpoint                                 | Method | Description               |
| ---------------------------------------- | ------ | ------------------------- |
| `/api/v1/packages/{name}`                | GET    | Query package information |
| `/api/v1/packages/{name}/versions`       | GET    | Query the version list    |
| `/api/v1/packages/{name}/{version}`      | GET    | Download a package        |
| `/api/v1/packages`                       | PUT    | Publish a package         |
| `/api/v1/packages/{name}/{version}/yank` | DELETE | Withdraw a version        |
| `/api/v1/search?q={query}`               | GET    | Search for packages       |
| `/api/v1/login`                          | POST   | Authenticate              |

### GitHub Integration

When GitHub is used as a package source, the strategy follows the Go modules model:

1. **Prefer Release assets**: check the GitHub Release page for prebuilt artifacts matching the
   platform
2. **Fall back to the main branch**: if there is no Release, use git clone

```toml
[dependencies]
# Basic git dependency
foo = { git = "https://github.com/user/foo" }

# Specify a version (match a tag)
bar = { git = "https://github.com/user/bar", version = "^1.0.0" }

# Specify a branch
baz = { git = "https://github.com/user/baz", branch = "main" }

# Specify a commit
qux = { git = "https://github.com/user/qux", rev = "abc123" }

# Private repository (use the GitHub token from credentials.toml)
private = { git = "https://github.com/my-org/private-lib" }
```

### Package Format (.yxpkg)

> Decision of 2026-09-15: source code only; prebuilt artifacts in `build/` are removed—binaries are
> always distributed through RFC-014b's external `[binaries]` links.

```
foo-1.2.3.yxpkg (tar.gz)
├── yaoxiang.toml          # Package metadata
├── src/                   # Source code
├── build.yx               # Build script (if any)
└── SHA256SUMS             # Checksums
```

### publish Process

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

Pre-publish validation:

1. `yaoxiang.toml` must contain `name`, `version`, and `description`
2. The version number must not already exist
3. Run tests (optional; skip with `--no-test`)
4. Calculate the SHA-256 of all files
5. Package as `.yxpkg` (tar.gz)
6. Upload to the Registry

### Yank Semantics

```bash
yaoxiang yank foo@1.2.3
```

**Deletion + version number lock:**

- The package is completely deleted and cannot be recovered
- The version number is permanently occupied, and the same version number cannot be republished
- Projects whose existing lockfile references that version receive an error and must upgrade to
  another version
- **Security purpose**: prevent npm-style supply-chain attacks. Attackers have previously rushed to
  register deleted package version numbers to inject malicious code; locking version numbers upon
  yank completely closes this attack path.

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
URL. If there is no match, a new entry is created, with an automatically generated name such as
`reg-1`.

**Priority:** environment variables > configuration files

| Environment Variable | Purpose                                    |
| -------------------- | ------------------------------------------ |
| `$YX_GITHUB_TOKEN`   | GitHub authentication                      |
| `$YX_REGISTRY_TOKEN` | Registry authentication (default Registry) |
| `$YX_REGISTRY_URL`   | Default Registry URL                       |

**CLI commands:**

```bash
yaoxiang login --registry https://yxreg.example.com   # Match by URL or create a new entry
yaoxiang login --github                                # GitHub OAuth or token
yaoxiang logout --registry https://yxreg.example.com   # Delete the matching entry
```

**Security constraints:**

- Tokens are never written to `yaoxiang.toml` or `yaoxiang.lock`
- The `credentials.toml` file has permissions 600
- Use environment variables in CI environments and files in development environments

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
        // ... extract to dest ...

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

| crate             | Purpose                                                                                   |
| ----------------- | ----------------------------------------------------------------------------------------- |
| `reqwest`         | HTTP client                                                                               |
| `sha2`            | SHA-256 verification                                                                      |
| `flate2` + `tar`  | Package format handling                                                                   |
| ~~`async-trait`~~ | Dropped—Decision 4 uses enum dispatch + native async fn in trait, with no such dependency |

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

- Open protocol, with no binding to a specific server
- GitHub provides a lightweight distribution channel, lowering the barrier to entry
- Security model with permanently locked version numbers
- Installation strategy that prioritizes prebuilt artifacts

### Disadvantages

- The official Registry requires independent operations and maintenance
- The GitHub API has rate limits
- Permanently locking version numbers may waste version numbers

## Alternatives

| Alternative                | Why It Was Not Selected                                             |
| -------------------------- | ------------------------------------------------------------------- |
| GitHub-only support        | Constrained by the GitHub ecosystem and cannot self-host a Registry |
| Cargo-style crates.io      | Overly complex and not needed in the early YaoXiang ecosystem       |
| npm-style yank (mark only) | Security risk; there are known supply-chain attack cases            |

## Implementation Strategy

### Phase Breakdown

| Phase     | Content                                                                                                                                                                                                                                                                                                  | Status                                                         |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| Phase 3.5 | Source dispatch converted to an enum (Decision 4) + native async fn in trait + migration of all implementations                                                                                                                                                                                          | ✅ Completed                                                   |
| Phase 4a  | GitHub adapter layer (the original "Registry trait + reqwest + local mock" scope reduced per Decision 1: route github.com git dependencies to `GitHubSource`, provide API parsing + `.yxpkg` asset download + git fallback, and implement exponential backoff + ETag conditional caching for Decision 6) | ✅ Completed                                                   |
| Phase 4b  | `.yxpkg` package format (tar.gz + SHA256SUMS + 20 MiB limit, Decisions 3/7; deterministic packaging and mandatory checksum validation during extraction)                                                                                                                                                 | ✅ Completed                                                   |
| Phase 4c  | publish command (`--dry-run` exercises the full local chain; `--github` performs duplicate detection → tag validation → Release → asset upload; 6d workspace reference substitutions are materialized during packaging)                                                                                  | ✅ Completed                                                   |
| Phase 4d  | Authentication (login/logout/credentials.toml) + yank                                                                                                                                                                                                                                                    | Deferred indefinitely (with the official Registry, Decision 1) |

**Implementation notes (2026-09-29):**

- HTTP stack: reqwest (rustls, avoiding OpenSSL cross-compilation) + the package manager's own tokio
  current_thread runtime (`package::runtime::drive`); POST requests (creating a Release/uploading
  assets) are not retried automatically because they are non-idempotent, and resending after a 5xx
  response may create duplicates.
- Target repository resolution for publish: `[package].repository` takes precedence, falling back to
  `git remote origin`; the tag must already exist (Cargo-equivalent semantics: publish does not
  create tags on your behalf).
- The pre-publish test run (step 3 of the validation checklist above) is wired up (2026-09-30, with
  RFC-014b): by default, it runs tests discovered through `[tool.test]`; a failure aborts
  publication, and `--no-test` skips the tests.
- `credentials.toml` and the `login`/`logout`/`yank` commands are deferred along with the official
  Registry; current authentication supports only the `$YX_GITHUB_TOKEN` environment variable (the
  priority rule remains unchanged: environment variable > configuration file).

### Dependencies

- Depends on RFC-014 Phase 3 (global cache, semver replacement)
- Depends on RFC-014b (build system, used to handle the `build/` directory)

## Open Questions

- [x] Does the Registry API need versioning (`/api/v1/` vs `/api/v2/`)? → URL `/api/v1/` + version
      response header; breaking changes move to v2 and coexist (2026-09-15)
- [x] Do package names support namespaces (such as `@org/pkg`)? → Not initially supported; flat
      package names are used (2026-09-15; see the general outline)
- [x] Rate-limiting policy? → Backoff + caching in the GitHub adapter; the Registry side is deferred
      along with the official Registry (2026-09-15)
- [x] Package size limit? → Initial source-package limit of 20 MiB (2026-09-15; adjustable)

---

## References

- [crates.io API](https://crates.io/)
- [Go Module Proxy Protocol](https://go.dev/ref/mod#module-proxy)
- [npm Registry API](https://github.com/npm/registry/blob/main/docs/REGISTRY-API.md)
- [GitHub Packages](https://docs.github.com/en/packages)
