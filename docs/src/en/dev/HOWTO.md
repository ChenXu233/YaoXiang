# Implementer's Manual (HOWTO)

> **This page is the unified entry point for all changes; it is not the rules themselves.** The sole
> authority for the rules is:
>
> - Code changes → [coding-rules.md](coding-rules.md) (three prohibitions + D0–D4, the exact rules)
>   and [RFC-039](../rfc/accepted/039-compiler-architecture.md) plus the accompanying
>   `architecture/` documents
> - Documentation changes → [docs-rules.md](docs-rules.md) (Diátaxis classification rules +
>   wiki-style language conventions)
>
> This page does only two things: **mandatory self-checks before starting work** and **determining
> whether a change is a "patch-style fix."** If this page conflicts with the authoritative rules,
> the authoritative rules prevail.

## Step 0: Decide What You Are Changing

| Your change                     | Section to read | Authoritative rules                | Pre-submit validation     |
| ------------------------------- | --------------- | ---------------------------------- | ------------------------- |
| Code changes (`src/`, `tests/`) | Section I       | [coding-rules.md](coding-rules.md) | See the end of Section I  |
| Documentation changes (`docs/`) | Section II      | [docs-rules.md](docs-rules.md)     | See the end of Section II |
| Both                            | Read both       | Follow both rulebooks              | Run both sets of commands |

Note: Code changes often require corresponding documentation changes—error-code tables, CLI
arguments, and user-visible behavior are all asserted in the documentation. Passing Section I's
acceptance criteria does not mean you are done. First answer: "Where is this behavior documented,
and does it need to change too?"

## I. Changing Code

### Which Layer Your Change Belongs To

First read the four-layer model and the contracts for each layer in
[RFC-039](../rfc/accepted/039-compiler-architecture.md), and determine which layer the change
belongs to. Then use [07](architecture/07-equivalence-oracle.md) to confirm which C1–C6 tier it
falls into. For cross-layer changes or changes to an external contract, first establish the basis
for the decision. If you cannot articulate that basis, stop and fill in the missing rationale.

### Pre-Work Self-Check (Run Through Every Item Before Writing Code)

- [ ] I have read the architecture document and the original RFC decision relevant to this change,
      not just the task title
- [ ] I have read the **actual context** of the code being changed (I opened the file rather than
      imagining it from the task description)
- [ ] I know this task's acceptance-criterion tier (C1 zero-diff / C2 diagnostic set / C3 diagnostic
      codes / C4 behavioral equivalence / C5 AST+diagnostics+behavior / C6 deletion only)
- [ ] I have identified the **error category (A–F, according to the triage criteria in 07)**:
      Categories A/B/C (the old behavior was **unsuccessful**—crash/stack overflow, silent failure,
      silent mismatch, or silently producing the wrong answer) may be fixed opportunistically during
      refactoring, but they must **go red first, then green**, without changing the externally
      visible behavior of programs that previously succeeded. Categories D/E/F (user-visible
      semantics / external contract tables / RFC-level design) require a user decision first (see
      the criteria in
      [07 §Semantic Correction Triage Criteria](architecture/07-equivalence-oracle.md))
- [ ] I have run **D0**: Does this change touch any table (error codes/opcodes/types/phases)? Which
      module is the authoritative source? — If I cannot name the module, I have not checked
- [ ] I have run **D1/D2**: Can newly added type/enum/constant tables be expressed with existing
      concepts + parameters? Do they have the same semantics as existing concepts? (Import aliases
      must not be used to paper over identical semantics)
- [ ] I have run **D4**: Does the new code belong to an **existing responsibility category** in the
      target module? (See the directory responsibility table in
      [01-routing.md](architecture/01-routing.md) for the authoritative definitions)
