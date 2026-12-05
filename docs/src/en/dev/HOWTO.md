# Implementer's Guide (HOWTO)

> **This page is the single entry point for all changes; it is not the rules themselves.** The sole
> authority for the rules is:
>
> - Change code → [coding-rules.md](coding-rules.md) (three prohibitions + D0–D4, the precise rule
>   set), plus [RFC-039](../rfc/accepted/039-compiler-architecture.md) and the supporting documents
>   in `architecture/`
> - Change documentation → [docs-rules.md](docs-rules.md) (Diátaxis classification rules +
>   wiki-style prose style)
>
> This page does only two things: **mandatory self-checks before starting work** and **determining
> whether a fix is a "patch-style fix."** If this page conflicts with the authoritative rule set,
> the authoritative rule set prevails.

## Step 0: Decide What You Need to Change

| Your change                    | Which section to read | Authoritative rules                | Validation before commit  |
| ------------------------------ | --------------------- | ---------------------------------- | ------------------------- |
| Change code (`src/`, `tests/`) | Section I             | [coding-rules.md](coding-rules.md) | See the end of Section I  |
| Change documentation (`docs/`) | Section II            | [docs-rules.md](docs-rules.md)     | See the end of Section II |
| Change both                    | Read both sections    | Follow both rule sets              | Run both sets of commands |

Note: Code changes often require documentation updates—error-code tables, CLI options, and
user-visible behavior all have assertions in the documentation. Passing Section I's acceptance
criteria does not mean you are done. First answer: "Where is this behavior documented, and does it
need to be updated accordingly?"

## I. Changing Code

### Which Layer Your Change Belongs To

First read the four-layer model and the contracts for each layer in
[RFC-039](../rfc/accepted/039-compiler-architecture.md) and determine which layer the change belongs
to. Then use [07](architecture/07-equivalence-oracle.md) to confirm which C1–C6 level it belongs to.
For a cross-layer change or one that alters an external contract, first confirm the decision's
rationale. If you cannot write it down, stop and fill it in.

### Pre-Work Self-Check (Complete Every Item Before Writing Code)

- [ ] I have read the architecture documentation and the full RFC decision relevant to this change,
      not just the task title
- [ ] I have read the **actual context** of the code being changed (I opened the file rather than
      imagining it from the task description)
- [ ] I know the acceptance-criterion level for this task (C1 zero-diff / C2 diagnostic suite / C3
      diagnostic codes / C4 behavioral equivalence / C5 AST+diagnostics+behavior / C6 deletion only)
