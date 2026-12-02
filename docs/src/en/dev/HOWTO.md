# Implementer's Handbook (HOWTO)

> **This page is the common entry point for every change; it is not the normative rule set.** The
> sole authority for the rules is:
>
> - Changing code → [coding-rules.md](coding-rules.md) (three prohibitions + D0–D4, the precise
>   normative rules) and [RFC-039 decision registry](../rfc/accepted/039-compiler-architecture.md)
>   (D1–D52)
> - Changing documentation → [docs-rules.md](docs-rules.md) (Diátaxis classification rules +
>   wiki-style prose conventions)
>
> This page does only two things: **mandatory pre-work self-checks** and **determining whether a
> change is a "patch-style fix."** If this page conflicts with the normative rule set, the normative
> rule set takes precedence.

## Step 0: Determine What You Are Changing

| Your change                      | Section to read | Normative rule set                 | Validation before commit  |
| -------------------------------- | --------------- | ---------------------------------- | ------------------------- |
| Changing code (`src/`, `tests/`) | Section 1       | [coding-rules.md](coding-rules.md) | See the end of Section 1  |
| Changing documentation (`docs/`) | Section 2       | [docs-rules.md](docs-rules.md)     | See the end of Section 2  |
| Changing both                    | Read both       | Follow both                        | Run both sets of commands |

Note: Changing code often requires corresponding documentation changes: error-code tables, CLI
arguments, and user-visible behavior are all asserted in the documentation. Passing Section 1's
acceptance criteria does not mean the work is complete. First answer: "Where is this behavior
documented, and does it need to be updated?"

## 1. Changing Code

### Which Stage Are You In?

The implementation work plan is [09-execution-wbs.md](architecture/09-execution-wbs.md). **First
locate your level-3 task entry** (such as 4.2.7) and confirm:

- Whether its prerequisites are complete
- Which acceptance-criterion level applies, C1–C6 (the criteria are defined in
  [07](architecture/07-equivalence-oracle.md))
- Whether it is marked as an "exclusive commit"

### Pre-Work Self-Check (Complete Every Item Before Writing Code)

- [ ] I read the original level-3 entry for this task in [09](architecture/09-execution-wbs.md),
      rather than only its title
- [ ] I read the **actual context** of the code being changed (I opened the file instead of
      imagining it from the task description)
- [ ] I know this task's acceptance-criterion level (C1 zero-diff / C2 diagnostic set / C3
      diagnostic code / C4 behavioral equivalence / C5 AST + diagnostics + behavior / C6 deletion
      only)
- [ ] I identified the **error category (A–F, according to RFC-039 D59)**: A/B/C categories (the old
      behavior **did not succeed**—crash/stack overflow, silent failure, silent mismatch, or
      silently returning the wrong answer) may be fixed alongside the refactoring, but they must
      **go red before green** and must not change the externally visible behavior of programs that
      previously succeeded; D/E/F categories (user-visible semantics / external contract tables /
      RFC-level design) require a user decision first (for the criterion, see
      [07 §Semantic-correction triage criteria](architecture/07-equivalence-oracle.md))
- [ ] I ran **D0**: Does this change touch any table (error code/opcode/type/phase)? Which module is
      the authoritative source? If you cannot name the module, you have not investigated
- [ ] I ran **D1/D2**: Can newly added type/enum/constant tables be expressed with existing concepts
      and parameters? Are they semantically equivalent to existing concepts? (When the semantics are
      the same, do not bridge the difference with an import alias)
- [ ] I ran **D4**: Does the new code belong to an **existing responsibility category** of the
      target module? (For the authoritative definition of responsibility categories, see the
      directory responsibility table in [01-routing.md](architecture/01-routing.md))
- [ ] I ran the **trade-off criterion**: Are my rejection reasons (or the proposal author's
      rejection reasons) based only on **correctness** and **readability**? Rejecting a proposal
      because it is "a large change / requires a new mechanism / is expensive" is an invalid
      rejection, and review will send it back (Part 2 of coding-rules); trade-offs requiring a user
      decision must follow the root `AGENTS.md` and provide all four required items