- [ ] I have run the **trade-off criteria**: Is my (or the proposal author's) rejection rationale
      based only on **correctness** and **readability**? Rejecting a proposal on the grounds of
      "large change surface / requires a new mechanism / high cost" is an invalid rejection, and
      review will send it back (Part Two of coding-rules); for trade-offs requiring a user decision,
      provide all four items as specified in the repository-root `AGENTS.md`
- [ ] Is my new mechanism of the "register–consume" type (one party registers data and another
      consumes it)? If so, were the **direct-driven** end-to-end tests for the producer and consumer
      delivered in the same batch? A consumer test that manually constructs registered data is a
      silent channel, and review will send it back (Part Six of coding-rules; see the LSP semantic
      index in [02-stage-contract §4.6](architecture/02-stage-contract.md) for a precedent)
- [ ] If this task requires writing or changing tests: I have read
      [test-specification.md](test-specification.md)—the `test_<what>_<scenario>` prefix, AAA
      three-part comments longer than 5 lines, assertions with custom messages, enum matching via
      `assert!(matches!(...))`, no `use super::*`, and no inline `mod tests {}`
- [ ] If my change affects IR or corpus runtime behavior (frontend/ir_gen/std/corpus `.yx`): I plan
      to update the IR snapshots and corpus differential baselines **in the same commit** (see the
      common commands in AGENTS.md), and manually review both diffs—the parallel stream #385 once
      failed to synchronize the snapshots and was caught by the gate (precedent dabdfd96)
- [ ] If the change falls under Categories A/B/C according to the triage criteria in 07, I have
      confirmed that the failing criterion already exists and is currently failing
- [ ] I have not prepared to "delete failing tests" or "relax the criteria" just to pass
      acceptance—**being unable to do so is an implementation defect and must be reported
      truthfully; it is not grounds for relaxing the criteria** (there is no C5′)
- [ ] I have asked myself where this behavior is documented and whether the documentation must
      change with this change (if so, proceed to Section II)

### Is This a "Patch-Style Fix"? (D3: Stop When It Matches)

```
1) 同一行为需要在 ≥2 处复制？        → 是 → ⛔ 必须提到共享层，禁止复制
2) 需要新增"第 6 个入口/接线点"？    → 是 → ⛔ 禁止手工接线，改为登记进阶段表
3) 一次修改要同步改 ≥3 处同义映射？  → 是 → ⛔ 这是架构变更，停工，走设计文档流程
4) 以上皆否                          → 允许局部补丁，但必须附带回归测试
```

**Rule 3 is the reason this manual exists.** Changing ≥3 synonymous mappings means you are
maintaining a parallel source of truth—the correct action is to eliminate the parallelism, not add
another instance. Historical incidents: three sets of operator enums, five compiler entry points,
and a hand-written table of type synonyms (see the incident table in
[08](architecture/08-maintenance-mechanism.md)).

### A Few Hard Rules That Are Easy to Violate

- **Do not change code you have not inspected**: You may not modify anything whose file you have not
  opened or whose references you have not grepped. Line numbers reflect the repository's current
  state; documentation line numbers drift.
- **Do not leave deferred implementation behind**: Core functionality must not contain `todo!()` /
  `Vec::new() // Not implemented yet` / "a separate issue will fix this later." If you find one, fix
  it; do not introduce new deferred work. The two actual losses of `upvalue_count` and `globals` in
  `.42` must be persisted; `exception_handlers` is a dead field and must not be persisted.
- **Verification items must be checked line by line**: When a task says "must be verified line by
  line; do not assume equivalence," record the verification conclusions in the PR description.
- **Deleting tests to get a green build is a violation**: The number of tests after submission must
  not be lower than before submission.
- **Do not manually check mechanical issues already covered by tooling**: fmt / clippy / `build.rs`
  gates / `scripts/ci/check-*.py`. Review should focus only on what machines cannot check
  (responsibility determination, D3).

### What to Do If You Get Stuck

| Situation                           | Correct action                                                                                                                                                       | Wrong action                                                 |
| ----------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| The acceptance criteria do not pass | Report truthfully and fix the implementation; if you suspect the criteria are wrong, return to [07](architecture/07-equivalence-oracle.md) and propose changing them | Add a whitelist or exemption to the criteria                 |
| A design premise proves invalid     | Return to [RFC-039](../rfc/accepted/039-compiler-architecture.md) or [07](architecture/07-equivalence-oracle.md), change the criteria, and explain why               | Bypass the decision and do it quietly                        |
| The task is larger than expected    | Split it into independently verifiable small steps, each carrying only one acceptance criterion                                                                      | Use one oversized commit to mix multiple acceptance criteria |
| The documentation and code conflict | Trust the code first, then fix the documentation (precedent: the layer-order table in `layers/README.md` does not match the actual call order)                       | Write code based on incorrect documentation                  |

### Pre-Submit Verification (Code Changes)

```bash
cargo fmt                                              # Format (required)
cargo clippy --all --all-features --all-targets -- -D warnings
python scripts/dev/testsuite.py run fast               # Required before submission: lib + integration side; see below
python scripts/ci/check-test-channel.py                # Keep the wording consistent across four locations (this page / AGENTS.md / test-specification / pre-commit)
python scripts/dev/test-gate-census.py --check         # The census table matches the current tree (pre-commit runs automatically when .rs files / the census table change)
```

The goal set for `run fast` is explicit: `--lib` (unit tests under `src/`) plus four
integration-side targets: `integration` / `formatter_integration` / `yx_runner` /
`yx_multifile_runner`. The first stage of `pre-commit` runs this command, and the second stage runs
`cargo test --all --quiet` to block the commit. Doctests (`cargo test --doc`) and corpus
differentials are not covered by `run fast`; CI handles them. Any exclusive wave that does not fit
the budget will be listed item by item as "skipped N tests" at the end, with a fallback path; it is
never skipped silently.

Before pushing, also run the CI-only gates. If they are not on the local checklist, they effectively
do not exist:

```bash
python scripts/ci/check-docs-truth.py
python scripts/ci/check-boundary.py --strict
python scripts/ci/check-fanout.py --strict
python scripts/ci/check-docs-refs.py
```

**The error-code reference page is a build-time artifact and is not checked in**: when the
documentation site is built, `scripts/docs/gen-error-code-docs.py` regenerates it from the code
registry and `locales/*.json` for both zh and en. It is therefore no longer regenerated and
committed locally. When changing a diagnostic code, change the authoritative source—the
`define_codes!` registry and its text. A new code must also be added to both `locales/zh.json` and
`locales/en.json`; otherwise, the generated page displays "no locales entry" for that code. To
preview the generated result, run `node docs/gen-error-docs.js`.

## II. Changing Documentation

### Classification: Which Directory This Document Belongs In

Use the decision tree in [docs-rules.md](docs-rules.md) §1 to answer, and the answer must be unique
(tutorial / guide / reference / explanation / dev / rfc). **If you cannot give a unique answer, this
document serves two audiences—split it before making any changes.**

### Pre-Work Self-Check (Run Through Every Item Before Editing Documentation)

- [ ] I used the docs-rules §1 decision tree to determine the directory, and the answer is unique
- [ ] I grepped for similar content; the same content does not have ≥2 copies (if it does, merge
      them; do not add a third copy)
- [ ] I checked `docs/glossary.json` and the existing documentation, reused established terminology,
      and did not invent new names
- [ ] New document: the frontmatter `title` has been written; the sidebar entry has been added
      (`config.js` + `i18n/en.json`; `generateSidebar` scans files in the directory, so no manual
      entry is needed)
- [ ] Moved/renamed document: all six synchronizations are complete (see "Six Synchronizations When
      Moving a Document" below)
- [ ] The language style passes docs-rules §2: active voice, declarative sentences, present tense,
      consistent terminology, and no marketing language

### Six Synchronizations When Moving a Document (Moving = Changing the URL; All Six Are Required)

1. Move it with `git mv` (preserving file history)
2. Site-wide links: grep for the old path and update each occurrence (the build's dead-link check
   provides a backstop, but does not do this for you)
3. Sidebar and navigation: `docs/src/.vitepress/config.js` and `docs/src/.vitepress/i18n/en.json`
4. The `en/` mirror: move the corresponding English file in sync
5. Scripts and configurations that reference the path: `scripts/`, `docs/scripts/`, `.github/`
   workflows, `AGENTS.md`, and `README.md`
6. The cache key in `docs/src/.i18n-cache.json` (the key contains the file path)

### Is This a "Patch-Style Fix"? (Documentation Version of D3: Stop When It Matches)

```
1) 同一内容要改到第 2 处副本？                    → 是 → ⛔ 合并副本，只留一处
2) 要给一个目录新增第 N 个"例外说明"？           → 是 → ⛔ 这是分类问题，先调结构
3) 读者要在两个顶级目录间来回跳转才能凑齐一件事？ → 是 → ⛔ 拆分或合并，先调结构
4) 以上皆否                                        → 允许局部修改
```

### Pre-Submit Verification (Documentation Changes)

```bash
cd docs
pnpm docs:build                                # Zero tolerance for dead links; the build must pass
pnpm lint:md                                   # markdownlint
pnpm format:md:check                           # prettier
python ../scripts/ci/check-docs-examples.py    # Execute documentation examples for real
python ../scripts/ci/check-docs-orphan.py      # Orphan pages and duplicate H1s
python ../scripts/ci/check-docs-truth.py       # Version injection and fact reconciliation
python ../scripts/ci/check-docs-refs.py        # Reference paths are resolvable (only checked-in paths count)
```

markdownlint cannot catch VitePress Vue compilation errors (angle-bracket placeholders are treated
as elements, producing `Element is missing end tag`), and it is skipped with `no files to check` in
documentation-only commits—**a real build is the only criterion**. Always put placeholders in
backticks.

If you changed `rfc/`, add one more command:

```bash
python ../scripts/rfc/check_tracking.py        # RFC status consistency
```

## III. Measurement (Batch Trees)

Measurements must be performed on a **frozen revision**. Cargo fingerprints include source
paths—**changing trees means a full rebuild, while switching revisions within the same tree is
incremental**—so use one tree per batch, fixed inside the repository at
`target/yx-scratch/<batch>/tree` (already covered by `.gitignore`). Do not create it directly with
`git worktree add` / `git clone` / a new directory outside the repository.

Workflow: `init <batch>` creates the tree (the first full build takes about 5 minutes / 3 GB) →
`use <batch> --rev <sha> --by <member> --task <id>` locks it and switches revisions →
`build <batch>` performs the unified build (fixed `cargo build --bin yaoxiang-rs`; do not invent
your own command) → measure → `release <batch>` unlocks it → wrap up with `gc` and paste the
`status` output into the task output. See `python scripts/dev/scratch.py --help` for the parameters.

- **Only one holder is allowed at a time**; implementers do not enter this tree (they write code in
  the main repository working tree).
- Only when two people genuinely need to measure different revisions in parallel should you open a
  second tree, `<batch>-b`, and record the reason in the batch record (the cost = another full
  build).
- **Command form for `trial`**: `trial <batch> --patch <p> -- <command...>` (recommended; tokens
  after `--` are used verbatim as the command, and the command may contain `-`/`--` arguments) and
  `trial <batch> <command...> --patch <p>` (usable when the command contains no arguments beginning
  with `-`) are equivalent. `--patch` must appear before `--`; the command must not be empty; mixing
  the two forms (commands on both sides of `--`) is rejected (exit 2).
- **`build` must follow `trial` before measuring**: the mechanical restoration performed by `trial`
  covers source files only, while the mutation tests have already rebuilt the batch-tree
  binary—without another build, all subsequent measurements come from the mutated artifacts.
- Probes (`.yx`) also go in `target/yx-scratch/<batch>/` (`target/` is ignored and therefore
  excluded from corpus differentials); they are workspace artifacts, not documentation sources (see
  AGENTS meta-rule ①).

## References

- [coding-rules.md](coding-rules.md) — three prohibitions, D0–D4, red lines, and the review
  checklist (**the authoritative code rules**)
- [docs-rules.md](docs-rules.md) — Diátaxis classification rules and wiki-style language conventions
  (**the authoritative documentation rules**)
- [08-maintenance-mechanism.md](architecture/08-maintenance-mechanism.md) — historical incident
  table, external references, and rejected-proposal rationales (diagnostic records, not rule
  sources)
- [07-equivalence-oracle.md](architecture/07-equivalence-oracle.md) — definitions of the C1–C6
  criteria
- [01-routing.md](architecture/01-routing.md) — authoritative definitions of responsibility
  categories and the target directory structure
- [RFC-039](../rfc/accepted/039-compiler-architecture.md) — four-layer model, stage contracts, and
  criteria tiers
