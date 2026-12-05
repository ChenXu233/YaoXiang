# Repository Maintenance Mechanism and Code Placement Decision Procedure

> **The rules themselves have been migrated (2026-10-05)**: The **precise rule descriptions** for
> the three prohibitions, D0–D4, red lines, and review checklist are in
> [coding-rules.md](../coding-rules.md)—the sole long-term authoritative source. This article is
> retained as an **October 2026 diagnostic and decision record**: incident evidence, line numbers,
> references to external conventions, and arguments for rejected proposals, to live and die with
> RFC-039. When applying these rules, cite coding-rules.md, not this article as the source of the
> rules.

> **Supporting design document**. This article is a supporting document for
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). It documents the
> repository maintenance mechanism and decision criteria; it does not produce compiler code.

## Position and Scope

This article defines an executable procedure for **where new code should go, how it should be
written, and when work must stop for refactoring rather than patching**. There are three
prohibitions:

1. **Do not invent**—before introducing a concept, you must prove that it does not duplicate an
   existing concept.
2. **Do not accumulate responsibilities**—a module has only one kind of responsibility; create a new
   module when adding a new responsibility.
3. **A patch was applied where a refactor was required**—every change must first pass through the
   decision procedure.

**This article covers**: the decision procedure for adding or modifying code, machine-checkable
rules, and the code review checklist.

**This article does not cover**: the four-layer model and directory structure (see `01-routing.md`),
stage contracts (see `02`), or concrete refactoring designs (`03`–`07`).

## Current State: Why This Mechanism Is Needed

This repository has **both mature countermeasures and the same maladies, each of which has occurred
at least once**. The incidents that have been confirmed are:

| Incident                                                                                                                                                                                                                                          | Scale                                                                                       | Violated prohibition                                            |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| 3 parallel type representations (`ast::Type` / `MonoType` / `ir::Type`) + a serialized `type_table`, with differences papered over by a hand-written synonym table `"Int" \| "int" \| "i64" => ...`                                               | `ir.rs:3` re-exports via `pub use`; `mono.rs:618-643` contains the synonym table            | Invention + patch concealment                                   |
| 2 parallel operator enums (`ast::BinOp/UnOp` vs `const_data::BinOp/UnOp`), **without any `From`/`TryFrom`**, distinguished through import aliases `AstBinOp`/`CEBinOp`/`B`; the bytecode layer has a third set (`BinaryOp`/`UnaryOp`/`CompareOp`) | Aliases begin in 5+ files; `const_eval.rs:185-216` contains a hand-written lossy conversion | Invention                                                       |
| 5 compiler entry points that each manually wire together the stages                                                                                                                                                                               | Behavior differs in 11 places                                                               | Patch concealment                                               |
| 8 test subtrees that never participate in compilation because the parent module omitted `mod tests;`                                                                                                                                              | 1005 lines / 78 tests never ran                                                             | Responsibilities were not separated (tests had nowhere to live) |
| **`ir_gen.rs` has 8448 lines because it simultaneously handles 6 unrelated responsibilities** (symbol table / module-level globals / statement lowering / constant folding / loop iteration / call dispatch)                                      | —                                                                                           | **Responsibility accumulation**                                 |
| **`From<BytecodeFile>` has 1400 lines because the entire file structure was stuffed into one `From`**                                                                                                                                             | —                                                                                           | **Responsibility accumulation**                                 |
| `include!` was used to concatenate 1547 lines, and the file had no module identity (**handled in P5 5.1**)                                                                                                                                        | The repository's only `include!` has been eliminated                                        | Responsibility accumulation                                     |
| **At the same time**, `build.rs` applies a build-time hard gate to error codes, immediately calling `panic!` when they are inconsistent                                                                                                           | 145 codes + `--fix` remediation                                                             | — This is a positive example                                    |

**Key observation**: Positive examples and incidents exist in the same repository. The difference is
not capability, but whether there is a mechanism that turns "taste" into machine-checkable rules.
`build.rs:19-55` has already proven that this path is feasible—**all this mechanism needs to do is
extend it**.

## Target Design

### Operational Definitions of the Three Prohibitions

Each prohibition is given **measurable criteria**, rather than slogans.

#### Prohibition One: Do Not Invent

