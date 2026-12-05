# Coding Rules

> **This document is the sole authoritative source for YaoXiang code-change rules.** It precisely
> specifies the rules and contains no current-state diagnosis or historical rationale. Historical
> incident evidence and decision rationale are documented in
> [08-maintenance-mechanism.md](architecture/08-maintenance-mechanism.md) (diagnosis record from
> 2026-10, archived with RFC-039); references to external conventions (Go / rustc, etc.) are in the
> same document. Execution entry point: [HOWTO.md](HOWTO.md) (pre-work self-check) → this document
> (rules) → PR template (mandatory upon submission).

## Part One: The Three Prohibitions

### Prohibition One: Do Not Invent New Concepts

Before adding any `pub` type / enum / constant table / concept, all four criteria below must pass. A
match on any one of them is a violation:

| Criterion                                  | Rule                                                                                                                                                                                    |
| ------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Overlapping responsibilities            | The new item's variant name overlaps an existing item's variant name by ≥ half, and their responsibilities overlap → violation                                                          |
| B. Insufficient call sites                 | The new `pub` item has < 2 call sites (only the definition site + the sole call site) → violation; there is no way to establish that it is a concept rather than a local implementation |
| C. Disambiguating alias required           | An alias of the form `use … as XxxBinOp` is needed to distinguish items with the same semantics → violation                                                                             |
| D. Differences bridged via a synonym table | Differences are bridged through hand-written string matching → violation; exhaustive handling or explicit conversion is required                                                        |

### Prohibition Two: No Accumulation of Responsibilities

A module has only one kind of responsibility. There is no line-count / size / file-size gate—size
problems are solved through separation of responsibilities, not through numbers.

| Criterion                             | Rule                                                                                                                                                                                                                                                             |
| ------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Responsibility category            | The new code does not belong to any of the target module's **existing responsibility categories** (category 2 and above) → violation; create a new module or move the existing code for that responsibility as well. **Human judgment; it cannot be mechanized** |
| B. Bypassing the authoritative source | A table entry is added without updating the sole authoritative source (by hand-copying outside the authoritative table) → violation                                                                                                                              |
| C. Boundary erosion                   | Any new cross-layer dependency (L2→L3, L4→L1/L2), `include!`, or `pub(crate)` cross-layer leak is added → violation. **Machine-enforceable and checked by CI**                                                                                                   |

### Prohibition Three: Refactor, Not Patch

| Criterion                 | Rule                                                                                                                                                                           |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| A. Synonymous duplication | The same behavior appears in ≥ 2 places (alias / conversion / stage wiring / error mapping) → violation; it must be promoted to a shared layer                                 |
| B. Excessive fan-out      | A single change requires synchronously updating ≥ 3 existing synonymous mappings → **classified as an architectural change**; stop work and follow the design-document process |
| C. New entry point        | An “Nth entry point / table entry” is added instead of being registered in the declarative stage table → violation                                                             |

## Part Two: Decision Procedure (D0–D4)

Every code change passes through five gates in order. Each gate is a decidable Boolean condition;
**stop as soon as one is triggered**:

```
D0  门禁本次改动是否触碰任何一张已存在的表（错误码/opcode/类型/入口阶段）？
             ├─ 是 → 能指出该表的唯一权威实现模块吗？
             │        ├─ 能 → 继续
             │        └─ 不能 → ⛔ 停止。先建立权威源
             └─ 否 → 继续
                    ↓
D1  防生造去掉新概念后，能否用「既有概念 + 参数」表达同样的语义？
             ├─ 能 → ⛔ 禁止新增。理由记入 PR
             └─ 不能 → 继续
                    ↓
D2  防并行新概念是否与某既有概念同语义（变体名重合 ≥ 半数）？
             ├─ 是 → 有 From/TryFrom 转换且机检吗？
             │        ├─ 有 → 继续
             │        └─ 无 → ⛔ 合并为一份（禁止用 import 别名区分）
             └─ 否 → 继续
                    ↓
D3  补丁?    依次判定，命中即止：
             1) 同一行为需在 ≥2 处复制？        → 是 → ⛔ 必须提到共享层
             2) 需要新增"第 6 个入口"？         → 是 → ⛔ 禁止手工接线，改为登记进阶段表
             3) 一次修改要改 ≥3 处同义映射？   → 是 → ⛔ 判定为架构变更，停工走设计文档
             4) 以上皆否                       → 允许局部补丁，但必须附带回归测试
                    ↓
D4  职责?    本次新增代码属于目标模块已有的职责类别吗？
             ├─ 否（第 2 类及以上）→ ⛔ 新建模块，或把该职责的现有代码一并搬过去
             └─ 是 → 合规
```

