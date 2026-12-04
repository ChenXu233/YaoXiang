# Implementer’s Guide (HOWTO)

> **This page is the single entry point for all changes; it is not the source of the rules.** The
> sole authority for the rules is:
>
> - Code changes → [coding-rules.md](coding-rules.md) (three prohibitions + D0–D4, the precise
>   rules) and [RFC-039 Decision Registry](../rfc/accepted/039-compiler-architecture.md) (D1–D64)
> - Documentation changes → [docs-rules.md](docs-rules.md) (Diátaxis classification rules +
>   wiki-style language)
>
> This page does only two things: **mandatory self-checks before starting work** and **determining
> whether a change is a “patch-style fix.”** If this page conflicts with the source rules, the
> source rules take precedence.

## Step 0: Determine What You Are Changing

| Your change                     | Section to read    | Source rules                       | Validation before commit  |
| ------------------------------- | ------------------ | ---------------------------------- | ------------------------- |
| Code changes (`src/`, `tests/`) | Section 1          | [coding-rules.md](coding-rules.md) | See the end of Section 1  |
| Documentation changes (`docs/`) | Section 2          | [docs-rules.md](docs-rules.md)     | See the end of Section 2  |
| Both                            | Read both sections | Follow both sets of rules          | Run both sets of commands |

Note: Code changes often require corresponding documentation changes. Error-code tables, CLI
arguments, and user-visible behavior are all asserted in the documentation. Passing Section 1 does
not complete the task. First answer: “Where is this behavior documented, and does it need to change
with this patch?”

## 1. Changing Code

### Which Layer Your Change Belongs To

First read the four-layer model and decision registry in
[RFC-039](../rfc/accepted/039-compiler-architecture.md) to determine the layer and contract affected
by the change. Then use [07](architecture/07-equivalence-oracle.md) to identify its C1–C6 acceptance
level. For cross-layer changes or changes to an external contract, confirm the decision basis first.
If you cannot state the basis, stop and supplement it.

### Pre-Work Self-Check (Complete Every Item Before Writing Code)

- [ ] I have read the architecture documentation and the original RFC decision relevant to this
      change, not just the task title.
- [ ] I have read the **actual context** of the code being changed by opening the file, not imagined
      it from the task description.
- [ ] I know the acceptance level for this task (C1 zero-diff / C2 diagnostic suite / C3 diagnostic
      codes / C4 behavioral equivalence / C5 AST + diagnostics + behavior / C6 deletion only).
- [ ] I have classified the **error type (A–F, per RFC-039 D59)**. A/B/C errors (the old behavior
      **did not succeed**—crash/stack overflow, silent failure, silent mismatch, or silently
      returning the wrong answer) may be fixed alongside the refactor. They must **go red before
      green** and must not change the externally observable behavior of programs that previously
      succeeded. D/E/F errors (user-visible semantics / external contract tables / RFC-level design)
      require a user decision first. See
      [07 §Routing Criteria for Semantic Corrections](architecture/07-equivalence-oracle.md) for the
      criteria.
- [ ] I have checked **D0**: Does this change touch any table (error code/opcode/type/phase)? Which
      module is the authoritative source? If you cannot name the module, you have not investigated.
- [ ] I have checked **D1/D2**: Can newly added types/enums/constant tables be expressed with
      existing concepts plus parameters? Are they semantically identical to existing concepts? If
      the semantics are identical, do not bridge the gap with an import alias.
- [ ] I have checked **D4**: Does the new code belong to a responsibility category already present
      in the target module? See the directory responsibility table in
      [01-routing.md](architecture/01-routing.md) for the authoritative definitions.
- [ ] I have checked the **trade-off criteria**: Are the reasons for rejecting my proposal (or the
      proposal submitter’s proposal) based only on **correctness** and **readability**? Rejecting a
      proposal because the “change is large” / “it introduces a new mechanism” / “it is expensive”
      is an invalid rejection, and review will send it back (Part Two of coding-rules). For
      trade-offs that require a user decision, provide all four items required by `AGENTS.md` at the
      repository root.