Before adding any `pub` type, enum, constant table, or concept, all four criteria must pass for the
addition to be compliant:

| Criterion                                            | Content                                                                                                                                                                     | Supporting incident in this repository                                                |
| ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| **A. Responsibility overlap detection**              | The new item has **at least half its variant names in common** with an existing item and their responsibilities overlap → violation                                         | 3 sets of operator enums (ast / const_data / bytecode)                                |
| **B. Insufficient call sites**                       | The new `pub` item has fewer than 2 call sites (only the definition and one call site) → violation. It cannot be shown to be a "concept" rather than a local implementation | —                                                                                     |
| **C. Disambiguation alias required**                 | An alias such as `use … as AstBinOp` / `CEBinOp` / `B` is needed to distinguish items with the same semantics → violation                                                   | `const_eval.rs:19,1061`, `ownership.rs:19`, `termination.rs:15,226`, `ir_gen.rs:2317` |
| **D. Differences papered over with a synonym table** | A new or modified item uses hand-written string matching to bridge differences → violation; it must use exhaustive handling or an explicit conversion instead               | `mono.rs:618-643`                                                                     |

> **External basis**: Go's official Code Review Comments explicitly state: **"Do not define an
> interface before there is a real use for it; it is difficult to determine which methods are
> needed, and even harder to determine whether the interface is needed at all"**
> (https://go.dev/wiki/CodeReviewComments ). Another statement in the same document, **"good package
> names should not need renaming"**, corresponds directly to criterion C.

#### Prohibition Two: Do Not Accumulate Responsibilities

> **Decision (2026-10-03, ChenXu233)**: **Do not impose line-count, size, or file-size gates.** This
> repository's scale problem is not solved with numbers, but with **semantic separation**—that is,
> "one module has one kind of responsibility." The line-count ratchet proposal originally in this
> section has been deprecated.

The correct way to address a scale problem is to **redraw the responsibility boundaries**, not to
impose numerical limits on those boundaries. The reasons are:

- The reason `ir_gen.rs` has 8448 lines is that **it simultaneously handles 6 unrelated
  responsibilities** (symbol table / module-level globals / statement lowering / constant folding /
  loop iteration / call dispatch). After splitting it into 6 modules, each would naturally contain
  only a few hundred lines—**without any line-count rule**.
- The reason `From<BytecodeFile>` has 1400 lines is that **a single `From` was made to perform
  field-by-field transfer of the entire file structure**. After changing it to 82 `decode_<op>`
  functions, it naturally becomes smaller.
- Conversely, setting a threshold produces two bad outcomes: either legitimizing 8448 lines by
  choosing the maximum, or creating a one-time remediation burden by choosing the median. **Both
  approaches address symptoms rather than causes.**

| Criterion                                    | Content                                                                                                                                                                                                                  | Supporting incident in this repository                                                    |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------- |
| **A. Responsibility category determination** | Does the new code belong to the module's **existing responsibility category**? If it belongs to the second category or later → violation; create a new module rather than continuing to stuff code into the existing one | A single `ir_gen.rs` file handles 6 responsibility categories                             |
| **B. Bypassing the authoritative source**    | A table entry is added without updating the sole authoritative source (bypassing `code_tables` with a hand-written copy) → violation                                                                                     | Synonym table + parallel enums                                                            |
| **C. Boundary erosion**                      | The change introduces any cross-layer dependency (L2→L3, L4→L1/L2), `include!`, or a cross-layer `pub(crate)` leak → violation                                                                                           | 2 instances of `operator_interfaces::spec()`, the sole `include!` (**handled in P5 5.1**) |

**Criterion A requires human judgment and cannot be mechanized**—which is precisely why it is more
important than a line-count rule: a line-count rule can be defeated by "splitting the code into two
files of 4000 lines each," whereas responsibility determination cannot.

Criterion C can be mechanized; see the section “Machine-Checkable Rules Checklist” below.

> **External basis**: Go's official Code Review Comments explicitly reject line-count rules: _"There
> is no rule saying that functions must not exceed N lines... The solution is to change function
> boundaries rather than start counting lines"_
> (https://go.dev/wiki/CodeReviewComments#short-functions ). **This repository adopts that
> position**—the only difference is that we have confirmed that "the boundaries are not drawn
> correctly" is the real cause, so criterion A defines the boundaries rather than introducing a
> numerical threshold.

#### Prohibition Three: A Patch Was Applied Where a Refactor Was Required

| Criterion                     | Content                                                                                                                                                                        | Supporting incident in this repository    |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------- |
| **A. Synonymous duplication** | The same behavior appears in 2 or more places (aliases / conversions / stage wiring / error mappings) → violation; it must be moved to a shared layer                          | Import aliases, stage wiring              |
| **B. Excessive fan-out**      | A single change must synchronously modify 3 or more existing synonymous mappings → **classified as an architectural change**; stop work and follow the design-document process | Synonym table + 3 sets of representations |
| **C. New entry point**        | Adding an "Nth entry/table item" rather than registering it in the declarative stage table → violation                                                                         | 5 entry points with separate wiring       |

### Decision Procedure

**Every step is a decidable Boolean condition. Stop as soon as one is hit.**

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
             2) 需要新增"第 6 个入口"？          → 是 → ⛔ 禁止手工接线，改为登记进阶段表
             3) 一次修改要改 ≥3 处同义映射？    → 是 → ⛔ 判定为架构变更，停工走设计文档
             4) 以上皆否                        → 允许局部补丁，但必须附带回归测试
                    ↓
