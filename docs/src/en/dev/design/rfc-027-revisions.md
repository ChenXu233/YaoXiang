---
title: 'RFC-027 Revision Checklist (P0-03)'
description:
  'Item-by-item revisions to RFC-027’s Γ, kernel, SMT, and proof functions, with compatibility and
  acceptance mappings'
---

# RFC-027 Revision Checklist (P0-03)

> **Subject**:
> [RFC-027: Compile-Time Predicates and Unified Static Verification](../../rfc/accepted/027-compile-time-evaluation-types.md)
> (accepted; implementation under way).
>
> **Nature**: P0-03 deliverable; item-by-item revision checklist. The user approved B, and the main
> text of RFC-027 has been implemented in accordance with this checklist; the checklist is retained
> as the acceptance basis. SPEC will be synchronized subsequently. R-23–R-29 were added on
> 2026-12-12 as part of an obligation-loss audit; see the [design outline](./verification.md) §1.2.6
> and §1.2.7 for measured data.
>
> **Dependencies**: [RFC-011c draft](../../rfc/draft/011c-dependently-typed-core.md) §5.8,
> [RFC-027c draft](../../rfc/draft/027c-relation-specs.md) §8.5, and the
> [design outline](./verification.md) §9.2 and D1–D12.
>
> **Principle**: Modifications first, additions second; each item specifies the current state,
> revision, rationale, compatibility, and acceptance criteria. New semantic objects are carried by
> 011c/027c, while 027 retains the contracts for the kernel, certificates, and producers.

## 1. Scope and Invariants

This checklist covers five groups of revisions:

| Group               | Content                                                                                                                       | Rationale                                                                           |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| Γ                   | Kernel-entry context, path conditions, assumptions                                                                            | D1; 011c §5.8; 027c §8.5                                                            |
| Kernel              | Proof terms/certificates, equality, space, erasure                                                                            | 011c §5.1–§5.11                                                                     |
| SMT                 | Untrusted producers, proof-producing adapters, fallback, budgets                                                              | 027 §8; D7/D11                                                                      |
| Proof functions     | `ExplicitProof` to core proof term, Bool migration, trust                                                                     | D4; 027 §4.3                                                                        |
| Obligation coverage | Obligation generation, self-cycles, loop-exit verification conditions, termination hard obligations, SMT translation fidelity | §3.4, §6, §6.8/§6.9, §8.3; measured results in the design outline §1.2.6 and §1.2.7 |

The revisions preserve the following invariants:

1. The kernel is the sole exit for `Proved`; producers remain outside the TCB;
2. `unsat` does not constitute `Proved`; a `sat` model constitutes `Disproved` only after kernel
   confirmation;
3. The specification surface retains the three rules, and the keyword set remains unchanged;
4. RFC-027’s accepted contract is preserved; revisions are registered through the RFC process, and
   the main text is rewritten in place after approval;
5. The behavior of previously accepted programs remains unchanged; Class D changes are registered
   individually, and their baselines are regenerated in the same commit.

## 2. Revision Summary