**Trade-off criteria (applicable throughout D0–D4)**: Grounds for rejecting a proposal may be based
**only** on **correctness** and **readability**; the **size of the change surface**, **whether a new
mechanism is introduced**, and **implementation cost** do **not** constitute grounds for rejection.
This runs in parallel with Prohibition One without contradiction—Prohibition One constrains
**whether concepts are duplicated**, whereas this provision constrains **whether the grounds for a
trade-off are valid**: any proposal rejected on the grounds of change surface or a new mechanism
must be sent straight back during review.

For trade-offs requiring a user decision—architectural choices, semantic deviations, whether to
register something, breaking changes, or priority ordering—provide all four items required by the
repository-root `AGENTS.md` section “When Requesting a User Decision (Mandatory)”: situation +
evidence, item-by-item pros and cons, an explicit recommendation + cost, and breaking changes named
explicitly.

**Semantic-fix triage (the triage criteria from 07)**: Retain D0–D4 in full, and add one further
step: labeling the **error type**—**categories A/B/C** (the old behavior was **not a success**:
crash/stack overflow, silent failure, silent mismatch, silent no-op, silently wrong answer) may be
corrected in passing during the refactoring, provided that there is **red before green + no change
to the externally observable behavior of programs that previously succeeded + registration in the
same commit + regeneration of the baseline in the same commit + manual review**; **categories
D/E/F** (changing the observable behavior of programs that previously succeeded, external contract
tables, or RFC-level design changes) **must first be adjudicated by the user**. See
[07 §Semantic-fix triage criteria](architecture/07-equivalence-oracle.md) for the expanded criteria;
add a line reading “Error type (A–F)” to the PR required block.

## Part Three: Red Lines (Review Must Reject)

1. **Do not change code you have not reviewed**—if you have not opened the file being changed or
   grepped for related references, you may not modify it
2. **Do not leave core functionality as a deferred implementation**—do not add `todo!()`,
   `unimplemented!()`, or silent-discard patterns such as `Vec::new() // Not implemented yet`, nor
   indefinite “standalone issues”. Fix them immediately upon discovery, or register them as tasks
   for the current phase
3. **Do not delete tests or relax criteria merely to turn the lights green**—inability to do so is
   an implementation defect; report it honestly and reassess, rather than treating it as a reason to
   change the criteria. **Test admission and retirement follow Part Seven**: a test may be retired
   only if it fails all three gates (clause / incident history / proof); “delete it because it is
   red” must always be rejected
4. **Do not use import aliases to bridge concepts with the same semantics**
5. **Do not add `include!` or new reverse cross-layer dependencies; `pub(crate)` cross-layer leaks
   may only decrease, never increase**
6. **The PR required block must be completed truthfully**—if the name of the D0 authoritative-source
   module cannot be provided, it was not investigated, and the PR must be sent straight back; if
   “Error type (A–F, according to the triage criteria in 07)” is omitted or does not match the
   actual change, the PR must likewise be sent straight back

## Part Four: Division of Labor Between Machines and Humans

**Delegate mechanical problems to tools; reviews should focus only on non-mechanical issues.**

| Category                                                                                                                        | Executor                                                                   |
| ------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| Formatting, linting, table consistency, boundary erosion (Prohibition Two C), test wiring, and cross-layer dependencies         | Tools: `cargo fmt` / `clippy` / `build.rs` gates / `scripts/ci/check-*.py` |
| Responsibility-category determination (Prohibition Two A), D3's “patch or architectural change” decision, and waiver rationales | Humans: PR required block + review                                         |

**Write corrections directly into the text, without an old-versus-new comparison**: when
documentation or a comment does not match reality, rewrite the passage to match reality and delete
the old wording; do not retain the old text and append a “revision note” or “formerly …, now …”
comparison—readers should not have to read what is wrong before what is right. Evidence from the
correction process (red→green, before/after diff, adjudication number) belongs in the commit
message, not in the corrected passage. Work orders/change lists (such as `02` §Change List) are
exempt.

## Part Five: Waiver Mechanism

- Waivers to machine-enforced criteria must always use an inline `// reason: <reason>` comment
- The number of waivers itself is included in the gate report, and each one must be reviewed
  individually
- A waiver is an **exception credential**, not a **routine practice**; when the same kind of waiver
  appears for the second time, the correct action is to change the rule or criterion, not to add a
  third waiver

## Part Six: Code Review Checklist

Review each PR against the following items:

- [ ] **D0** Does the change touch any table? Which module is that table's sole authoritative
      implementation?
- [ ] **D1** Can the new concept be expressed with an existing concept + parameters? If not, where
      is the rationale documented?
- [ ] **D2** Is it semantically equivalent to an existing concept? Where is the conversion? Is an
      import alias needed?
- [ ] **D3** Does the same behavior appear in ≥ 2 places? Was an entry added instead of being
      registered in the stage table? Will one change require modifying ≥ 3 synonymous mappings?
