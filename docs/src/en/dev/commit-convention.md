# Commit Guidelines

This document defines the Git commit conventions for the YaoXiang project, with the goal of keeping
the commit history clear, readable, and easy to understand.

---

## Table of Contents

- [Commit Format](#commit-format)
- [Commit Types](#commit-types)
- [Commit Granularity](#commit-granularity)
- [Complete Emoji Reference](#complete-emoji-reference)
- [Scope](#scope)
- [Version Management](#version-management)
- [Message Guidelines](#消息规范)
- [Language Guidelines](#language-guidelines)
- [🔖 Release Commit](#release-commit)
- [Examples](#examples)
- [Using the Commit Template](#1-set-up-the-commit-template)
- [FAQ](#faq)

---

## Commit Format {#commit-format}

**Extremely important!!!!!! Do not forget!!!** All commit messages must follow the following format:

```
:emoji代码: type(scope): 主题（中文）

[可选的主体内容]

[可选的页脚]
```

> ⚠️ **Important**: You must use an **emoji code** (such as `:sparkles:`) rather than entering emoji
> characters directly.
>
> **Chinese commit messages are recommended** to keep team communication consistent.

### Components

| Part       | Description                                            | Required |
| ---------- | ------------------------------------------------------ | -------- |
| emoji code | Emoji identifier for the commit type                   | ✅       |
| type       | Commit type                                            | ✅       |
| scope      | Area affected                                          | ✅       |
| subject    | Brief description (in Chinese, 50 characters or fewer) | ✅       |
| body       | Detailed explanation (optional)                        | ❌       |
| footer     | Breaking changes or issue closures (optional)          | ❌       |

---

## Commit Types {#commit-types}

| Emoji code              | type     | Description                                |
| ----------------------- | -------- | ------------------------------------------ |
| :sparkles:              | feat     | New feature                                |
| :bug:                   | fix      | Fix a bug                                  |
| :memo:                  | docs     | Documentation-only changes                 |
| :lipstick:              | style    | Code formatting (does not affect behavior) |
| :recycle:               | refactor | Refactor code                              |
| :zap:                   | perf     | Performance optimization                   |
| :white_check_mark:      | test     | Add or modify tests                        |
| :wrench:                | chore    | Changes to build tools or utilities        |
| :building_construction: | build    | Build system changes                       |
| :rocket:                | ci       | CI configuration changes                   |

---

## Complete Emoji Reference {#complete-emoji-reference}

The following is the complete emoji list aligned with the gitmoji project. Select the appropriate
emoji based on the commit content:

| Emoji | Emoji code                    | Commit description                      |
| :---- | :---------------------------- | :-------------------------------------- |
| 🎨    | `:art:`                       | Improve code structure/formatting       |
| ⚡️    | `:zap:` / `:racehorse:`       | Improve performance                     |
| 🔥    | `:fire:`                      | Remove code or files                    |
| 🐛    | `:bug:`                       | Fix a bug                               |
| 🚑    | `:ambulance:`                 | Important patch                         |
| ✨    | `:sparkles:`                  | Introduce a new feature                 |
| 📝    | `:memo:`                      | Write documentation                     |
| 🚀    | `:rocket:`                    | Deploy functionality                    |
| 💄    | `:lipstick:`                  | Update the UI and style files           |
| 🎉    | `:tada:`                      | Initial commit                          |
| ✅    | `:white_check_mark:`          | Add tests                               |
| 🔒    | `:lock:`                      | Fix a security issue                    |
| 🍎    | `:apple:`                     | Fix content on macOS                    |
| 🐧    | `:penguin:`                   | Fix content on Linux                    |
| 🏁    | `:checkered_flag:`            | Fix content on Windows                  |
| 🤖    | `:robot:`                     | Fix something on Android                |
| 🍏    | `:green_apple:`               | Solve certain issues on iOS             |
| 🔖    | `:bookmark:`                  | Release/version tag                     |
| 🚨    | `:rotating_light:`            | Remove linter warnings                  |
| 🚧    | `:construction:`              | Work in progress                        |
| 💚    | `:green_heart:`               | Fix CI build issues                     |
| ⬇️    | `:arrow_down:`                | Downgrade dependencies                  |
| ⬆️    | `:arrow_up:`                  | Upgrade dependencies                    |
| 📌    | `:pushpin:`                   | Pin dependencies to a specific version  |
| 👷    | `:construction_worker:`       | Add a CI build system                   |
| 📈    | `:chart_with_upwards_trend:`  | Add analytics or tracking code          |
| ♻️    | `:recycle:`                   | Refactor code                           |
| 🔨    | `:hammer:`                    | Major refactoring                       |
| ➖    | `:heavy_minus_sign:`          | Remove a dependency                     |
| 🐳    | `:whale:`                     | Docker-related work                     |
| ➕    | `:heavy_plus_sign:`           | Add a dependency                        |
| 🔧    | `:wrench:`                    | Modify configuration files              |
| 🌐    | `:globe_with_meridians:`      | Internationalization and localization   |
| ✏️    | `:pencil2:`                   | Fix a typo                              |
| 💩    | `:hankey:`                    | Write bad code that needs improvement   |
| ⏪️    | `:rewind:`                    | Revert changes                          |
| 🔀    | `:twisted_rightwards_arrows:` | Merge branches                          |
| 📦    | `:package:`                   | Update compiled files or packages       |
| 👽    | `:alien:`                     | Update code due to external API changes |
| 🚚    | `:truck:`                     | Move or rename files                    |
| 📄    | `:page_facing_up:`            | Add or update the license               |
| 💥    | `:boom:`                      | Introduce breaking changes              |
| 🍱    | `:bento:`                     | Add or update assets                    |
| 👌    | `:ok_hand:`                   | Update code due to code review changes  |
| ♿️    | `:wheelchair:`                | Improve accessibility                   |
| 💡    | `:bulb:`                      | Document source code                    |
| 🍻    | `:beers:`                     | Write code drunk                        |
| 💬    | `:speech_balloon:`            | Update text and literals                |
| 🗃️    | `:card_file_box:`             | Make database-related changes           |
| 🔊    | `:loud_sound:`                | Add logs                                |
| 🔇    | `:mute:`                      | Remove logs                             |
| 👥    | `:busts_in_silhouette:`       | Add contributors                        |
| 🚸    | `:children_crossing:`         | Improve user experience/usability       |
| 🏗️    | `:building_construction:`     | Make architectural changes              |
| 📱    | `:iphone:`                    | Work on responsive design               |
| 🤡    | `:clown_face:`                | Mock things                             |
| 🥚    | `:egg:`                       | Add an Easter egg                       |
| 🙈    | `:see_no_evil:`               | Add or update the .gitignore file       |
| 📸    | `:camera_flash:`              | Add or update snapshots                 |

---

## Commit Granularity {#commit-granularity}

One commit = one understandable reason + one independently revertible unit.

- **No bookkeeping-only commits**: Changes carrying no substantive information—such as only checking
  boxes, incrementing or decrementing numbers or counts, or fixing typos—should be folded into the
  adjacent feature commit or wrap-up commit rather than submitted separately.
- **Substantive documentation follows the work**: Corrections to RFCs / specifications / contract
  descriptions should be committed together with their corresponding code changes.
- **Generated artifacts follow the code**: Documentation regenerated by generators should be folded
  into the feature commit to which it belongs; documentation tables reconciled against multiple
  sources by the gate must be committed together with their corresponding code. **Exception**: The
  error-code reference page is a build-time artifact and is not committed to the repository (see
  [HOWTO](HOWTO.md) “Pre-release Validation”); therefore, a commit that changes diagnostic codes
  does not include the generated page.
- **Wrap-up documentation is committed last**: Task status, records, and registry pointers are
  bundled into the final commit for that push; do not create a separate commit just for one
  registration.
- **Make each commit self-contained**: In the body, explain what changed, why, the criteria, and the
  measured gate metrics. Task IDs in historical commits and code comments (such as `（7b.4）`) serve
  as traceability keys; use `git log --grep '<任务号>'` to locate them. The plan table itself is not
  included in the repository documentation.
- **Obtain commit IDs after pushing**: `pull --rebase` rewrites local hashes, so a commit referenced
  in documentation must come from the remote after the push. Therefore, the wrap-up entry is written
  only after the implementation commit has been pushed; the wrap-up commit itself does not contain a
  commit ID.

### Commit Window

`pre-commit` stashes all unstaged changes before running the hooks and restores them when it
finishes (logs `Stashing unstaged files to …` / `Restored changes from …`). While a commit is in
progress, others reading the working tree may see the false impression that “only staged files
remain”; during this period, measure only against the frozen SHA and do not inspect the working
tree. After each commit is complete, use `git status` to verify that the remaining changes are
intact.

---

## Scope {#scope}

Scopes are based on the repository directory structure, and **the following defined scopes must be
used**:

### Top-Level Modules

| Scope       | Corresponding Directory              | Description                                                                                   |
| ----------- | ------------------------------------ | --------------------------------------------------------------------------------------------- |
| `frontend`  | `src/frontend/`                      | Front end: lexical analysis, syntax parsing, type checking                                    |
| `middle`    | `src/middle/`                        | Middle layer: IR, optimization, monomorphization                                              |
| `backends`  | `src/backends/`                      | Backends: interpreter, runtime, REPL                                                          |
| `std`       | `src/std/`                           | Standard library                                                                              |
| `formatter` | `src/formatter/`                     | Code formatter                                                                                |
| `lsp`       | `src/lsp/`                           | Language Server Protocol                                                                      |
| `package`   | `src/package/`                       | Package manager                                                                               |
| `util`      | `src/util/`                          | Utility library: diagnostics, caching, i18n                                                   |
| `proof`     | `src/frontend/core/typecheck/proof/` | Proof and verification support (promoted to a top-level domain in the final state of RFC-039) |
| `driver`    | `src/driver/`                        | L1 orchestration layer: unified Driver and stage contracts (established in RFC-039 P4)        |

### Front-End Submodules

| Scope       | Corresponding Directory        | Description             |
| ----------- | ------------------------------ | ----------------------- |
| `parser`    | `src/frontend/core/parser/`    | Syntax parser           |
| `lexer`     | `src/frontend/core/lexer/`     | Lexical analyzer        |
| `typecheck` | `src/frontend/core/typecheck/` | Type checker            |
| `types`     | `src/frontend/core/types/`     | Type system definitions |

### Middle-Layer Submodules

| Scope          | Corresponding Directory       | Description                                                                        |
| -------------- | ----------------------------- | ---------------------------------------------------------------------------------- |
| `codegen`      | `src/middle/passes/codegen/`  | Code generation (bytecode)                                                         |
| `monomorphize` | `src/middle/passes/mono/`     | Monomorphization processing (the directory rename follows the RFC-039 P6 decision) |
| `lifetime`     | `src/middle/passes/lifetime/` | Lifetime analysis                                                                  |

### Backend Submodules

| Scope     | Corresponding Directory | Description                   |
| --------- | ----------------------- | ----------------------------- |
| `repl`    | `src/repl/`             | Interactive REPL command line |
| `runtime` | `src/backends/runtime/` | Runtime execution engine      |

### Documentation Scopes

| Scope    | Description                                           |
| -------- | ----------------------------------------------------- |
| `docs`   | General documentation updates                         |
| `design` | Language design specifications (docs/src/dev/design/) |
| `plan`   | Implementation plan documents                         |
| `rfc`    | RFC documents (docs/src/rfc/)                         |

### Other Scopes

| Scope      | Description                                                      |
| ---------- | ---------------------------------------------------------------- |
| `build`    | Build system and Cargo configuration                             |
| `ci`       | CI/CD configuration (GitHub Actions)                             |
| `test`     | Test-related changes                                             |
| `release`  | Release-related changes                                          |
| `meta`     | Project meta-configuration (.claude, .gitignore, etc.)           |
| `deps`     | Dependency upgrades (following the dependabot naming convention) |
| `examples` | Examples directory `examples/`                                   |
| `vscode`   | VS Code extension `vscode-extension/`                            |
| `benches`  | Benchmarks `benches/`                                            |

---

## Message Guidelines

### Version Management {#version-management}

The version number is defined in the `version` field of `Cargo.toml` in the project root:

```toml
[package]
version = "0.7.2"
```

Semantic versioning `MAJOR.MINOR.PATCH` is used:

| Version type | Description                                | Example       |
| ------------ | ------------------------------------------ | ------------- |
| **major**    | Major update with incompatible API changes | 0.7.2 → 1.0.0 |
| **minor**    | New features, backward compatible          | 0.7.2 → 0.8.0 |
| **patch**    | Bug fixes, backward compatible             | 0.7.2 → 0.7.3 |

> ⚠️ When releasing, **update the version number in `Cargo.toml` on the dev branch**, then merge it
> into main through a PR; CI will automatically create the tag and Release. **Do not push the tag
> manually**, otherwise CI will skip the release process.

---

## CI Release Process

Releases are completed automatically by GitHub Actions (`dist-release.yml`) using the following
process:

```
1. 在 dev 分支上更新 Cargo.toml 的 version 字段
2. cargo build 更新 Cargo.lock
3. 按发版格式 commit（见下方 🔖 发版提交）
   - commit message 必须包含自上次发版以来的所有变更（即 PR 的完整内容）
4. 从 dev 创建 PR 到 main
5. 合并 PR 到 main
6. gate job 自动检测：
   - 读取 Cargo.toml 版本号 → "v{version}"
   - 检查该 tag 是否已存在
   - 不存在 → 触发完整 release 流程
   - 已存在 → 跳过（不会重复发布）
7. 门禁：安全审计 + fmt/clippy/单测/doc test 全过
8. 全过之后：创建并推送 tag
9. tag 后构建与发布：
   - cargo-dist 跨平台构建（Linux/Windows/macOS 五平台）+ 重组包（bin/ + lib/）+ wasm + Inno 向导
   - 发布 GitHub Release（body 由 generate-commit-list.ts 生成）；apt 仓库另发 GitHub Pages
```

### Key Rules

| Rule                                                   | Description                                                                                                                                                                                        |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Do not push tags manually**                          | Releases rely only on the gate decision after pushing to main; a manually pushed tag will not trigger a release. To publish again, use workflow_dispatch in `dist-release.yml` to specify the tag. |
| **Bump the version on dev**                            | The release commit is completed on dev and merged into main through a PR.                                                                                                                          |
| **The release commit contains the complete changelog** | The commit message must contain all changes in this release because it is the source of the PR description.                                                                                        |
| **Do not merge main back into dev**                    | After the PR is merged, dev syncs automatically; no reverse merge is needed.                                                                                                                       |

---

## Message Guidelines

### Language Guidelines {#language-guidelines}

**Chinese commit messages are recommended** to keep team communication consistent.

- Use Chinese in the Subject, keeping it concise and clear
- The Body may provide a detailed explanation in Chinese
- English may be retained for special technical terms

### Subject (Summary)

- Use Chinese, keeping it concise and clear
- No more than 50 characters
- Do not end with a period

### Body

- Explain in detail why and how the change was made
- No more than 72 characters per line
- Use - or * to list points

### Footer

- **Breaking changes**: Begin with `BREAKING CHANGE:`
- **Close an Issue**: Use `关闭 #123` or `修复 #456`

---

## Examples {#examples}

### ✨ feat - New Feature

```
:sparkles: feat(parser): 添加闭包语法解析支持

实现闭包表达式解析：
- 支持 |args| body 简写语法
- 支持 move 语义捕获
- 添加闭包类型推断

关闭 #42
```

### 🐛 fix - Bug Fix

```
:bug: fix(repl): 修复多行输入时补全器失效的问题

SessionREPL 在多行模式下未正确注册补全器，
导致 Tab 补全无法触发。

修复 #128
```

### 📝 docs - Documentation Update

```
:memo: docs(design): 更新所有权模型与类型系统规范

同步 RFC-009 和 RFC-011 的最新设计变更。
```

### ♻️ refactor - Refactoring

```
:recycle: refactor(typecheck): 分离原语值类型与 Dup 浅拷贝语义

将 MonoType 中的值类型和拷贝语义解耦，
消除 match 分支中的特殊情况。
```

### ⚡️ perf - Performance Optimization

```
:zap: perf(types): 优化 const generic 求值性能

为递归求值添加深度限制（默认 128），
避免恶意构造的类型表达式导致栈溢出。
```

### ✅ test - Tests

```
:white_check_mark: test(typecheck): 补充 scope VarInfo 可变性测试

覆盖场景：
- 不可变绑定的只读访问
- mut 绑定的可变性追踪
- 跨作用域的可变性传播
```

### 🔧 chore - Miscellaneous

```
:wrench: chore(build): bump rand, hashbrown, tempfile, ron, clap

升级 6 个生产依赖至最新稳定版本。
```

### 🚀 ci - CI Configuration

```
:rocket: ci: 修复 nightly 构建 Rust 版本过低的问题

将 RUST_TOOLCHAIN 从 1.91.0 更新至 1.96.0，
匹配 Cargo.toml 中的 rust-version 要求。
```

### 💄 style - Formatting Adjustments

```
:lipstick: style(frontend): 应用 cargo fmt 格式化

统一函数签名的换行风格。
```

---

---

## 🔖 Release Commit {#release-commit}

When the current commit is a **release**, it must follow the conventions below:

### Release Commit Format

```
:bookmark: V<版本号>: <发版标题>

## 📦 版本信息

**发布日期:** YYYY-MM-DD

**版本号:** <旧版本> → <新版本>

---

## ✨ 新功能

### <功能模块>
- :sparkles: feat(<scope>): <功能描述>

---

## ♻️ 重构优化

- :recycle: refactor(<scope>): <重构描述>

---

## 🐛 Bug 修复

- :bug: fix(<scope>): <修复描述>

---

## 🔧 其他变更

- :wrench: chore: <变更描述>

---

## 📦 新增文件

- `<文件路径>` - <文件说明>

---
```

### Release Requirements

1. **Message header**: Must use the `:bookmark:` + `V<version number>` format
2. **Version number**: Must follow the semantic versioning specification
3. **Content completeness**: Must include descriptions of **all commits** since the previous release
4. **Categorize by type**: Organize entries by type, such as `feat`, `fix`, `refactor`, and `chore`

### Release Example

```

:bookmark: V0.7.2: REPL 重写与类型系统改进

## 📦 版本信息

**发布日期:** 2026-06-01

**版本号:** 0.7.1 → 0.7.2

---

## ✨ 新功能

- :sparkles: feat(typecheck): 实现泛型类型参数自动推断
- :sparkles: feat(typecheck): 添加 MonoType::Generic 结构化泛型表示
- feat: 接入 CLI REPL 命令到 SessionREPL

---

## ♻️ 重构优化

- :recycle: refactor(backends): 移除 tui_repl 模块，重写为 SessionREPL
- :recycle: refactor(typecheck): scope 变量存储引入 VarInfo 追踪可变性
- :recycle: refactor(typecheck): 分离原语值类型与 Dup 浅拷贝语义

---

## 🐛 Bug 修复

- :bug: fix(repl): 配置默认 REPL 历史记录，修复 shell evaluate_code
- :bug: fix(repl): 注册补全器并修复多行输入
- :bug: fix(repl): 移除 wrap_code 中多余的分号以保留表达式值

---

## ⚡ 性能优化

- :zap: perf(types): 为 const generic 求值添加递归深度限制

---

## 🔧 其他变更

- :wrench: chore(build): bump rand, hashbrown, tempfile, ron, clap, owo-colors
- :white_check_mark: test(typecheck): 补充 scope VarInfo 可变性测试

```

### Reference Template

For the release document format, follow the template in [`release.md`](release.md).

---

### 1. Set Up the Commit Template {#1-set-up-the-commit-template}

```bash
# Run from the project root
git config commit.template .gitmessage.txt
```

### 2. Template File

The `.gitmessage.txt` file in the project root should have the following format:

```
# emoji code type(scope): subject (Chinese)
#
# Body (optional)
#
# Footer (optional)
#
# Types: ✨feat, 🐛fix, 📝docs, 💄style, ♻️refactor, ⚡️perf, ✅test, 🔧chore, 🚀ci, 🔖release
# Scopes: frontend, parser, lexer, typecheck, types, middle, codegen,
#         monomorphize, lifetime, backends, repl, runtime, proof,
#         std, formatter, lsp, package, util, docs, design, plan, rfc,
#         build, ci, test, release, meta, deps, examples, vscode, benches
#
# Example:
# ✨ feat(db): Add bulk deletion of to-dos
# 🐛 fix(provider): Fix timer resumption in the background
#
# Release format: 🔖 V1.0.0: Release title
```

---

## FAQ {#faq}

### Q: How do I choose a commit type?

- **feat**: User-visible feature changes
- **fix**: Fixes to issues reported by users
- **docs**: README, comments, and other documentation
- **chore**: Dependency updates and configuration files
- **refactor**: Code optimizations that do not change behavior

### Q: When should I split a commit?

- Each commit should do **only one thing**
- Commit related functionality together and keep unrelated changes separate
- Follow the Atomic Commits principle

---

## References

- [Conventional Commits](https://www.conventionalcommits.org/)
- [gitmoji](https://gitmoji.carloscuesta.me/)
- [Complete Emoji List](#complete-emoji-reference)
- [release.md](release.md) - Release template

---

> 💡 **Tip**: Keep commits atomic and descriptions clear to make code review and tracing more
> efficient!