- [ ] Is my new mechanism of the “register–consume” type, where one side registers data and the
      other consumes it? If so, have you delivered end-to-end tests that directly drive the producer
      and consumer in the same batch? A consumer test that manually constructs registered data
      creates a silent channel, and review will send it back (Part Six of coding-rules; see the
      precedent in RFC-039 Decision Registry D55).
- [ ] If this task requires writing or changing tests, I have read
      [test-specification.md](test-specification.md): use the `test_<what>_<scenario>` prefix, use
      three-part AAA comments for tests longer than 5 lines, include custom assertion messages,
      match enums with `assert!(matches!(...))`, do not use `use super::*`, and do not use an inline
      `mod tests {}`.
- [ ] If this change affects IR or corpus execution behavior (frontend/`ir_gen`/`std`/corpus `.yx`),
      I plan to update the IR snapshot and corpus differential baseline **in the same commit** (see
      the common commands in AGENTS.md) and manually review both diffs. Parallel stream #385
      previously omitted the synchronized snapshot and was blocked by the gate (precedent:
      `dabdfd96`).
- [ ] If this change falls under A/B/C errors according to D59, I have confirmed that the red
      criterion already exists and currently fails.
- [ ] I have not prepared to “delete failing tests” or “relax the criteria” just to pass validation.
      **If that is impossible, the implementation is defective. Report it honestly; this is not a
      reason to relax the criteria** (D24/no C5′).
- [ ] I have asked myself where this behavior is documented and whether the documentation needs to
      change with the patch (change → Section 2).

### Is This a “Patch-Style Fix”? (D3: Stop When Matched)

```
1) 同一行为需要在 ≥2 处复制？        → 是 → ⛔ 必须提到共享层，禁止复制
2) 需要新增"第 6 个入口/接线点"？    → 是 → ⛔ 禁止手工接线，改为登记进阶段表
3) 一次修改要同步改 ≥3 处同义映射？  → 是 → ⛔ 这是架构变更，停工，走设计文档流程
4) 以上皆否                          → 允许局部补丁，但必须附带回归测试
```

**Rule 3 is the reason this guide exists.**

Changing ≥3 synonymous mappings means you are maintaining a parallel source of truth. The correct
action is to eliminate the parallel source, not add another one. Historical incidents include three
sets of operator enums, five compiler entry points, and a hand-written table of type synonyms. See
the incident table in [08](architecture/08-maintenance-mechanism.md).

### Several Hard Rules That Are Easy to Violate

- **Do not change code you have not inspected**: You may not modify code until you have opened the
  file and grepped for its references. Use line numbers from the current repository state because
  documentation line numbers drift.
- **Do not leave deferred implementation behind**: Core functionality must not contain `todo!()` /
  `Vec::new() // Not implemented yet` / “fix it in a separate issue later”. If you find deferred
  work, fix it; do not introduce new deferred work. The two actual omissions in `.42`,
  `upvalue_count` and `globals`, must be written to disk. `exception_handlers` is a dead field and
  must not be written to disk.
- **Verification items require line-by-line verification**: When a task says “must verify line by
  line; do not assume equivalence,” record the verification conclusions in the PR description.
- **Deleting tests to get a green build = violation**: The number of tests after the commit must not
  be lower than before it.
- **Do not manually check mechanical problems already covered by tools**: fmt / clippy / `build.rs`
  gates / `scripts/ci/check-*.py`. Review only what machines cannot check (responsibility
  classification, D3).

### What to Do When Blocked

