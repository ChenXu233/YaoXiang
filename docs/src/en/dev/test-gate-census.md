---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Grand Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list and retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Grand Cleanup)

Prerequisite material for WBS 0.6, “Grand Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clause / history / proof)** in
[coding-rules Part Seven](./coding-rules.md), producing a rerunnable, per-entry decision table. A
40-entry sampling audit of the clause gate measured the proportion of tests that “cited a clause but
whose citations could not support their assertions” and was used to **tighten the criteria**; that
audit was abolished and deleted in 0.6-19. **This page and the generator itself only read tests;
they do not modify them.** Test retirement is executed in batches (one commit per batch, each
revertible as a whole with `git revert`), and the results are recorded in the per-batch retirement
sections below and in the commit messages.

Outputs:

| Output                              | Purpose                                                                                   |
| ----------------------------------- | ----------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-entry decision table (2,804 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable; supports `--check` and `--selftest`)                               |

## Definitions

### Scan scope

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                 |
| ------------------------------------------------------------------------ | --------------------- |
| Root package lib (`src/`, including each module's `tests/` subdirectory) | 2,138                 |
| `tests/integration`                                                      | 463                   |
| `tests/formatter_integration.rs`                                         | 52                    |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                 |
| `tools/`                                                                 | 83                    |
| `benches/`                                                               | 9                     |
| **Total**                                                                | **2,804** (351 files) |

### Machine criteria for the three gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                            | Meaning of a hit                                             |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| Clause gate (tightened in 0.6-10) | The first 25 lines of the file contain a **verifiable reference**: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are evaluated together with their parent `mod.rs`                                                                                                                                                                                                  | The test maps to a specific clause that can be cited         |
| History gate                      | The test function body, function doc comment, or **file header** (for example, `//! 回归背景：issue #226`) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                 | The test pins an incident that actually occurred             |
| Proof gate                        | **Not machine-decidable** (“If it were replaced with another correct implementation, would it fail?” requires human judgment). Therefore, every test that fails the preceding two gates is classified as “Pending judgment,” never automatically as “Fails both”; the sole exception is a test with **not a single assertion** (including no delegation to `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | It can only be assigned “Pending judgment” or “No assertion” |

Rationale for tightening: In 0.6-9, the clause gate required only that the file header contain the
token `§`/`RFC`/`SPEC`, so 2,403 entries were classified as “Keep.” A 40-entry stratified sample
measured in 0.6-10 found that **half of the citations could not support their assertions** (50%
mis-citation rate, 95% interval 35%–65%)—this measurement was the **direct reason for abandoning the
rule of keeping a test based on a citation alone**. After tightening, only section-number forms are
accepted, and **having a citation still does not mean that the citation supports the assertion**—all
clause references stop at “Pending verification.” (The sampling audit was abolished and deleted in
0.6-19: after the test pool shrank through retirements, 38 entries in the original sample no longer
existed, and `--check` consistently reported “missing 38, extra 38.” The conclusion is retained, but
the audit artifacts are no longer maintained.)

Rationale for the file-header radius: This repository's convention is to write “回归背景：issue #N”
in the file header and not repeat it in the comments for individual tests. Looking only at each
test's own comments would miss the history of entire files (measured: 7 entries at the test's own
radius versus 291 entries at the file-header radius).

### Categories that are never retired

The following tests are **always “Keep”** and never enter the retirement-candidate pool:

- The corpora under `tests/yaoxiang/**` and the project-shaped corpus under
  `tests/project-corpus/**` (behavioral criterion surface);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and operating across process boundaries);
- Tests whose names contain `unchanged` / `anchor` / `guard` / `preserv` / `baseline`, which serve
  as current-state anchors.

### Disposition semantics

| Disposition          | Meaning                                                                                                                                                            |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Keep                 | Only two possibilities: the history gate is hit, or the proof gate applies (spec-shaped directories / current-state anchor names)                                  |
| Pending verification | A clause is cited (with a section number, or an entire RFC without one), but the citation has not been manually verified—it must be verified before it can be kept |
| Retirement candidate | Fails both gates and has only weak assertions (or no assertions) in its assertion surface—a candidate is not a verdict; the proof gate still requires human review |
| Pending judgment     | Fails both gates but has strong assertions; the machine reaches no conclusion                                                                                      |

## Distribution (regenerated 2026-11-30; 4.9.9 narrowing round, batch 8.7, 4.9.10-L0, init test rewrite, batch D53, L3-1b S1, batch 7e, #593 criteria, and L3-1 identity switch)

| Gate                                                             | Count     |
| ---------------------------------------------------------------- | --------- |
| Clause (with a verifiable reference)                             | 1,055     |
| History                                                          | 603       |
| Proof (spec-shaped criterion surface / current-state anchors)    | 574       |
| Pending judgment (fails both gates; proof awaits human judgment) | 566       |
| Fails both (no assertions in the body)                           | 6         |
| **Total**                                                        | **2,804** |

| Disposition          | Count     | Compared with 0.6-19 (2026-11-07) |
| -------------------- | --------- | --------------------------------- |
| Keep                 | **1,177** | 737 (+440)                        |
| Pending verification | 1,336     | 1,054 (+282)                      |
| Pending judgment     | 232       | 203 (+29)                         |
| Retirement candidate | 59        | 61 (−2)                           |
| **Total**            | **2,804** | 2,055 (+749)                      |

Keep breakdown: 1,177 = 574 proof-gate entries (518 on the spec-shaped criterion surface + 56
current-state anchors) + 603 history-gate entries. At file level, the **clause gate covers 128 of
the 351 test files**.

Regeneration reconciliation: this regeneration matches the checked-in table key by key (0 additions,
0 deletions, 0 content recomputations), with 2,804 rows. The key-by-key records are in the TSV.

Latest full regeneration (after the 4.9.12 table-key normalization closure): 2,804 rows, matching
the current tree key by key (`--check` exits 0).

### Two criteria changes at the 0.6-19 point

1. **Keep breakdown**: 737 = 424 proof-gate entries (390 on the spec-shaped criterion surface + 34
   current-state anchors) + 313 history-gate entries. Of the original 2,897 entries, the 2,121 that
   had been kept “based on a single citation” now fall under Pending verification. (After the
   sampling audit was abolished in 0.6-19, the 9 entries previously classified as “audit-confirmed
   genuine support” also fell under Pending verification—clause references no longer have an
   “audit-confirmed” tier.)
2. **History gate 47 → 313**: These are not newly discovered history cases; this is a **label
   realignment**. In 0.6-9, an entry that hit both the clause and history gates was recorded under
   the clause gate. After tightening, a clause hit no longer automatically resulted in “Keep,” so
   the history gate had to catch these entries. The total number kept was therefore unaffected (this
   batch was also kept in 0.6-9).

File-level figures at the time: of 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion identified 221).

## Reconciliation between the 0.6-19 point and the 0.6-2 survey

The 0.6-2 survey figures provide the first comparison baseline. The reasons for each difference are
listed below:

| Item                            | 0.6-2 survey                   | Current                                                                                                                                            | Reason for the difference                                                                                                                                                                                                                                                                               |
| ------------------------------- | ------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`       | 3,443                          | 2,055                                                                                                                                              | Two entries were added after 0.6-2 (the check-criterion regression tests for E3005 and E3022), followed by the deletion of 21 assertion-free tests in the first batch, 11 weak-assertion tests in the second batch, 2 in the third batch, 1 in the fourth batch, and 1,353 in the fifth batch; net −388 |
| Number of test files            | 296                            | 285                                                                                                                                                | Eleven files were retired in full in the fifth batch                                                                                                                                                                                                                                                    |
| Clause gate                     | 227 files (77%)                | 136 files after tightening; 808 entries                                                                                                            | The criterion was tightened from the mere presence of a token to a section number `§<number>`, nearly halving the file count; the fifth batch retired 902 entries, and after the sampling audit was abolished in 0.6-19, another 9 entries moved from “Keep” to “Pending verification”                  |
| History signals                 | 442 entries / 148 files        | 313 entries in the gate; three radii: 7 at the test's own radius / 291 at the file-header radius (38 files) / 1,218 across entire files (79 files) | The 148 files in the 0.6-2 survey exceed even the 79 files found at the current whole-file radius because its vocabulary and scope were broader; the current census strictly uses the four signals on the gate surface                                                                                  |
| Strong characterization signals | 1,176 (34%) / strong 631 (18%) | Not evaluated                                                                                                                                      | Characterization is not one of the three gates; mixing it into retirement conclusions would exceed the criteria's authority                                                                                                                                                                             |
| Weak assertions                 | 473 (14%)                      | See the “Assertion Summary” column in the TSV                                                                                                      | The counting units differ: 0.6-2 counted patterns that asserted only `is_ok`/`is_some`; the current census uses lexical counts and distinguishes strong, weak, and delegated assertions                                                                                                                 |

## 0.6-19 conclusion summary (historical)

1. **The clause gate had previously been significantly inflated**: under the old criterion, 2,403
   entries were classified as “Clause/Keep.” The sampling audit measured a 50% mis-citation rate
   (95% interval 35%–65%)—a “citation” and a “citation that supports the assertion” are different
   things, but the old criterion treated them as the same. (The sampling audit was abolished and
   deleted in 0.6-19; its conclusion is retained, and the reason for deletion is described under
   “Abolition of the Sampling Audit” below.)
2. **After tightening, approximately 1,202 entries genuinely had clause support** (range 846–1,557);
   the rest either require follow-up verification or should be judged through the history/proof
   gates.
3. **The retirement surface was independent of the clause mis-citation surface**: the 136 candidates
   had no clause (they had no assertions or only weak assertions). The first batch retired 21
   entries, the second batch retired 11, a generator correction added 1, the third batch removed 2,
   the 0.6-15 criterion correction removed 3, a redundant scan removed 1, the fourth batch removed
   1, and the fifth batch removed 1,353 under the mechanical rule of keeping only the strongest test
   for the same symbol and result category, reducing the candidates to 61. The fifth batch's
   retirement count by gate was: Clause 902 · Pending judgment 428 · Proof 23 · History 0 · Fails
   both 0—**not a single history-gate or zero-assertion entry was removed**.
4. **The history gate was the largest legitimate source of “Keep”** (313 entries): it demonstrates
   that pinning an actual incident is more reliable than copying a line from an RFC.

## First retirement batch (executed 2026-11-06)

**First batch: 21 of the 26 assertion-free tests under `src/frontend/core/types/eval/tests/` were
retired, and 5 were kept** (a single-directory cluster; criterion = all **three gates fail** under
Part Seven of coding-rules: no clause gate, no history gate, and no assertions in the body). The
per-entry decisions and “same-cell coverage” are provided by the 0.6-11a decision table (21 deleted
/ 5 kept); this page does not repeat the rationales and records only the execution result.

- **21 entries retired** (2 in `normalizer.rs` + 19 in `reducer.rs`): `test_normalizer_with_config`,
  `test_normalizer_evaluator`, `test_type_computer_register_alias`,
  `test_type_computer_compute_primitive`, `test_type_computer_set_context`,
  `test_type_computer_compute_type_var`, `test_type_computer_compute_list`,
  `test_type_computer_compute_tuple`, `test_type_computer_compute_fn`,
  `test_reducer_reduce_with_limit`, `test_unifier_different_types`,
  `test_unifier_substitution_after_unify`, `test_unifier_unify_option_same`,
  `test_unifier_unify_result_same`, `test_unifier_unify_dict_same`, `test_unifier_unify_set_same`,
  `test_unifier_unify_range_same`, `test_unifier_unify_arc_same`, `test_unifier_unify_weak_same`,
  `test_unifier_unify_enum_same`, `test_unifier_unify_struct_same`.
- **5 entries kept** (the decision table could not identify alternative coverage, so they were kept
  under the hard requirement): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are committed
  together); `git revert <sha>` rolls back the whole batch.

## Second retirement batch (executed 2026-11-06)

**Second batch: 11 of the 18 weak-assertion tests in `src/frontend/core/parser/pratt/tests/nud.rs`
were retired, and 7 were kept** (a single-directory cluster = the Pratt prefix-parsing module;
criterion = all **three gates fail** under Part Seven of coding-rules: no clause gate, no history
gate, and the body contains only weak assertions such as `is_some()` / `is_none()`—it pins neither
binding power nor the parse result).

The difference from the first batch must be stated clearly: these tests **do contain assertions**
and are not empty. The reason for retirement was “all three gates fail + zero criterion increment,”
not “there are no assertions.” Every deleted entry identifies a **unit-level replacement test in the
same module**.

- **11 entries retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. Every replacement
  follows the **same** `parse_expression → parse_prefix → prefix_info` path and makes a stronger
  assertion (pinning the AST shape rather than merely checking `is_some`): `test_parse_int_literal`
  / `test_parse_float_literal` / `test_parse_string_literal` / `test_parse_bool_true` /
  `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` / `test_parse_return_expr`
  in the same file, as well as `test_grouped_expr` / `test_tuple` / `test_list_literal` /
  `test_list_empty` / `test_ref_expr` in `src/frontend/core/parser/tests/expressions.rs`.
- **7 entries kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the rationale for each is in the commit message (Task 0.6, second test
  retirement batch). The rationales fall into two categories: **the proof gate applies** (the first
  three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the sole traversal points
  for their corresponding facts at the **unit level**, and the repository contains no second unit
  test that observes them), and **the history gate applies** (`break_removed` / `continue_removed`
  name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are committed
  together); `git revert <sha>` rolls back the whole batch.

## Generator correction (0.6-13)

**`body_span` truncated function bodies when it encountered braces inside literals—this has been
fixed.**

The old implementation located function bodies by balancing braces without distinguishing real code
from string/character literals or comments. Expressions such as `tokenize("{")` are common in Rust
source, so balancing was thrown off and the function body was truncated: the body of
`test_prefix_info_lbrace` was previously truncated to the end of the file, causing the “Assertion
Summary” to consume the rest of the file (`matchesx11 assertx24 …`) and the entry to be placed in
“Pending judgment” rather than “Retirement candidate”—a **misclassification**.

Fix: add `mask_noncode`, first replace the contents of string literals, character literals, line
comments, block comments (including nested ones), and raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (preserving newlines, line numbers, and line counts), and only then balance
the braces. **The mask is used solely to locate function-body boundaries**; assertion statistics and
the history gate still read the original source, and the criteria themselves have not been relaxed.
`--selftest` gained four cases (paired and unpaired braces in an ordinary string, braces in a raw
string and a block comment, and braces in a character literal), each followed by a sentinel test—the
old implementation found the wrong boundary in all four cases, while the new implementation finds
all of them correctly.

### Tests affected by the same bug: 11

Counting method: compare the **function-body boundaries before and after the fix** file by file and
test by test (the old implementation balanced braces literally; the new implementation balances them
after masking). Any entry with different boundaries is affected. Of 3,413 tests across the
repository, the old implementation found incorrect boundaries for **11**:

| File                                                   | Count |
| ------------------------------------------------------ | ----- |
| `src/frontend/core/lexer/tests/fstring.rs`             | 3     |
| `src/formatter/handlers/tests/expr.rs`                 | 2     |
| `src/driver/tests/manifest_error.rs`                   | 1     |
| `src/frontend/core/lexer/tests/literals.rs`            | 1     |
| `src/frontend/core/parser/pratt/tests/nud.rs`          | 1     |
| `src/frontend/core/parser/statements/tests/imports.rs` | 1     |
| `src/frontend/core/parser/statements/tests/types.rs`   | 1     |
| `src/frontend/core/parser/tests/expressions.rs`        | 1     |

### Before/after classification differences: 2

For the other 9, **8 affected only the “Assertion Summary” column** (the classification did not
change), and **1 did not even change the summary** (`test_fstring_close_brace_escape_preserved_raw`:
the old implementation omitted the closing `}` line, and that line contained no assertion token).
The eight summary changes are listed individually in the commit message.

| Test name                   | File                                          | Old classification                  | New classification                          | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending judgment / Pending judgment | Pending judgment / **Retirement candidate** | The real function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; there is no § section number and no issue/regression/defect/incident in either the file header or body ⇒ both the clause and history gates fail; the body has only an `is_some()`-style weak assertion ⇒ Retirement candidate (a candidate is not a verdict; the proof gate still requires human review)                                                              |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                      | Clause / **Pending verification**           | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” causing a false history-gate hit; the real function body contains no such wording ⇒ the history gate no longer applies; the file header contains verifiable references (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit, but the citation was not confirmed by the sampling audit ⇒ Pending verification |

The distribution consequently changed as follows: Clause 1,713 → 1,714 · History 314 → 313 · Keep
776 → 775 · Pending verification 2,121 → 2,122 · Pending judgment 412 → 411 · Retirement candidate
104 → 105. **The repository-wide `#[test]` count remains unchanged (3,413)**—this round changed only
the implementation of the criteria, not any test.

## Third retirement batch (executed 2026-11-07)

**Third batch: of 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were retired
and 3 were kept.** (a single-directory cluster = the tested module `middle::passes::codegen`;
criterion = all **three gates fail** under Part Seven of coding-rules.)

This batch retains the **Keep criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpora and integration tests
operate at the process-boundary layer and cannot replace a unit observation point.

- **2 entries retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its body is **verbatim identical** to
    `test_global_slot_store_then_load_roundtrip` in the same file (apart from the function name
    after comments are removed): both consist of `run_fixture()` + `assert_slot_is_42(&interp)`. Its
    doc comment claims to verify that “the `execute_module` entry path returns non-Void,” but the
    body never observes `execute_module`'s return value (`run_fixture` discards it with
    `.expect(...)`)—the stated intent is not implemented, and the body is a pure duplicate ⇒ zero
    criterion increment. Replacement coverage = `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)` has the same shape as the inline `Symbol` in this
    test). “A name that was never inserted cannot be found” and “it cannot be found after being
    popped” follow the same path in `SymbolScopeManager::lookup` (search each level with
    `scope.get(name)`, returning `None` when not found) ⇒ this test adds zero increment. Replacement
    coverage = `test_scope_nesting`.
- **3 entries kept**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that does
    not use direct serialized execution (the serialized variant is another path), and
    `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit observation point for the `id > 255`
    rejection branch of `OperandResolver::to_reg` (the bytecode layer has separate overflow checks
    and does not cover this function; no second case in the repository drives `to_reg` out of
    range). `is_err()` is a discriminating assertion (it would fail if the guard were removed), not
    merely a check that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are committed
  together); `git revert <sha>` rolls back the whole batch.

### One census blind spot found in this batch (**fixed in 0.6-15**, see “Generator Criterion Correction” below)

The census's “delegated assertion” pattern, `\b(assert|check)[A-Za-z_]*\s*\(`, could not match
helpers with digits in their names: because `[A-Za-z_]*` does not include digits, a call such as
`assert_slot_is_42(&interp)` was not recognized as an assertion—2 of the 5 candidates in this batch
were consequently misclassified as “no assertions in the body.”

After all 15 “Fails both” entries were reviewed (expanding helper names to include digits and
additionally recognizing the `match` + `panic!` form), **4 did in fact contain assertions**—3 used
the numeric helpers above, and 1 was `src/backends/interpreter/tests/weak.rs`'s `test_weak_from_arc`
(`match` + `panic!` form; test-specification rule 6.1 requires `assert!(matches!(...))`, but the
test does assert). The remaining 11 truly contained no assertions.

**Taking these 4 entries directly under the machine's “Fails both” classification would have wrongly
deleted tests that carried criteria**—the manual per-entry review in this batch prevented that; the
generator-side fix is described under “Generator Criterion Correction (0.6-15)” below.

## Generator criterion correction (0.6-15)

**Two criterion blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3,411)
and changes only how the generator detects whether a body contains assertions.

### What was fixed

1. **Digits were allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so a test containing such a call was
   treated as having “not a single assertion in the body.”
2. **The `match` + `panic!` form was added**: `match <expr> { … panic!(…) … }`—the assertion resides
   in one of the arms, so the `assert!` macro is not visible lexically (test-specification rule 6.1
   requires `assert!(matches!(...))`, but existing code contains this form). Detection method: scan
   the expression after the `match` keyword up to the first `{`, which opens the block; determine
   the block boundary by **brace balancing**; and only treat the entry as an assertion if `panic!(`
   occurs inside the block. **Detection operates on the masked lines**— braces in strings and
   comments do not participate in balancing, and `panic!` in a comment is not treated as an
   assertion.

### Classification differences: 3 (both the gate and disposition changed)

| Test name                                           | File                                           | Old classification                | New classification                  | Basis                                                                                                                                                                                                                                                        |
| --------------------------------------------------- | ---------------------------------------------- | --------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Fails both / Retirement candidate | Pending judgment / Pending judgment | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but its form was not previously recognized; it is now recognized as an assertion, while the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Fails both / Retirement candidate | Pending judgment / Pending judgment | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, which the old pattern could not match; it is now recognized as an assertion                                                                                     |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Fails both / Retirement candidate | Pending judgment / Pending judgment | The same applies (the serialization round-trip entry)                                                                                                                                                                                                        |

Another **77 entries changed only the “Assertion Summary” column** (the gate and disposition did not
change): most summaries gained `match_panicxN` because their bodies contain the `match` + `panic!`
form, and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3 entries;
`src/package/tests/cache.rs`: 1 entry—helper names containing digits).

**The relaxation changes only the “Fails both” tier**: this tier is the machine's **confident
verdict** (not a single assertion in the body), and its criterion is a hard requirement; a
“Retirement candidate” is only a pool awaiting human review, so the size of that pool is not a
verdict. All other classifications, including the weak-assertion pool, continue to use the original
criteria. Result: gates—Fails both 14 → 11 · Pending judgment 923 → 926; dispositions—Retirement
candidate 103 → 100 · Pending judgment 411 → 414.

### Review of the current 11 “Fails both” entries

After all 11 repository-wide “Fails both” entries were read in their original form, **all 11 truly
contained not a single assertion** (including no `assert*` / `check*` helper, no `match` + `panic!`
form, and no `#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                     | Review conclusion                                       |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls, merely guaranteeing no crash                                         | Truly no assertions (only proves that it did not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains a `context()` handle and discards it                                                    | Truly no assertions                                     |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` values, obtains their contexts, and discards them                 | Truly no assertions                                     |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Truly no assertions                                     |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Truly no assertions                                     |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Truly no assertions                                     |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Truly no assertions (only proves that it did not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Truly no assertions (only proves that it did not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Truly no assertions (only proves that it did not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (inside the wasm32 cfg gate)                            | Truly no assertions                                     |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Truly no assertions                                     |

Five of these (`test_normalizer_context` and the four entries in reducer.rs) were kept in the
0.6-11a decision table because **no alternative coverage could be identified**; this review reaches
the same conclusion.

### Reverse spot check: was the relaxation too broad?

Five entries were selected with a fixed seed (20261107) from the 88 newly recognized as assertions,
and their original source was read to confirm that they genuinely assert:

| Spot-check entry                                            | File                                                 | Assertions in the original source                                                                                                                 |
| ----------------------------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm; `panic!("Expected AssocType")` if it does not match                                                   |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; `panic!("expected InvalidPackage, got …")` if it does not match                       |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | An `assert_eq!` comparing the constraint type in the matching arm; `panic!("不是 Dynamic 变体…")` if it does not match                            |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; `panic!("Expected TokensDelta variant")` if it does not match                             |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm that verify the error code and message; `panic!("不是 Disproved…")` if it does not match |

All 5 assert a concrete value or variant (replacing the implementation with another correct path
would turn them red)—**the relaxation did not go too far**. The reverse controls were also added to
`--selftest`: a `match` without `panic!`, and a `panic!` that occurs only in a comment; neither may
be recognized as an assertion.

### The criterion has teeth (developmental proof)

When the generator was reverted to the old implementation (`HELPER_RE` without digits and `match` +
`panic!` detection disabled), all the newly added `--selftest` cases **failed**, with exit code 1;
the new implementation passes all of them.

### Rollback

The generator and census table are committed together; `git revert <sha>` restores the whole state.

## Fourth retirement batch (executed 2026-11-07)

**Fourth batch: of 10 retirement candidates in the directory cluster `src/backends/interpreter/`
(the interpreter backend's test directories), 1 was retired and 9 were kept** (a single-directory
cluster; all three files were read before making any decision: 4 entries in `tests/bytecode_load.rs`
· 2 in `tests/weak.rs` · 4 in `executor/tests/debug.rs`). Criterion = the **three gates** under Part
Seven of coding-rules; Keep criterion = “a unit-level observation point can only be replaced by
another unit test; corpora/integration operate at the process-boundary layer”; **deletion requires
identifying a concrete replacement test by name—if it cannot be identified or understood, the entry
is kept**.

- **1 entry retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, one step, then obtain
  `capture_stack`) and makes a **strictly stronger** assertion: it asserts that the stack is
  nonempty and that `stack[0].function_name == "main"` (pinning the top-of-stack position), whereas
  the retired entry asserts only `stack.iter().any(|f| f.function_name == "main")` (any position is
  sufficient) —the former being true implies the latter ⇒ zero criterion increment.
- **9 entries kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each entry in its
  original form, each is the **sole unit observation point** for a particular property (the distinct
  magic-number and version branches under load, the YXBC routing layer, both sides of Weak's
  Some/None behavior, stepping with no frame, the stack pop in step_out, and an empty stack after
  running to completion). No unit test capable of replacing them could be identified ⇒ they were
  kept under the hard requirement. The rationale for each is in the commit message (the decision
  table is not included on this page).
- **Figures**: repository-wide `#[test]` 3,409 → 3,408; 1 deletion = `git diff` counts `-#[test]` 1
  line and `+#[test]` 0 lines; the dominant test, `test_capture_stack_during_execution`, passes in
  isolation. Census: Retirement candidate 99 → 98 · Pending judgment 925 → 924 · Clause 1,713 ·
  History 313 · Proof 447 · Fails both 11 · Pending verification 2,121 · Keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are committed
  together); `git revert <sha>` rolls back the whole batch.

## Fifth retirement batch (executed 2026-11-07)

**Fifth batch: 1,353 unit tests were retired in bulk under the mechanical rule “for the same symbol
and result category, keep only the strongest one”** (only unit tests under `src/**/tests/**` were
changed; not a single test on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without per-entry argument)**:
  - Tested symbol = a repository-internal symbol called by the test body (including one level
    propagated through a helper function in the same file). When multiple symbols are reached,
    classify by the **primary symbol** (the first repository-internal call). Symbols are qualified
    by their in-repository path and are not merged across modules based on bare names.
  - Result category = a concrete value / a particular error code (E code) / a particular variant
    match / only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when strengths are equal within a group,
    retain the first entry in the file.
  - **Keep** a test that asserts multiple categories (when the primary category cannot be
    determined); do not guess.
- **Three exceptions (not one was removed)**: ① the name or comment cites `issue #` / regression /
  defect / incident (history gate); ② the symbol has only one test (removing it would leave the
  symbol without a unit observation point); ③ the test uses `#[should_panic]` and is the symbol's
  only should_panic case. **Zero** of the 313 history-gate entries and 11 “Fails both” entries were
  retired.
- **Figures**: repository-wide `#[test]` 3,408 → 2,055; 1,353 deletions = `git diff` counts
  `-#[test]` 1,353 lines and `+#[test]` 0 lines. Census by gate (current values after the 0.6-19
  abolition of the sampling audit): Clause 808 · History 313 · Proof 424 · Pending judgment 499 ·
  Fails both 11. Census by disposition (current values): Keep 737 · Pending verification 1,054 ·
  Pending judgment 203 · Retirement candidate 61. The batch's retirement count by gate was: Clause
  902 · Pending judgment 428 · Proof 23 (the current gate/disposition values differ from those at
  the close of the fifth batch because 0.6-19 reclassified 9 entries “audit-confirmed genuine
  support” as Pending verification).
- **Cleanup following the deletions**: helper functions used only by deleted tests, imports that
  became invalid, and struct fields that became unused were removed as well
  (`cargo clippy --all --all-features --all-targets -- -D warnings` reported 0 warnings).
- **Two out-of-bounds deletions that must be recorded**: 29 entries that the census originally
  classified as “Keep” were nevertheless deleted by this batch's rule—23 current-state anchors
  (names containing unchanged/anchor/guard/preserve/baseline, many of which were false positives
  caused by domain terms such as “guard” and “preserves,” for example
  `test_while_guard_scope_balanced`) and 6 entries whose clause support had been audit-confirmed.
  This batch followed the closed list of three exceptions on the gate surface and did not
  additionally protect these two categories; to restore them, fill them back in using the
  Keep/deletion comparison table on this page.
- **Failure and abolition of the sampling audit**: the 40-entry sample was drawn from the test pool
  with a fixed seed, and after the fifth batch's retirements, 38 entries in the original sample no
  longer existed. The audit's `--check` therefore consistently reported “missing 38, extra 38.” The
  sampling audit was abolished and deleted in 0.6-19 (the script, its data file, and the generator's
  dependency on it were removed together); see “Abolition of the Sampling Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are committed
  together); `git revert <sha>` rolls back the whole batch.

## Sixth retirement batch (executed 2026-11-26)

**Sixth batch: 28 tests were retired because their mechanism was removed during the 4.9.9 narrowing
round; another 4 prohibition criteria had never entered the repository.** This batch does not use
the three gates to decide whether tests “should be kept.” Instead, the mechanism under test was
**rolled back as a whole**: criteria written in the first six rounds of 4.9.9 for the downstream
ambiguity mechanism (candidate-provider priority / candidate-signature comparison /
owner-compatibility inference / IR-side named-argument fallback / imported-name resolution point
E5006 prohibition) were retired along with the mechanism—the mechanism no longer exists, so the
tests have no subject. These deletions are registered as a “batch” under coding-rules 7.3 and do not
enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 deleted: 27
    downstream-mechanism criteria from the first six rounds + 1 alias-import named-argument
    criterion). The 2 retained entries pin the minimal fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired as a
    file—the file existed only in an intermediate 4.9.9 commit, and neither the parent commit nor
    that version's checked-in table included it; after the prohibition was withdrawn, there was no
    subject under test, so this batch does not decrement the checked-in table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the candidate-injection surface for alias imports was rolled back, so the fixture's
    behavior no longer holds); the same-named corpus differential-baseline entry was deleted in the
    same batch. The baseline figures are stated separately: **relative to the immediate parent
    commit `ac810e97`, 405 → 404 lines** (the intermediate state had included the fixture);
    **relative to the pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 for the base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applies**: the 2 retained entries = **history gate** (they pin a real defect
  registered in 4.9.9: a cross-unit named argument could not obtain the declaration-time
  formal-parameter name, leaving `E1014 available` empty). Most of the 28 retired entries were
  originally history-gate criteria, but their reason for deletion was **not** the three gates—they
  were not judged unworthy; the mechanism under test was rolled back.
- **Replacement coverage**: cross-unit named arguments for bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so it has no replacement
  criteria; the 4.9.8 dispatch-attribution criteria (10 driver entries + 5 integration entries) are
  retained unchanged.
- **Restoration**: `src/middle/lower/tests/query.rs`'s
  `test_method_param_info_empty_name_table_returns_none` was restored in the same batch (the
  empty-name-table guard for `method_param_info` is retained; this shape is unreachable under the
  public syntax and is a defensive guard, whose unit test merely prevents accidental deletion).
- **Figures** (after this batch's regeneration): repository-wide `#[test]` 2,680 entries / 334
  files; the previous checked-in table had 2,688 entries → the current tree has 2,680 (−8); the
  current tree has 1 entry absent from the old table, and the old table has 9 entries absent from
  the current tree; 0 same-key rows had their content recomputed.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  committed together); `git revert <sha>` rolls back the whole batch.

## Abolition of the sampling audit (0.6-19)

**Rationale**: The sampling audit from 0.6-10 measured the “genuine support rate” of clause
references, but after 0.6-18 the Keep rule no longer examines references (it changed to “for the
same symbol and result category, keep only the strongest one,” and the test pool shrank from 3,408
to 2,055). Of the original 40 samples, 38 no longer existed, so the audit's `--check` consistently
reported “missing 38, extra 38”; retaining it would only produce a permanent warning. It was
therefore **abolished and deleted**.

**What was deleted**: the sampling-audit script under `scripts/dev/` (the one that reproduced the
40-entry sample with a fixed seed) and its JSON data file (the 40 per-entry decisions and
rationales).

**The generator's dependency was removed at the same time**: the generator previously read that JSON
and classified “audit-confirmed genuine support” as “Clause gate + Keep”; that branch was
removed—**clause references no longer have an “audit-confirmed” tier** and uniformly fall under
“Clause / Pending verification.”

**Distribution change** (all 2,055 repository-wide `#[test]` entries remain unchanged, and the TSV
was regenerated): Keep 746 → 737 (−9: the 9 entries previously audit-confirmed as genuine support
fell back to Pending verification); Pending verification 1,045 → 1,054; by gate: Clause 811 → 808,
Pending judgment 496 → 499 (all others unchanged: History 313 · Proof 424 · Fails both 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are committed together); `git revert <sha>` rolls back the whole batch.

## Rerun and Self-Check

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs produce byte-identical output)
python scripts/dev/test-gate-census.py --check    # CI/before commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-tests (does not scan the repository)
```

The generator performs lexical classification only, and its boundaries are stated honestly:

- **Delegated assertions are identified only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name does not begin with either prefix, it will be
  misclassified as “no assertions”—all 26 entries in the first batch (21 retired / 5 kept) and all
  18 entries in the second batch (11 retired / 7 kept) had their function bodies manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: when locating a function body, the generator
  balances braces; braces in strings/character literals or comments throw the balance off, causing
  the body to be truncated—the body of `test_prefix_info_lbrace` (which contains `tokenize("{")`)
  was previously truncated to the end of the file, causing the “Assertion Summary” to consume the
  rest of the file and the entry to be classified as “Pending judgment” rather than “Retirement
  candidate.” The generator now first masks non-code regions (strings / character literals / line
  comments / block comments / raw strings) and then balances the braces; see “Generator Correction”
  below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not allow digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions—tests containing such calls were
  misclassified as having “not a single assertion in the body.” At the time, 4 of the
  repository-wide 15 “Fails both” entries actually contained assertions (3 numeric helpers + 1
  `match` + `panic!` form). The name portion has now been expanded to `[A-Za-z0-9_]*`, and
  recognition of the `match` + `panic!` form has been added; see “Generator Criterion Correction”
  below.
- **The proof gate is not judged**: every test that fails the preceding two gates is classified only
  as “Pending judgment” or “Retirement candidate”; the generator never declares that it “should be
  deleted.”
- **No cross-file deduplication**: exact duplicate tests are not identified in this table (0.6-2
  measured them at only 1%, so they do not constitute a retirement surface).
- **All clause references require verification**: a verifiable section number in the file header
  means only that the test “maps to a specific clause that can be cited”; it does not mean that the
  citation supports the assertion. The machine does not judge whether it does, so a clause hit stops
  at “Pending verification” and must be verified by a human before it can be kept.
