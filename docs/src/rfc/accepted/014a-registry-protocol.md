---
title: 'RFC-014a: Registry 协议规范'
status: '已接受'
author: '晨煦'
created: '2026-06-11'
updated: '2026-12-20（补充追踪字段）'
group: 'rfc-014'
issue: '#91, #113'
---

# RFC-014a: Registry 协议规范

> 本 RFC 是 [RFC-014: 包管理系统设计](014-package-manager.md) 的子 RFC。

## 2026-09-15 审核决议

以下决议由所有者于 2026-09-15 拍板，正文相应章节作为「官方 Registry 上线后」的完整规范保留：

1. **范围缩减（本文档最重要的一条）**：官方 Registry 服务器、认证（login/logout）、yank
   **无限期后置**。Phase 4 实际交付物 = GitHub Release/Git 适配层 + Registry trait 定型 + `.yxpkg`
   打包 +
   `publish --github`。理由：生态冷启动只需 git/GitHub 渠道（Go 早期同型）；Registry 服务器的运维、账号体系与滥用治理成本在无第三方包阶段是纯负债。
2. **裸包名 add 不可用**：官方 Registry 上线前 `yaoxiang add <裸包名>`
   报错，添加依赖须显式来源（`--git` /
   `--path`）。下方「源优先级」默认查找链自 Registry 上线起生效。
3. **包格式归一**：`.yxpkg` 只含源码（`yaoxiang.toml`/`src/`/`build.yx`/`SHA256SUMS`），删除
   `build/native/` 预编译产物目录；二进制分发一律走 RFC-014b 的 `[binaries]`
   外链（Release/CDN），避免包体积与全局缓存膨胀。
4. **Source 分发实现**：内置四源（Local/Git/Registry/GitHub）是封闭集合，实现层用 enum 分发（避免 dyn-async 的 Send 约束与
   `async-trait` 依赖）；`Source`
   trait 定义保留在语义层，未来若开放第三方 Source 再经 trait 对象接入。
5. **API 版本化**：URL 路径 `/api/v1/` + 响应头携带协议版本；破坏性变更升 v2 并存，不做原地变更。
6. **速率限制**：GitHub 适配层指数退避 +
   ETag 条件请求缓存；Registry 端速率策略随官方 Registry 一并后置。
7. **包大小上限**：源码包 20 MiB（初值，可调）；GitHub 渠道由平台自管。

## 摘要

定义 YaoXiang 包管理系统的 Registry 协议：开放接口设计、官方 Registry 规范、GitHub 适配层、包发布/撤回流程、认证模型。

## 动机

RFC-014 总纲定义了包管理系统的整体架构，但 Registry 部分仅标记为"预留"。没有 Registry 协议，包无法分发——这就像设计了一个没有商店的购物车。

### 当前的问题

- `RegistrySource` 是桩代码（`source/mod.rs:150-203`），`resolve` 直接返回声明版本，`download`
  返回空路径
- 没有 HTTP 客户端（无 `reqwest` 依赖）
- 没有包发布机制
- 没有认证/授权

## 提案

### 核心设计：开放协议 + 适配层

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

### 异步架构决策

`Source` trait 统一改为 async，全面拥抱 tokio：

```rust
// 现有（同步）→ 改为（异步）
#[async_trait]
pub trait Source: Send + Sync {
    fn name(&self) -> &str;
    fn kind(&self) -> SourceKind;

    async fn resolve(&self, spec: &DependencySpec) -> PackageResult<String>;
    async fn download(&self, spec: &DependencySpec, dest: &Path) -> PackageResult<ResolvedPackage>;
}
```

所有实现（`LocalSource`、`GitSource`、`RegistrySource`）统一改为 async。CLI 入口通过
`#[tokio::main]` 或 `Runtime::block_on` 驱动。

**理由：**

- Registry 需要 HTTP 请求，阻塞会卡死整个安装流程
- 多依赖并行下载（`join_all`）显著提升安装速度
- Git clone 也是 I/O 操作，async 更自然
- tokio 已在项目依赖中

### Registry Trait

```rust
#[async_trait]
trait Registry: Send + Sync {
    /// 发布包
    async fn publish(&self, package: &PackageManifest, artifact: &Path) -> PackageResult<()>;

    /// 删除已发布版本（不可恢复，版本号锁死）
    async fn yank(&self, name: &str, version: &Version) -> PackageResult<()>;

    /// 查询包信息
    async fn info(&self, name: &str) -> PackageResult<PackageInfo>;

    /// 查询可用版本列表
    async fn versions(&self, name: &str) -> PackageResult<Vec<Version>>;

    /// 搜索包
    async fn search(&self, query: &str) -> PackageResult<Vec<PackageSummary>>;

    /// 下载指定版本
    async fn download(&self, name: &str, version: &Version) -> PackageResult<PathBuf>;

    /// 认证
    async fn authenticate(&self, credentials: &Credentials) -> PackageResult<()>;
}
```