| Situation                                 | Correct action                                                                                                                                                            | Wrong action                                                         |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| The acceptance criterion does not pass    | Report the failure honestly and fix the implementation. If the criterion appears wrong, return to [07](architecture/07-equivalence-oracle.md) and propose a change to it. | Add a whitelist or exemption for the criterion.                      |
| A design premise proves invalid           | Return to the [RFC-039 Decision Registry](../rfc/accepted/039-compiler-architecture.md), change the decision, and explain why.                                            | Bypass the decision and proceed quietly.                             |
| The task is larger than expected          | Split it into independently verifiable small steps, each with only one acceptance criterion.                                                                              | Create one oversized commit that mixes multiple acceptance criteria. |
| The documentation conflicts with the code | Trust the code first, then fix the documentation (precedent: the layer order in `layers/README.md` was reversed, D7).                                                     | Write code according to incorrect documentation.                     |

### Pre-Commit Validation (Code Changes)

```bash
cargo fmt                                              # Formatting (required)
cargo clippy --all --all-features --all-targets -- -D warnings
python scripts/dev/testsuite.py run fast               # Required before commit: lib + integration sides, see below
python scripts/ci/check-test-channel.py                # Four locations use the same source (this page / AGENTS.md / test-specification / pre-commit)
python scripts/dev/test-gate-census.py --check         # The census table matches the current tree (pre-commit runs it automatically when .rs / census files change)
```

The target set of `run fast` is explicit: `--lib` (unit tests under `src/`) plus four integration
targets: `integration` / `formatter_integration` / `yx_runner` / `yx_multifile_runner`. The first
stage of `pre-commit` runs this command; the second runs `cargo test --all --quiet` to block the
commit. Doctests (`cargo test --doc`) and corpus differential testing are outside the scope of
`run fast`; CI covers them. An exclusive wave that does not fit the budget lists “skipped N tests”
individually at the end and provides a degraded path. It never skips tests silently.

Before pushing, also run the CI-only gates. A gate that is absent from the local list does not
exist:

```bash
python scripts/ci/check-docs-truth.py
python scripts/ci/check-boundary.py --strict
python scripts/ci/check-fanout.py --strict
python scripts/ci/check-docs-refs.py
```

**The error-code reference page is a build-time artifact and is not checked in.** The documentation
build regenerates it with `scripts/docs/gen-error-code-docs.py` from the code registry and
`locales/*.json` for both zh and en. Do not “regenerate and commit” it locally. When changing
diagnostic codes, change the authoritative source: the `define_codes!` registry and its copy. Every
new code must have entries in both `locales/zh.json` and `locales/en.json`; otherwise, the generated
page displays “no entry in locales” for that code. To preview the generated result, run
`node docs/gen-error-docs.js`.

## 2. Changing Documentation

### Classification: Which Directory Does This Document Belong To?

Use the decision tree in [docs-rules.md](docs-rules.md) §1 to determine the answer. It must be
unique (tutorial / guide / reference / explanation / dev / rfc). **If you cannot produce a unique
answer, the document serves two audiences. Split it before making changes.**

### Pre-Work Self-Check (Complete Every Item Before Changing Documentation)

- [ ] I have used the docs-rules §1 decision tree to determine the directory, and the answer is
      unique.
- [ ] I have grepped for similar content. The same content does not exist in ≥2 places. If it does,
      merge the copies instead of adding a third.
- [ ] I have checked `docs/glossary.json` and existing documentation, reused existing terms, and
      avoided inventing new names.
- [ ] New document: the frontmatter `title` is present; it is linked from the sidebar (`config.js` +
      `i18n/en.json`; `generateSidebar` scans the directory and does not require manual
      registration).
- [ ] Moved or renamed document: all six synchronization steps are complete (see “Six
      Synchronization Steps for Moving Documents” below).
- [ ] The language style passes docs-rules §2: active voice, definitive statements, present tense,
      consistent terminology, and no marketing language.

### Six Synchronization Steps for Moving Documents (Moving = Changing the URL; Every Step Is Required)

1. Move the file with `git mv` to preserve its history.
2. Update site-wide links: grep for the old path and update each occurrence. The build’s dead-link
   check provides a backstop, but it does not update links for you.