D4  职责?    本次新增代码属于目标模块已有的职责类别吗？
             ├─ 否（第 2 类及以上）→ ⛔ 新建模块，或把该职责的现有代码一并搬过去
             └─ 是 → 合规
```

**Basis for D0**: `build.rs:19-55` has already implemented this pattern—`code_tables` is the
**sole** implementation point for parsing, validating, and comparing error codes; if `validate`
fails, `panic!` rejects the compilation and provides a `--fix` remediation command. **This is not a
new invention; it extends an existing pattern from "error codes only" to "all tables."**

**External basis for D1/D2**: Go's official guidance to **"not define an interface before there is a
real use for it"** (https://go.dev/wiki/CodeReviewComments ) and that **"good package names should
not need renaming"** (https://go.dev/wiki/CodeReviewComments#imports ). D2 borrows the uniqueness
principle from RFC 2451 (https://rust-lang.github.io/rfcs/2451-re-rebalancing-coherence.html ).

**D4 is entirely a matter of human judgment, with no machine substitute**—which is why it is more
important than a line-count rule: a line-count rule can be defeated by "splitting the code into two
files of 4000 lines each," whereas responsibility determination cannot. The reason `ir_gen.rs` has
8448 lines is that it **simultaneously handles 6 unrelated responsibilities**; after splitting it
into 6 modules, each would naturally contain only a few hundred lines, with no need for numerical
rules.

### Machine-Checkable Rules Checklist

| Rule                                                                      | Implementation                                                                                                                                                                              | External reference                                                                                                        |
| ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| **Table consistency** (error codes / opcodes / type tables / test wiring) | Extend the existing `build.rs` gate: add table types to `code_tables`; `parse` → `validate` → `panic!` on failure, with `--fix`                                                             | `build.rs:19-55` in this repository is the example                                                                        |
| **Consistent stage sequences for all 5 entry points**                     | Add a **declarative stage table** (`stage_table.rs`); all 5 entry points obtain their sequence from it; tests assert that "the stage sequences produced by the 5 entry points == the table" | rustc's declarative `rustc_queries!` query table (https://github.com/rust-lang/rustc-dev-guide/blob/master/src/query.md ) |
| **Parallel enums without conversions**                                    | CI uses `syn` to traverse every `enum`: Jaccard similarity of variant names with an existing enum ≥ 0.5 and no `From`/`TryFrom` anywhere in the repository → failure                        | RFC 2451's uniqueness principle (https://rust-lang.github.io/rfcs/2451-re-rebalancing-coherence.html )                    |
| **Duplicate concept detection**                                           | Scan the entire repository for `pub enum/struct` declarations with identical names or overlapping responsibilities; report “choose one or provide a rationale” when a match is found        | Same as above                                                                                                             |
| **Uncompiled test trees**                                                 | Scan with `walkdir`: a directory contains `#[cfg(test)]` or a test module file, but the parent module has no corresponding `mod` declaration → failure                                      | Same principle as `stage_table`                                                                                           |
| **Disambiguation import aliases**                                         | Count `use … as …` occurrences; exceeding the threshold requires a `// reason:` comment                                                                                                     | Go's “avoid renaming imports” (https://go.dev/wiki/CodeReviewComments#imports )                                           |
| **Boundary erosion** (Prohibition Two, Criterion C)                       | Ban `include!`; the count of cross-layer `pub(crate)` leaks may only decrease, never increase; ban reverse L2→L3 `use`                                                                      | rustc's unique provider ownership per crate                                                                               |

