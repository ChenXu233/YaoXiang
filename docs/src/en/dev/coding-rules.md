# Coding Rules

This document specifies the rules that changes to code, tests, scripts, and generated artifacts must
follow. The sequence of operations before starting work and the pre-commit commands are described in
the [Implementer's Manual (HOWTO.md)](HOWTO.md); rules for documentation changes are described in
[Documentation Rules (docs-rules.md)](docs-rules.md).

Items that can be determined mechanically are enforced by CI and local checks; responsibility
ownership, option trade-offs, and design judgments are handled through manual review (see Part
Four).

## I. Three Prohibitions

### Prohibition One: Do Not Invent

Before adding a public type, enum, constant table, or externally visible concept, check the
following four criteria. If any criterion is met, do not add the item or merge it first.
`scripts/ci/check-concepts.py` runs the automated initial screening shown below.

| Criterion                        | Rule                                                                                                                                                                                                                                                                                                                                         |
| -------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Overlapping responsibility    | The new item expresses the same concept as an existing item, or its variants/fields largely correspond and their responsibilities overlap → merge them into one definition. `check-concepts.py` treats a Jaccard similarity of variant names ≥ 0.5 as a possible match; a human ultimately confirms whether they represent the same concept. |
| B. Insufficient call sites       | A new `pub` item is referenced by fewer than 2 files outside its defining file → do not add it by default. If it is genuinely a cross-module concept, state its purpose and callers in the PR; otherwise, narrow it to private scope or fold it into the call site.                                                                          |
| C. Disambiguation alias required | Two semantically equivalent items can only be distinguished with `use … as …` → merge them into one. Renamed same-name imports from external crates are exempt.                                                                                                                                                                              |
| D. Bridged with a synonym table  | When the type layer can already express the difference but a handwritten string match or synonym table is used to bridge it → replace it with an exhaustive `match` over an enum or a single explicit conversion.                                                                                                                            |

### Prohibition Two: Do Not Accumulate Responsibilities

A module has only one kind of responsibility. There is no threshold for line count, size, or number
of files; scaling problems are addressed by separating responsibilities.

| Criterion                             | Rule                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| ------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Responsibility category            | The new code does not belong to an existing responsibility category of the target module → create a new module for that responsibility, or migrate all existing code for that responsibility into the new module. Responsibility categories are determined by module documentation comments and the “Directory Responsibilities” table in [Compiler Architecture and Routing](architecture/01-architecture.md), and are judged through manual review. |
| B. Bypassing the authoritative source | Tabular data is defined in exactly one place. When adding or modifying entries, update the authoritative definition and have it generate or synchronize copies; manually editing a copy is a violation. Error codes, opcodes, types, and compiler phases all fall into this category.                                                                                                                                                                 |
| C. Boundary erosion                   | Do not add reverse cross-layer dependencies, `include!`, or cross-layer `pub(crate)` leaks; permitted directions and existing leak counts are specified in [RFC-039 Compiler Architecture](../rfc/accepted/039-compiler-architecture.md) and the “Dependency Direction” table in [Compiler Architecture and Routing](architecture/01-architecture.md). `scripts/ci/check-boundary.py` performs the machine check.                                     |

### Prohibition Three: Refactor Rather Than Patch

| Criterion                             | Rule                                                                                                                                                                                                                                                                                                                                     |
| ------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Semantically redundant duplication | The same behavior—including aliases, conversions, stage wiring, and error mappings—is implemented separately in two or more locations → extract it into a single shared implementation and make every call site invoke that shared implementation.                                                                                       |
| B. Excessive fan-out                  | A single change requires synchronously modifying three or more existing semantically equivalent mapping points → treat it as an architectural change, stop implementation, write a design document as required by D3 in Part Two, and obtain user approval.                                                                              |
| C. New entry point                    | An existing stage primitive requires a new manually wired call chain (a new wiring point) → do not add the call chain. Register the new stage or stage combination in the `Stage` / `ProgramKind` stage table in `src/driver/stage.rs`, and let `Driver` dispatch exhaustively. `scripts/ci/check-fanout.py` performs the machine check. |

## II. Change Classification (D0–D4)

Before starting each change, answer the following five questions. D0–D4 are identifiers cited in PRs
and reviews; each classification is determined solely by the corresponding section's heading and
body.

| ID  | Name                              | Classification summary                                                                                                                                                                                  |
| --- | --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D0  | Authoritative source              | Before changing a table entry, identify the sole authoritative implementation module. If this cannot be identified, stop implementation and establish an authoritative source first.                    |
| D1  | New concept                       | If an existing concept plus a parameter can express the same semantics, do not add a new one.                                                                                                           |
| D2  | Parallel representation           | Merge representations with the same semantics. A second representation may be retained only for contract types in different layers, and it must have an exhaustive, machine-checkable conversion point. |
| D3  | Local fix or architectural change | Extract shared behavior instead of duplicating it; replace manual wiring with stage-table registration; write a design document when a change fans out to three semantically equivalent mapping points. |
| D4  | Responsibility ownership          | New code may belong only to one of the target module's existing responsibilities. If it introduces a second responsibility, split it into a separate module.                                            |

### D0 Table Changes: Identify the Authoritative Source

Applies to adding, modifying, or deleting any table entry, including error codes, opcodes, types,
compiler phases or entry points, and similar lists consumed by generated pages or reconciliation
scripts.

- The change does not touch a table entry: it passes; write “None” in the PR's D0 field.
- The change touches a table entry: provide the repository path of the table's sole authoritative
  implementation module. If this cannot be identified, stop implementation and first locate or
  establish the authoritative source.
- The authoritative source already exists: modify only that source. Copies generated by the
  authoritative source, such as `locales/`, generated documentation, and snapshots, must be
  synchronized or regenerated in the same commit. Do not create a parallel table or modify only a
  copy.

### D1 New Concepts: Use Existing Concepts and Parameters First

Applies to adding public types, enums, constant tables, or externally visible concepts.

- If the same semantics can be expressed by an existing concept plus a parameter → do not add a new
  concept. Implement it using the existing concept and parameter, and state in the PR which concept
  was reused and why a new concept is unnecessary.
- If an existing concept plus a parameter cannot express the semantics → proceed to D2 and explain
  in the PR why the existing concept is insufficient.

### D2 Parallel Representations: Keep Only One Definition of a Concept

Classification question: does the new item express the same semantics as an existing item? Determine
this from the semantics, the correspondence between variants or fields, and the conversion
relationship. Highly overlapping variant names are only a clue (`check-concepts.py` uses Jaccard ≥
0.5 as an initial possible-match screen); a human ultimately confirms the result.

- Different semantics: passes.
- Same semantics: merge into one definition by default and do not retain the new item.

Two representations may be retained only if they belong to different layers and each is a contract
type for its layer. When retaining them, all of the following must hold:

- There is exactly one explicit conversion point between them, implemented through `From` /
  `TryFrom` or an equivalent explicit conversion.
- The conversion exhausts all variants or fields and does not retain a wildcard fallback.
- Tests cover the conversion, and machine checks can detect omitted conversions.
- The two names must not be mixed through a `use … as …` alias or a handwritten string synonym
  table.

If these conditions are not met, merge the representations into one. Using import aliases to
distinguish semantically equivalent items after merging is also prohibited (see Prohibition One C).

### D3 Local Fix or Architectural Change

Before implementing, check the following three questions in order:

1. Must the same behavior be implemented separately in two or more locations? If yes → first extract
   the behavior into a shared implementation and make every call site invoke it. Do not duplicate it
   and rely on tests to keep it synchronized.
2. Must two or more existing stage primitives be manually chained from a new entry point, creating a
   new call chain or wiring point? If yes → do not add a manual call chain. Register the new stage
   or stage combination in the `Stage` / `ProgramKind` stage table in `src/driver/stage.rs`, and let
   `Driver` dispatch it uniformly. Adding logic only within an existing stage does not count as a
   new wiring point.
3. Must a single change synchronously modify three or more existing semantically equivalent mapping
   points? If yes → classify it as an architectural change: stop implementation and first write a
   design document—either an RFC draft or a design document under `docs/src/dev/design/`, depending
   on the impact—that explains which parallel source of truth is to be eliminated, the target form,
   and the migration order. Obtain user approval before implementation.

If the answer to all three questions is no → a local fix is permitted. It must include a regression
test that reproduces the defect (red before the fix, green after it). If a test that initially fails
cannot be written, return to questions 1–3 and reassess whether the problem is already structural.

### D4 Responsibility Ownership

Classification question: which existing responsibility category of the target module does the newly
added or moved code belong to? In the PR's “Responsibility Ownership” field, state the directory and
responsibility.

- It belongs to one existing responsibility of the target module: it may be placed there.
- It would give the target module a second category of responsibility: do not place it there; create
  a new module for that responsibility, or migrate all existing code for that responsibility to a
  new module.
- No module is responsible for it: create a new module, or first modify the design document to
  determine ownership.

Module responsibilities are determined by module documentation comments and the “Directory
Responsibilities” table in [Compiler Architecture and Routing](architecture/01-architecture.md).
This classification is completed through manual review and does not use line count, size, or file
size as criteria for splitting a module.

### Option Trade-offs

When rejecting an option during review, the reason may rely only on correctness or readability.
Rejection based on “large change surface,” “requires introducing a new mechanism,” or “high
implementation cost” is invalid.

Trade-offs requiring a user decision—architecture choices, semantic deviations, whether to register
something, breaking changes, or queue priority—must follow the “Requesting User Adjudication”
section in the repository-root `AGENTS.md` and provide four items: the situation and evidence, the
advantages and disadvantages of each option, a clear recommendation and its cost, and any
irreversible or breaking parts.

### Semantic Correction Triage (A–F)

Refactors that do not change observable behavior are accepted under the C1–C6 equivalence criteria,
which are defined in the “Equivalence Criteria” table in
[IR and Equivalence Criteria](architecture/03-ir-and-criteria.md).

When behavior changes, classify the change into one of the following categories according to its
primary error type. Other types may be included, but the primary type must be stated:

| Category | Name                                                     |
| -------- | -------------------------------------------------------- |
| A        | Silent failure                                           |
| B        | Silent mismatch                                          |
| C        | Undefined behavior and uncontrolled resource consumption |
| D        | User-visible semantics                                   |
| E        | External contract table                                  |
| F        | RFC-level design change                                  |

Classification criteria: the old behavior in categories A/B/C is never a successful execution, such
as a crash, stack overflow, silent failure, silent mismatch, silent no-op, or silently incorrect
result. Categories D/E/F change the externally visible behavior of a previously successful program,
its external contract table, or an RFC-level design. The entry criterion is whether the old behavior
conforms to a written specification clause. If the specification is silent or ambiguous, classify
the change as D/E/F; whether the old compiler accepted the behavior must not be used as the
classification criterion.

Changes in categories A/B/C may fix the issue incidentally, provided that all five of the following
conditions are met:

1. The criterion covering the error already existed before the change and was confirmed to fail (red
   before, green after).
2. For programs that previously conformed to the specification and ran successfully, externally
   visible behavior remains unchanged: diagnostic codes, diagnostic messages, and exit codes all
   remain unchanged. Behavior that previously violated the specification and now fails or reports an
   error is itself the correction.
3. The affected specification or design body is corrected in the same commit.
4. The affected baselines are regenerated in the same commit, and the baseline diff is manually
   reviewed.
5. The commit message and PR state the corresponding RFC / SPEC section number and a minimal
   counterexample (something that should have been reported but was not, should have passed but did
   not, or silently produced an incorrect result).

Changes in categories D/E/F require user adjudication before implementation.

## III. Red Lines

1. Do not modify code you have not reviewed: no changes are permitted without opening the modified
   file and grepping for related references.
2. Do not leave unfinished implementation placeholders for core functionality: do not introduce
   silent-discard patterns such as `todo!()`, `unimplemented!()`, or
   `Vec::new() // Not implemented yet`, and do not defer them indefinitely under a “separate issue.”
   Fix them immediately or record them as a task for the current phase.
3. Do not delete tests or relax criteria to make checks pass: if this cannot be done, the
   implementation is defective and must be reported truthfully. Tests and checks are retired
   according to the three gates in Part Seven; tests or criteria must not be deleted merely because
   a check fails.
4. Do not use import aliases to bridge semantically equivalent concepts.
5. Do not add `include!`, reverse cross-layer dependencies, or cross-layer `pub(crate)` leaks.
6. The PR's “Responsibility Ownership and Decision Procedure” block must be completed truthfully:
   being unable to name the D0 authoritative source module means it has not been verified; a missing
   or inaccurate error type in A–F likewise requires correction.

## IV. Division of Labor Between Machines and Humans

Assign mechanical issues to tools and focus reviews on non-mechanical issues.

| Category                                                                                                                             | Executed by                                                                 |
| ------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------- |
| Formatting, linting, table consistency, boundary erosion (Prohibition Two C), test wiring, and cross-layer dependencies              | Tools: `cargo fmt`, `clippy`, `build.rs` gates, and `scripts/ci/check-*.py` |
| Responsibility-category classification (Prohibition Two A), D3 local-fix-versus-architecture classification, and exemption rationale | Humans: required PR block and review                                        |

When documentation or comments disagree with the facts, correct them in place to match the facts and
remove the old wording. Do not retain an errata comparison such as “originally … now changed to …”.
Evidence for the correction (red → green, before/after diff, or adjudication record) belongs in the
commit message, not in the corrected body. Task plans and change-list documents may enumerate the
changes.

## V. Exemption Mechanism

- Exemptions from machine-verifiable criteria must always use an inline comment of the form
  `// reason: <reason>`.
- The number of exemptions is included in the gate report and each one is checked during review.
- An exemption is only evidence of an exception. When the same type of exemption occurs for the
  second time, modify the rule or criterion; do not add a third exemption.

## VI. Code Review Checklist

Review every PR against the following checklist:

- [ ] **D0**: Does the change touch a table? Which module is the table's sole authoritative
      implementation?
- [ ] **D1**: Can the new concept be expressed with an existing concept plus a parameter? If not,
      where is the reason documented?
- [ ] **D2**: Is the concept semantically equivalent to an existing concept? If so, has it been
      merged? When a cross-layer representation is permitted, where are the conversion point and
      exhaustive tests?
- [ ] **D3**: Does the same behavior appear in two or more locations? Has manual wiring been added
      without stage-table registration? Does the change require synchronously modifying three or
      more semantically equivalent mapping points?
- [ ] **D4**: Which existing responsibility of the target module does the new code belong to? Is a
      new module or migration of that responsibility required?
- [ ] **Silent channel**: For mechanisms where one party registers data and another consumes it,
      such as SemanticDB, `proof_calls`, or an obligation ledger, do the producer and consumer have
      a directly driven end-to-end test delivered in the same batch? If consumer tests manually
      construct registered data and the producer has no direct-driving evidence, require that
      evidence.
- [ ] **Boundaries**: Does the change add a cross-layer dependency, `include!`, or cross-layer
      `pub(crate)` leak?
- [ ] **Check admission**: Under which of the three gates in Part Seven does each new test or gate
      enter? Where is the rationale documented? For checks admitted through the “Proof” gate, would
      the check turn red with a different, correct implementation?
- [ ] **Division of labor**: Are mechanical issues covered by tools? Does the review address only
      non-mechanical issues?

## VII. Admission and Retirement of Tests and Checks

A check—a test, script, or gate—is worth retaining only if it safeguards an explicitly stated
property. A green result means only that this run found no error at that point.

### 7.1 Sole Validation: Substitute a Correct Alternative Implementation and See Whether the Check Turns Red

| Result            | Meaning                                                                                                                 | Action                                                              |
| ----------------- | ----------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| Turns red         | The check freezes an implementation choice (output text, message wording, exact line number, internal structural shape) | Classify it as a characterization test; do not admit it to the gate |
| Does not turn red | The check safeguards a property                                                                                         | Valid check                                                         |

Any check that freezes the current overall output, such as a full snapshot or byte-for-byte
comparison, necessarily turns red when a different correct implementation is substituted and
therefore cannot pass this gate.

The atomic unit of a test is one falsifiable distinction. Writing N tests with the same code path,
input category, and assertion intent provides zero incremental evidence; the total number of tests
is not itself evidence.

### 7.2 Admission: Three Gates

Every new check must pass at least one of the following gates, and the rationale must be recorded in
a comment at the top of the test file or in the commit message:

| Gate    | Required submission                                                                                                                                                  |
| ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Clause  | Identify the specific SPEC / RFC clause.                                                                                                                             |
| History | Identify a real failure: which change introduced it, which defect was involved, and how it surfaced.                                                                 |
| Proof   | ① What is the property? ② Why is that property independent of implementation choices and necessarily true? ③ Why is this test its least expensive observation point? |

The three gates have different evidentiary strength: clauses come from external constraints and may
be ambiguous; history covers only one failure that has occurred; proof covers the entire class of
properties and is therefore the most durable. All three gates share the validation from 7.1: a check
that turns red when a correct alternative implementation is substituted does not qualify as proof
and must be returned to the characterization category.

### 7.3 Retirement: Burden of Proof

Re-evaluate existing checks under 7.2: retain a check that satisfies any one gate, and delete a
check that satisfies none. Do not introduce transitional states such as an “observation period,”
“downgrade to warning,” or “retain after marking as characterization.”

- Deletion is reversible: history is preserved in git, and the check can be retrieved from a commit
  when needed. Therefore, “delete first and retrieve if needed” is preferable to “retain
  everything.”
- Delete in batches, with one commit per batch that can be reverted as a whole.
- In each commit message, record the deleted content, the gate used to determine its disposition,
  and whether alternative coverage exists.

### 7.4 Cost Discipline

Calculate cost and justification separately. Measure cost using the repository's existing `cost:`
resource-profiling tag and include it in the gate budget. Cost must not be ignored on the grounds
that “CI runs in parallel, so it does not matter”: parallelism saves wall-clock time, not the time
each person spends running local checks, and the cost of local checks is paid every day.

### 7.5 Boundary with Red Line 3

Red Line 3 governs motivation: criteria must not be modified and tests must not be deleted merely to
obtain a green result. This section governs cost and benefit: whether a check is worth retaining.
When a check is currently red, adjudicate it in the following order:

1. Determine whether the implementation or the criterion is wrong.
2. If this cannot be determined, do not delete the check or modify the criterion.
3. If the criterion is wrong, retire the check under 7.3; do not modify its assertion to accommodate
   the implementation.