- [ ] Is my new mechanism of the "register-consume" type (one party registers data and another
      consumes it)? If so, were the directly driven end-to-end tests for both the producer and
      consumer delivered in the same batch? A consumer test that manually constructs registration
      data is a silent path, and review will send it back (Part 6 of coding-rules; for a precedent,
      see D55 in the RFC-039 decision registry)
- [ ] If this task involves writing or changing tests: I read
      [test-specification.md](test-specification.md)—use the `test_<what>_<scenario>` naming prefix,
      provide a three-part AAA comment for tests longer than five lines, include custom messages in
      assertions, match enums with `assert!(matches!(...))`, do not use `use super::*`, and do not
      use an inline `mod tests {}`
- [ ] If my change affects IR or corpus execution behavior (front end/ir_gen/std/corpus `.yx`): I
      plan to update the IR snapshots and corpus differential baselines **in the same commit** (see
      the common-commands section of AGENTS.md), and manually review both diffs—parallel stream #385
      once missed a snapshot update and was blocked by the gate (precedent: dabdfd96)
- [ ] If the task says "red before green" (such as 2.4.1 and 8.8.1), I confirmed that the red
      criterion already exists and is currently red
- [ ] I have not prepared to "delete failing tests" or "relax the criteria" merely to pass
      acceptance—failure to satisfy them is an implementation defect and must be reported
      truthfully, not a reason to relax them (D24/no C5′ exists)
- [ ] I asked myself where this behavior is documented and whether this change requires a
      corresponding documentation update (change → Section 2)

### Is This a "Patch-Style Fix"? (D3—Stop as Soon as One Item Matches)

```
1) 同一行为需要在 ≥2 处复制？        → 是 → ⛔ 必须提到共享层，禁止复制
2) 需要新增"第 6 个入口/接线点"？    → 是 → ⛔ 禁止手工接线，改为登记进阶段表
3) 一次修改要同步改 ≥3 处同义映射？  → 是 → ⛔ 这是架构变更，停工，走设计文档流程
4) 以上皆否                          → 允许局部补丁，但必须附带回归测试
```

**Item 3 is why this handbook exists.**

Changing ≥3 synonymous mappings means maintaining a parallel source of truth. The correct response
is to eliminate the parallel fact, not add another one. Historical incidents include three sets of
operator enums, five compiler entry points, and a hand-written table of type synonyms (see the
incident table in [08](architecture/08-maintenance-mechanism.md)).

### Several Strict Rules That Are Easy to Violate

- **Do not change code you have not inspected**: if you have not opened the file or searched for
  references, you may not modify it. Use line numbers from the current repository; documentation
  line numbers drift.
- **Do not leave deferred implementation remnants**: core functionality must not contain `todo!()` /
  `Vec::new() // Not implemented yet` / "a separate issue to fix later". If you find one, fix it or
  register it as a task in the current phase—do not introduce new deferred work (D52 precedent: both
  genuine omissions in `.42` have been incorporated into P7; re-reviewing the third,
  `exception_handlers`, identified a false positive—a dead field that **has already been deleted
  with P10 S6.1 (6753bbe)**).
- **Verify required items line by line**: when a task says "verification is required line by line;
  equivalence must not be assumed" (such as 4.2.7 and 6.1.3), record the verification conclusion in
  the PR description.
- **Deleting tests to turn the build green is a violation**: the DoD requires the test count at the
  end of each phase to be no lower than it was at the beginning.
- **Do not manually check mechanical issues already covered by tools**: fmt / clippy / `build.rs`
  gates / `scripts/ci/check-*.py` from P0 onward. Review should focus only on what machines cannot
  check (responsibility determination and D3).

### What to Do When You Are Blocked

| Situation                                               | Correct action                                                                                                                                                     | Incorrect action                                           |
| ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------- |
| The acceptance criteria cannot pass                     | Report truthfully and fix the implementation; if you suspect the criterion is wrong, return to [07](architecture/07-equivalence-oracle.md) and propose changing it | Add a whitelist or exemption to the criterion              |
| You discover that a design premise is invalid           | Return to the [RFC-039 decision registry](../rfc/accepted/039-compiler-architecture.md), change the decision, and explain why                                      | Quietly work around the decision                           |
| The task is larger than expected                        | Break the level-3 task into smaller tasks in [09](architecture/09-execution-wbs.md)                                                                                | Put multiple acceptance criteria into one oversized commit |
| You find a contradiction between documentation and code | Trust the code first, then fix the documentation (precedent: the layer order in `layers/README.md` was reversed, D7)                                               | Write code according to incorrect documentation            |

