# Implementer's Handbook (HOWTO)

> **This page is the single entry point for all changes; it is not the rules themselves.** The sole
> authority for the rules is:
>
> - Code changes → [coding-rules.md](coding-rules.md) (three prohibitions + D0–D4, the exact rules)
>   and [RFC-039](../rfc/accepted/039-compiler-architecture.md) and the supplementary documents
>   under `architecture/`
> - Documentation changes → [docs-rules.md](docs-rules.md) (Diátaxis categorization rules +
>   wiki-style writing style)
>
> This page does only two things: **mandatory pre-work self-check** and **determining whether a fix
> is "patch-style"**. If this page conflicts with the authoritative rules, the authoritative rules
> prevail.

## Step 0: Determine What You Need to Change

| Your change             | Section to read | Authoritative rules                | Pre-submission validation |
| ----------------------- | --------------- | ---------------------------------- | ------------------------- |
| Code (`src/`, `tests/`) | Section 1       | [coding-rules.md](coding-rules.md) | See the end of Section 1  |
| Documentation (`docs/`) | Section 2       | [docs-rules.md](docs-rules.md)     | See the end of Section 2  |
| Both                    | Both sections   | Follow both rulebooks              | Run both command sets     |

Note: Code changes often require synchronized documentation changes—error-code tables, CLI options,
and user-visible behavior all have assertions in the documentation. Passing Section 1's acceptance
criteria is not enough. First answer: “Where is this behavior documented, and does it need to change
too?”

## 1. Changing Code

### Which Layer Does Your Change Belong To?

First read the four-layer model and the contracts for each layer in
[RFC-039](../rfc/accepted/039-compiler-architecture.md), and determine which layer the change
belongs to. Then use [03](architecture/03-ir-and-criteria.md) to confirm which C1–C6 tier it falls
under. For cross-layer changes or changes to an external contract, first confirm the decision basis;
if you cannot state it, stop and fill it in.

### Pre-Work Self-Check (Complete Every Item Before Writing Code)

- [ ] I have read the architecture documents and original RFC resolution that apply to this change,
      not merely the task title
- [ ] I have read the **actual context** of the code being changed (I opened the file; I did not
      imagine it from the task description)
- [ ] I know this task's acceptance-criterion tier (C1 zero-diff / C2 diagnostic suite / C3
      diagnostic codes / C4 behavioral equivalence / C5 AST + diagnostics + behavior / C6 pure
      deletion)
- [ ] I have classified the **error type (A–F, according to the routing criteria in
      03-ir-and-criteria)**: A/B/C (the old behavior was **unsuccessful**—crash/stack overflow,
      silent failure, silent mismatch, or silently returning the wrong answer) may be fixed along
      the way during a refactor, but must go **red before green** and must not change the externally
      visible behavior of programs that previously succeeded; D/E/F (user-visible semantics /
      external contract tables / RFC-level design) require a user decision first (see
      [03 §Semantic-correction routing](architecture/03-ir-and-criteria.md))
- [ ] I have completed **D0**: Does this change touch any table (error codes/opcodes/types/phases)?
      Which module is the authoritative source? — If I cannot name the module, I have not
      investigated
- [ ] I have completed **D1/D2**: Can the newly added type/enum/constant table be expressed using
      existing concepts plus parameters? Is it semantically identical to an existing concept?
      (Import aliases must not be used to paper over identical semantics)
- [ ] I have completed **D4**: Does the new code belong to a **responsibility category already
      present in the target module**? (See the directory responsibility table in
      [01-architecture.md](architecture/01-architecture.md) for the authoritative definitions of
      responsibility categories)
