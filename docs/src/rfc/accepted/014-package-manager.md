---
title: 'RFC-014: 包管理系统设计'
status: '已接受'
author: '晨煦'
created: '2026-02-12'
updated: '2026-10-03'
group: 'rfc-014' # 本 RFC 是包管理系统的总纲，子 RFC：014a/014b/014c
issue: '#88'
impl: '100%'
impl_status: 'complete'
---

# RFC-014: 包管理系统设计（总纲）

> **子 RFC：**
>
> - [RFC-014a: Registry 协议规范](014a-registry-protocol.md)
> - [RFC-014b: 构建系统与二进制分发](014b-build-system.md)
> - [RFC-014c: 工作空间支持](014c-workspace.md)

## 摘要

设计 YaoXiang 语言的包管理系统，支持语义化版本控制、本地与 GitHub 依赖、统一导入语法、`yaoxiang.toml`
配置文件和 `yaoxiang.lock` 锁定文件。

## 动机

### 为什么需要这个特性/变更？

包管理是现代编程语言生态的基础设施。当前 YaoXiang 语言缺少：

- 依赖声明机制
- 版本管理能力
- 标准分发渠道

### 当前的问题

```
my-project/
├── src/
│   └── main.yx          # 代码依赖其他模块
├── lib/                  # 手动复制的模块
│   ├── foo.yx
│   └── bar.yx
└── ???                   # 没有标准依赖管理
```

## 提案

### 核心设计

**分层架构**：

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

**扩展机制**：新增 Source 类型只需实现 trait，无需修改解析引擎。

### 示例

```bash
# 1. 创建项目
yaoxiang init my-project

# 2. 编辑 yaoxiang.toml 添加依赖
[dependencies]
foo = "^1.0.0"
bar = { git = "https://github.com/user/bar", version = "0.5.0" }

# 3. 安装依赖
yaoxiang add foo

# 4. 代码中使用
use foo;
use bar.baz;
```

### 项目结构

```
my-project/
├── yaoxiang.toml        # 包配置
├── yaoxiang.lock        # 锁定文件（自动生成）
├── src/
│   └── main.yx
└── .yaoxiang/
    └── vendor/              # 本地依赖
        ├── foo-1.2.3/
        └── bar-0.5.0/
```

## 详细设计

### 配置文件格式

**yaoxiang.toml**：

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
foo = "1.2.3"           # 精确版本
bar = "^1.0.0"          # 兼容版本
baz = "~1.2.0"          # 补丁版本
qux = { git = "...", version = "0.5.0" }
local_pkg = { path = "./local-module" }

[dev-dependencies]
test-utils = "0.1.0"

[build]
strategy = "none"       # none | cargo | cmake | custom

[binaries]
"linux-x86_64" = { url = "...", sha256 = "..." }

[workspace.members]     # 仅工作空间根
core = "packages/core/yaoxiang.toml"
```

**yaoxiang.lock**：

```toml
version = 1

[[package]]
name = "foo"
version = "1.2.3"
source = "git"
resolved = "https://github.com/user/foo?tag=v1.2.3"
integrity = "sha256-xxxx"
```

### 模块解析顺序

> **2026-09-15 决议：核心包源互斥语义（Python venv / Node node_modules 式）。**
> 废弃原「5 层穿透查找链」描述——vendor 与全局**二选一**作为唯一核心包源，std 内嵌于核心源，本地模块可覆盖其余一切。

**核心包源判定（互斥，永不混用）**：

- 项目存在 `.yaoxiang/vendor/` → **vendor 是唯一核心包源**。所有非本地模块的 `use`
  只从 vendor 解析，vendor 缺包直接报错（提示 `yaoxiang install`），**不做全局回落**。
- 否则 → **全局是核心包源**（安装目录 std + 全局缓存）。

不存在「vendor 里没有就退回全局缓存」的逐包穿透——两套来源混用正是版本漂移与「在我机器上能跑」的根源。

#### 项目模式（有 yaoxiang.toml）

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

**项目模式规则**：

- vendor 存在但与 `yaoxiang.lock` 不一致时，`run`/`build` 报错并提示
  `yaoxiang install`（Node 语义：不静默自动安装）
- 本地模块覆盖核心源同名模块时，默认发射 W 级诊断提示遮蔽（`--deny-shadowing` 可升级为错误）
- `path` 依赖视同本地模块的延伸，直接按路径解析，不经核心包源

**std 与工具链同版本发布。** std 嵌入编译器二进制；`std.*` 是保留命名空间，
本地模块不遮蔽它。`yaoxiang add std@<ver>` 不提供。RFC-037 的
`.yaoxiang/vendor/std/` 保存接口文件，供 LSP 查找和查看源码。

#### 单文件模式（无 yaoxiang.toml）

```
use foo.bar.baz;