### Pre-Commit Validation (Changing Code)

```bash
cargo fmt                                              # Format (required)
cargo clippy --all --all-features --all-targets -- -D warnings
python scripts/dev/testsuite.py run fast               # Required before commit: lib + integration sides, see below
python scripts/ci/check-test-channel.py                # One source of truth across four places (this page / AGENTS.md / test-specification / pre-commit)
python scripts/dev/test-gate-census.py --check         # The census table is consistent with the current tree (pre-commit runs this automatically when .rs / the census table changes)
```

The target set for `run fast` is explicit: `--lib` (unit tests under `src/`) plus four
integration-side targets: `integration` / `formatter_integration` / `yx_runner` /
`yx_multifile_runner`. The first stage of `pre-commit` runs this command, and the second stage runs
`cargo test --all --quiet` to block the commit. Doctests (`cargo test --doc`) and corpus
differentials are not covered by `run fast`; CI handles them. Any exclusive wave that does not fit
the budget lists each skipped test at the end and provides a fallback path; nothing is skipped
silently.

Before pushing, also run the CI-specific gates. They are not in the local checklist, so they do not
exist until you run them:

```bash
python scripts/ci/check-docs-truth.py
python scripts/ci/check-boundary.py --strict
python scripts/ci/check-fanout.py --strict
python scripts/ci/check-docs-refs.py
```

**The error-code reference page is a build-time artifact and is not checked in**: when the
documentation site is built, `scripts/docs/gen-error-code-docs.py` regenerates it from the code
registry and `locales/*.json` for both zh and en, so there is no local "regenerate and check in"
step anymore. When changing diagnostic codes, change the authoritative sources—the `define_codes!`
registry and the message text. A new code must also have entries in both `locales/zh.json` and
`locales/en.json`; otherwise, the generated page displays "no entry in locales" for that code. To
preview the generated output, run `node docs/gen-error-docs.js`.

## 2. Changing Documentation

### Classification: Which Directory Does This Document Belong To?

Use the decision tree in §1 of [docs-rules.md](docs-rules.md). The answer must be unique (tutorial /
guide / reference / explanation / dev / rfc). **If you cannot give a unique answer, this document
serves two audiences—split it before making any changes.**

### Pre-Work Self-Check (Complete Every Item Before Changing Documentation)

- [ ] I used the docs-rules §1 decision tree to determine the directory, and the answer is unique
- [ ] I searched for similar content; the same content does not exist in ≥2 places (if it does,
      merge the copies rather than adding a third)
- [ ] I checked docs/glossary.json and the existing documentation, reused existing terminology, and
      did not invent a new name
- [ ] For a new document: the frontmatter `title` is present, and the page is linked from the
      sidebar (`config.js` + `i18n/en.json`; generateSidebar scans the files in the directory, so no
      manual registration is needed)