### 源优先级（默认查找链）

`yaoxiang add foo`（无 flag）时的默认查找顺序：

| 优先级 | 查找          | 说明                                    |
| ------ | ------------- | --------------------------------------- |
| 1      | 全局缓存      | `~/.yaoxiang/cache/registry/foo-<ver>/` |
| 2      | 官方 Registry | 查询版本 → 下载                         |
| 3      | 失败          | 报错，提示用户检查包名或网络            |

**显式覆盖（不走默认链）：**

| flag               | 行为                                                                          |
| ------------------ | ----------------------------------------------------------------------------- |
| `--git <url>`      | 跳过 Registry，直接 Git clone（优先 Release assets → fallback 到 tag/branch） |
| `--path <dir>`     | 跳过 Registry，直接用本地路径                                                 |
| `--registry <url>` | 跳过官方 Registry，用指定 Registry                                            |

### 官方 Registry

官方 Registry 类似 crates.io，是包分发的主要渠道。

**API 端点：**

| 端点                                     | 方法   | 说明         |
| ---------------------------------------- | ------ | ------------ |
| `/api/v1/packages/{name}`                | GET    | 查询包信息   |
| `/api/v1/packages/{name}/versions`       | GET    | 查询版本列表 |
| `/api/v1/packages/{name}/{version}`      | GET    | 下载包       |
| `/api/v1/packages`                       | PUT    | 发布包       |
| `/api/v1/packages/{name}/{version}/yank` | DELETE | 撤回版本     |
| `/api/v1/search?q={query}`               | GET    | 搜索包       |
| `/api/v1/login`                          | POST   | 认证         |

### GitHub 集成

GitHub 作为包源时，采用 Go modules 风格的策略：

1. **优先 Release assets**：检查 GitHub Release 页面有无匹配平台的预编译产物
2. **Fallback 到 main 分支**：无 Release 则 git clone

```toml
[dependencies]
# 基本 git 依赖
foo = { git = "https://github.com/user/foo" }

# 指定版本（匹配 tag）
bar = { git = "https://github.com/user/bar", version = "^1.0.0" }

# 指定分支
baz = { git = "https://github.com/user/baz", branch = "main" }

# 指定 commit
qux = { git = "https://github.com/user/qux", rev = "abc123" }

# 私有仓库（使用 credentials.toml 中的 GitHub token）
private = { git = "https://github.com/my-org/private-lib" }
```

### 包格式（.yxpkg）

> 2026-09-15 决议：仅含源码，`build/` 预编译产物移除——二进制一律经 RFC-014b `[binaries]` 外链分发。

```
foo-1.2.3.yxpkg (tar.gz)
├── yaoxiang.toml          # 包元数据
├── src/                   # 源代码
├── build.yx               # 构建脚本（如果有）
└── SHA256SUMS             # 校验和
```

### publish 流程

```bash
# 发布到官方 Registry
yaoxiang publish

# 发布到指定 Registry
yaoxiang publish --registry my-company

# 同时创建 GitHub Release
yaoxiang publish --github

# 干跑
yaoxiang publish --dry-run
```

发布前校验：

1. `yaoxiang.toml` 必须有 `name`、`version`、`description`
2. 版本号不能已存在
3. 运行测试（可选，`--no-test` 跳过）
4. 计算所有文件的 SHA-256
5. 打包为 `.yxpkg`（tar.gz）
6. 上传到 Registry

### yank 语义

```bash
yaoxiang yank foo@1.2.3
```

**删除 + 版本号锁死：**

- 包被彻底删除，不可恢复
- 版本号永久占用，不能重新发布同版本号
- 已有 lockfile 引用该版本的项目会报错，需要升级到其他版本
- **安全目的**：防止 npm 式供应链攻击。攻击者曾抢注被删除的包版本号注入恶意代码，yank 锁死版本号彻底堵死这条路。

### 认证模型

```toml
# ~/.yaoxiang/credentials.toml
[github]
token = "ghp_xxxx"

[registries.my-company]
url = "https://yxreg.my-company.com"
token = "xxx"
```

**映射规则：** `yaoxiang login --registry <url>` 按 URL 匹配 `[registries.*]` 中的 `url`
字段。如果没有匹配，新建一个条目（自动生成名称，如 `reg-1`）。

**优先级：** 环境变量 > 配置文件

| 环境变量             | 用途                               |
| -------------------- | ---------------------------------- |
| `$YX_GITHUB_TOKEN`   | GitHub 认证                        |
| `$YX_REGISTRY_TOKEN` | Registry 认证（用于默认 Registry） |
| `$YX_REGISTRY_URL`   | 默认 Registry 地址                 |

**CLI 命令：**

```bash
yaoxiang login --registry https://yxreg.example.com   # 按 URL 匹配或新建
yaoxiang login --github                                # GitHub OAuth 或 token
yaoxiang logout --registry https://yxreg.example.com   # 删除匹配的条目
```

