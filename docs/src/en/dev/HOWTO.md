# Implementer Handbook (HOWTO)

> **This page is the single entry point for all changes; it is not the rules themselves.** The sole
> authority for the rules is:
>
> - To change code → [coding-rules.md](coding-rules.md) (the three prohibitions + D0–D4, the precise
>   rules) and [RFC-039](../rfc/accepted/039-compiler-architecture.md) and the supporting
>   `architecture/` documents
> - To change documentation → [docs-rules.md](docs-rules.md) (Diátaxis classification rules +
>   wiki-style language)
>
> This page does only two things: **mandatory self-check before starting work** and **determining
> whether a change is a “patch-style fix.”** If this page conflicts with the rules themselves, the
> rules themselves prevail.

## Step 0: Determine What You Are Changing

| Your change                    | Which section to read | Rules                              | Validation before commit  |
| ------------------------------ | --------------------- | ---------------------------------- | ------------------------- |
| Change code (`src/`, `tests/`) | Section 1             | [coding-rules.md](coding-rules.md) | See the end of Section 1  |
| Change documentation (`docs/`) | Section 2             | [docs-rules.md](docs-rules.md)     | See the end of Section 2  |
| Change both                    | Read both sections    | Follow both sets of rules          | Run both sets of commands |

Note: Code changes often require documentation changes—error-code tables, CLI arguments, and
user-visible behavior are all asserted in the documentation. Passing Section 1's acceptance criteria
does not mean you are done. First answer: “Where is this behavior described, and does it need to be
updated accordingly?”

## 1. Changing Code

### Which Layer Does Your Change Belong To?

First read the four-layer model and the contracts for each layer in
[RFC-039](../rfc/accepted/039-compiler-architecture.md), then use
[03](architecture/03-ir-and-criteria.md) to determine which C1–C6 level the change belongs to. For a
cross-layer change or a change to an external contract, first establish the decision basis. If you
cannot articulate the basis, stop and fill it in.

### Pre-Work Self-Check (Complete Every Item Before Writing Code)

- [ ] I have read the architecture documentation and the original RFC decision corresponding to this
      change, not merely the task title
- [ ] I have read the **actual context** of the code being changed (I opened the file rather than
      imagining it from the task description)
- [ ] I know this task's acceptance-criterion level (C1 zero-diff / C2 diagnostic suite / C3
      diagnostic codes / C4 behavioral equivalence / C5 AST+diagnostics+behavior / C6 pure deletion)
- [ ] I have identified the **error category (A–F, according to the routing criteria in
      03-ir-and-criteria)**. Categories A/B/C (old behavior **did not succeed**—crash/stack
      overflow, silent failure, silent mismatch, or silently giving the wrong answer) may be fixed
      as part of a refactoring, but they must **go red before going green** and must not change the
      externally observable behavior of programs that previously succeeded. Categories D/E/F
      (user-visible semantics / external-contract table / RFC-level design) require a user decision
      first (see the criteria in
      [03 §Semantic-Correction Routing](architecture/03-ir-and-criteria.md))
- [ ] I have run **D0**: Does this change touch any table (error code/opcode/type/stage)? Which
      module is the authoritative source?—If you cannot name the module, you have not checked
- [ ] I have run **D1/D2**: Can a newly added type/enum/constant table be expressed using existing
      concepts + parameters? Is it semantically identical to an existing concept? (When the
      semantics are identical, do not bridge the difference with an import alias)
- [ ] I have run **D4**: Does the new code belong to an **existing responsibility category** in the
      target module? (See the directory-responsibility table in
      [01-architecture.md](architecture/01-architecture.md) for the authoritative definitions)
