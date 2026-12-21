# Git Branch Maintenance Guide

> This guide defines the Git branch management strategy for the YaoXiang project, with the aim of
> ensuring orderly codebase development and efficient collaboration.

---

## 📋 Contents

- [Branch Type Conventions](#branch-type-conventions)
- [Naming Rules](#naming-rules)
- [Branch Lifecycle](#branch-lifecycle)
- [Workflow](#workflow)
- [Worktree Parallel Workbench](#worktree-parallel-workbench)
- [Branch Protection Strategy](#branch-protection-strategy)
- [Best Practices](#best-practices)
- [FAQ](#faq)

---

## 🏷️ Branch Type Conventions {#branch-type-conventions}

### Core Branches

| Branch Name | Purpose                    | Lifecycle | Protection Level    |
| ----------- | -------------------------- | --------- | ------------------- |
| `main`      | Production code            | Permanent | Strict protection   |
| `dev`       | Primary development branch | Permanent | Moderate protection |

### Feature Branches

| Prefix     | Purpose                       | Naming Example                                        | Merge Target   |
| ---------- | ----------------------------- | ----------------------------------------------------- | -------------- |
| `feature/` | New feature development       | `feature/type-inference`<br>`feature/ownership-model` | `dev`          |
| `bugfix/`  | Fix known defects             | `bugfix/memory-leak`<br>`bugfix/parser-error`         | `dev`          |
| `hotfix/`  | Urgent production issue fixes | `hotfix/security-patch`<br>`hotfix/crash-bug`         | `main` + `dev` |
| `release/` | Release preparation branch    | `release/v0.8.0`<br>`release/v1.0.0`                  | `main`         |

### Auxiliary Branches

| Prefix      | Purpose                     | Naming Example                                             | Merge Target |
| ----------- | --------------------------- | ---------------------------------------------------------- | ------------ |
| `docs/`     | Documentation updates       | `docs/api-reference`<br>`docs/tutorial-update`             | `dev`        |
| `ci/`       | CI/CD configuration changes | `ci/add-deploy-script`<br>`ci/optimize-build`              | `dev`        |
| `refactor/` | Code refactoring            | `refactor/lexer-optimization`<br>`refactor/memory-manager` | `dev`        |
| `test/`     | Test-related changes        | `test/add-integration`<br>`test/performance-bench`         | `dev`        |

---

## 📝 Naming Rules {#naming-rules}

### Basic Naming Format

```bash
# Feature branch
<type>/<short-description>

# Example
feature/add-type-inference
bugfix/fix-parser-crash
hotfix/security-vulnerability
```

### Naming Conventions

1. **Use lowercase letters**: use lowercase letters in all branch names
2. **Separate words with hyphens**: use `-` to separate words, not underscores
3. **Use descriptive names**: branch names should clearly convey their purpose
4. **Avoid special characters**: do not use spaces, periods, or other special characters
5. **Length limit**: branch names must not exceed 50 characters

### Detailed Examples

```bash
# ✅ Good naming
feature/user-authentication-system
bugfix/fix-compilation-error-on-windows
hotfix/memory-leak-in-vm
docs/update-api-documentation
refactor/optimize-lexer-performance
test/add-e2e-test-cases

# ❌ Bad naming
Feature/NewFeature  # Uses uppercase
bug_fix            # Uses underscores
hotfix/fix        # Unclear description
feature/ADD_NEW_FEATURE_WITH_LOTS_OF_DETAILS_THAT_IS_TOO_LONG  # Too long
```

---

## 🔄 Branch Lifecycle {#branch-lifecycle}

### Branch Creation

```bash
# 1. Create from the latest dev branch
git checkout dev
git pull origin dev
git checkout -b feature/your-feature-name

# 2. Push the remote branch
git push -u origin feature/your-feature-name
```

### Branch Development

```bash
# Periodically synchronize with the latest code
git checkout dev
git pull origin dev
git checkout feature/your-feature-name
git rebase dev  # or git merge dev

# Commit the code
git add .
git commit -m ":sparkles: feat(frontend): 添加类型推断功能"
git push origin feature/your-feature-name
```

### Branch Merging

```bash
# 1. Create a Pull Request
# 2. After the code review is approved
git checkout dev
git pull origin dev
git merge --no-ff feature/your-feature-name
git push origin dev

# 3. Clean up the branch
git branch -d feature/your-feature-name  # Delete locally
git push origin --delete feature/your-feature-name  # Delete remotely
```

### Branch Deletion

```bash
# Delete merged feature branches
git branch -d feature/completed-feature
git push origin --delete feature/completed-feature

# Bulk-clean merged branches
git branch --merged dev | grep feature | xargs -n 1 git branch -d
```

---

## 🚀 Workflow {#workflow}

### Feature Development Workflow

```mermaid
graph TD
    A[dev 分支] --> B[创建 feature 分支]
    B --> C[开发功能]
    C --> D[提交代码]
    D --> E[创建 PR 到 dev]
    E --> F[代码审查]
    F -->|通过| G[合并到 dev]
    F -->|拒绝| C
    G --> H[删除 feature 分支]
    G --> I[CI/CD 触发]
```

### Emergency Fix Workflow

```mermaid
graph TD
    A[main 分支] --> B[创建 hotfix 分支]
    B --> C[修复问题]
    C --> D[提交代码]
    D --> E[创建 PR 到 main + dev]
    E --> F[快速审查]
    F --> G[同时合并到 main 和 dev]
    G --> H[发布 hotfix]
    I[删除 hotfix 分支]
```

### Dependabot Security Updates (Always Target `main`; Handle as Emergency Fixes)

GitHub's Dependabot **security updates** do not read the `target-branch` setting in
`.github/dependabot.yml`: they are driven by dependency graph alerts from the **default branch**
(`main` in this repository), and all PRs target `main`. Only the weekly **version update** PRs
continue to go to `dev` as usual. This is existing GitHub behavior, not a configuration mistake
([dependabot-core#2767](https://github.com/dependabot/dependabot-core/issues/2767) still does not
support changing the target).

Therefore, security update PRs follow the process above, and both steps are required:

1. **Merge it into `main`**. Do not change the base to `dev`—alert determination is based on the
   default branch, and changing the base only leaves the alert open. Dependabot may also open
   another PR against `main` for the same alert.
2. **On the same day**, merge `main` back into `dev`:

```bash
git fetch origin
git switch dev
git merge --ff-only origin/main   # Fast-forward directly when dev has no independent commits
git push origin dev
```

If `dev` has independent commits and cannot be fast-forwarded, use `git merge origin/main` instead
(the resulting history entry is `Merge remote-tracking branch 'origin/main' into dev`).

> **Scope**: `docs/` and similar **build-time** dependencies (not included in release artifacts)
> follow the process above. **Cargo production dependencies** (runtime dependencies included in the
> binary) **are not subject to this process**: waiting for the weekly version update or the next
> release would delay the fix by more than a week. In that case, open a PR manually against `dev`;
> the fix will reach `main` with the next release.

### Release Process

```mermaid
graph TD
    A[dev 分支] --> B[创建 release 分支]
    B --> C[版本准备]
    C --> D[测试验证]
    D --> E[创建 PR 到 main]
    E --> F[最终审查]
    F --> G[合并到 main]
    G --> H[打版本标签]
    H --> I[合并回 dev]
    J[清理 release 分支]
```

---

## 🗂️ Worktree Parallel Workbench {#worktree-parallel-workbench}

> Use case: a single person needs to handle several tasks in parallel that "must be developed on
> branches" while keeping the `dev` working directory stable. By convention, designate one worktree
> as a personal parallel workbench—create it as needed, delete it when finished, and do not keep it
> permanently. An idle workbench merely consumes disk space. (This machine previously had a
> permanently resident workbench at `E:/git/YaoXiang-wt`, which was deleted on 2026-10-15 because it
> was idle and had no unmerged commits.)

### Conventions

| Item           | Value                         | Description                                                                                              |
| -------------- | ----------------------------- | -------------------------------------------------------------------------------------------------------- |
| Workbench path | `E:/git/YaoXiang-wt`          | Fixed path with no task suffix; rename it using `git worktree move`                                      |
| Parking branch | `scratch`                     | A "parking space" between tasks; exists only locally, is never pushed, and is deleted with the workbench |
| Task branch    | Follow the naming rules above | Create and switch to a fresh branch for each task in the worktree, then delete it when finished          |

> **Division of responsibility with the AGENTS.md team-orchestration convention "validation
> evidence"**: It governs the **batch validation tree** (the sole entry point
> `scripts/dev/scratch.py`, always created within the repository's **working area**, excluded by
> `.gitignore`, at `target/yx-scratch/<batch>/tree` (**not committed**; its contents must not be
> cited as documentation sources—AGENTS meta-rule ①), and prohibits members from creating
> directories outside the repository); this section describes a **human-facing parallel personal
> branch workbench**—the former supports frozen-point measurements, whereas the latter supports
> branch development. Their purposes differ, but they follow the same principle: **do not keep them
> permanently**.

### The Complete Loop for One Task

```bash
# 0. Create as needed (delete when finished)
git worktree add E:/git/YaoXiang-wt -b scratch dev

# 1. Pick up a task: switch to the task branch from the latest dev in the worktree
cd E:/git/YaoXiang-wt
git switch -c <task-branch> dev

# 2. Develop and commit (the hook chain still runs in the worktree)

# 3. Merge: do this in the [main repository], not in the worktree
cd E:/git/YaoXiang
git merge <task-branch>   # Small fixes can fast-forward directly, keeping dev's first-parent history linear

# 4. Finish: switch back to scratch → delete the merged task branch → remove the worktree
cd E:/git/YaoXiang-wt
git switch scratch
cd E:/git/YaoXiang
git branch -d <task-branch>
git worktree remove E:/git/YaoXiang-wt
git branch -d scratch
```

This loop is intended for quick individual fixes; larger changes should still follow the PR process
described above.

### Hard Constraints and Pitfalls

1. **The same branch cannot be checked out in two worktrees at the same time**. `dev` is permanently
   checked out in the main repository, so `git switch dev` in the worktree will be rejected. You can
   only create a new branch based on `dev`—which is exactly why the `scratch` parking branch is
   needed.
2. **Always merge in the main repository**. The main repository holds `dev` and is the only merge
   point; the worktree is only for development and commits on the task branch.
3. **`target/` build artifacts are not shared**. Each worktree compiles independently (this
   repository has roughly 160,000 lines of Rust, and the first full rebuild takes several minutes).
   Conversely, the build cache remains useful only during a period of branch-based work spanning
   several days; this is its main benefit. When idle, the benefit is zero, so remove it promptly.
4. **Hooks are shared and run normally**. The worktree and main repository share the same hook
   configuration, and the full hook chain runs as usual when committing (the historical worktree
   `GIT_DIR` leakage issue has been fixed); do not execute `pre-commit install` / `autoupdate` in
   the worktree.
5. **Always use absolute paths**; relative paths are prone to causing problems on Windows.
6. Common management commands: `git worktree list` / `git worktree move <old-path> <new-path>` /
   `git worktree remove <path>`.
7. **`git worktree remove` may leave directory remnants on Windows**: after a workbench with
   `node_modules` is deleted (pnpm uses junctions), the files have been cleared and the worktree has
   been unregistered from `.git/worktrees`, but the junction skeleton and empty directories remain
   (one observed case left 1,238 junctions, 0 files, and 0 bytes). The path is then an ordinary
   directory and can be cleared with `cmd /c rd /s /q <path>`. Before deleting it, confirm that
   every junction target is within that directory (inspect `.Target` for each entry returned by
   `Get-ChildItem -Recurse -Force`); otherwise, recursive deletion may penetrate into another tree.

---

## 🛡️ Branch Protection Strategy {#branch-protection-strategy}

### Main Branch Protection

**main branch**

- Direct pushes are prohibited
- Merging must be performed through a PR
- Force pushes are prohibited
- Code review is required
- Status checks must pass

**dev branch**

- Direct pushes are prohibited (for developers)
- Merging via a PR is required
- Status checks must pass
- Administrators may push directly

### Branch Permission Settings

| Branch Type | Developer    | Maintainer   | Administrator |
| ----------- | ------------ | ------------ | ------------- |
| `main`      | PR only      | PR only      | Approve PRs   |
| `dev`       | Merge via PR | Merge via PR | Direct push   |
| `feature/*` | Full access  | Full access  | Full access   |
| `hotfix/*`  | Full access  | Full access  | Full access   |

---

## ✅ Best Practices {#best-practices}

### 1. Branch Management

- **Frequent synchronization**: regularly obtain the latest code from the `dev` branch
- **Atomic commits**: each commit should contain only related changes
- **Timely cleanup**: promptly delete completed feature branches after merging
- **Clear descriptions**: branch names and commit messages should clearly convey their intent

### 2. Commit Convention

Follow the [Commit Convention](commit-convention.md):

```bash
# Format
:emoji: type(scope): 主题（中文）

# Example
:sparkles: feat(frontend): 添加类型推断功能
:bug: fix(parser): 修复解析器崩溃问题
:recycle: refactor(vm): 重构虚拟机内存管理
```

### 3. Pull Request

- **Clear description**: explain the changes and their reasons in detail
- **Link issues**: use `Closes #123` to link to the relevant Issue
- **Prompt responses**: respond to review comments promptly
- **Thorough testing**: ensure that all tests pass

### 4. Code Review

- **Functional correctness**: verify that the code works correctly
- **Code quality**: check that the code follows the conventions
- **Test coverage**: ensure that appropriate tests are included
- **Documentation updates**: check whether the documentation needs to be updated

---

## ❓ FAQ {#faq}

### Q1: How do I choose a branch type?

**Answer:**

- New feature → `feature/`
- Known defect fix → `bugfix/`
- Urgent production fix → `hotfix/`
- Documentation update → `docs/`
- Code refactoring → `refactor/`
- Test-related work → `test/`

### Q2: From which branch should a feature branch be created?

**Answer:** Always create it from the `dev` branch to ensure that the feature is based on the latest
development code:

```bash
git checkout dev
git pull origin dev
git checkout -b feature/new-feature
```

### Q3: When should a release branch be created?

**Answer:**

- When preparing to release a new version
- When new feature additions must be frozen
- When a stable version requires dedicated testing

### Q4: How should branch conflicts be handled?

**Answer:**

1. Update the target branch: `git checkout dev && git pull origin dev`
2. Switch to the feature branch: `git checkout feature/your-branch`
3. Merge and resolve conflicts: `git rebase dev` or `git merge dev`
4. Continue development after resolving the conflicts

**Do not resolve conflicts by taking one entire side**: never use `git checkout --ours` / `--theirs`
(or an equivalent method) to take an entire file from one side—this silently discards all changes
from the other side. The correct approach is a three-way merge using `git merge-file` or to resolve
each hunk individually. After resolving the conflicts, a local build and tests for the affected
areas must pass before committing. Commits described as "pure moves" are subject to the same
constraint—the criterion for a correct move is "zero semantic diff except for the path."

### Q5: How should a hotfix branch be handled?

**Answer:**

1. Create it from the `main` branch: `git checkout main && git checkout -b hotfix/urgent-fix`
2. Fix the issue and test it
3. Create PRs to both `main` and `dev` simultaneously
4. Deploy immediately after merging

### Q6: Is there a length limit for branch names?

**Answer:** It is recommended that names not exceed 50 characters to keep them concise and clear.
Git itself supports longer names, but overly long names reduce readability.

---

## 📚 Related Documentation

- [Commit Convention](commit-convention.md)
- [Test Specification](test-specification.md)

---

## 🔧 Tools and Scripts

### Bulk-Cleaning Merged Branches

```bash
# Delete local branches already merged into dev
git checkout dev
git pull origin dev
git branch --merged dev | grep -E "^(feature|bugfix|docs|refactor|test)/" | xargs -n 1 git branch -d

# Delete remote branches that have already been merged
git remote prune origin
```

### Creating a Branch Template

```bash
#!/bin/bash
# Helper script for creating feature branches

BRANCH_TYPE=$1
BRANCH_NAME=$2

if [ -z "$BRANCH_TYPE" ] || [ -z "$BRANCH_NAME" ]; then
    echo "用法: $0 <类型> <分支名>"
    echo "类型: feature, bugfix, hotfix, docs, refactor, test"
    exit 1
fi

git checkout dev
git pull origin dev
git checkout -b "$BRANCH_TYPE/$BRANCH_NAME"
git push -u origin "$BRANCH_TYPE/$BRANCH_NAME"

echo "已创建并推送分支: $BRANCH_TYPE/$BRANCH_NAME"
```

---

> 💡 **Tip**: Keep branches atomic and focused, with each branch doing only one thing, to make code
> management clearer and more efficient!

> 📞 **Support**: If you have any questions, please discuss them in GitHub Discussions.