- [ ] **D4** Does the new code belong to one of the target module's existing responsibility
      categories?
- [ ] **Silent channel** For a “register–consume” mechanism (one party registers data and another
      consumes it, such as SemanticDB, proof_calls, or an obligation ledger), are the producer-side
      and consumer-side direct-drive tests delivered in the same batch? If the consumer-side test
      manually constructs registered data while the producer side has no direct-drive evidence, the
      mechanism exists only superficially and the data flow never actually occurred—send it back
      (three existing cases: proof_calls, declaration-driven comparison, and LSP semantic indexing)
- [ ] **Boundary** Has the boundary been eroded? Any new cross-layer dependency / `include!` /
      `pub(crate)` cross-layer leak?
- [ ] **Check admission** Which of the three gates in Part Seven does the newly added test / gate
      pass? Where is the basis documented? (For one that passes the **Proof** gate, also answer: if
      it were replaced with another correct implementation, would it turn red?)
- [ ] **Division of labor** Are mechanical problems covered by tools? Is the review spending time
      only on non-mechanical issues?

## Part Seven: Admission and Retirement of Checks and Tests

**A green light proves nothing.** Checks have only negative epistemic value: what they prove is that
“on this occasion, it did not fail at this point.” Whether a check is worth having depends solely on
whether it guards a property that has been explicitly written down; if that cannot be answered, it
is not safety—it is a tax on people who follow the rules.

### 7.1 The Sole Validation: Replace It with Another Correct Implementation—Will It Turn Red?

| Result            | Meaning                                                                                                                      | Disposition                                          |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| Turns red         | It freezes an **implementation choice** (rendered text, message wording, exact line number, shape of the internal structure) | Characterize it; **do not admit it as a gate check** |
| Does not turn red | It guards a **property**                                                                                                     | Legitimate check                                     |

Any check that “freezes the current output wholesale” (a full snapshot, byte-for-byte comparison)
will inevitably turn red once it is replaced with another correct implementation—by definition, it
cannot pass this gate.

Implication: the atomic unit of a test is not “one test,” but **a falsifiable distinction**. Writing
N tests for the same code path, the same class of input, and the same assertion intent provides zero
incremental information; the number itself—“this repository has thousands of tests”—is not evidence
of anything.

### 7.2 Admission: Three Gates

A new check must pass at least one of the following gates and document the basis in a header comment
in the test file or in the commit description:

| Gate                 | What must be provided                                                                                                                       |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| **Clause**           | Identify the specific SPEC / RFC clause                                                                                                     |
| **Incident history** | Identify a real failure: which change, which defect, and how it was exposed at the time                                                     |
| **Proof**            | ① What is the property? ② Why **must** it hold, independently of implementation choices? ③ Why is this test its cheapest observation point? |

The three gates are **not equivalent**: a clause is an external constraint and may be ambiguously
worded; incident history covers only the one occurrence; **proof covers an entire class of
properties** and is therefore the most durable over time—its value lies not in what it caught in the
past, but in the class of violations it blocks.

The third gate must have teeth. Everyone can say “This is an invariant,” yet for the vast majority
of things described this way, what is actually frozen is the current implementation. All three gates
share the validation in 7.1: if replacing the checked implementation with another correct
implementation makes the check turn red, return it to characterization—it is not proof, but a freeze
disguised as proof.

### 7.3 Retirement: Reversed Burden of Proof

Run existing checks through 7.2: **keep any that can pass one of the gates; delete any that pass
none.** There is no “observation period,” “downgrade to advisory,” or “mark as characterization and
retain”—all three merely keep alive something whose basis cannot be articulated.

- **Deletion is not an irreversible operation**: history is in git, and it can be retrieved from a
  commit when needed. Precisely because it can be retrieved, “delete first, retrieve if needed” is
  better than “keep everything”;
- Deletions are performed in batches, with one commit per batch, and each batch can be reverted as a
  whole;
- For each batch, the commit message records “what was deleted, which gate it was judged against,
  and whether alternative coverage exists.”

### 7.4 Cost Discipline

Cost and justification are unrelated. Cost must be measurable (using the repository's existing
`cost:` resource-profile marker) and must be included in the gate budget. **Do not use “CI is
parallel, so it does not matter” as a rationale**—parallelism saves wall-clock time, not each
person's local self-check time, and only the latter is paid every day.

### 7.5 Boundary with Red Line 3

Red Line 3 concerns **motivation** (changing a criterion to make CI green), whereas this section
concerns **cost-benefit** (whether the check is worth it); the two do not conflict.

**Arbitration order in the event of a conflict (mandatory)**: ① Is it red now because the
**implementation is wrong** or the **criterion is wrong**? ② If that cannot be answered, do not
delete it and do not change the criterion; ③ If the **criterion is wrong**, retire it through 7.3
rather than changing the assertion.
