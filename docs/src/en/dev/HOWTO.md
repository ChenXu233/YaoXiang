# Implementer's Handbook (HOWTO)

This handbook provides the workflow for a single change: what to read before starting, what to
self-check, and what to run before committing. The rules themselves are in two documents:

- Rules for changes to code, tests, scripts, and generated artifacts:
  [Coding Rules (coding-rules.md)](coding-rules.md)
- Rules for documentation classification, language style, and structure:
  [Documentation Rules (docs-rules.md)](docs-rules.md)

For the architectural and design basis, start with the
[Compiler Architecture Documentation Index](architecture/index.md). For an overview of the
four-layer model, phase contracts, and C1–C6 criterion tiers, see
[RFC-039 Compiler Architecture](../rfc/accepted/039-compiler-architecture.md).

## Step 0: Identify the Change Target

| Change target                                         | What to read before starting                                                | Execution steps                     | Pre-commit validation                                      |
| ----------------------------------------------------- | --------------------------------------------------------------------------- | ----------------------------------- | ---------------------------------------------------------- |
| Code (`src/`, `tests/`, scripts, generated artifacts) | The full “Coding Rules”; relevant architecture documents and RFC text       | Section 1, “Changing Code”          | Section 1, “Pre-Commit Validation (Code Changes)”          |
| Documentation (`docs/`)                               | The full “Documentation Rules”; relevant upstream RFCs and design documents | Section 2, “Changing Documentation” | Section 2, “Pre-Commit Validation (Documentation Changes)” |
| Both code and documentation                           | Both rule sets                                                              | Execute both sections               | Run both sets of commands                                  |

Code changes often require corresponding documentation updates: error-code tables, CLI options, and
user-visible behavior are all described in the documentation. Before completing code validation,
first identify which documents are affected by the behavior change and whether they need to be
updated in sync.

## 1. Changing Code

### Pre-Work Self-Check

- [ ] You have read the full “Coding Rules,” as well as the architecture documents and full text of
      the RFCs relevant to this change.
- [ ] You have opened and read the files to be modified and their actual context, and grepped for
      related references; the basis for your judgment is the code, not merely the task title or task
      description.
- [ ] You have evaluated every item in Section 2, “Change Classification (D0–D4),” of the “Coding
      Rules,” and recorded the result: the D0 tables and authoritative source modules affected; why
      the D1 new concept cannot be expressed through existing concepts and parameters; whether D2
      has the same semantics as an existing concept; whether D3 falls under “duplicating behavior in
      two places / manual wiring / synonymous mappings in three places”; and which existing D4
      responsibility in the target module the change belongs to. Record the result in the PR's
      “Responsibility Assignment and Decision Process” block.
- [ ] You have determined the equivalence criterion level for this change (C1–C6, defined in the
      “Equivalence Criteria” table of
      [IR and Equivalence Criteria](architecture/03-ir-and-criteria.md)); select it according to the
      layers actually touched, and take the union when multiple layers are involved.
- [ ] If the change will alter existing behavior: you have followed “Routing for Semantic
      Corrections (A–F)” in the “Coding Rules” to determine the primary error type and handling
      method. Types A/B/C require a red criterion confirmed to fail before the change, and must not
      alter the externally observable behavior of programs that previously succeeded; types D/E/F
      require prior user adjudication and a recorded decision.
- [ ] If you are adding or modifying tests: you have read the
      [Test Specification (test-specification.md)](test-specification.md) and complied with its
      naming, AAA structure, assertion message, and file placement rules.
- [ ] If the change will alter IR or corpus execution behavior (front end, IR construction and
      transformation, standard library `std`, corpus `.yx`, etc.): you have planned to update the IR
      snapshot and corpus differential baseline in the same commit and manually review both diffs;
      see “Baseline Regeneration” in this section for the commands.
- [ ] If you are adding a mechanism where “one party registers data and another consumes it” (such
      as SemanticDB, `proof_calls`, or an obligation ledger): the producer and consumer are
      delivered in the same batch with direct-driven end-to-end tests; consumer-side tests do not
      manually construct registered data.
- [ ] You have no intention of deleting failing tests, relaxing criteria, or adding whitelist
      exceptions merely to make checks pass; if the implementation cannot meet the requirements,
      report the issue honestly as required by the rules.
- [ ] You have confirmed which existing documents are affected by this change and whether they need
      to be updated in sync; if so, follow Section 2.

### When Blocked