查找顺序:
1. ./src/foo/bar/baz.yx     本地模块
2. 全局核心包源: <install-dir>/yx/<version>/std/foo/bar/baz.yx
3. 嵌入二进制 std 兜底
4. $YXPATH/foo/bar/baz.yx   （全局路径，预留）
```

**单文件模式规则**：

- 无项目级依赖概念，std 直接来自全局；全局标准库路径与编译器版本绑定：`<install-dir>/yx/<version>/std/`
- 单文件模式永不读取 `.yaoxiang/`（无 vendor 概念）

### 标准库安装目录结构

#### 全局标准库

```
<yaoxiang-install-dir>/
├── yx/                          # YaoXiang 语言目录
│   ├── 1.0.1/                   # 版本目录
│   │   ├── std/
│   │   │   ├── test.yx          # 纯 YaoXiang 标准库模块
│   │   │   ├── math.yx          # 未来自举模块
│   │   │   └── ...
│   │   └── ...
│   └── 1.1.0/
│       └── std/
│           └── ...
└── bin/
    └── yaoxiang                 # 编译器二进制
```

#### 项目级标准库

项目不安装独立的 std 包。std 随编译器发布；`.yaoxiang/vendor/std/` 是 RFC-037 的接口文件目录。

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

**设计要点**：

- std 随工具链发布，与编译器版本一致
- 第三方依赖按 add/lock/vendor 管理
- `.yaoxiang/vendor/std/` 仅用于 LSP 查找和源码查看

### 核心数据结构

```rust
// 依赖来源（可扩展）
enum Source {
    Local { path: PathBuf },
    Git { url: Url, version: Option<VersionConstraint> },
    Registry { registry: String, namespace: Option<String> },
    GitHub { owner: String, repo: String, ref_: GitRef },  // GitHub 原生
}

enum GitRef {
    Tag(String),
    Branch(String),
    Rev(String),
    DefaultBranch,
}

// 依赖声明
enum DependencySpec {
    Version(VersionConstraint),
    Git { url: Url, version: Option<VersionConstraint> },
    Local { path: PathBuf },
    Workspace { member: String },  // 工作空间成员引用
}

// 解析后的依赖（2026-09-15 决议：完整性只用 integrity 单字段，格式 "sha256-<hex>"，不设重复的 checksum）
struct ResolvedDependency {
    name: String,
    version: Version,
    source: Source,
    integrity: Option<String>,
}