**安全约束：**

- Token 永远不写入 `yaoxiang.toml` 或 `yaoxiang.lock`
- `credentials.toml` 文件权限 600
- CI 场景用环境变量，开发场景用文件

## 详细设计

### RegistrySource 实现

替换现有桩代码（`source/mod.rs:150-203`）：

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

        // SHA-256 校验
        let actual_hash = sha256_hex(&bytes);
        // ... 解压到 dest ...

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

### 依赖项

| crate             | 用途                                                           |
| ----------------- | -------------------------------------------------------------- |
| `reqwest`         | HTTP 客户端                                                    |
| `sha2`            | SHA-256 校验                                                   |
| `flate2` + `tar`  | 包格式处理                                                     |
| ~~`async-trait`~~ | 弃置——决议 4 采用 enum 分发 + 原生 async fn in trait，无此依赖 |

### 错误类型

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

## 权衡

### 优点

- 开放协议，不绑定特定服务器
- GitHub 作为轻量级分发渠道，降低入门门槛
- 版本号锁死的安全模型
- 预编译优先的安装策略

### 缺点

- 官方 Registry 需要独立运维
- GitHub API 有速率限制
- 版本号锁死可能导致版本号浪费

## 替代方案

| 方案                    | 为什么没选                            |
| ----------------------- | ------------------------------------- |
| 仅支持 GitHub           | 受限于 GitHub 生态，无法自建 Registry |
| Cargo 风格 crates.io    | 过于复杂，YaoXiang 生态初期不需要     |
| npm 风格 yank（仅标记） | 安全风险，已知供应链攻击案例          |

## 实现策略

### 阶段划分

| 阶段      | 内容                                                                                                                                                                                             | 状态                                  |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------- |
| Phase 3.5 | Source 分发 enum 化（决议 4）+ 原生 async fn in trait + 所有实现迁移                                                                                                                             | ✅ 已完成                             |
| Phase 4a  | GitHub 适配层（原「Registry trait + reqwest + 本地 mock」按决议 1 缩减：github.com 的 git 依赖路由 `GitHubSource`，API 解析 + `.yxpkg` 资产下载 + git 回退；指数退避 + ETag 条件缓存落地决议 6） | ✅ 已完成                             |
| Phase 4b  | `.yxpkg` 包格式（tar.gz + SHA256SUMS + 20 MiB 上限，决议 3/7；打包确定性、解包强制校验）                                                                                                         | ✅ 已完成                             |
| Phase 4c  | publish 命令（`--dry-run` 本地全链；`--github` 查重 → tag 校验 → Release → 资产上传；6d workspace 引用替换在打包时物化）                                                                         | ✅ 已完成                             |
| Phase 4d  | 认证（login/logout/credentials.toml）+ yank                                                                                                                                                      | 无限期后置（随官方 Registry，决议 1） |

**落地说明（2026-09-29）**：

- HTTP 栈：reqwest（rustls，免 OpenSSL 交叉编译）+ 包管理自有 tokio
  current_thread 运行时（`package::runtime::drive`）；POST 类请求（创建 Release/上传资产）不做自动重试——非幂等，5xx 后重发可能重复创建。
- publish 的目标仓库解析：`[package].repository` 优先，回退
  `git remote origin`；要求 tag 已存在（Cargo 同款语义：publish 不代打 tag）。
- 发布前测试运行（上方校验清单第 3 步）已接线（2026-09-30，随 RFC-014b）：默认运行 `[tool.test]`
  发现的测试，失败中止发布，`--no-test` 跳过。
- `credentials.toml` 与 `login`/`logout`/`yank` 命令随官方 Registry 后置；当前认证仅
  `$YX_GITHUB_TOKEN` 环境变量（优先级规则不变：环境变量 > 配置文件）。

### 依赖关系

- 依赖 RFC-014 Phase 3（全局缓存、semver 替换）
- 依赖 RFC-014b（构建系统，用于 `build/` 目录处理）

## 开放问题

- [x] Registry API 是否需要版本化（`/api/v1/` vs `/api/v2/`）？→ URL
      `/api/v1/` + 版本响应头，破坏性变更升 v2 并存（2026-09-15）
- [x] 包名是否支持 namespace（如 `@org/pkg`）？→ 初期不支持，扁平包名（2026-09-15，见总纲）
- [x] 速率限制策略？→ GitHub 适配层退避 + 缓存；Registry 端随官方 Registry 后置（2026-09-15）
- [x] 包大小上限？→ 源码包 20 MiB 初值（2026-09-15，可调）

---

## 参考文献

- [crates.io API](https://crates.io/)
- [Go Module Proxy Protocol](https://go.dev/ref/mod#module-proxy)
- [npm Registry API](https://github.com/npm/registry/blob/main/docs/REGISTRY-API.md)
- [GitHub Packages](https://docs.github.com/en/packages)