| Situation                                   | Action                                                                                                                                                                                                                                                                                                                                                         |
| ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A validation criterion fails                | Report the failure honestly and fix the implementation; if you suspect that the criterion itself is incorrect, return to [IR and Equivalence Criteria](architecture/03-ir-and-criteria.md) to propose a change to the criterion and obtain a decision. Do not bypass it with a whitelist or exemption.                                                         |
| An upstream design assumption does not hold | Return to [RFC-039 Compiler Architecture](../rfc/accepted/039-compiler-architecture.md) or [IR and Equivalence Criteria](architecture/03-ir-and-criteria.md) to modify the design or criterion and explain why. Do not bypass the decision and continue implementing.                                                                                          |
| The task is larger than expected            | Split it into small, independently verifiable steps, each with only one criterion.                                                                                                                                                                                                                                                                             |
| The documentation and code conflict         | Compare the upstream RFC or specification to determine which side violates the written terms: if the documentation is wrong, fix the documentation; if the code violates the specification, fix the code and classify it according to the semantic-correction routing. Do not continue implementing by following either side before making this determination. |
| A user decision is required                 | As required by “When Requesting User Adjudication” in the repository-root `AGENTS.md`, provide four items: the situation and evidence, item-by-item advantages and disadvantages, a clear recommendation and its cost, and any irreversible or destructive aspects.                                                                                            |

### Pre-Commit Validation (Code Changes)

Required:

```bash
cargo fmt
cargo clippy --all --all-features --all-targets -- -D warnings
python scripts/dev/testsuite.py run fast
python scripts/ci/check-test-channel.py
python scripts/dev/test-gate-census.py --check
```

- `python scripts/dev/testsuite.py run fast` covers `--lib` (`src/` unit tests) and four integration
  test targets: `integration`, `formatter_integration`, `yx_runner`, and `yx_multifile_runner`. The
  first pre-commit stage runs the same command, and the second runs `cargo test --all --quiet`;
  `cargo test --doc` and corpus differentials are run by CI. When the budget is insufficient,
  `run fast` lists every test that was not run rather than silently skipping it.
- `python scripts/ci/check-test-channel.py` verifies that the testsuite, three documentation
  descriptions, pre-commit, and CI use the same set of test targets;
  `python scripts/dev/test-gate-census.py --check` verifies that the test census table matches the
  current tree.

Also run the following checks before committing (consistent with CI):

```bash
python scripts/ci/check-docs-truth.py
python scripts/ci/check-boundary.py --strict
python scripts/ci/check-fanout.py --strict
python scripts/ci/check-docs-refs.py
```

When changing diagnostic codes, the authoritative definitions are in the code-table registry under
`src/util/diagnostic/codes/` and the corresponding wording in `locales/zh.json` and
`locales/en.json`; new codes must have wording added to both locale files. The error-code reference
page is generated at build time by `scripts/docs/gen-error-code-docs.py` and is not checked into the
repository; to preview the generated result locally, run `node docs/gen-error-docs.js`.

#### Baseline Regeneration

When a change affects IR or corpus behavior, regenerate the baselines in the same commit and
manually review the diff:

```bash
UPDATE_SNAPSHOTS=1 cargo test --lib snapshot -- --ignored
cargo run --quiet --example corpus_probe > tests/baselines/corpus-parity.jsonl
```

## 2. Changing Documentation

### Pre-Work Self-Check

- [ ] You have read the full “Documentation Rules” and used the classification rules in Section 1 of
      the “Documentation Rules” to determine the target directory; every document has exactly one
      classification, and the answer must be one of tutorial / guide / reference / explanation / dev
      / rfc.
- [ ] You have grepped for similar content and checked `docs/glossary.json` and existing documents;
      the same content is retained in only one place. If it can be incorporated into an existing
      document, modify that document rather than creating a duplicate.
- [ ] A new document has a `title` in its frontmatter; it has been added to the sidebar in
      `docs/src/.vitepress/config.js` and `docs/src/.vitepress/i18n/en.json` (sections that
      automatically scan files within a directory do not require manual registration).
- [ ] When moving or renaming a document, you have completed all the synchronizations listed under
      “Six Synchronization Steps for Moving a Document” below.
- [ ] Changes to normative or design content have been checked against the upstream RFC or design
      document and adjacent documents at the same level: this change has an upstream basis, and the
      same table or set of terms has no second definition (see Section 5 of the “Documentation
      Rules”).
- [ ] The language style has been checked according to Section 2 of the “Documentation Rules”:
      active voice, definite statements, present tense, one idea per sentence, consistent
      terminology, and no marketing language; every pronoun has a unique referent, or a specific
      name is used instead.
- [ ] Every behavioral assertion can be substantiated by code or a test; executable examples can run
      (`python scripts/ci/check-docs-examples.py` runs these examples), and examples that cannot be
      executed are marked as required by the rules with `<!-- docs-example: skip -->` and a reason.
- [ ] References state the exact path and section title of the target document, not a bare number
      (such as “see 03”) or line number; if line numbers must be checked verbatim, retrieve them
      again from the corresponding revision according to Section 3 of the “Documentation Rules.”

### Six Synchronization Steps for Moving a Document

Moving a file changes its URL, so all six of the following must be completed:

1. Move the file with `git mv` to preserve its history.
2. Use grep to find site-wide references to the old path and update them to relative paths; the
   build's dead-link check will catch any omissions.
3. Synchronize the sidebar and navigation paths in `docs/src/.vitepress/config.js` and
   `docs/src/.vitepress/i18n/en.json`.
4. Move the corresponding file in the English mirror under `docs/src/en/`.
5. Update scripts and configurations that reference the path: `scripts/`, `docs/scripts/`,
   `.github/` workflows, `AGENTS.md`, and `README.md`.