- [ ] I have run the **trade-off criterion**: Are my (or the proposal author's) reasons for
      rejection based solely on **correctness** and **readability**? Rejecting a proposal because it
      has a “large change footprint / requires a new mechanism / is expensive” constitutes an
      invalid rejection, and review will send it back (Part 2 of coding-rules); any trade-off
      requiring a user decision must provide all four items specified in the repository-root
      `AGENTS.md`
- [ ] Is my new mechanism of the “register-consume” type (one party registers data and another
      consumes it)? If so, have the producer's and consumer's **directly driven** end-to-end tests
      been delivered in the same batch? A consumer test that manually constructs registered data is
      a silent channel, and review will send it back (Part 6 of coding-rules; for a precedent, see
      LSP capability routing in [01-architecture](architecture/01-architecture.md))
- [ ] If this task involves writing or changing tests: I have read
      [test-specification.md](test-specification.md)—the `test_<what>_<scenario>` naming prefix, AAA
      three-part comments for blocks longer than five lines, assertions with custom messages, enum
      matching via `assert!(matches!(...))`, no `use super::*`, and no inline `mod tests {}`
- [ ] If my change affects IR or corpus execution behavior (frontend/ir_gen/std/corpus `.yx`): I
      plan to update the IR snapshot and corpus differential baseline **in the same commit** (see
      the common-commands section of AGENTS.md), and manually review both diffs—parallel stream #385
      once missed a snapshot update and was blocked by the gate (precedent: dabdfd96)
- [ ] If the change falls into categories A/B/C under the routing criteria in 03-ir-and-criteria, I
      have confirmed that the red criterion already exists and currently fails
- [ ] I have not prepared to “delete failing tests” or “relax the criteria” merely to pass
      acceptance—**if that is impossible, it is an implementation defect; report it truthfully
      rather than weakening the criteria** (there is no C5′)
- [ ] I have asked myself where this behavior is described in the documentation and whether this
      change requires a corresponding documentation update (change → Section 2)

### Is This a “Patch-Style Fix”? (D3—Stop When Any Condition Is Hit)

```
1) 同一行为需要在 ≥2 处复制？        → 是 → ⛔ 必须提到共享层，禁止复制
2) 需要新增"第 6 个入口/接线点"？    → 是 → ⛔ 禁止手工接线，改为登记进阶段表
3) 一次修改要同步改 ≥3 处同义映射？  → 是 → ⛔ 这是架构变更，停工，走设计文档流程
4) 以上皆否                          → 允许局部补丁，但必须附带回归测试
```

**Rule 3 is the reason this handbook exists.**

Changing “≥3 synonymous mappings” means you are maintaining a parallel source of truth—the correct
action is to eliminate the parallelism, not add another instance.

### Several Hard Rules That Are Easy to Violate

- **Never change code you have not inspected**: If you have not opened the file or grepped for its
  references, you may not modify it. Line numbers are based on the repository's current state; line
  numbers in documentation drift.
- **Leave no deferred implementation**: Core functionality must not contain `todo!()` /
  `Vec::new() // Not implemented yet` / “a separate issue will be fixed later.” If you find one, fix
  it; do not introduce new ones. The two genuine losses of `upvalue_count` and `globals` in `.42`
  must be persisted; `exception_handlers` is a dead field and must not be persisted.
- **Verification items must be checked line by line**: When a task is marked “must be verified line
  by line; equivalence must not be assumed,” write your verification conclusion in the PR
  description.
- **Deleting tests to get a green build = a violation**: The number of tests after the commit must
  not be lower than before it.
- **Do not manually check mechanical issues already covered by tools**: fmt / clippy / `build.rs`
  gates / `scripts/ci/check-*.py`. Review should focus only on what machines cannot check
  (responsibility classification, D3).

### What If You Get Stuck?

| Situation                                        | Correct action                                                                                                                                                    | Wrong action                                              |
| ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| The criteria cannot pass                         | Report truthfully and fix the implementation; if you suspect the criteria are wrong, return to [03](architecture/03-ir-and-criteria.md) and propose changing them | Add a whitelist or exemption for the criteria             |
| A design premise proves invalid                  | Return to [RFC-039](../rfc/accepted/039-compiler-architecture.md) or [03](architecture/03-ir-and-criteria.md) to change the criteria and explain why              | Bypass the decision and proceed quietly                   |
| The task is larger than expected                 | Split it into independently verifiable steps, each carrying only one acceptance criterion                                                                         | Mix multiple acceptance criteria into one enormous commit |
| The documentation and code contradict each other | Trust the code first, then fix the documentation (precedent: the layer-ordering table in `layers/README.md` does not match the actual call order)                 | Write code according to incorrect documentation           |

### Pre-Commit Validation (Code Changes)

```bash
cargo fmt                                              # Format (required)
cargo clippy --all --all-features --all-targets -- -D warnings
python scripts/dev/testsuite.py run fast               # Required before commit: lib + integration targets, see below
python scripts/ci/check-test-channel.py                # Keep all four definitions consistent (this page / AGENTS.md / test-specification / pre-commit)
python scripts/dev/test-gate-census.py --check         # The inventory table matches the current tree (pre-commit runs automatically when .rs files or the inventory table change)
```

The target set for `run fast` is explicit: `--lib` (unit tests under `src/`) plus the four
integration-side targets `integration` / `formatter_integration` / `yx_runner` /
`yx_multifile_runner`; the first stage of `pre-commit` runs this command, and the second runs
`cargo test --all --quiet` to block the commit. Doctests (`cargo test --doc`) and corpus
differentials are not covered by `run fast`; CI provides that coverage. Exclusive waves that do not
fit within the budget will be listed individually at the end as “Skipped N tests,” with a fallback
path provided; nothing is silently skipped.

Before pushing, also run the CI-only gates—without them, they effectively do not exist:

```bash
python scripts/ci/check-docs-truth.py
python scripts/ci/check-boundary.py --strict
python scripts/ci/check-fanout.py --strict
python scripts/ci/check-docs-refs.py
```

**The error-code reference page is a build-time artifact and is not checked in**: when the
documentation site is built, `scripts/docs/gen-error-code-docs.py` regenerates it from the code
registry and `locales/*.json` (on both the zh and en sides), so it is no longer “regenerated and
checked in” locally. When changing a diagnostic code, change the authoritative sources—the
`define_codes!` registry and its copy. Every new code must be added to both `locales/zh.json` and
`locales/en.json`; otherwise, the generated page will display “locales has no entry” for that code.
To preview the generated result, run `node docs/gen-error-docs.js`.

## 2. Changing Documentation

### Classification: Which Directory Does This Document Belong To?

Use the decision tree in [docs-rules.md](docs-rules.md) §1 to answer. The answer must be unique
(tutorial / guide / reference / explanation / dev / rfc). **If you cannot identify a unique answer,
the document is serving two audiences—split it before making any changes.**

### Pre-Work Self-Check (Complete Every Item Before Changing Documentation)

- [ ] I used the decision tree in docs-rules §1 to determine the directory, and the answer is unique
- [ ] I grepped for similar content; no content is duplicated in ≥2 locations (if it is, merge the
      copies rather than adding a third)
- [ ] I checked `docs/glossary.json` and the existing documentation, reused established terminology,
      and did not invent a new name
- [ ] New document: its frontmatter `title` has been written; it is linked in the sidebar
      (`config.js` + `i18n/en.json`; `generateSidebar` scans files in the directory, so no manual
      link is needed)
- [ ] Moved/renamed document: all six synchronizations are complete (see “Six Synchronizations for
      Moving Documents” below)
- [ ] The language style passes docs-rules §2: active voice, declarative statements, present tense,
      consistent terminology, and no marketing language

### Six Synchronizations for Moving Documents (a Move = a URL Change; Every One Is Mandatory)

1. Move it with `git mv` (preserving file history)
2. Update site-wide links one by one by grepping for the old path (the build's dead-link check
   provides a backstop, but does not do this for you)
3. Update the sidebar and navigation: `docs/src/.vitepress/config.js` and
   `docs/src/.vitepress/i18n/en.json`
4. Move the corresponding English file in the `en/` mirror
5. Update scripts and configurations that reference the path: `scripts/`, `docs/scripts/`,
   `.github/` workflows, `AGENTS.md`, and `README.md`
6. Update the cache keys in `docs/src/.i18n-cache.json` (the keys contain file paths)

### Is This a “Patch-Style Fix”? (Documentation D3—Stop When Any Condition Is Hit)

```
1) 同一内容要改到第 2 处副本？                    → 是 → ⛔ 合并副本，只留一处
2) 要给一个目录新增第 N 个"例外说明"？           → 是 → ⛔ 这是分类问题，先调结构
3) 读者要在两个顶级目录间来回跳转才能凑齐一件事？ → 是 → ⛔ 拆分或合并，先调结构
4) 以上皆否                                        → 允许局部修改
```

### Pre-Commit Validation (Documentation Changes)

```bash
cd docs
pnpm docs:build                                # No dead links are tolerated; the build must pass
pnpm lint:md                                   # markdownlint
pnpm format:md:check                           # prettier
python ../scripts/ci/check-docs-examples.py    # Execute documentation examples for real
python ../scripts/ci/check-docs-orphan.py      # Check orphan pages and duplicate H1s
python ../scripts/ci/check-docs-truth.py       # Version injection and fact reconciliation
python ../scripts/ci/check-docs-refs.py        # Resolve referenced paths (only checked-in paths count)
```

Markdownlint cannot catch VitePress Vue compilation errors (angle-bracket placeholders are treated
as elements, producing `Element is missing end tag`), and in documentation-only commits it is
skipped with `no files to check`—**the actual build is the only criterion**. Always put placeholders
in backticks.

If you changed `rfc/`, add one more command:

```bash
python ../scripts/rfc/check_tracking.py        # RFC status consistency
```

## 3. Validation Measurements (Batch Trees)

Measurements must be performed on a **frozen revision**. Cargo's fingerprints include source
paths—**changing trees means a full rebuild, while switching revisions within the same tree is
incremental**—so use one tree per batch, consistently through the batch trees provided by
`scripts/dev/scratch.py` (`target/yx-scratch/<batch>/tree`, already covered by `.gitignore`); do not
invent your own build commands. If the working directory is a linked worktree and Cargo workspace
metadata cannot be resolved, you may create a batch tree in an independent clone, but the clone must
also be frozen to the revision being tested.

**Cleanup is mandatory at the end**: Each batch must end with `release` + `gc`, and clones, probes,
logs, and other temporary directories must be deleted. The task output must include
`scratch.py status` (no batch-tree residue). Any residue means validation is incomplete and the gate
fails.

Process: `init <batch>` creates the tree (the initial full build takes about 5 minutes / about 3 GB)
→ `use <batch> --rev <sha> --by <member> --task <id>` locks it and switches the revision →
`build <batch>` performs the unified build (fixed to `cargo build --bin yaoxiang-rs`; do not invent
commands) → take measurements → `release <batch>` unlocks it → finish with `gc` and paste the
`status` output into the task output. For parameters, see `python scripts/dev/scratch.py --help`.

- **Only one holder is allowed at a time**; the implementer does not enter this tree (they write
  code in the main repository working tree).
- Only when two people genuinely need to measure different revisions in parallel should you create a
  second tree, `<batch>-b`, and record the reason in the batch record (the cost is another full
  build).
- **The `trial` command forms** are `trial <batch> --patch <p> -- <command...>` (recommended; tokens
  after `--` are used verbatim as the command, which may contain `-`/`--` arguments) and
  `trial <batch> <command...> --patch <p>` (usable when the command does not begin with a `-`
  argument), and they are equivalent. `--patch` must appear before `--`; the command cannot be
  empty; mixing the two forms (placing commands on both sides of `--`) is rejected (exit 2).
- **After `trial`, you must run `build` before measuring**: `trial`'s mechanical restoration covers
  only source files, and the mutated-version test has already recompiled the batch-tree
  binary—without rebuilding, every subsequent measurement comes from the mutated artifact.
- Probes (`.yx`) also belong in `target/yx-scratch/<batch>/` (`target/` is ignored and does not
  enter corpus differentials); they are workspace artifacts, not documentation sources (see AGENTS
  meta-rule ①).

## References

- [coding-rules.md](coding-rules.md) — the three prohibitions, D0–D4, red lines, and review
  checklist (**the authoritative code rules**)
- [docs-rules.md](docs-rules.md) — Diátaxis classification rules and wiki-style language (**the
  authoritative documentation rules**)
- [03-ir-and-criteria.md](architecture/03-ir-and-criteria.md) — definitions of the C1–C6 criteria
- [01-architecture.md](architecture/01-architecture.md) — authoritative responsibility-category
  definitions and target directory structure
- [RFC-039](../rfc/accepted/039-compiler-architecture.md) — four-layer model, stage contracts, and
  criterion levels