// 构建策略
enum BuildStrategy {
    None,          // 纯 .yx 包
    Cargo,         // 调用 cargo build
    Cmake,         // 调用 cmake
    Custom,        // 执行 build.yx 脚本
    Precompiled,   // 直接用预编译产物
}
```

### CLI 命令设计

采用统一方案，将编译器、包管理器、REPL 整合为单一 CLI 工具：

#### 单文件模式 vs 项目模式

| 命令                    | 单文件 | 项目模式 | 说明              |
| ----------------------- | ------ | -------- | ----------------- |
| `yaoxiang run <file>`   | ✅     | ✅       | 运行文件/项目入口 |
| `yaoxiang build`        | ❌     | ✅       | 构建项目          |
| `yaoxiang build <file>` | ✅     | ✅       | 构建单个文件      |
| `yaoxiang init <name>`  | ❌     | ✅       | 创建项目          |
| `yaoxiang add <dep>`    | ❌     | ✅       | 添加依赖          |
| `yaoxiang update`       | ❌     | ✅       | 更新依赖          |
| `yaoxiang fmt`          | ✅     | ✅       | 格式化            |
| `yaoxiang check`        | ✅     | ✅       | 类型检查          |
| `yaoxiang` (无参数)     | ✅     | ✅       | 直接进入 REPL     |

#### 命令详解

| 命令                               | 功能                                                    | 示例                                                        |
| ---------------------------------- | ------------------------------------------------------- | ----------------------------------------------------------- |
| `yaoxiang`                         | 直接进入 REPL                                           | `yaoxiang`                                                  |
| `yaoxiang run <file>`              | 运行单文件/项目                                         | `yaoxiang run main.yx`                                      |
| `yaoxiang init <name>`             | 创建新项目                                              | `yaoxiang init my-app`                                      |
| `yaoxiang build`                   | 构建项目                                                | `yaoxiang build`                                            |
| `yaoxiang build <file>`            | 构建单个文件                                            | `yaoxiang build foo.yx`                                     |
| `yaoxiang add <dep>`               | 添加依赖                                                | `yaoxiang add foo`                                          |
| `yaoxiang add -D <dep>`            | 添加开发依赖                                            | `yaoxiang add -D test`                                      |
| `yaoxiang rm <dep>`                | 移除依赖                                                | `yaoxiang rm foo`                                           |
| `yaoxiang update`                  | 更新所有依赖                                            | `yaoxiang update`                                           |
| `yaoxiang update foo`              | 更新指定依赖                                            | `yaoxiang update foo`                                       |
| `yaoxiang install`                 | 安装所有依赖                                            | `yaoxiang install`                                          |
| `yaoxiang list`                    | 列出依赖                                                | `yaoxiang list`                                             |
| `yaoxiang outdated`                | 检查过时依赖                                            | `yaoxiang outdated`                                         |
| `yaoxiang fmt`                     | 格式化代码                                              | `yaoxiang fmt`                                              |
| `yaoxiang check`                   | 类型检查                                                | `yaoxiang check`                                            |
| `yaoxiang clean`                   | 清理构建产物                                            | `yaoxiang clean`                                            |
| `yaoxiang task <name>`             | 运行自定义任务                                          | `yaoxiang task lint`                                        |
| `yaoxiang publish`                 | 发布包到 Registry                                       | 后置：官方 Registry 无限期后置，裸 publish 报错指路         |
| `yaoxiang publish --dry-run`       | 校验 + 打包 `.yxpkg` 到 `target/yxpkg/`                 | `yaoxiang publish --dry-run`                                |
| `yaoxiang publish --github`        | 发布为 GitHub Release（`.yxpkg` 资产；要求 tag 已存在） | `yaoxiang publish --github`                                 |
| `yaoxiang yank <pkg>@<ver>`        | 删除已发布版本（不可恢复）                              | 后置：随官方 Registry                                       |
| `yaoxiang login --registry <url>`  | Registry 认证                                           | 后置：随官方 Registry（GitHub 侧当前用 `$YX_GITHUB_TOKEN`） |
| `yaoxiang login --github`          | GitHub 认证                                             | 后置：同上                                                  |
| `yaoxiang logout --registry <url>` | 登出                                                    | 后置：同上                                                  |
| `yaoxiang cache clean`             | 清理全局缓存                                            | `yaoxiang cache clean`                                      |
| `yaoxiang workspace <cmd>`         | 工作空间操作                                            | `yaoxiang workspace list`                                   |

#### 命令约束说明

```bash
# 单文件模式：不需要 yaoxiang.toml
yaoxiang run hello.yx   # ✅ 正常工作
yaoxiang add foo        # ❌ 报错：不是项目目录