3. Update the sidebar and navigation: `docs/src/.vitepress/config.js` and
   `docs/src/.vitepress/i18n/en.json`.
4. Update the en/ mirror by moving the corresponding English file in parallel.
5. Update scripts and configurations that reference the path: `scripts/`, `docs/scripts/`,
   `.github/` workflows, `AGENTS.md`, and `README.md`.
6. Update the cache key in `docs/src/.i18n-cache.json` (the key contains the file path).

### Is This a “Patch-Style Fix”? (Documentation Version of D3: Stop When Matched)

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
python ../scripts/ci/check-docs-refs.py        # Reference paths resolve (only checked-in paths count)
```

markdownlint does not catch VitePress Vue compilation errors. It treats angle-bracket placeholders
as elements and reports `Element is missing end tag`. In a documentation-only commit, it also skips
the check with `no files to check`. **A real build is the only criterion.** Put every placeholder in
backticks.

If you changed `rfc/`, add this command:

```bash
python ../scripts/rfc/check_tracking.py        # RFC status consistency
```

## 3. Validation Measurements (Batch Trees)

Perform measurements on a **frozen revision**. Cargo fingerprints include source paths. **Changing
trees causes a full rebuild; switching revisions within the same tree is incremental.** Use one tree
per batch, always created inside the repository at `target/yx-scratch/<batch>/tree` (already covered
by `.gitignore`). Do not use `git worktree add` or `git clone`, and do not create directories
outside the repository.

Workflow: `init <batch>` creates the tree (the initial full build takes about 5 minutes / 3 GB) →
`use <batch> --rev <sha> --by <member> --task <id>` locks the tree and switches the revision →
`build <batch>` performs the standard build (the fixed command is `cargo build --bin yaoxiang-rs`;
do not invent another command) → measure → `release <batch>` unlocks it → close out with `gc` and
paste the `status` output into the task output. See `python scripts/dev/scratch.py --help` for the
parameters.

- **Only one holder is allowed at a time**. Implementers do not enter this tree; they write code in
  the main repository working tree.
- Create a second `<batch>-b` tree only when two people genuinely need to measure different
  revisions in parallel. Record the reason in the batch record. The cost is another full build.
- **The `trial` command has two forms**: `trial <batch> --patch <p> -- <command...>` (recommended;
  tokens after `--` are passed through verbatim as the command, which may contain `-`/`--` options)
  and `trial <batch> <command...> --patch <p>` (equivalent when the command does not begin with a
  `-` option). `--patch` must appear before `--`; the command cannot be empty; mixing the two forms
  by placing commands both before and after `--` is rejected (exit 2).
- **You must run `build` after `trial` before measuring**: the mechanical restoration in `trial`
  covers only source files, while the mutation-version test has already rebuilt the binary in the
  batch tree. Without another build, all subsequent measurements come from the mutated artifacts.
- Put probes (`.yx`) in `target/yx-scratch/<batch>/` as well (`target/` is ignored and does not
  enter corpus differential testing). A probe is a workspace artifact, not a documentation source
  (see AGENTS meta-rule ①).

## References

- [coding-rules.md](coding-rules.md) — three prohibitions, D0–D4, red lines, and the review
  checklist (**source of the code rules**)
- [docs-rules.md](docs-rules.md) — Diátaxis classification rules and wiki-style language (**source
  of the documentation rules**)
- [08-maintenance-mechanism.md](architecture/08-maintenance-mechanism.md) — historical incident
  table, external references, and rejected proposal rationales (diagnostic records, not rule
  sources)
- [07-equivalence-oracle.md](architecture/07-equivalence-oracle.md) — definitions of the C1–C6
  criteria
- [01-routing.md](architecture/01-routing.md) — authoritative responsibility categories and target
  directory structure
- [RFC-039](../rfc/accepted/039-compiler-architecture.md) — overview and Decision Registry D1–D64