| ID   | Clause                                             | Current State                                                                                                                                               | Revision                                                                                                                                                                            | Decision/Category                                                | Acceptance                                                                                                           |
| ---- | -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| R-01 | §4 `Kernel::check` input                           | Three arguments: signature/certificate/proposition                                                                                                          | Four arguments: `(Γ, proof, proposition, signature)`; Γ is the real type context                                                                                                    | D1; Class D                                                      | Forged assumptions are rejected; call sites missing Γ fail to compile                                                |
| R-02 | §4.2 `ProofStep.context`                           | The certificate carries Γ without reconciling it against the real Γ                                                                                         | Remove the field; assumptions come only from Γ; `Assumption` is a variable reference                                                                                                | D1; Class D                                                      | A forged `[P]` cannot prove `P`                                                                                      |
| R-03 | §4.2 `EvidenceRef::ExplicitProof`                  | Stores `AstNodeId`                                                                                                                                          | Store a core proof term; the kernel checks it directly                                                                                                                              | D4; Class D                                                      | Proof functions are type-checked; Bool execution is explicitly registered                                            |
| R-04 | §4.1 `CheckVerdict` / implementation `ProofResult` | A three-valued verdict and `Result<(), ProofFailure>` coexist                                                                                               | Unified success payload: `CheckVerdict<C>`; unified failure side: `ProofFailure`                                                                                                    | B/D; implementation                                              | Each obligation follows exactly one decision path                                                                    |
| R-05 | §4.1 `SortSpace`                                   | Binary `Proof/Data`, per-family                                                                                                                             | Three-valued `Data/Proof/TypeLevel` plus space templates; report an error when unresolved                                                                                           | D; Class D                                                       | `And`/`ExistsI`/`Acc` decisions agree with 011c                                                                      |
| R-06 | §4 `Certificate` and proof term                    | Certificate steps are the primary representation                                                                                                            | Internal proofs use proof terms; `Certificate` is retained for external lemma/axiom libraries                                                                                       | D; Class D                                                       | Both forms use the same kernel; there is no second checker                                                           |
| R-07 | §4.3 Proof functions                               | `ExplicitProof` plus Bool execution                                                                                                                         | Return the proposition as a core proof term; retain Bool only as migration compatibility and register its trust                                                                     | D4; Class D                                                      | New code requires proof terms; the migration list is auditable                                                       |
| R-08 | §8.1 Prohibition of `Unsat ⇒ Proved`               | Already documented                                                                                                                                          | Retain; see §8.7 for acceptance                                                                                                                                                     | Retain                                                           | Forged `unsat` results do not pass                                                                                   |
| R-09 | §8.1 `sat` model                                   | Directly constructs `Disproved`                                                                                                                             | Convert the model into a kernel-checkable counterexample/certificate; otherwise return `Unproven`                                                                                   | D; Class D                                                       | A false model does not cause a false rejection                                                                       |
| R-10 | §8.3 proof-producing adapter                       | Designed                                                                                                                                                    | Implement in phase 2; register rules such as `linarith` in the signature                                                                                                            | D7/D11                                                           | Every adapter-produced step passes through the kernel                                                                |
| R-11 | §8.3 phase 1 fallback                              | Conservative fallback permitted                                                                                                                             | Use `unsat` only as `ProducerHint`; always return `Unproven` when a certificate is missing                                                                                          | D7; adjudication required                                        | Phase 1 never blindly trusts SMT                                                                                     |
| R-12 | §8.4 Budget/replay                                 | Producer budget                                                                                                                                             | Set an independent hard cap on kernel replay steps                                                                                                                                  | B; implementation                                                | Over-budget execution reports `Unproven`; the kernel does not time out                                               |
| R-13 | §8.6 wasm differences                              | Interpreted according to decision precision                                                                                                                 | Interpret according to producer availability; signature and kernel remain consistent                                                                                                | Documentation                                                    | native/wasm use the same signature and reach the same conclusion                                                     |
| R-14 | SMT blind-trust branch                             | `predicate.rs` blindly trusts SMT                                                                                                                           | Produce a candidate certificate and call `Kernel::check`; confirm `Sat` through the kernel                                                                                          | B (fix)                                                          | Red-state tests turn green; §8.7 acceptance                                                                          |
| R-15 | §12 Γ/equality bridge                              | Path conditions plus q=0 evidence                                                                                                                           | Materialize Γ as proof variables; revise q per 011c §5.6; retain the `n: N` pinning rule                                                                                            | D1/D4; Class D                                                   | Γ assumptions are verifiable; previously accepted programs show zero drift                                           |
| R-16 | §11 dispatch                                       | CompileTime/Runtime                                                                                                                                         | Retain both modes; clearly define the division of labor between proof terms and runtime checks                                                                                      | B/D                                                              | Runtime checks are not treated as proofs                                                                             |
| R-17 | §13 erasure                                        | Three categories: certificate/q=0/witness                                                                                                                   | Extend to type/index/Proof/TypeLevel; align with 011c §5.7                                                                                                                          | B/D                                                              | Proof fields consume no slots; TypeLevel is erased                                                                   |
| R-18 | §14 Σ/space                                        | Per-family `SortDecl.space`                                                                                                                                 | Use space templates; classify proof/data fields; use the 011c forms of `ExistsI` and related constructs                                                                             | D; Class D                                                       | Dependent-record field classification agrees with 011c                                                               |
| R-19 | §4.1 Signature hash/libraries                      | Covers sorts/rules/axioms/libraries                                                                                                                         | Retain; include the proof-term mode in the same hash domain                                                                                                                         | B                                                                | Changing a library or rule changes the signature                                                                     |
| R-20 | §8.3 SMT proof format                              | SMT-LIB input                                                                                                                                               | Use registered rules plus an adapter; `unsat` for an unregistered theory cannot produce `Proved`                                                                                    | Adjudication required (Q)                                        | Unregistered-theory cases return Unproven                                                                            |
| R-21 | RFC process/compatibility                          | 027 accepted                                                                                                                                                | The user approved B; the main text has been implemented; SPEC will be synchronized subsequently                                                                                     | Process                                                          | Main-text changes have adjudication records                                                                          |
| R-22 | Acceptance/testing                                 | Distributed                                                                                                                                                 | Four groups: adversarial, mutation, regression, and baseline; regenerate Class D baselines in the same commit                                                                       | B                                                                | No false acceptance; all gates are green                                                                             |
| R-23 | §3.4 Exhaustive obligation generation              | Actual-argument obligations are generated only at three statement positions; the entire obligation is skipped for unknown values or multiple free variables | Generate obligations at every expression position; report `Unproven` for shapes that cannot be handled                                                                              | A (fix)                                                          | Four counterexamples turn from red to green; the control program still reports E4018/E2030                           |
| R-24 | §6.1 Self-cycle                                    | The dependency graph excludes the variable itself                                                                                                           | Record a self-cycle when a constraint includes the variable itself, and revalidate after assignment                                                                                 | A (fix)                                                          | `mut z: NonNeg(z) = 3; z = 0 - 5` turns from red to green                                                            |
| R-25 | §6 Loop verification conditions                    | The rules say “every assignment preserves the type,” but the example proves an entire iteration                                                             | One verification condition per exit; do not assume the invariant inside the loop body                                                                                               | F (clause, approved); A (fix)                                    | Counterexamples that break the invariant turn from red to green; positive multi-variable update cases do not regress |
| R-26 | §6.9 and RFC-027a well-foundedness                 | Failure to derive well-foundedness does not reject, contradicting §6.8 and §12.2                                                                            | Both decrease and well-foundedness must be `Proved`; report an error with direction if proof fails                                                                                  | F (clause, approved); D/F (implementation, pending adjudication) | The measure counterexample for `while true` turns from red to green; `explicit_termination_measure.yx` is rewritten  |
| R-27 | “6.1 Design Principles,” §6.4, and §6.5            | Strategies 3 and 4 do not require the assignment to execute on every path                                                                                   | All four strategies share one set of acceptance obligations: the measure is nonnegative whenever the loop condition holds and strictly decreases on every path reaching a back edge | A (fix)                                                          | Counterexamples with conditional decreases turn from red to green                                                    |
| R-28 | §8.3 Translation fidelity                          | `/` and `%` are translated to SMT-LIB `div` and `mod`, which differ from language evaluation                                                                | Perform operator-by-operator fidelity dual tests; do not translate operators whose semantics differ                                                                                 | B (fix)                                                          | The `{ a >= a / 2 }` counterexample turns from red to green                                                          |
| R-29 | §11 and syntax-section implementation status       | Automatic dispatch and the two predicate-body forms are unimplemented but not documented as such                                                            | Document the implementation status and the clauses currently in effect                                                                                                              | Documentation                                                    | Readers can distinguish the target form from the current behavior                                                    |