6. Update the cache keys containing that path in `docs/src/.i18n-cache.json`.

### Local Edits or Structural Issues

When the same content must be copied into a second document, another exception must be added for a
directory, or a reader must move between two top-level directories to finish reading a single topic,
first adjust the structure according to Section 0, Item 3 of the “Documentation Rules” (merging
duplicate content or separating audiences), and then revise the content.

### Pre-Commit Validation (Documentation Changes)

```bash
cd docs
pnpm docs:build
pnpm lint:md
pnpm format:md:check
python ../scripts/ci/check-docs-examples.py
python ../scripts/ci/check-docs-orphan.py
python ../scripts/ci/check-docs-truth.py
python ../scripts/ci/check-docs-refs.py
```

- `pnpm docs:build` checks for dead links and renders all documents; whether the structure is
  correct is determined by the `dist/**/*.html` output produced by this build (see Section 3 of the
  “Documentation Rules”).
- markdownlint does not compile Vue templates. VitePress treats bare angle brackets as elements and
  reports `Element is missing end tag`, so placeholders must always be enclosed in backticks.
- When changing `rfc/`, also run:

```bash
python ../scripts/rfc/check_tracking.py
```

## 3. Benchmarking (Batch Trees)

Measurements are performed on a frozen revision. Cargo fingerprints include source paths: switching
trees triggers a full rebuild, while only switching revisions within the same tree uses an
incremental build. Therefore, each batch uses one tree, consistently using the batch tree at
`scripts/dev/scratch.py`'s `target/yx-scratch/<batch>/tree` (the entire batch directory tree is
already covered by `.gitignore`); do not create a separate build command. If the workspace is a
linked worktree and Cargo workspace metadata cannot be resolved, you can create the batch tree in an
independent clone frozen at the same revision under test.

At the end of each batch, run `release` and `gc`, and delete the clones, probes, logs, and other
temporary directories created during that batch. Include the output of
`python scripts/dev/scratch.py status` in the task output to confirm that no batch trees remain. Any
leftovers mean that validation is incomplete.

Workflow:

1. `python scripts/dev/scratch.py init <batch>`: create the batch tree (the initial full build takes
   about 5 minutes and uses about 3 GB).
2. `python scripts/dev/scratch.py use <batch> --rev <sha> --by <member> --task <id>`: acquire the
   lock and switch to the revision under test.
3. `python scripts/dev/scratch.py build <batch>`: perform the standard build, which runs
   `cargo build --bin yaoxiang-rs` by default. For performance measurements, use
   `python scripts/dev/scratch.py build <batch> --release`; the artifacts are in the batch tree's
   `target/release/`. For functional validation, use the default debug profile. Build both profiles
   only through `scripts/dev/scratch.py build`.
4. Perform the measurements or probes.
5. Run `python scripts/dev/scratch.py release <batch> --by <member>` to release the lock, then run
   `python scripts/dev/scratch.py gc` to clean up and include the `status` output.

Constraints:

- Only one holder is allowed at a time. The implementer writes code in the local main worktree and
  does not enter the batch tree.
- Only when two people genuinely need to measure different revisions in parallel should a second
  tree, `<batch>-b`, be created, with the reason recorded in the batch record (at the cost of one
  additional full build).
- `python scripts/dev/scratch.py trial <batch> --patch <p> -- <command...>`: run a command after
  mutating the source and then restore it automatically (recommended; tokens after `--` are used
  verbatim as the command and may include `-` / `--` arguments). When the command has no arguments
  beginning with `-`, it can also be written as
  `python scripts/dev/scratch.py trial <batch> <command...> --patch <p>`. `--patch` must appear
  before `--`; the command cannot be empty; and specifying the command both before and after `--` is
  rejected (exit 2).
- After every `trial`, you must run `build` again before measuring: the trial's mechanical
  restoration covers source files only, and the mutated version has already caused the batch tree's
  binary to be recompiled; without a rebuild, subsequent measurements may continue to use the
  mutated artifacts.
- Probes (`.yx` files) are placed under `target/yx-scratch/<batch>/`. A probe is a temporary
  workspace artifact and must not be written to `docs/`, the test corpus, or the baselines.

## Related Documentation

| Document                                                                      | Content                                                                                                                                |
| ----------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| [Coding Rules (coding-rules.md)](coding-rules.md)                             | Three prohibitions, D0–D4 change classification, red lines, review checklist, and criteria for admitting and retiring tests and checks |
| [Documentation Rules (docs-rules.md)](docs-rules.md)                          | Documentation classification, language style, structural rules, directory index pages, and authority chains                            |
| [Compiler Architecture Documentation Index](architecture/index.md)            | 01 layering and routing, 02 front end and types, 03 IR and equivalence criteria                                                        |
| [RFC-039 Compiler Architecture](../rfc/accepted/039-compiler-architecture.md) | Four-layer model, phase contracts, equivalence criterion tiers, and terminology                                                        |
| [Test Specification (test-specification.md)](test-specification.md)           | Test layering, naming, AAA structure, assertions, and resource markers                                                                 |