- [ ] For a moved or renamed document: all six synchronization steps are complete (see "Six
      Synchronization Steps for Moving a Document" below)
- [ ] The prose passes docs-rules §2: active voice, declarative sentences, present tense, consistent
      terminology, and no marketing language

### Six Synchronization Steps for Moving a Document (Moving Means Changing the URL; Every Step Is Required)

1. Move the file with `git mv` (preserving file history)
2. Update site-wide links: search for the old path and update each occurrence (the build's dead-link
   check will catch omissions, but it will not update them for you)
3. Update the sidebar and navigation: `docs/src/.vitepress/config.js` and
   `docs/src/.vitepress/i18n/en.json`
4. Update the en/ mirror: move the corresponding English file in sync
5. Update scripts and configurations that reference the path: `scripts/`, `docs/scripts/`,
   `.github/` workflows, `AGENTS.md`, and `README.md`
6. Update the cache key in `docs/src/.i18n-cache.json` (the key contains the file path)

### Is This a "Patch-Style Fix"? (Documentation D3—Stop as Soon as One Item Matches)

```
1) 同一内容要改到第 2 处副本？                    → 是 → ⛔ 合并副本，只留一处
2) 要给一个目录新增第 N 个"例外说明"？           → 是 → ⛔ 这是分类问题，先调结构
3) 读者要在两个顶级目录间来回跳转才能凑齐一件事？ → 是 → ⛔ 拆分或合并，先调结构
4) 以上皆否                                        → 允许局部修改
```

### Pre-Commit Validation (Changing Documentation)

```bash
cd docs
pnpm docs:build                                # Zero tolerance for dead links; the build must pass
pnpm lint:md                                   # markdownlint
pnpm format:md:check                           # prettier
python ../scripts/ci/check-docs-examples.py    # Execute documentation examples for real
python ../scripts/ci/check-docs-orphan.py      # Orphan pages and duplicate H1s
python ../scripts/ci/check-docs-truth.py       # Version injection and factual reconciliation
python ../scripts/ci/check-docs-refs.py        # Resolve reference paths (only checked-in paths count)
```

`markdownlint` cannot catch VitePress Vue compilation errors (angle-bracket placeholders are treated
as elements and produce `Element is missing end tag`). In documentation-only commits, it is skipped
with `no files to check`—**a real build is the only criterion**. Always put placeholders in
backticks.

If you changed anything under `rfc/`, add one more command:

```bash
python ../scripts/rfc/check_tracking.py        # RFC status consistency
```

## 3. Measurement (Batch Trees)

Measurements must be performed on a **frozen revision**. Cargo fingerprints include the source
path—**switching trees means a full rebuild, while switching revisions within the same tree is
incremental**—so use one tree per batch, fixed at the in-repository path
`target/yx-scratch/<batch>/tree` (already covered by `.gitignore`). Do not directly use
`git worktree add` / `git clone` / create a directory outside the repository.

The workflow is: `init <batch>` creates the tree (the initial full build takes about 5 minutes / 3
GB) → `use <batch> --rev <sha> --by <member> --task <id>` locks it and switches the revision →
`build <batch>` performs the standardized build (use the fixed `cargo build --bin yaoxiang-rs`; do
not invent another command) → measure → `release <batch>` unlocks it → close out with `gc` and paste
the `status` output into the task output. For parameters, see
`python scripts/dev/scratch.py --help`.

- **Only one holder is allowed at a time**; implementers do not enter this tree because they write
  code in the main repository working tree.
- Only when two people genuinely need to measure different revisions in parallel should you create a
  second `<batch>-b` tree, and you must record the reason in the batch record (the cost is another
  full build).
- **`trial` command forms**: `trial <batch> --patch <p> -- <command...>` (recommended; tokens after
  `--` are used verbatim as the command, and the command may contain `-`/`--` arguments) and
  `trial <batch> <command...> --patch <p>` (usable when the command does not contain an argument
  beginning with `-`) are equivalent. `--patch` must appear before `--`; the command must not be
  empty; mixing the two forms (placing commands on both sides of `--`) is rejected (exit 2).
- **You must run `build` after `trial` before measuring**: `trial`'s mechanical restoration only
  covers source files, and the mutation-version test has already rebuilt the batch-tree binary.
  Without rebuilding, all subsequent measurements come from the mutated artifact.
- Probes (`.yx`) also go in `target/yx-scratch/<batch>/` (`target/` is ignored and is not included
  in corpus differentials). A probe is a workspace artifact, not a documentation source (see AGENTS
  meta-rule ①).

## References

- [coding-rules.md](coding-rules.md) — three prohibitions, D0–D4, red lines, and the review
  checklist (**the normative code rules**)
- [docs-rules.md](docs-rules.md) — Diátaxis classification rules and wiki-style prose conventions
  (**the normative documentation rules**)
- [08-maintenance-mechanism.md](architecture/08-maintenance-mechanism.md) — historical incident
  table, external references, and rationale for rejected proposals (diagnostic records, not rule
  sources)
- [09-execution-wbs.md](architecture/09-execution-wbs.md) — level-3 task table, dependencies, and
  parallel groups
- [07-equivalence-oracle.md](architecture/07-equivalence-oracle.md) — definitions of the C1–C6
  criteria
- [01-routing.md](architecture/01-routing.md) — authoritative responsibility-category definitions
  and target directory structure
- [RFC-039](../rfc/accepted/039-compiler-architecture.md) — overarching design and decision registry
  D1–D52