- [ ] I have applied the **trade-off criteria**: Are the reasons for rejecting a proposal (whether
      mine or the proposer's) based solely on **correctness** and **readability**? Rejecting a
      proposal because it has a “large change surface / requires a new mechanism / is expensive” is
      invalid, and review will send it back (Part 2 of coding-rules); trade-offs requiring a user
      decision must provide all four items specified in the root `AGENTS.md`
- [ ] Is my new mechanism of the “register–consume” type (one side registers data and the other
      consumes it)? If so, were the end-to-end tests that **directly drive** both the producer and
      the consumer delivered in the same batch? A consumer test that manually constructs
      registration data creates a silent channel, and review will send it back (Part 6 of
      coding-rules; precedent: LSP capability routing in
      [01-architecture](architecture/01-architecture.md))
- [ ] If this task requires writing or changing tests, I have read
      [test-specification.md](test-specification.md)—use the `test_<what>_<scenario>` prefix; use
      three-part AAA comments for cases longer than five lines; include custom assertion messages;
      match enums with `assert!(matches!(...))`; do not use `use super::*`; do not use an inline
      `mod tests {}`
- [ ] If my change affects IR or corpus execution behavior (frontend/ir_gen/std/corpus `.yx`): I
      plan to **update the IR snapshot and corpus differential baseline in the same commit**
      (commands in the common commands section of AGENTS.md), and manually review both
      diffs—parallel stream #385 once missed a synchronized snapshot update and was blocked by the
      gate (precedent: dabdfd96)
- [ ] If the change falls under A/B/C according to the routing criteria in 03-ir-and-criteria, I
      have confirmed that the red criterion already exists and is currently red
- [ ] I have not prepared to pass acceptance by “deleting failed tests” or “relaxing the
      criteria”—**being unable to do so is an implementation defect; report it truthfully rather
      than relax the criterion** (there is no C5′)
- [ ] I have asked myself: Where is this behavior documented, and does this change require a
      synchronized documentation update (if so, proceed to Section 2)

### Is This a "Patch-Style Fix" (D3: Stop When a Trigger Is Hit)?

```
1) 同一行为需要在 ≥2 处复制？        → 是 → ⛔ 必须提到共享层，禁止复制
2) 需要新增"第 6 个入口/接线点"？    → 是 → ⛔ 禁止手工接线，改为登记进阶段表
3) 一次修改要同步改 ≥3 处同义映射？  → 是 → ⛔ 这是架构变更，停工，走设计文档流程
4) 以上皆否                          → 允许局部补丁，但必须附带回归测试
```

**Rule 3 is the reason this handbook exists.**

“Changing ≥3 synonymous mappings” means maintaining a parallel source of truth—the correct action is
to eliminate the parallelism, not add another location.

### Hard Rules That Are Easy to Violate

- **If you have not looked at the code, do not change it**: You may not touch anything unless you
  have opened the file and grepped for references. Line numbers reflect the current repository
  state; documentation line numbers drift.
- **Do not leave implementation stubs behind**: Core functionality must not contain `todo!()` /
  `Vec::new() // Not implemented yet` / “fix it in a separate issue later.” If you find one, fix it;
  do not introduce new leftovers. The two genuine omissions in `.42`—`upvalue_count` and
  `globals`—must actually be written to disk; `exception_handlers` is a dead field and must not be
  written to disk.
- **Verification items must be checked line by line**: When a task states that something “must be
  verified line by line and cannot be assumed equivalent,” write the verification conclusion in the
  PR description.
- **Deleting tests to get a green suite is a violation**: The number of tests after the commit must
  not be lower than before the commit.
- **Do not manually check mechanical issues already covered by tooling**: fmt / clippy / `build.rs`
  gate / `scripts/ci/check-*.py`. Review should focus only on what machines cannot check
  (responsibility classification, D3).

### What to Do When Blocked

| Situation                         | Correct action                                                                                                                                                    | Incorrect action                                                 |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| The criteria do not pass          | Report truthfully and fix the implementation; if you suspect the criteria are wrong, return to [03](architecture/03-ir-and-criteria.md) and propose changing them | Add a whitelist or exemption to the criteria                     |
| A design premise does not hold    | Return to [RFC-039](../rfc/accepted/039-compiler-architecture.md) or [03](architecture/03-ir-and-criteria.md), change the criteria, and explain why               | Bypass the decision and do it quietly                            |
| The task is larger than expected  | Split it into independently verifiable steps, with only one criterion per step                                                                                    | Use one oversized commit that mixes multiple acceptance criteria |
| Documentation conflicts with code | Trust the code first, then fix the documentation (precedent: the layer-order table in `layers/README.md` does not match the actual call order)                    | Write code according to the incorrect documentation              |

### Pre-Submission Validation (Code Changes)

```bash
cargo fmt                                              # Formatting (required)
cargo clippy --all --all-features --all-targets -- -D warnings
python scripts/dev/testsuite.py run fast               # Required before submission: lib + integration targets; see below
python scripts/ci/check-test-channel.py                # One source of truth for all four locations (this page / AGENTS.md / test-specification / pre-commit)
python scripts/dev/test-gate-census.py --check         # The census table matches the current tree (pre-commit runs this automatically when .rs files / the census table change)
```

The target set for `run fast` is explicit: `--lib` (`src/` unit tests) plus four integration
targets: `integration` / `formatter_integration` / `yx_runner` / `yx_multifile_runner`. The first
stage of `pre-commit` runs this command, and the second runs `cargo test --all --quiet` to block the
commit. Doctests (`cargo test --doc`) and corpus differentials are not covered by `run fast`; CI
handles them. Exclusive waves that do not fit the budget are listed individually at the end as
“Skipped N tests,” with a fallback path; nothing is skipped silently.

Before pushing, also run the CI-only gates. If a gate is not on the local checklist, it does not
exist for verification purposes:

```bash
python scripts/ci/check-docs-truth.py
python scripts/ci/check-boundary.py --strict
python scripts/ci/check-fanout.py --strict
python scripts/ci/check-docs-refs.py
```

**The error-code reference page is a build-time artifact and is not committed**: during the
documentation-site build, `scripts/docs/gen-error-code-docs.py` regenerates it from the code
registry and `locales/*.json` for both zh and en, so it is no longer “regenerated and committed”
locally. When changing a diagnostic code, change its authoritative source—the `define_codes!`
registry and wording: every new code must also have entries in both `locales/zh.json` and
`locales/en.json`; otherwise, the generated page will show “no entry in locales” for that code. To
preview the generated result, run `node docs/gen-error-docs.js`.

## 2. Changing Documentation

### Classify: Which Directory Does This Document Belong To?

Use the decision tree in [docs-rules.md](docs-rules.md) §1. The answer must be unique (tutorial /
guide / reference / explanation / dev / rfc). **If you cannot give a unique answer, this document is
serving two audiences—split it before making any changes.**

### Pre-Work Self-Check (Complete Every Item Before Changing Documentation)

- [ ] I used the docs-rules §1 decision tree to determine the directory, and the answer is unique
- [ ] I grepped for similar content; the same content is not duplicated in ≥2 places (if it is,
      merge it; do not add a third copy)
- [ ] I checked `docs/glossary.json` and the existing documentation, reused established terminology,
      and did not invent a new name
- [ ] New document: the frontmatter `title` has been written; the sidebar has been updated
      (`config.js` + `i18n/en.json`; generateSidebar scans files in the directory, so manual linking
      is unnecessary)
- [ ] Moved or renamed document: all six synchronizations are complete (see “Six Synchronizations
      for Moving a Document” below)
- [ ] The prose has passed docs-rules §2: active voice, declarative sentences, present tense,
      consistent terminology, and no marketing language

### Six Synchronizations for Moving a Document (Moving Means Changing the URL; None May Be Omitted)

1. Move the file with `git mv` (preserving file history)
2. Update site-wide links: grep for the old path and update each occurrence (the build's dead-link
   check will catch omissions, but it will not update them for you)
3. Update the sidebar and navigation: `docs/src/.vitepress/config.js` and
   `docs/src/.vitepress/i18n/en.json`
4. Mirror in en/: move the corresponding English file in sync
5. Update scripts and configuration that reference the path: `scripts/`, `docs/scripts/`, `.github/`
   workflows, `AGENTS.md`, and `README.md`
6. Update the cache key in `docs/src/.i18n-cache.json` (the key contains the file path)

### Is This a "Patch-Style Fix" (Documentation D3: Stop When a Trigger Is Hit)?

```
1) 同一内容要改到第 2 处副本？                    → 是 → ⛔ 合并副本，只留一处
2) 要给一个目录新增第 N 个"例外说明"？           → 是 → ⛔ 这是分类问题，先调结构
3) 读者要在两个顶级目录间来回跳转才能凑齐一件事？ → 是 → ⛔ 拆分或合并，先调结构
4) 以上皆否                                        → 允许局部修改
```

### Pre-Submission Validation (Documentation Changes)

```bash
cd docs
pnpm docs:build                                # Zero tolerance for dead links; the build must pass
pnpm lint:md                                   # markdownlint
pnpm format:md:check                           # prettier
python ../scripts/ci/check-docs-examples.py    # Documentation examples are actually executed
python ../scripts/ci/check-docs-orphan.py      # Orphan pages and duplicate H1s
python ../scripts/ci/check-docs-truth.py       # Version injection and fact reconciliation
python ../scripts/ci/check-docs-refs.py        # Reference paths resolve (only paths present in the repository count)
```

markdownlint cannot catch VitePress Vue compilation errors (angle-bracket placeholders are treated
as elements, producing `Element is missing end tag`), and in a documentation-only commit it is
skipped with “no files to check”—**an actual build is the only criterion**. Put every placeholder in
backticks.

If you changed anything under `rfc/`, add one more command:

```bash
python ../scripts/rfc/check_tracking.py        # RFC status consistency
```

## 3. Validation Measurement (Batch Trees)

Measurements must be performed on a **frozen revision**. Cargo fingerprints include source
paths—**switching trees means a full rebuild; switching revisions within the same tree is
incremental**—so use one tree per batch and always go through the batch-tree mechanism in
`scripts/dev/scratch.py` (`target/yx-scratch/<batch>/tree`, already covered by `.gitignore`); do not
invent build commands. If the workspace is a linked worktree and Cargo workspace metadata cannot be
resolved, you may create the batch tree in a separate clone, but the clone must also be frozen at
the revision under test.

**Cleanup is mandatory**: At the end of a batch, you must `release` + `gc`, and delete temporary
directories such as clones, probes, and logs; paste `scratch.py status` into the task output (with
no batch-tree residue). Residue means validation is incomplete, and the gate is red.

Workflow: `init <batch>` creates the tree (the first full build takes about 5 minutes / about 3 GB)
→ `use <batch> --rev <sha> --by <member> --task <id>` locks the batch and switches revisions →
`build <batch>` performs the unified build (by default, it runs `cargo build --bin yaoxiang-rs`) →
measurement → `release <batch>` unlocks the batch → close out with `gc` and paste the `status`
output into the task output. Performance measurements use `build <batch> --release`, with artifacts
under the batch tree's `target/release/`; functional validation defaults to the debug profile. Both
profiles may be built only through this entry point; do not invent commands. See the parameters with
`python scripts/dev/scratch.py --help`.

- **Only one holder is allowed at any given time**; implementers do not enter this tree because they
  write code in the main repository working tree.
- Only when two people genuinely need to measure different revisions in parallel should you create a
  second tree, `<batch>-b`, and record the reason in the batch record (cost = one more full build).
- **Command form of `trial`**: `trial <batch> --patch <p> -- <command...>` (recommended; tokens
  after `--` are used verbatim as the command, and the command may contain `-`/`--` arguments) and
  `trial <batch> <command...> --patch <p>` (available when the command contains no arguments
  beginning with `-`) are equivalent. `--patch` must appear before `--`; the command must not be
  empty; mixing the two forms (commands on both sides of `--`) is rejected (exit 2).
- **A `build` must follow `trial` before measurement**: trial's mechanical restoration covers only
  source files, and the mutation run has already rebuilt the binary in the batch tree—without a
  rebuild, every subsequent measurement comes from the mutated artifact.
- Probes (`.yx`) also belong under `target/yx-scratch/<batch>/` (`target/` is ignored and excluded
  from corpus differentials); they are workspace artifacts, not documentation sources (see meta-rule
  ① in AGENTS).

## References

- [coding-rules.md](coding-rules.md) — Three prohibitions, D0–D4, red lines, and the review
  checklist (**the authoritative code rules**)
- [docs-rules.md](docs-rules.md) — Diátaxis categorization rules and wiki-style writing style (**the
  authoritative documentation rules**)
- [03-ir-and-criteria.md](architecture/03-ir-and-criteria.md) — Definitions of the C1–C6 acceptance
  criteria
- [01-architecture.md](architecture/01-architecture.md) — Authoritative definitions of
  responsibility categories and the target directory structure
- [RFC-039](../rfc/accepted/039-compiler-architecture.md) — The four-layer model, phase contracts,
  and criterion tiers