# 项目模式：需要 yaoxiang.toml
cd my-project
yaoxiang run main.yx    # ✅ 运行入口文件
yaoxiang build          # ✅ 构建项目
yaoxiang add foo        # ✅ 添加依赖
```

### 向后兼容性

- ✅ 现有 `use` 语法完全保留
- ✅ 现有模块解析逻辑不变
- ✅ 新增 .yaoxiang/vendor 目录不影响现有项目

### 全局缓存

所有下载的依赖缓存到 `~/.yaoxiang/cache/`，项目 vendor 目录从缓存复制。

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

缓存失效规则：

- Registry 包：版本号不可变，永不失效
- Git 依赖：按 tag/rev 缓存，tag 不变则不失效
- `yaoxiang cache clean` 手动清理

### 认证

```toml
# ~/.yaoxiang/credentials.toml
[github]
token = "ghp_xxxx"

[registries.my-company]
url = "https://yxreg.my-company.com"
token = "xxx"
```

- 环境变量优先：`$YX_GITHUB_TOKEN`、`$YX_REGISTRY_TOKEN`
- Token 永远不写入 `yaoxiang.toml` 或 `yaoxiang.lock`
- 文件权限 600

### yank 语义

`yaoxiang yank foo@1.2.3` 执行**删除 + 版本号锁死**：

- 包被彻底删除，不可恢复
- 版本号永久占用，不能重新发布同版本号
- 已有 lockfile 引用该版本的项目会报错，需要升级
- **安全目的**：防止 npm 式供应链攻击（攻击者抢注被删除的版本号注入恶意代码）

### Registry 协议

详见 [RFC-014a: Registry 协议规范](014a-registry-protocol.md)。

核心设计：开放协议 + 适配层。官方 Registry 为主，GitHub Release/main 分支为辅，支持自定义 Registry。

### 构建系统

详见 [RFC-014b: 构建系统与二进制分发](014b-build-system.md)。

核心设计：声明式 `[build]` 配置，预编译优先/源码兜底，支持 cargo/cmake/custom 策略。

### 工作空间

详见 [RFC-014c: 工作空间支持](014c-workspace.md)。

核心设计：字典形式 members 声明，共享 lockfile，路径依赖，Cargo workspace 集成。

## 权衡

### 优点

- 统一导入语法，用户无需关心依赖来源
- 确定性构建，lock 文件保证构建一致性
- 离线支持，下载到本地后可离线开发
- Source trait 便于后续扩展

### 缺点

- 需要额外存储空间（.yaoxiang/vendor 目录）
- 版本冲突需要用户手动解决

## 替代方案

| 方案                       | 为什么没选                    |
| -------------------------- | ----------------------------- |
| 实时 GitHub 访问           | 安全性和缓存复用难以保证      |
| 全局缓存 ($HOME/.yaoxiang) | 隔离性差，版本冲突复杂        |
| 仅支持注册表               | GitHub 是当前主流代码托管平台 |

## 实现策略

### 阶段划分

| 阶段          | 内容                                                                                              | 状态                                    |
| ------------- | ------------------------------------------------------------------------------------------------- | --------------------------------------- |
| **Phase 1**   | toml 解析、本地依赖、lock 生成、基础算法                                                          | ✅ 已完成                               |
| **Phase 2**   | GitHub 支持、.yaoxiang/vendor 管理、下载工具                                                      | ✅ 已完成                               |
| **Phase 3**   | 全局缓存、semver crate 替换、CLI 完善                                                             | ✅ 已完成                               |
| **Phase 3.5** | Source 分发 enum 化 + 原生 async（014a 决议 4，不引 async-trait）                                 | ✅ 已完成                               |
| **Phase 4**   | GitHub 适配层、.yxpkg 打包、publish --github（RFC-014a 缩减后范围；官方 Registry/auth/yank 后置） | ✅ 已完成                               |
| **Phase 5**   | 构建系统、预编译二进制（RFC-014b）                                                                | ✅ 已完成                               |
| **Phase 6**   | 工作空间支持（RFC-014c）                                                                          | ✅ 6a-c + 成员管理 + 6d 完成（6e 后置） |

**执行顺序调整（2026-09-15）**：`3 → 3.5 → 6 → 4 → 5`。

- 工作空间（Phase
  6）提前至构建系统之前——它不依赖网络与构建系统（纯本地路径解析 + 共享 lockfile），对多包开发收益最直接。
- Phase 4 范围缩减：**官方 Registry 服务器与 auth/yank 无限期后置**，先交付 GitHub
  Release/Git 适配层 + `.yxpkg` 打包 +
  `publish --github`。生态冷启动只需 git/GitHub 渠道（Go 早期同型），Registry 服务器的运维与治理成本在无第三方包阶段是纯负债。
- 随之约束：官方 Registry 上线前 `yaoxiang add <裸包名>` 不可用，添加依赖须显式来源（`--git` /
  `--path`）。

**Phase 3 落地说明（2026-09-28）**：

- Phase 3.5 落地说明（2026-09-29）：Source 分发按决议 4 采用 `AnySource`
  四源封闭集合（Local/Git/Registry/GitHub，后两者为 Phase 4 占位）；`Source`
  trait 的 resolve/download 为原生 async fn in trait，命令层以 `futures::executor::block_on`
  驱动（无运行时，Git 子进程保持 std::process；Phase 4 接 reqwest 时换真执行器即可）；新增 `futures`
  依赖（wasm32 兼容）。install 并行下载推迟到引入真运行时时一并做。
- Phase 4 落地说明（2026-09-29，提交 234dfea5/e1873133/5ffee636）：
  - **GitHub 适配层**（4a）：github.com 的 git 依赖路由到 `GitHubSource`——版本解析走 REST
    API（releases 端点，空则回退 tags），下载优先 Release 的 `.yxpkg` 资产（解包校验后入
    `cache/github/` 再复制 vendor），无资产回退 git 克隆（SourceKind 如实报
    `Git`）。API 访问带指数退避（1s/2s/4s，Retry-After 优先）+
    **ETag 条件请求缓存**（`cache/github/*.etag|body`，304 不计 GitHub 速率配额）；403+`x-ratelimit-remaining: 0`
    识别为主速率限制、不重试。
  - **`.yxpkg` 包格式**（4b）：tar.gz + `SHA256SUMS`
    清单（coreutils 双空格格式），打包确定性（条目排序、mtime/uid/gid 归零）；解包强制校验（清单缺失/篡改/清单外文件/路径逃逸/解压总量超限一律报错）；内容总量 20
    MiB 上限（决议 7）。排除项取黑名单（`.git`/`.yaoxiang`/`target`/`node_modules`/`*.yxpkg`
    等）而非白名单——`[exports]` 允许把 src/ 外的文件纳入导出面，白名单会静默漏掉。
  - **`publish`**（4c）：裸 `publish` 报错指路（Registry 后置）；`--dry-run`
    完成「校验（description 必填）→ 打包 → SHA-256」；`--github` 继而查重 Release
    → 校验 tag 已存在（Cargo 同款语义：打 tag 是用户的事）→ 创建 Release → 上传资产。目标仓库取
    `[package].repository`，回退 `git remote origin`；认证读
    `$YX_GITHUB_TOKEN`（credentials.toml 随官方 Registry 落地）。HTTP 栈为 reqwest（rustls）+ 包管理自有 tokio
    current_thread 运行时（`package::runtime::drive`），`futures` 依赖随之移除。
  - 发布前测试运行（014a 校验清单第 3 步）随 Phase 5 接线（03929ffa）。
- Phase 5 落地说明（2026-09-30，feat/rfc014）：
  - **安装决策树接线**（b6a5b98f 前后多个提交）：`install/update` 下载依赖后对有
    `[build]`/`[binaries]` 的包走 `build::run_install_build`——预编译优先（整包 SHA-256 + 安全解包）→
    headers（026b 前明确报错）→ 策略执行（cargo 真实现 / cmake 待实现 /
    custom 信任门）。无构建声明的包零成本直过。
  - **cargo 策略**：`[build.cargo]` 拼命令 + 平台覆盖合并；scratch 经 `CARGO_TARGET_DIR` 隔离到
    `.yaoxiang/build/`，FFI 产物复制进 vendor
    `build/native/<triple>/`；vendor 完整性语义明确为源码树完整性（`build/` 不入校验和）。
  - **信任门**（014b 决议 1）：信任记录在用户配置 `[trust] build-scripts`；`--trust`
    放行即持久化；非交互环境默认拒绝。
  - publish 发布前测试默认运行（RFC-036 发现机制），`--no-test` 跳过。
  - cmake 执行与 yx-bindgen 生成器（RFC-026b）待后续；其余详见 014b 落地说明。

- 全局缓存先覆盖 **git 渠道**（`cache/git/<url>-<tag|rev|commit>/`，分支经 `ls-remote`
  解析 commit 入缓存并写指针文件供离线回退）；`cache/registry/`、`cache/binaries/`
  为目录预留。vendor 副本剔除
  `.git`，目录名以依赖 manifest 探测到的真实版本命名（vendor/lock/清理三者同源）。
- `semver` 与 `sha2` crate 按依赖表替换手写实现；`is_compatible` 由 10 万次枚举改为区间交集判定。
- CLI 新增 `outdated` / `clean` / `cache clean`，并给 `add` 加上 `--git` / `--path`
  显式来源（即上述约束的落地）。`clean` 除 `.yaoxiang/build/`
  外同时裁剪 vendor 中不被 lock 引用的残留包。
- 缓存 `[cache] dir` 配置并入既有 `~/.config/yaoxiang/config.toml` 用户配置体系（RFC 草拟时的
  `~/.yaoxiang/config.toml` 未曾存在），缓存数据默认位置仍为 `~/.yaoxiang/cache`。

### 依赖关系

- 无前置依赖
- 需与 `ModuleGraph`（`middle/passes/module/`）集成

### 风险

| 风险             | 缓解措施                     |
| ---------------- | ---------------------------- |
| 依赖解析算法复杂 | 先实现简单版本，后加冲突检测 |
| Git 下载不稳定   | 重试和缓存机制               |
| 性能问题         | 惰性加载、增量解析           |

## 开放问题

- [x] `dev-dependencies` 条件编译语法？→ 由 RFC-014b 构建系统统一处理
- [x] 完整性校验算法（SHA-256 / BLAKE3）？→ SHA-256
- [x] 包命名规范（是否支持 namespace，如 `@org/pkg`）？→ 初期扁平包名，不支持 namespace；`@org/pkg`
      预留（2026-09-15 决议）
- [x] Registry API 版本化策略？→ URL 路径
      `/api/v1/` + 响应头携带协议版本，破坏性变更升 v2 并存（2026-09-15 决议，见 RFC-014a）
- [ ] `excludes` 排除特定文件不下载？

---

## 依赖项（Cargo.toml 需新增）

| 用途        | crate            | 说明                     |
| ----------- | ---------------- | ------------------------ |
| 语义化版本  | `semver`         | 替换手写解析器           |
| HTTP 客户端 | `reqwest`        | Registry 通信（Phase 4） |
| SHA-256     | `sha2`           | 完整性校验               |
| 压缩        | `flate2` + `tar` | 包格式处理               |

---

## 参考文献

- [Cargo Dependency Resolution](https://doc.rust-lang.org/cargo/)
- [Go Modules](https://go.dev/ref/mod)
- [PEP 440: Version Identification](https://peps.python.org/pep-0440/)