- [ ] I have identified the **error class (A–F, according to 07's triage criteria)**: A/B/C classes
      (the old behavior **was not a success**—crash/stack overflow, silent failure, silent mismatch,
      or silently incorrect result) may be fixed as part of the refactoring, provided the change is
      **red before green** and does not alter the externally observable behavior of programs that
      previously succeeded; D/E/F classes (user-visible semantics / external contract table /
      RFC-level design) require user adjudication first (see
      [07 §Triage Criteria for Semantic Corrections](architecture/07-equivalence-oracle.md))
- [ ] I have run **D0**: Does this change touch any table (error code/opcode/type/stage)? Which
      module is the authoritative source? — If you cannot name a module, you have not investigated
- [ ] I have run **D1/D2**: Can the newly added type/enum/constant table be expressed using existing
      concepts + parameters? Is it semantically identical to an existing concept? (For identical
      semantics, using an import alias to paper over the difference is forbidden)
- [ ] I have run **D4**: Does the new code belong to an **existing responsibility category** of the
      target module? (The authoritative definition of responsibility categories is in the directory
      responsibility table in [01-routing.md](architecture/01-routing.md))
- [ ] I have run the **trade-off criterion**: Are my (or the proposal sponsor's) reasons for
      rejecting a proposal based solely on **correctness** and **readability**? Rejecting a proposal
      because "the change scope is large / it introduces a new mechanism / it is expensive" is an
      invalid rejection, and review will send it back (Part Two of coding-rules); trade-offs
      requiring a user decision must provide all four items as specified by the repository-root
      `AGENTS.md`
- [ ] Is my new mechanism of the "register–consume" type (one party registers data and another
      consumes it)? If so, have end-to-end tests that directly exercise both the producer and
      consumer been delivered in the same batch? A consumer test that manually constructs
      registration data is a silent channel, and review will send it back (Part Six of coding-rules;
      see the LSP semantic index in [02-stage-contract §4.6](architecture/02-stage-contract.md) for
      precedent)
- [ ] If this task requires writing or changing tests: I have read
      [test-specification.md](test-specification.md)—the `test_<what>_<scenario>` naming prefix, AAA
      three-part comments for code longer than five lines, assertions with custom messages,
      `assert!(matches!(...))` for enum matching, no `use super::*`, and no inline `mod tests {}`
- [ ] If my change will alter IR or corpus execution behavior (front end/ir_gen/std/corpus `.yx`): I
      plan to update the IR snapshots and corpus differential baseline **in the same commit**
      (commands are in the common-commands section of AGENTS.md), and manually review both diffs—the
      parallel stream #385 once failed to synchronize the snapshot and was caught by the gate
      (precedent: dabdfd96)
- [ ] If my change falls into the A/B/C classes according to 07's triage criteria, I have confirmed
      that the red criterion already exists and is currently red
- [ ] I have not prepared to "delete failing tests" or "relax the criteria" merely to pass
      acceptance—being unable to do so is an implementation defect that must be reported honestly,
      not a reason to relax the criteria (there is no C5′)
- [ ] I have asked myself: Where is this behavior documented, and should this change update the
      documentation accordingly (change → Section II)

### Is This a "Patch-Style Fix" (D3; Stop on the First Match)

```
1) 同一行为需要在 ≥2 处复制？        → 是 → ⛔ 必须提到共享层，禁止复制
2) 需要新增"第 6 个入口/接线点"？    → 是 → ⛔ 禁止手工接线，改为登记进阶段表
3) 一次修改要同步改 ≥3 处同义映射？  → 是 → ⛔ 这是架构变更，停工，走设计文档流程
4) 以上皆否                          → 允许局部补丁，但必须附带回归测试
```

**Rule 3 is the reason this guide exists.** Changing ≥3 synonymous mappings means you are
maintaining a parallel source of truth—the correct action is to eliminate the parallel version, not
add another one.

### Several Hard Rules That Are Easy to Violate

- **If you have not looked at the code, do not change it**: If you have not opened the file or
  grepped for its references, you may not touch it. Line numbers reflect the repository's current
  state; line numbers in documentation will drift.
- **Do not leave implementation debris**: Core functionality must not contain `todo!()` /
  `Vec::new() // Not implemented yet` / "a separate issue to fix later." If you find any, fix it; do
  not introduce new debris. The two genuine omissions in `.42`—`upvalue_count` and `globals`—must be
  persisted; `exception_handlers` is a dead field and must not be persisted.
- **Verification items must be checked line by line**: If a task says "must be verified line by
  line; equivalence must not be assumed," write your verification conclusion in the PR description.
- **Deleting tests to get a green build is a violation**: The number of tests after the commit must
  not be lower than before it.
- **Do not manually check mechanical issues already covered by tools**: fmt / clippy / `build.rs`
  gates / `scripts/ci/check-*.py`. Reviewers should focus only on what machines cannot check
  (responsibility classification, D3).

### What to Do When You Are Stuck

| Situation                           | Correct action                                                                                                                                                        | Wrong action                                                        |
| ----------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| The criteria will not go green      | Report honestly and fix the implementation; if you suspect the criteria are wrong, return to [07](architecture/07-equivalence-oracle.md) and propose a change to them | Add a whitelist or exemption to the criteria                        |
| A design assumption does not hold   | Return to [RFC-039](../rfc/accepted/039-compiler-architecture.md) or [07](architecture/07-equivalence-oracle.md) to revise the criteria and explain why               | Quietly proceed around the decision                                 |
| The task is larger than expected    | Split it into independently verifiable small steps, with only one criterion per step                                                                                  | Create one oversized commit that mixes multiple acceptance criteria |
| The documentation and code conflict | Trust the code first, then fix the documentation (precedent: the layer-order table in `layers/README.md` does not match the actual call order)                        | Write code according to incorrect documentation                     |

### Pre-Commit Validation (Code Changes)

```bash
cargo fmt                                              # Format (required)
cargo clippy --all --all-features --all-targets -- -D warnings
python scripts/dev/testsuite.py run fast               # Required before committing: lib + integration targets, see below
python scripts/ci/check-test-channel.py                # One source of truth across four locations (this page / AGENTS.md / test-specification / pre-commit)
python scripts/dev/test-gate-census.py --check         # The census table matches the current tree (pre-commit runs automatically when .rs / the census table changes)
```

The target set for `run fast` is explicit: `--lib` (unit tests under `src/`) plus four integration
targets: `integration` / `formatter_integration` / `yx_runner` / `yx_multifile_runner`. The first
stage of `pre-commit` runs exactly this command; the second runs `cargo test --all --quiet` to block
the commit. Doctests (`cargo test --doc`) and corpus differential testing are not covered by
`run fast`; CI provides the safety net. Exclusive test waves that do not fit the budget will list
each "skipped N tests" item at the end and provide a fallback path; nothing is skipped silently.

Before pushing, also run the CI-only gates—if they are not on the local checklist, they do not
exist:

```bash
python scripts/ci/check-docs-truth.py
python scripts/ci/check-boundary.py --strict
python scripts/ci/check-fanout.py --strict
python scripts/ci/check-docs-refs.py
```

**The error-code reference page is a build-time artifact and is not checked in**: When the
documentation site is built, `scripts/docs/gen-error-code-docs.py` regenerates it from the
code-table registry and `locales/*.json` on both the zh and en sides, so it is no longer regenerated
and committed locally. When changing a diagnostic code, change the authoritative source—the
`define_codes!` registry and its messages: every new code must also have an entry in both
`locales/zh.json` and `locales/en.json`; otherwise, the generated page will show "locales has no
entry" for that code. To preview the generated result, run `node docs/gen-error-docs.js`.

## II. Changing Documentation

### Classification: Which Directory This Document Belongs To

Use the decision tree in [docs-rules.md](docs-rules.md) §1 to answer; the answer must be unique
(tutorial / guide / reference / explanation / dev / rfc). **If you cannot give a unique answer, this
document serves two audiences—split it before making any changes.**

### Pre-Work Self-Check (Complete Every Item Before Changing Documentation)

- [ ] I used the docs-rules §1 decision tree to determine the directory, and the answer is unique
- [ ] I grepped for similar content; the same content does not exist in ≥2 places (if it does, merge
      it and do not add a third copy)
- [ ] I checked `docs/glossary.json` and the existing documentation, reused existing terminology,
      and did not invent a new name
- [ ] New document: the frontmatter `title` has been written, and the sidebar has been linked
      (`config.js` + `i18n/en.json`; `generateSidebar` scans files in the directory, so no manual
      linking is needed)
- [ ] Moved or renamed document: all six synchronizations have been completed (see "Six
      Synchronizations When Moving a Document" below)
- [ ] The prose style has passed docs-rules §2: active voice, declarative statements, present tense,
      consistent terminology, and no marketing language

### Six Synchronizations When Moving a Document (Moving = Changing the URL; None May Be Omitted)

1. Move it with `git mv` (to preserve the file history)
2. Site-wide links: grep for the old path and update every occurrence (the build's dead-link check
   provides a backstop, but it does not do this for you)
3. Sidebar and navigation: `docs/src/.vitepress/config.js` and `docs/src/.vitepress/i18n/en.json`
4. The `en/` mirror: move the corresponding English file in sync
5. Scripts and configurations that reference the path: `scripts/`, `docs/scripts/`, `.github/`
   workflows, `AGENTS.md`, and `README.md`
6. The cache key in `docs/src/.i18n-cache.json` (the key contains the file path)

### Is This a "Patch-Style Fix" (Documentation D3; Stop on the First Match)

```
1) 同一内容要改到第 2 处副本？                    → 是 → ⛔ 合并副本，只留一处
2) 要给一个目录新增第 N 个"例外说明"？           → 是 → ⛔ 这是分类问题，先调结构
3) 读者要在两个顶级目录间来回跳转才能凑齐一件事？ → 是 → ⛔ 拆分或合并，先调结构
4) 以上皆否                                        → 允许局部修改
```

### Pre-Commit Validation (Documentation Changes)

```bash
cd docs
pnpm docs:build                                # Zero tolerance for dead links; the build must pass
pnpm lint:md                                   # markdownlint
pnpm format:md:check                           # prettier
python ../scripts/ci/check-docs-examples.py    # Execute documentation examples for real
python ../scripts/ci/check-docs-orphan.py      # Orphan pages and duplicate H1s
python ../scripts/ci/check-docs-truth.py       # Version injection and fact reconciliation
python ../scripts/ci/check-docs-refs.py        # Referenced paths must resolve (only repository paths count)
```

markdownlint cannot catch VitePress Vue compilation errors (angle-bracket placeholders are treated
as elements and produce `Element is missing end tag`), and in a docs-only commit it is skipped with
`no files to check`—**a real build is the only criterion**. Always put placeholders in backticks.

If you changed anything under `rfc/`, add one more command:

```bash
python ../scripts/rfc/check_tracking.py        # RFC status consistency
```

## III. Verification Measurements (Batch Trees)

Measurements must be performed on a **frozen revision**. Cargo's fingerprints include source
paths—**switching trees = a full rebuild; switching revisions within the same tree = an incremental
build**—so each batch gets one tree, always created at the fixed location
`target/yx-scratch/<batch>/tree` inside the repository (already ignored by `.gitignore`). Do not
directly use `git worktree add` / `git clone` / create a directory outside the repository.

Process: `init <batch>` creates the tree (the first full build takes about 5 minutes / about 3 GB) →
`use <batch> --rev <sha> --by <member> --task <id>` locks it and switches the revision →
`build <batch>` performs the unified build (the fixed command is `cargo build --bin yaoxiang-rs`; do
not invent your own) → measure → `release <batch>` unlocks it → close out with `gc` and paste the
`status` output into the task output. See `python scripts/dev/scratch.py --help` for the parameters.

- **Only one holder is allowed at any given time**; implementers do not work in this tree (they
  write code in the main repository working tree).
- Only when two people genuinely need to measure different revisions in parallel should you create a
  second tree, `<batch>-b`, and record the reason in the batch record (the cost is another full
  build).
- **`trial` command forms**: `trial <batch> --patch <p> -- <command...>` (recommended; the tokens
  after `--` are used verbatim as the command, and the command may contain `-`/`--` options) and
  `trial <batch> <command...> --patch <p>` (usable when the command contains no option beginning
  with `-`) are equivalent. `--patch` must appear before `--`; the command cannot be empty; mixing
  the two forms (having commands both before and after `--`) is rejected (exit 2).
- **`build` must run after `trial`, before measuring**: Trial's mechanical restoration covers only
  source files, while the mutation-test run has already rebuilt the batch-tree binary; without
  rebuilding, every subsequent measurement comes from the mutated artifact.
- Probes (`.yx`) also go in `target/yx-scratch/<batch>/` (`target/` is ignored and does not enter
  the corpus diff); they are workspace artifacts, not documentation sources (see AGENTS meta-rule
  ①).

## References

- [coding-rules.md](coding-rules.md) — Three prohibitions, D0–D4, red lines, and the review
  checklist (**the authoritative code rules**)
- [docs-rules.md](docs-rules.md) — Diátaxis classification rules and wiki-style prose style (**the
  authoritative documentation rules**)
- [07-equivalence-oracle.md](architecture/07-equivalence-oracle.md) — Definitions of the C1–C6
  acceptance criteria
- [01-routing.md](architecture/01-routing.md) — Authoritative definitions of responsibility
  categories and the target directory structure
- [RFC-039](../rfc/accepted/039-compiler-architecture.md) — The four-layer model, stage contracts,
  and criterion tiers
