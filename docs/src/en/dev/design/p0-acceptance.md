---
title: 'P0 Acceptance Corpus and Baseline Snapshot'
description: 'Existing corpus selected for P0 acceptance, baseline subset, and review commands'
---

# P0 Acceptance Corpus and Baseline Snapshot

> **Snapshot**: `tests/baselines/corpus-parity.jsonl` at `9676bd31b`.
>
> **Scope**: The P0 acceptance corpus is selected from the existing three-tier corpus and **adds no
> test semantics**; it covers positive and negative forms of Π/Σ/refinement/evidence/termination.
> The full baseline remains `corpus-parity.jsonl`; this document provides the P0 subset for P0
> closure review.

## 1. Corpus Inventory

| #   | File                                                                                     | Expected            | Coverage                                     |
| --- | ---------------------------------------------------------------------------------------- | ------------------- | -------------------------------------------- |
| 1   | `tests/yaoxiang/02-type-system/refinement/call_arg_evidence.yx`                          | Behavioral test     | Call-site evidence                           |
| 2   | `tests/yaoxiang/02-type-system/refinement/return_refinement.yx`                          | Behavioral test     | Return-position refinement                   |
| 3   | `tests/yaoxiang/02-type-system/refinement/type_level_evidence_path.yx`                   | Behavioral test     | Type-level evidence                          |
| 4   | `tests/yaoxiang/02-type-system/generics/const_arg_evidence_forms.yx`                     | Behavioral test     | Compile-time value argument evidence         |
| 5   | `tests/yaoxiang/02-type-system/termination/explicit_termination_measure_loop.yx`         | Behavioral test     | Explicit measure loop                        |
| 6   | `tests/yaoxiang/06-compile-errors/refinement/call_arg_no_evidence_err.yx`                | Compile error       | Missing call-site evidence                   |
| 7   | `tests/yaoxiang/06-compile-errors/refinement/witness_field_read_err.yx`                  | Compile error       | Witness value-level read (E1114)             |
| 8   | `tests/yaoxiang/06-compile-errors/refinement/return_refinement_multi_arg_literal_err.yx` | Compile error       | Return-position multi-argument predicate     |
| 9   | `tests/yaoxiang/06-compile-errors/generics/const_arg_missing_evidence_err.yx`            | Compile error       | Missing compile-time value argument evidence |
| 10  | `tests/yaoxiang-multifile/record-evidence-import/main.yx`                                | Multi-file behavior | Cross-module Σ evidence                      |
| 11  | `tests/yaoxiang-multifile/record-evidence-import-violation/main.yx`                      | Multi-file error    | Cross-module evidence violation              |
| 12  | `tests/yaoxiang-multifile/record-evidence-witness-premise/main.yx`                       | Multi-file behavior | Witness as premise                           |
| 13  | `tests/yaoxiang-multifile/record-evidence-source-drift/main.yx`                          | Multi-file error    | Evidence source drift                        |

## 2. Baseline Subset

`tests/baselines/p0-acceptance.jsonl` is a **read-only snapshot** filtered from
`tests/baselines/corpus-parity.jsonl` according to the 13 files above, with 13 lines in total; its
record format is consistent with the full baseline (expectation / file / check / run). The full
baseline remains authoritative in `corpus-parity.jsonl`.

## 3. Review Command

```bash
# Check only the P0 subset; run check-corpus-parity.py separately for the full baseline
python scripts/ci/check-corpus-parity.py \
  tests/baselines/p0-acceptance.jsonl \
  corpus-current.jsonl
```

The behavioral probe command for the full corpus can be found in the header of the
`examples/corpus_probe.rs` file; this subset does not replace the full baseline gate.

## 4. Boundaries

- This inventory is an **acceptance selection**, not a new corpus, and does not change the
  expectation of any test.
- The red-state cases for “unknown type/TypeVar/MetaType” in P0-04 currently have no stable
  source-level representation and have not been included in this subset; they remain in the P0-04
  red-state inventory and will be added once the implementation boundaries are clear.
- The file timestamps and record order of the baseline subset remain consistent with those of the
  full baseline; if the full baseline is regenerated, the subset must be re-filtered in sync and
  manually reviewed.