## 3. Γ and the Kernel

### R-01 Kernel Entry Point

**Current state**: The §4 entry point is
`Kernel::check(signature, certificate, proposition) -> CheckVerdict<Certificate>`. The certificate
carries `ProofStep.context`, and the kernel replays the certificate’s steps.

**Revision**: Standardize the entry point as:

```text
Kernel::check(Γ, proof, proposition, signature) -> CheckVerdict<Checked>
```

- Γ is the real type context: variable bindings plus Proof type assumptions; elaboration
  materializes path conditions into Γ variables;
- `proof` accepts either a core proof term or a `Certificate`; `Certificate` is a step encoding for
  external lemma/axiom libraries;
- `proposition` is the type of the proof; `signature` provides sorts/rules/axioms/libraries/hash;
- This checklist defines the parameter order; 011c §5.8, 027c §8.5, and the design outline §4.9 are
  synchronized accordingly;
- `check` remains a pure, deterministic function with no search; fuel/step exhaustion returns
  failure.

**Rationale**: Design outline D1; 011c §5.8; 027c §8.5; the current §4.2 `context` is not reconciled
against the real Γ.

**Acceptance**:

1. A certificate carrying `[P]` cannot prove `P` (`Assumption` is rejected when it is absent from
   Γ);
2. The same proof reaches a different conclusion after assumptions are added to or removed from Γ;
3. Kernel calls missing Γ do not compile;
4. Reuse across signatures is rejected (the hashes differ).

### R-02 Remove `ProofStep.context`

**Current state**: §4.2 `ProofStep` carries `context: Γ`, allowing certificates to supply their own
assumptions; the kernel replays the certificate without reconciling it against the real Γ.

**Revision**:

- Remove `ProofStep.context`;
- Change `GammaId` in `premises` to a Γ variable reference;
- Change the `Assumption` rule to “reference a variable in Γ” and no longer obtain assumptions from
  the certificate;
- A certificate now needs only steps + conclusion + signature_hash; the entry-point Γ supplies the
  context.

**Rationale**: D1; §4.2; 011c §5.1, “Γ has only one form of variable binding.”

**Acceptance**: Four use cases—forging `context`, forging `GammaId`, removing a real assumption, and
replacing Γ—are all rejected.

### R-03 `ExplicitProof` to Proof Term

**Current state**: §4.2 `EvidenceRef = ExplicitProof(AstNodeId)`; §4.3 describes proof functions as
“a class of proof terms,” but the representation stops at an AST node ID.

**Revision**:

- `ExplicitProof` carries a core proof term (011c’s `Term`); retain `AstNodeId` only for
  diagnostics/source locations;
- Elaboration converts proof functions into core terms, and the kernel checks them using the 011c
  rules;
- Retain the Bool execution form as migration compatibility: register trust assumptions and the
  migration list in the signature; new code must return a proof term for the proposition;
- Proof terms and `Certificate` use the same entry point and the same kernel.

**Rationale**: D4; 011c §5.8; 027 §4.3.

**Acceptance**: A proof function with the wrong type is rejected; unregistered Bool execution is
rejected; the migration list is auditable.

### R-04 Unify `CheckVerdict` and `ProofResult`