**The most important rule is "consistent stage sequences for all 5 entry points"**—it directly turns
D3-2 from something that "people must remember" into a compilation failure whenever the sequence is
absent from the table. rustc addresses this problem in the most mature way by using the declarative
`rustc_queries!` query table instead of sequential passes
(https://github.com/rust-lang/rustc-dev-guide/blob/master/src/query.md ).

> **Parts that cannot be copied directly**: The core benefit of rustc's query system is
> **incremental compilation and a dependency graph**. If YaoXiang has no need for incremental
> compilation, copying the entire query engine would be overengineering. **Borrow only two layers**:
> ① a declarative stage table; and ② a unique owning module for each stage.

### External Convention References

| Convention                                                                                                                               | Source                                                                                | Applicability to this repository                                                                                                            |
| ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| A compiler is a series of IRs distinguished by purpose (Token/AST/HIR/THIR/MIR/LLVM-IR), with each IR explicitly stating "why it exists" | rustc-dev-guide https://rustc-dev-guide.rust-lang.org/overview.html                   | **High**. It directly establishes the threshold for "a fourth type representation must justify which new purpose it serves"                 |
| Directory names correspond to pipeline stage names, with the same constructor names reused across stages                                 | Same as above                                                                         | **High**. The top level of `src/` should be named by stage, not by "tools/miscellaneous"                                                    |
| **Do not organize a compiler with sequential passes**; use a declarative query table and unique provider ownership                       | rustc-dev-guide https://github.com/rust-lang/rustc-dev-guide/blob/master/src/query.md | **Highest**. This is the direct remedy for "5 entry points wired manually"                                                                  |
| A central context object holds all queries and caches                                                                                    | rustc-dev-guide                                                                       | Medium. It can serve as a reference for a unified compilation context, but the benefit depends on whether incremental compilation is needed |
| **Put interfaces in the consumer package, not the implementation package**                                                               | Go CodeReviewComments https://go.dev/wiki/CodeReviewComments#interfaces               | High. Suitable for determining which layer a new abstraction should descend into                                                            |
| **Do not define an interface before there is a real use case**                                                                           | Same as above                                                                         | **Highest**. This is the closest external expression of "do not invent"                                                                     |
| **Avoid renaming imports to resolve ambiguity**                                                                                          | https://go.dev/wiki/CodeReviewComments#imports                                        | **Highest**. It directly addresses the `AstBinOp`/`CEBinOp`/`B` aliases                                                                     |
| Avoid meaningless names such as `util` / `common` / `misc` / `api`                                                                       | https://go.dev/wiki/CodeReviewComments#package-names                                  | Medium                                                                                                                                      |
| **Leave mechanical problems to tools; documentation should cover only non-mechanical problems**                                          | Opening section of CodeReviewComments                                                 | High. It determines the boundary for "which rules should be mechanized"                                                                     |
| Uniqueness is enforced by the language: coherence guarantees "for any trait+type, there is exactly one impl"                             | RFC 2451 https://rust-lang.github.io/rfcs/2451-re-rebalancing-coherence.html          | **Highest**, at the conceptual level. It turns "duplicate definitions" from a review topic into a machine invariant                         |
| One stage per file                                                                                                                       | Zig `lib/std/zig/` (https://github.com/ziglang/zig/tree/master/lib/std/zig )          | **Low**. See below                                                                                                                          |
| **Do not impose line-count or size rules**; "the solution is to change function boundaries rather than start counting lines"             | Go CodeReviewComments https://go.dev/wiki/CodeReviewComments#short-functions          | **Highest**. This repository has adopted it (decision of 2026-10-03)                                                                        |

### What Cannot Be Copied Directly

1. **Zig's "one stage per file" convention**. Zig's stages are clearly divided (`Ast.zig` /
   `Parse.zig` / `AstGen.zig` / `Zir.zig`), but **file size is completely out of
   control**—`AstGen.zig` is 576 KB, `Zir.zig` is 210 KB, and `Ast.zig` is 148 KB
   (https://github.com/ziglang/zig/tree/master/lib/std/zig ). **"Organizing by stage directory" can
   be borrowed; "one stage per file" cannot.**
2. **Coherence / orphan rules**. RFC 2451 addresses **cross-crate** impl conflicts; this
   repository's 3 sets of type representations and 2 sets of operator enums are duplicate
   definitions **within a single crate**, so language-level coherence will not report an error.
   **Custom CI checks are therefore mandatory.**

### Code Review Checklist

Run each PR's review against the following items:

- [ ] **D0**: Does the change touch any existing table? Which module is that table's sole
      authoritative implementation?
- [ ] **D1**: Can the new concept be expressed using an existing concept plus parameters? If not,
      where is the rationale documented?
- [ ] **D2**: Does it have the same semantics as an existing concept? Where is the conversion? Is an
      import alias required?
- [ ] **D3**: Does the same behavior appear in 2 or more places? Was an entry point added rather
      than registered in the stage table? Must 3 or more synonymous mappings be changed?
- [ ] **D4**: Does the new code belong to the target module's **existing responsibility category**,
      or is it the second category or later?
- [ ] Has the **boundary** been eroded? Are there new cross-layer dependencies, `include!` calls, or
      cross-layer `pub(crate)` leaks?
- [ ] Are **mechanical problems** covered by tools (fmt / clippy / `build.rs` gates)? Does the
      review focus only on non-mechanical problems?

The final item directly follows Go's division-of-labor principle: **leave mechanical problems to
tools and use reviews only for non-mechanical problems** (https://go.dev/wiki/CodeReviewComments ).

## Detailed Design

### Deliverables Checklist

| File                                                                   | Content                                                                                                                         | Type                          |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | ----------------------------- |
| The “Code Placement and Change Procedure” section of `CONTRIBUTING.md` | D0–D4 decision procedure + the three prohibitions                                                                               | Documentation                 |
| `scripts/ci/check-concepts.py`                                         | Criteria A/B/C/D of Prohibition One (parallel representations, disambiguation aliases, synonym tables, insufficient call sites) | Gate script                   |
| `scripts/ci/check-fanout.py`                                           | Criteria A/B/C of Prohibition Three                                                                                             | Gate script                   |
| `scripts/ci/check-boundary.py`                                         | Criterion C of Prohibition Two (ban `include!`, cross-layer `pub(crate)` leaks may only decrease, ban L2→L3)                    | Gate script                   |
| Extension of `tools/code-tables`                                       | Registration of D0 table types                                                                                                  | Reuse existing implementation |

**There is no `baseline.toml`, no `clippy.toml` threshold configuration, and no `check-scale.py`.**
Scale problems are solved through responsibility separation (Prohibition Two, Criterion A, manual
judgment); there are no numerical gates.

### How Responsibility Categories Are Defined

Criterion A of D4 requires the fact of "which responsibility categories this module already has." To
provide it:

1. In the **target directory structure** in `01-routing.md`, each directory already specifies its
   responsibilities and boundary invariants—**this is the authoritative definition of responsibility
   categories**.
2. When submitting a PR, declare in the PR description "which responsibility under
   `<directory name>` the new code belongs to."
3. If the target directory's responsibility list has no corresponding entry → this responsibility is
   a new category. **Either expand the responsibility list (and explain why it belongs there), or
   create a new directory.**

`check-boundary.py` handles the mechanical part (cross-layer dependencies / `include!` /
`pub(crate)`), while responsibility attribution itself requires human judgment—which is precisely
why it must be written into `CONTRIBUTING.md` rather than a script.

## Implementation Essentials

| Step | Content                                                                                                                                                      | Acceptance criteria                                                                                                                                                                      |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1    | Write D0–D4 and the three prohibitions into `CONTRIBUTING.md`; reference the directory responsibility table in `01-routing.md` for responsibility categories | Passed manual review                                                                                                                                                                     |
| 2    | Implement `check-concepts.py` (the four criteria of Prohibition One), and first run it against the **unmodified** code                                       | **It should report the existing 3 sets of operator enums and 2 sets of parallel type representations (including the `ir::Type` alias)**—it must report them for the gate to be effective |
| 3    | Implement `check-fanout.py` (Prohibition Three)                                                                                                              | **Deliberately adding a sixth entry-style wiring must fail**                                                                                                                             |
| 4    | Implement `check-boundary.py` (Criterion C of Prohibition Two)                                                                                               | **Deliberately adding a reverse L2→L3 `use` must fail**; record the initial `pub(crate)` leak count                                                                                      |
| 5    | Extend `tools/code-tables` to cover opcodes / type tables                                                                                                    | Deliberately introducing a never-constructed variant must fail (dependent on P6's T1)                                                                                                    |

**Step 2 is this phase's core acceptance criterion**: `check-concepts.py` must report the known 2
sets of operator enums **against the current unmodified code**. If it cannot report them, the
criteria have been designed incorrectly and the gate is a false gate.

## Key Decisions and Rationale

- **Do not impose any line-count or size gates whatsoever** (decision of 2026-10-03)—adopt Go's
  official position (https://go.dev/wiki/CodeReviewComments#short-functions ). This repository's
  scale problems arise because `ir_gen.rs` simultaneously handles 6 responsibility categories and
  `From<BytecodeFile>` stuffs the entire file structure into one `From`—**once the responsibilities
  are separated, the numbers naturally become smaller, and no numerical rule is needed**. The
  original `baseline.toml` ratchet and `clippy.toml` threshold proposals have both been deprecated.
- **The authoritative definition of responsibility categories belongs in the directory
  responsibility table in `01-routing.md`**, not in this article—to prevent the two definitions from
  drifting apart.
- **Borrow only rustc query's two layers, not its engine**—a declarative stage table and unique
  provider ownership. The core benefit of the query engine is incremental compilation, which this
  repository does not need.
- **The coherence principle requires a custom implementation**—RFC 2451 governs cross-crate impls,
  whereas this repository's problem consists of duplication within a single crate, which the
  language will not report.

### Rejected Directions

- **Line-count ratchet / `baseline.toml`**—this repository's scale problems arise from inadequate
  responsibility separation; setting a threshold would merely legitimize 8448 lines or create a
  one-time remediation burden. **Deprecated.**
- **`clippy.toml`'s `too-many-lines-threshold` / clang-tidy's `readability-function-size`**—same
  reason. **Deprecated.**
- **Copying rustc's query engine wholesale**—overengineering; borrow only the declarative table.

## Known Limitations and Risks

- **False positives from the criteria**: Criterion A of Prohibition One uses "at least half of the
  variant names overlap" as a heuristic, so two genuinely unrelated enums could have colliding
  names, such as `Field`. Mitigation: allow exemptions through `// reason:` comments.
- **Precision of `syn` analysis**: `syn` has limited ability to parse macro-expanded forms, so
  definitions generated across macros may be missed. Mitigation: the gate reports only "suspected"
  cases, which are adjudicated by humans.
- **Responsibility determination cannot be automated**: Criterion A of Prohibition Two requires
  human judgment. This means **it can only be enforced through reviews, not through CI**—the largest
  weakness in this mechanism. Mitigation: write the responsibility list into `01-routing.md` so it
  can be checked; use `check-boundary.py` to cover the mechanical parts (cross-layer dependencies /
  `include!` / `pub(crate)` leaks).
- **The gate may be bypassed**: the `// reason:` comment is a legitimate escape hatch. Mitigation:
  include the number of exemptions itself in the `check-boundary.py` report.

>

## See Also

- [01-routing.md](01-routing.md) — **Authoritative definition of responsibility categories**
  (directory responsibilities and boundary invariant table), dependency-direction rules, target
  directory structure, and routing table C
- [02-stage-contract.md](02-stage-contract.md) — `Stage` declarative table (landing point for
  D0/D3-2)
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — Historical incidents to be cleaned up by this
  procedure
- [RFC-009a Borrow Proof Pipeline](../../rfc/accepted/009a-borrow-proof-pipeline.md)
- [RFC-013 Error Code Specification](../../rfc/accepted/013-error-code-specification.md) — Normative
  source for the existing gates
- `build.rs:19-55` — The repository's existing `panic!`-level gate example and the direct basis for
  the D0/D0 gate pattern