**Current state**: §4.1 defines the three-valued `CheckVerdict<C>`; the implementation defines
`ProofResult = Result<(), ProofFailure>` in `verdict.rs`; both coexist.

**Revision**:

- Retain `CheckVerdict<C>` as the public type;
- The success payload is `Checked` (a proof/certificate verified by the kernel); the failure side is
  unified as `ProofFailure` (Disproved/Unproven, etc.);
- Implement `ProofResult` as an alias/adapter for `Result<C, ProofFailure>`, without retaining a
  second decision semantics;
- The diagnostic layer recognizes only one failure algebra.

**Rationale**: Design outline §9.2; the current `verdict.rs`.

**Acceptance**: Each obligation follows exactly one path; the three-valued diagnostics remain
distinguishable; behavior at old call sites remains unchanged after migration.

### R-05 Expand `SortSpace` to Three Values plus Templates

**Current state**: §4.1 defines `SortSpace = Proof/Data`; `SortDecl.space` is registered per family.

**Revision**:

- Expand the reading to `Data/Proof/TypeLevel` (011c §5.1);
- Expand `SortDecl.space` from a per-family constant into a **space template**: constants
  (`Vec`=Data, `Eq`=Proof) and parameterized forms (argument join for `And`/`Or`);
- Calculate record/Π space from their fields/return type; instantiate inductive families from
  templates;
- An unresolved `space` is an error; the `Unknown` placeholder exists only during elaboration;
- Handle `And(P,Q)` (where P/Q are Proof), `ExistsI`, and `Acc` according to the
  singleton-elimination criteria in 011c §5.7.

**Rationale**: 011c §5.1/§5.4/§5.7; the current implementation has a binary `SortSpace` in
`dependent_types.rs`.

**Acceptance**: Space decisions for `And`/`Or`/`ExistsI`/`Acc` agree with the 011c use cases;
unknown space is rejected.

### R-06 Dual Forms of `Certificate` and Proof Term

**Current state**: §4 primarily uses `Certificate` steps; §4.1’s `LibraryRef` supports axiom/proof
libraries.

**Revision**:

- Use core proof terms for internal proofs; retain `Certificate` for external lemma/axiom libraries,
  including lemmas produced by SMT adapters and tactics;
- An external lemma is a `lemma(id)` constant; the proposition is in the signature, and the evidence
  is a core term or certificate;
- Replay certificates according to registered rules; the kernel checks both forms without
  introducing a second checker;
- Retain the certificate’s `signature_hash`/`proposition`/`steps`; the entry-point Γ supplies the
  context.

**Rationale**: 011c §5.8; 027 §4.2; 027c §8.5.

**Acceptance**: Internal proofs, external lemmas, and SMT lemmas all pass through the same kernel;
unregistered axioms are rejected.

### R-07 Proof Functions

**Current state**: §4.3 defines proof functions as explicit evidence; in the implementation, Bool
proof functions are executed by an interpreter.

**Revision**:

- A proof function returns the proposition type, and elaboration produces a core proof term;
- Retain Bool execution as migration compatibility: register the trust assumption and migration
  list, and remove it when the migration period ends;
- New code, starting with P2, requires proof terms;
- Proof-function diagnostics provide the proposition, the gap, and suggestions for supplementary
  evidence.

**Rationale**: D4; 011c §5.8; 027 §4.3.

**Acceptance**: New proof-term cases; Bool migration cases; unregistered Bool cases are rejected.

### R-15 Γ, Equality Bridge, and q

**Current state**: Γ in §12 is a flow-sensitive assumption set; the equality bridge in §12 uses Γ
constant equalities as q=0 slot evidence.

**Revision**:

- During elaboration, materialize Γ as Proof variables in the kernel’s Γ; the kernel recognizes only
  variable references;
- Revise the q=0 strength declaration and four-source call-site evidence according to 011c §5.6:
  change q to an erasure/ownership reading; retire the call-site evidence obligation for ordinary
  bindings; retain the single-value/pinning rule for `n: N`;
- Preserve path-condition joins/disjunctions and the assumption-kill rule;
- Preserve the behavior of previously accepted programs; regenerate baselines for Class D changes in
  the same commit.

**Rationale**: D1/D4; 011c §5.6; 027 §12.

**Acceptance**: Γ assumptions are verifiable; q-view/count cases pass; old programs show zero drift.

## 4. SMT and Producers

### R-08 Prohibit `Unsat ⇒ Proved`

**Current state**: §8.1 already states “prohibit `Unsat ⇒ Proved`”; implementation advances
according to the adapters in §8.3.

**Revision**: Retain the clause; see §8.7 for acceptance.

**Rationale**: §8.1; D11; the current `predicate.rs` contains `SMTResult::Unsat => Ok(())`.

**Acceptance**: A producer that forges `unsat` cannot make an obligation pass; the kernel replays
`steps`.

### R-09 `sat` Models

**Current state**: §8.1 specifies that `sat` is only a candidate counterexample; §8.3 requires it to
become a disproof certificate that the kernel can decide.

**Revision**:

- Convert a `sat` model into a kernel-checkable counterexample/disproof certificate;
- Return `Unproven` for an unconfirmed model and prompt for a counterexample;
- Add translation-distortion cases (issue #561) to the adversarial list.

**Rationale**: §8.1; D11.

**Acceptance**: A false model does not cause a false rejection; a real counterexample is confirmed
by the kernel; an unconfirmed model reports Unproven.

### R-10 proof-producing Adapter

**Current state**: §8.3 designs the adapter; phase 1 uses conservative fallback.

**Revision**:

- Implement the adapter in phase 2: expand SMT `unsat` into a `ProofStep` sequence using registered
  rules;
- Add rules such as `linarith` to the axiom-library manifest in `libraries`;
- The adapter is a producer outside the TCB; replay each step;
- `unsat` for an unregistered theory cannot produce `Proved`.

**Rationale**: §8.3; D7/D11.

**Acceptance**: Linear-arithmetic cases pass through the adapter and the kernel; unregistered-theory
cases return Unproven; adapter errors are rejected.

### R-11 Conservative Fallback in Phase 1

**Current state**: §8.3 permits conservative fallback; design D7 recommends measuring before
applying fallback.

**Revision**:

- In phase 1, use `unsat` only as `ProducerHint`;
- Use direct kernel decisions plus registered proof libraries for the arithmetic fragment; always
  return `Unproven` when a certificate is missing;
- Clearly document the fallback scope, deadline, and user-visible diagnostics; Class D behavior
  changes require adjudication.

**Rationale**: D7; §8.3.

**Acceptance**: Phase 1 never blindly trusts SMT; users can see fallback diagnostics; the phase 2
switch has regression coverage.

### R-12 Budget/Replay

**Current state**: §8.4 has a producer budget table and a hard cap on kernel replay steps.

**Revision**:

- Keep the producer search budget independent from the kernel replay-step limit;
- Return `Unproven` when the budget is exceeded; diagnose it as a capability boundary or budget
  limitation;
- The kernel replay-step limit does not scale with the producer budget.

**Rationale**: §8.4.

**Acceptance**: Over-budget cases; kernel-step-limit cases; a one-line diagnostic summary.

### R-13 wasm Differences

**Current state**: §8.6 interprets wasm differences according to producer availability.

**Revision**: Retain; native/wasm kernel behavior is identical under the same signature; a producer
having one fewer search path affects only the acceptance rate.

**Rationale**: §8.6.

**Acceptance**: The same signature reaches the same conclusion; when Z3 is unavailable under wasm,
report Unproven with a reason.

### R-14 SMT Blind-Trust Branch

**Current state**: `try_implication`/`try_smt_solve` in `predicate.rs` blindly trust `Unsat`;
`ProofContext` has no `LogicSignature`; there is no `Certificate`.

**Revision**:

- Introduce `LogicSignature`/`Certificate`/`ProofTerm` representations;
- Have `ProofContext` carry the current signature and Γ;
- Change `try_implication`/`try_smt_solve` to produce candidate certificates;
- Make `Kernel::check` the sole exit for `Proved`;
- Confirm `Sat` counterexamples through the kernel;
- Register rules according to §8.3.

**Rationale**: §8.3/§8.7; issue #561; D11.

**Acceptance**: Red-state tests turn from red to green; previously valid programs do not regress;
Class D changes are registered in the same commit.

**Status**: The RFC contract has been implemented in accordance with P0-03; the `predicate.rs` code
fix belongs to design-outline P2-05 (SMT fallback) and parallel track D-07 (translation fidelity);
see §8.7 for acceptance.

### R-19 Signature Hash and Libraries

**Current state**: `signature.hash` covers sorts/rules/axioms/libraries; certificates carry
`signature_hash`.

**Revision**:

- Retain the hash domain; include the proof-term mode in the same signature domain;
- Changing any library or manifest changes the signature; invalidate caches/certificates
  accordingly;
- List built-in and user libraries together, with no hidden trust roots.

**Rationale**: §4.1.

**Acceptance**: Changing a library invalidates it; cross-signature reuse is rejected; a hash
mismatch yields Unproven.

### R-20 SMT Proof Format

**Current state**: SMT-LIB is the producer input; the adapter format is undecided.

**Revision**: Use registered rules plus an adapter; decide the concrete format (Alethe or a
proprietary step format) during the implementation round; the kernel recognizes only registered
rules.

**Rationale**: §8.3; D11.

**Acceptance**: Format changes do not affect the kernel; unregistered rules are rejected.

## 5. Erasure, Σ, Dispatch, and Compatibility

### R-16 Dispatch

**Current state**: §11 has CompileTime/Runtime modes; runtime checks and proof terms have separate
responsibilities.

**Revision**:

- CompileTime: the producer submits a candidate certificate → the kernel checks it;
- Runtime: insert a value-level check and inject refinement facts into Γ;
- Runtime checks are runtime behavior and do not enter certificates; proof terms are erased;
- Both modes share the same Γ/proposition semantics.

**Rationale**: §11; 011c §5.7.

**Acceptance**: Runtime checks do not masquerade as proofs; CompileTime reports Unproven when a
certificate is missing; Γ injection is verifiable.

### R-17 Erasure

**Current state**: §13 defines three kinds of erasure: certificate/q=0/Σ witness; runtime checks are
retained.

**Revision**:

- Retain proof terms/certificates at compile time and erase them at runtime;
- Erase q=0 and Σ witnesses;
- Extend erasure to the 011c TypeLevel/Proof elimination restrictions;
- Proof fields consume no slots; source-level constructor arguments contain only data fields;
- Retain runtime checks outside certificates.

**Rationale**: §13; 011c §5.7.

**Acceptance**: Proof fields consume no slots; TypeLevel is erased; runtime-check use cases pass.

### R-18 Σ and Space

**Current state**: §14 uses per-family `SortDecl.space` to classify evidence/data fields.

**Revision**:

- Use the space template (§4.1) as the sole criterion; calculate record/Π structures and instantiate
  inductive-family templates;
- Apply the 011c §5.7 singleton-elimination criteria to `ExistsI`/`And`/`Acc`;
- Preserve proof/data field classification, data-only constructors, and witness erasure;
- Align cross-module evidence slots with the signature hash.

**Rationale**: §14; 011c §5.1/§5.7.

**Acceptance**: `Box`/`Buf` cases; a large-elimination `ExistsI` case; unknown space is rejected.

### R-21 Process and Compatibility

**Current state**: RFC-027 is accepted; implementation is under way.

**Revision**:

- The user approved B; the main text of RFC-027 has been rewritten in place according to this
  checklist;
- Synchronize SPEC after the RFC revision is accepted; RFC remains upstream of SPEC;
- Register Class D changes individually, preserve the behavior of previously accepted programs, and
  regenerate baselines in the same commit;
- Review the 011c/027c drafts together with the 027 revision; carry new semantic objects in child
  RFCs;
- Preserve the keyword set and the three rules.

**Rationale**: Design outline §9.1; RFC-039; D12.

**Acceptance**: Main-text/SPEC changes have adjudication records; old programs show zero drift;
child-RFC links are consistent.

### R-22 Testing and Acceptance

**Current state**: 027’s tests are distributed across proof/verdict/checker; there is no unified
adversarial list.

**Revision**:

- Adversarial tests: forged `context`, forged `GammaId`, forged `unsat`, false models, unknown
  space, unregistered axioms, and cross-signature reuse;
- Mutation tests: removing one check must make the corresponding use case fail;
- Regression: previously accepted programs plus corpus differentials;
- Class D: regenerate baselines in the same commit and conduct a manual review;
- Diagnostics: include the three Unproven elements; make Disproved counterexamples verifiable.

**Rationale**: Design outline §11.1; RFC-036.

**Acceptance**: Zero false acceptance; red-state cases remain permanently in the suite; all gates
are green.

## 6. Obligation Coverage, Termination, and Translation Fidelity

This group was registered on 2026-12-12 under an obligation-loss audit. The clauses have been
rewritten in place; implementation involving user-visible behavior changes remains pending
adjudication. Red-state cases are in `tests/integration/type_leak_audit.rs`; the category numbering
(class 5 (a)–(f), class 6) is in the same file header.

### R-23 Exhaustive Obligation Generation

**Current state**: Actual-argument obligations are generated only at three statement positions; if
an obligation’s free variables take runtime values, or if there is more than one and the actual
arguments cannot be reduced to constants, the entire obligation is skipped.

**Minimal counterexample**: With `divide: (a: Int, b: IsPositive(b)) -> Int`, a function body
consisting directly of `divide(x, y)` reports E4018; writing it as `{ return divide(x, y) }` or
`v: Int = divide(x, y) + 1` passes without a diagnostic. Likewise,
`f: (y: Int) -> Int = { z: NonNeg(y) = y; return z }` passes even though it returns `-5` at runtime,
whereas a constant `y` reports E2030.

**Revision** (already written into §3.4): Obligations arise from “actual arguments entering refined
formal parameters” and are independent of syntax position; a shape that cannot be handled returns
`Unproven` and must not be skipped.

**Rationale**: §3.4 and §12.2. Category A (silent failure).

**Acceptance**: Class 5 (a)(b)(c) turn from red to green, with the assertions unchanged.

### R-24 Refinement-Variable Self-Cycle

**Current state**: The dependency graph excludes the variable itself when registering dependencies,
so assigning to a refinement variable does not trigger revalidation.

**Minimal counterexample**: After `mut z: NonNeg(z) = 3`, the assignment `z = 0 - 5` passes without
a diagnostic and returns `-5` at runtime; by contrast, `s: Inv(i, s)` followed by `i = 7` reports
E4018.

**Revision** (already written into §6.1): Record a self-cycle when a constraint’s free variables
include the variable itself; after assignment, the variable must satisfy its own type constraint
again.

**Rationale**: §6 assignment rules and §3.4. Category A.

**Acceptance**: Class 5 (d) turns from red to green.

### R-25 Loop-Exit Verification Conditions

**Current state**: The rules in §6 state that “the proof pipeline checks whether every assignment
preserves the type,” but the example proves an entire iteration, yielding opposite conclusions for
`s += arr[i]; i += 1`; assignments inside the loop body are not actually revalidated.

**Minimal counterexample**: With `mut s: Inv(i, s) = 0` and the loop body `s = s + 5; i = i + 1`,
the program passes without a diagnostic (for `n = 3`, it returns `15` at runtime even though the
type claims `s == i`); placing the same two assignments outside the loop reports E4018.

**Revision** (already written into §6): The invariant is the conjunction of refinement constraints
at the loop head that are affected by the loop body; each exit (back edge, `break`) has one
verification condition `Inv ∧ cond ⇒ wp(路径, Inv)`; the invariant is not assumed inside the loop
body.

**Rationale**: Floyd–Hoare loop rules; the while rule in 027c §6.1 has the same shape. The clause
change is category F and was approved by the user.

**Acceptance**: Class 5 (e) turns from red to green; positive cases such as `sum` with multiple
variable updates do not regress.

### R-26 Fail-Closed Termination Obligations

**Current state**: §6.8 requires a certificate for both decrease and well-foundedness, but §6.9 and
the “Diagnostics” section of RFC-027a state that failure to derive well-foundedness does not
directly reject; the corpus `explicit_termination_measure.yx` uses this as a guard. An explicit
measure is not decided when the loop condition is `true`.

**Minimal counterexample**: `while true { i = i + 1; i }` with `Terminates(0 - i)` (decrease holds,
but well-foundedness does not) or `Terminates(i)` (which increases) passes without a diagnostic, and
neither terminates at runtime.

**Revision** (already written into §6.9 and the “Diagnostics” and “Stages and Acceptance” sections
of RFC-027a): Both obligations must be `Proved`; report an error with the inspection direction if
proof fails; treat platforms where the solver is unavailable as inability to prove.

**Rationale**: §6.8 and §12.2. 027a is the host’s child RFC, and the host’s language semantics take
precedence.

**Acceptance**: The class 5 (f) `while true` counterexample turns from red to green;
`explicit_termination_measure.yx` is rewritten as a positive case with a lower-bound refinement and
supplemented with a negative case.

**Pending adjudication**: This is a user-visible behavior change (D/F category)—programs that
previously passed because an explicit measure could not be proved will now produce a compile error.
Adjudication by the user is required before implementation; see Q9 for the diagnostic code.

### R-27 Path-Sensitive Measure Validation

**Current state**: Strategies 3 and 4 treat a decreasing assignment in a conditional branch as
though it executes on every iteration.

**Minimal counterexample**: `mut i: AtMost(10, i) = 10` with `while i > 0 { if c { i = i - 1 } }`
passes without a diagnostic (when `c` is false, it does not terminate at runtime); by contrast, an
unconditional increment reports E4021.

**Revision** (already written into “6.1 Design Principles,” §6.4, and §6.5): All four strategies
merely propose candidate measures, and there is only one set of acceptance obligations—the measure
is nonnegative whenever the loop condition holds and strictly decreases on every path reaching a
back edge.

**Rationale**: RFC-027a “Obligation Generation” (every execution path). Category A.

**Acceptance**: The class 5 (f) conditional-decrease counterexample turns from red to green.

### R-28 SMT Translation Fidelity

**Current state**: `/` is translated to SMT-LIB `div` and `%` to `mod` (Euclidean division), which
differ from language evaluation; in the language, `/` truncates toward zero and `%` produces a
nonnegative remainder.

**Minimal counterexample**: The predicate `{ a >= a / 2 }`, called as `take(x)` under the path
condition `-1 <= x <= 0`, is accepted (returning `-1` at runtime); in the language, `-1 / 2 = 0`, so
`-1 >= 0` is false.

**Revision** (already written into §8.3): Translation fidelity is a prerequisite obligation for
producers; perform operator-by-operator dual tests against compile-time evaluation; do not translate
operators whose semantics differ, and return `Unproven` for any obligation containing one.

**Rationale**: “Translation distortion” in §8.1 discusses only spurious `sat` models; this item adds
the `unsat` side. Category B (silent mismatch). SPEC adjudicates the semantics of `/` and `%` (Q10).

**Acceptance**: Class 6 turns from red to green; dual tests cover every arithmetic operator.

### R-29 Implementation Status Annotation

**Current state**: Automatic dispatch in §11 and the Runtime mode under “Runtime Representation” are
unimplemented; the quantified and bound-variable forms of predicate bodies currently report E0010,
but the main text does not document this.

**Revision** (already written into §11, “Syntax,” “Runtime Representation,” and “Backward
Compatibility”): Document the implementation status and the clauses currently in effect (§3.4);
assign the two predicate-body forms to design-outline P4-01.

**Rationale**: Design outline §1.2.5 (normative commitments exceed implementation availability).
Category: documentation.

**Acceptance**: The main text distinguishes the target form from the current behavior. The future of
automatic dispatch is addressed by Q11.

## 7. Implementation Mapping

| Step | Content                                | File/Interface                                   | Acceptance                          |
| ---- | -------------------------------------- | ------------------------------------------------ | ----------------------------------- |
| S1   | Four-argument entry point + Γ          | Kernel entry point, `ProofContext`               | R-01/R-02 cases                     |
| S2   | Proof term + Certificate               | `Kernel::check`, certificate type                | R-03/R-06 cases                     |
| S3   | Unified `CheckVerdict`                 | `verdict.rs`, diagnostics                        | R-04 cases                          |
| S4   | Three-valued space/templates           | `dependent_types.rs`, signature                  | R-05/R-18 cases                     |
| S5   | Proof functions                        | Elaboration, proof executor                      | R-07 cases                          |
| S6   | SMT adapter/fallback                   | `predicate.rs`, `libraries`                      | R-08–R-14 cases                     |
| S7   | Erasure/Σ/Γ                            | §13/§14/§12 implementation                       | R-15–R-18 cases                     |
| S8   | Documentation/SPEC                     | RFC main text, SPEC                              | R-21 records                        |
| S9   | Obligation coverage (R-23, R-24)       | `checker/refinement.rs`, `proof/dep_graph.rs`    | R-23/R-24 red-state cases           |
| S10  | Loop exits and termination (R-25–R-27) | `checker/refinement.rs`, `layers/termination.rs` | R-25–R-27 red-state cases           |
| S11  | SMT translation fidelity (R-28)        | `proof/smt/translate.rs`, `const_eval`           | R-28 red-state cases and dual tests |

The implementation order is S1→S8. S9–S11 do not depend on S1–S8 and proceed first on the current
pipeline (parallel track D in the design outline); the S6 adapter depends on S2/S3; S4 depends on
the 011c space rules; and S7 depends on the 011c erasure rules.

## 8. Decisions and Open Questions

**Approved**: The user selected B; R-01–R-22 were all approved. The clauses in R-23–R-29 were
approved and rewritten in place (registered on 2026-12-12); implementation of R-26 and Q9–Q11 remain
pending adjudication. Q1–Q8 are implemented according to B; Q5 (format) and Q8 (compatibility-layer
deadline) will be decided during the implementation round.

| #   | Question                                                 | Options                                                                                | Recommendation                                                                                        | Status               |
| --- | -------------------------------------------------------- | -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- | -------------------- |
| Q1  | Entry-point parameter order                              | Four arguments/compatible legacy three-argument form                                   | Four arguments `(Γ, proof, proposition, signature)`                                                   | Approved (B)         |
| Q2  | Proof-function form                                      | Bool/proof term                                                                        | Proof terms for new code; register Bool migration                                                     | Approved (B)         |
| Q3  | SMT fallback timing                                      | Immediate/after measurement                                                            | Measure first, then apply fallback                                                                    | Approved (B)         |
| Q4  | SMT strategy                                             | Small kernel + certificates/verifying solver                                           | Small kernel + certificates by default                                                                | Approved (B)         |
| Q5  | SMT proof format                                         | Alethe/proprietary step                                                                | Decide during the implementation round; the kernel recognizes only registered rules                   | Implementation round |
| Q6  | Certificate caching                                      | Phase 1 within-tree/across phases                                                      | Within-tree in phase 1; cache in phase 4                                                              | No (engineering)     |
| Q7  | Boundary with 027c                                       | 027 revision/child RFC                                                                 | Put semantic objects in 027c and the kernel/certificates in 027                                       | Approved (B)         |
| Q8  | Legacy three-argument call sites                         | Delete immediately/compatibility layer                                                 | One compatibility-layer version, then delete                                                          | Implementation round |
| Q9  | Diagnostic code for the hard well-foundedness obligation | Reuse E4021/general `Unproven` code/new code                                           | Reuse E4021 “termination cannot be proved”                                                            | Pending adjudication |
| Q10 | Negative-operand semantics for integer `/`, `%`          | Both truncate toward zero/both floor/maintain current behavior and document it in SPEC | Maintain current behavior and document it in SPEC (SPEC is unspecified, and a change is user-visible) | Pending adjudication |
| Q11 | Future of automatic dispatch in §11                      | Retain as a design goal/delete and unify into §3.4                                     | Delete; runtime checks are handled by explicit constructs                                             | Pending adjudication |

**Recommended implementation order**: S1/S2 should first establish “true Γ + proof

**Implementation progress basis**: The `impl_percent` in RFC-027’s frontmatter (40 as of 2026-12-12)
is estimated from RFC-027’s “Implementation Strategy” phase table—the predicate surface (syntax,
call-site obligations, path conditions, Σ records) has been implemented; phase 1 has only a kernel
prototype not connected to production; phase 2 (libraries and the proof-producing adapter) has not
begun; phase 3’s Σ has been implemented, but loop-exit verification conditions, termination hard
obligations, and exhaustive obligation coverage are not yet covered; phase 4 is partially
implemented. term + kernel as the sole exit”; connect the S6 adapter after S2; synchronize S4/S7
with 011c; S8’s RFC main text has been changed and SPEC will be synchronized subsequently.
