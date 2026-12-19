---
title: 'RFC-027 Revision Checklist (P0-03)'
description:
  'Item-by-item revisions to RFC-027’s Γ, kernel, SMT, and proof functions, with compatibility and
  acceptance mappings'
---

# RFC-027 Revision Checklist (P0-03)

> **Target**:
> [RFC-027: Compile-Time Predicates and Unified Static Verification](../../rfc/accepted/027-compile-time-evaluation-types.md)
> (accepted; implementation in progress).
>
> **Status**: P0-03 deliverable; an item-by-item revision checklist. The user approved Option B, and
> the RFC-027 body has been implemented in accordance with this checklist; the checklist is retained
> as the acceptance basis. SPEC will be synchronized afterward. R-23–R-29 were added on 2026-12-12
> following an obligation-loss audit; empirical data is reported in the
> [Design Outline](./verification.md), §1.2.6 and §1.2.7.
>
> **Dependencies**: [RFC-011c Draft](../../rfc/draft/011c-dependently-typed-core.md) §5.8,
> [RFC-027c Draft](../../rfc/draft/027c-relation-specs.md) §8.5, and the
> [Design Outline](./verification.md) §9.2 and D1–D12.
>
> **Principles**: Primarily modifications, with additions secondary; every item specifies the
> current state, revision, basis, compatibility, and acceptance criteria; new semantic objects are
> carried by 011c/027c, while 027 retains the contracts for the kernel, certificates, and producers.

## 1. Scope and Invariants

This checklist covers five groups of revisions:

| Group                   | Content                                                                                                                      | Basis                                                                            |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| Γ                       | Context at the kernel entry point, path conditions, assumptions                                                              | D1; 011c §5.8; 027c §8.5                                                         |
| Kernel                  | Proof terms/certificates, equality, space, erasure                                                                           | 011c §5.1–§5.11                                                                  |
| SMT                     | Untrusted producer, proof-producing adapter, degradation, budget                                                             | 027 §8; D7/D11                                                                   |
| Proof functions         | `ExplicitProof` to core proof term, Bool migration, trust                                                                    | D4; 027 §4.3                                                                     |
| Obligation completeness | Obligation generation, self-loops, loop-exit verification conditions, hard termination obligations, SMT translation fidelity | §3.4, §6, §6.8/§6.9, §8.3; empirical results in Design Outline §1.2.6 and §1.2.7 |

The revisions preserve the following invariants:

1. The kernel is the sole exit for `Proved`; producers are outside the TCB;
2. `unsat` does not constitute `Proved`; a `sat` model constitutes `Disproved` only after
   confirmation by the kernel;
3. The specification surface retains its three rules; the keyword set remains unchanged;
4. RFC-027’s accepted contracts are retained; revisions are registered through the RFC process, and
   the body is rewritten in place after approval;
5. The behavior of existing accepted programs remains unchanged; Class D changes are registered
   individually, and their baselines are regenerated in the same commit.

## 2. Summary of Revisions

| ID   | Clause                                             | Current State                                                                                                                                                       | Revision                                                                                                                                                                        | Decision/Category                                   | Acceptance                                                                                                                  |
| ---- | -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| R-01 | §4 `Kernel::check` input                           | Three arguments: signature/certificate/proposition                                                                                                                  | Four arguments: `(Γ, proof, proposition, signature)`; `Γ` is the actual type context                                                                                            | D1; Class D                                         | Falsified assumptions are rejected; call sites missing Γ fail to compile                                                    |
| R-02 | §4.2 `ProofStep.context`                           | The certificate carries Γ without reconciling it with the actual Γ                                                                                                  | Remove the field; assumptions come only from `Γ`; `Assumption` is a variable reference                                                                                          | D1; Class D                                         | A forged `[P]` cannot prove `P`                                                                                             |
| R-03 | §4.2 `EvidenceRef::ExplicitProof`                  | Stores `AstNodeId`                                                                                                                                                  | Stores a core proof term; the kernel checks it directly                                                                                                                         | D4; Class D                                         | Proof functions are type-checked; Bool execution is explicitly registered                                                   |
| R-04 | §4.1 `CheckVerdict` / implementation `ProofResult` | A three-valued form and `Result<(), ProofFailure>` coexist                                                                                                          | Unify the success payload: `CheckVerdict<C>`; unify the failure side: `ProofFailure`                                                                                            | B/D; implementation                                 | Each obligation follows only one decision path                                                                              |
| R-05 | §4.1 `SortSpace`                                   | Binary `Proof/Data`, per family                                                                                                                                     | Three-valued `Data/Proof/TypeLevel` + space template; error if unresolved                                                                                                       | D; Class D                                          | `And`/`ExistsI`/`Acc` decisions agree with 011c                                                                             |
| R-06 | §4 `Certificate` and proof term                    | Certificate steps are primary                                                                                                                                       | Internal proofs use proof terms; `Certificate` is retained for external lemma/axiom libraries                                                                                   | D; Class D                                          | Both forms use the same kernel; there is no second checker                                                                  |
| R-07 | §4.3 Proof functions                               | `ExplicitProof` + Bool execution                                                                                                                                    | Return a core proof term for the proposition; Bool is retained only for migration compatibility, with trust registered                                                          | D4; Class D                                         | New code requires proof terms; the migration checklist is auditable                                                         |
| R-08 | §8.1 Prohibition of `Unsat ⇒ Proved`               | Already specified                                                                                                                                                   | Retain; see §8.7 for acceptance                                                                                                                                                 | Retained                                            | Forged `unsat` does not pass                                                                                                |
| R-09 | §8.1 `sat` models                                  | Directly constructs `Disproved`                                                                                                                                     | Convert the model into a kernel-checkable counterexample/certificate; report `Unproven` if it is not confirmed                                                                  | D; Class D                                          | A fake model does not cause a false rejection                                                                               |
| R-10 | §8.3 Proof-producing adapters                      | Design only                                                                                                                                                         | Implement in phase 2; register rules such as `linarith` in the signature                                                                                                        | D7/D11                                              | Steps produced by the adapter are replayed step by step by the kernel                                                       |
| R-11 | §8.3 Phase 1 degradation                           | Conservative degradation is permitted                                                                                                                               | `unsat` is only a `ProducerHint`; a missing certificate always yields `Unproven`                                                                                                | D7; decision required                               | Phase 1 contains no blind trust of SMT                                                                                      |
| R-12 | §8.4 Budget/replay                                 | Producer budget                                                                                                                                                     | A hard cap on kernel replay steps that is independent of the producer budget                                                                                                    | B; implementation                                   | Exceeding the budget reports `Unproven`; the kernel does not time out                                                       |
| R-13 | §8.6 wasm differences                              | Interpreted according to decision precision                                                                                                                         | Interpreted according to producer availability; signature and kernel remain consistent                                                                                          | Documentation                                       | native/wasm have the same signature and conclusion                                                                          |
| R-14 | SMT blind-trust branch                             | `predicate.rs` blindly trusts SMT                                                                                                                                   | Change to a candidate certificate + `Kernel::check`; `Sat` is confirmed by the kernel                                                                                           | B (fix)                                             | The red-state test fails before the fix and passes afterward; see §8.7 for acceptance                                       |
| R-15 | §12 Γ/equality bridge                              | Path conditions + q=0 evidence                                                                                                                                      | Materialize Γ as proof variables; revise q according to 011c §5.6; retain the `n: N` pinning rule                                                                               | D1/D4; Class D                                      | Γ assumptions are auditable; existing accepted programs have zero drift                                                     |
| R-16 | §11 Dispatch                                       | CompileTime/Runtime                                                                                                                                                 | Remove automatic dispatch; an unprovable obligation is a compile-time error, and runtime checks occur only through explicit construction                                        | F (decided)                                         | The body contains no Runtime mode                                                                                           |
| R-17 | §13 Erasure                                        | Certificate/q=0/witness categories                                                                                                                                  | Extend to type/index/Proof/TypeLevel; align with 011c §5.7                                                                                                                      | B/D                                                 | Proof fields occupy no slots; TypeLevel is erased                                                                           |
| R-18 | §14 Σ/space                                        | Per-family `SortDecl.space`                                                                                                                                         | Space template; proof/data fields; forms such as `ExistsI` from 011c                                                                                                            | D; Class D                                          | Dependent-record field classification agrees with 011c                                                                      |
| R-19 | §4.1 Signature hash/library                        | Covers sorts/rules/axioms/libraries                                                                                                                                 | Retain; include the proof-term mode in the same hash domain                                                                                                                     | B                                                   | Changing a library/rule changes the signature                                                                               |
| R-20 | §8.3 SMT proof format                              | SMT-LIB input                                                                                                                                                       | Registered rules + adapter; `unsat` for an unregistered theory does not enter `Proved`                                                                                          | Decision required (Q)                               | Cases involving unregistered theories report Unproven                                                                       |
| R-21 | RFC process/compatibility                          | 027 is accepted                                                                                                                                                     | The user approved B; the body has been implemented; SPEC is synchronized afterward                                                                                              | Process                                             | Body changes have a decision record                                                                                         |
| R-22 | Acceptance/testing                                 | Scattered                                                                                                                                                           | Four groups: adversarial/mutation/regression/baseline; regenerate the baseline in the same commit for Class D                                                                   | B                                                   | No false acceptances; all gates pass                                                                                        |
| R-23 | §3.4 Completeness of obligation generation         | Argument obligations are generated only in three statement positions; the entire obligation is skipped when values are unknown or there are multiple free variables | Generate obligations at all expression positions; report `Unproven` for unsupported shapes                                                                                      | A (fix)                                             | Four counterexamples transition from red to green; control programs still report E4018/E2030                                |
| R-24 | §6.1 Refined-variable self-loop                    | The dependency graph excludes the variable itself                                                                                                                   | When a constraint contains the variable itself, record a self-loop and revalidate after assignment                                                                              | A (fix)                                             | `mut z: NonNeg(z) = 3; z = 0 - 5` transitions from red to green                                                             |
| R-25 | §6 Loop verification condition                     | The rule says that every assignment preserves the type, but the example proves an entire iteration                                                                  | One verification condition per exit; the invariant is not assumed inside the loop body                                                                                          | F (clause, approved); A (fix)                       | A counterexample that breaks the invariant transitions from red to green; a positive multi-variable update does not regress |
| R-26 | §6.9, RFC-027a Well-foundedness                    | Failure to infer well-foundedness does not cause rejection, contradicting §6.8 and §12.2                                                                            | Both decrease and well-foundedness must be `Proved`; if they cannot be proved, report an error with the checking direction                                                      | F (clause, approved); D/F (implementation, decided) | The `while true` measure counterexample transitions from red to green; `explicit_termination_measure.yx` is rewritten       |
| R-27 | “6.1 Design Principles”, §6.4, §6.5                | Strategies 3 and 4 do not require the assignment to execute on every path                                                                                           | All four strategies share one set of acceptance obligations: the measure is nonnegative when the loop condition holds and strictly decreases on every path reaching a back edge | A (fix)                                             | The conditional-decrease counterexample transitions from red to green                                                       |
| R-28 | §8.3 Translation fidelity                          | `/` and `%` are translated to SMT-LIB `div` and `mod`, which differ from language evaluation                                                                        | Dual tests for fidelity operator by operator; do not translate operators whose semantics differ                                                                                 | B (fix)                                             | The counterexample `{ a >= a / 2 }` transitions from red to green                                                           |
| R-29 | §11 and syntax-section implementation status       | Automatic dispatch is not implemented but is written as the current rule; two predicate-body forms are unimplemented and are not annotated                          | Remove automatic dispatch; runtime checks occur only through explicit construction; annotate the clauses currently in force                                                     | F (decided); documentation                          | Readers can distinguish the target form from current behavior                                                               |

## 3. Γ and the Kernel

### R-01 Kernel Entry Point

**Current state**: The §4 entry point is
`Kernel::check(signature, certificate, proposition) -> CheckVerdict<Certificate>`. The certificate
carries `ProofStep.context`, and the kernel replays the certificate’s steps.

**Revision**: Standardize the entry point as:

```text
Kernel::check(Γ, proof, proposition, signature) -> CheckVerdict<Checked>
```

- `Γ` is the actual type context: variable bindings + Proof type assumptions; path conditions are
  materialized by elaboration into Γ variables;
- `proof` accepts both a core proof term and a `Certificate`; `Certificate` is the step encoding for
  external lemma/axiom libraries;
- `proposition` is the type of the proof; `signature` provides sorts/rules/axioms/libraries/hash;
- This checklist defines the parameter order; 011c §5.8, 027c §8.5, and Design Outline §4.9 are
  synchronized accordingly;
- `check` remains a pure, deterministic function with no search; fuel/step exhaustion returns
  failure.

**Basis**: Design Outline D1; 011c §5.8; 027c §8.5; the `context` in the current §4.2 is not
reconciled with the actual Γ.

**Acceptance**:

1. A certificate carrying a forged `[P]` cannot prove `P` (an `Assumption` not in Γ is rejected);
2. The conclusion of the same proof changes after assumptions are added to or removed from Γ;
3. A kernel call without Γ does not compile;
4. Transferring a proof across signatures is rejected (the hashes do not match).

### R-02 Remove `ProofStep.context`

**Current state**: §4.2 `ProofStep` carries `context: Γ`; a certificate can carry its own
assumptions; the kernel replays the certificate without reconciling it with the actual Γ.

**Revision**:

- Remove `ProofStep.context`;
- Change `GammaId` in `premises` to a Γ variable reference;
- Change the `Assumption` rule to “reference a variable in Γ” and no longer obtain assumptions from
  the certificate;
- A certificate needs only steps + conclusion + `signature_hash`; the context is supplied by the
  entry-point Γ.

**Basis**: D1; §4.2; “Γ has only one form of variable binding” in 011c §5.1.

**Acceptance**: All four cases—forged `context`, forged `GammaId`, removal of an actual assumption,
and replacement of Γ—are rejected.

### R-03 `ExplicitProof` to Proof Term

**Current state**: In §4.2, `EvidenceRef = ExplicitProof(AstNodeId)`; §4.3 describes proof functions
as “a class of proof terms,” but the representation stops at an AST node ID.

**Revision**:

- `ExplicitProof` carries a core proof term (011c’s `Term`); `AstNodeId` is retained only for
  diagnostics/source location;
- Proof functions are converted into core terms by elaboration; the kernel checks them according to
  011c’s rules;
- The Bool execution form is retained for migration compatibility: register the trust assumption and
  migration checklist in the signature; new code must return a proof term for the proposition;
- Proof terms and `Certificate` use the same entry point and the same kernel.

**Basis**: D4; 011c §5.8; 027 §4.3.

**Acceptance**: A proof function with the wrong type is rejected; unregistered Bool execution is
rejected; the migration checklist is auditable.

### R-04 Unify `CheckVerdict` and `ProofResult`

**Current state**: §4.1 defines the three-valued `CheckVerdict<C>`; the implementation side uses
`ProofResult = Result<(), ProofFailure>` (`verdict.rs`); both exist.

**Revision**:

- Retain `CheckVerdict<C>` as the public type;
- The success payload is `Checked` (a proof/certificate verified by the kernel); the failure side is
  unified as `ProofFailure` (Disproved/Unproven, etc.);
- Implement `ProofResult` as an alias/adapter for `Result<C, ProofFailure>`, without retaining a
  second decision semantics;
- The diagnostic layer recognizes only one failure algebra.

**Basis**: Design Outline §9.2; the current `verdict.rs`.

**Acceptance**: Each obligation follows only one path; three-valued diagnostics remain
distinguishable; old call sites behave identically after migration.

### R-05 Expand `SortSpace` to Three Values + a Template

**Current state**: §4.1 `SortSpace = Proof/Data`; `SortDecl.space` is registered per family.

**Revision**:

- Expand the readings to `Data/Proof/TypeLevel` (011c §5.1);
- Expand `SortDecl.space` from a per-family constant to a **space template**: constants (`Vec`=Data,
  `Eq`=Proof) and parameterization (the argument join for `And`/`Or`);
- Compute the space of records/Π from their fields/return type; instantiate inductive families from
  templates;
- An unresolved `space` is an error; the `Unknown` placeholder exists only during elaboration;
- Handle `And(P,Q)` (where P/Q are Proof), `ExistsI`, and `Acc` according to the
  singleton-elimination criterion in 011c §5.7.

**Basis**: 011c §5.1/§5.4/§5.7; the current implementation’s binary `SortSpace`
(`dependent_types.rs`).

**Acceptance**: The space decisions for `And`/`Or`/`ExistsI`/`Acc` agree with the 011c cases; an
unknown space is rejected.

### R-06 Two Forms: `Certificate` and Proof Term

**Current state**: §4 primarily uses `Certificate` steps; §4.1’s `LibraryRef` supports axiom/proof
libraries.

**Revision**:

- Internal proofs use core proof terms; `Certificate` is retained for external lemma/axiom libraries
  (lemmas produced by SMT adapters and tactics);
- An external lemma is a `lemma(id)` constant; the proposition is in the signature; evidence is a
  core term or certificate;
- Replay certificates according to registered rules; the kernel checks both forms without creating a
  second checker;
- Retain the certificate’s `signature_hash`/`proposition`/`steps`; the context comes from the
  entry-point Γ.

**Basis**: 011c §5.8; 027 §4.2; 027c §8.5.

**Acceptance**: Internal proofs, external lemmas, and SMT lemmas all pass through the same kernel;
unregistered axioms are rejected.

### R-07 Proof Functions

**Current state**: §4.3 proof functions are explicit evidence; in the implementation, Bool proof
functions are executed by an interpreter.

**Revision**:

- A proof function returns the proposition type; elaboration produces a core proof term;
- Retain Bool execution for migration compatibility: register trust assumptions and a migration
  checklist, and remove it eventually;
- New code (from P2 onward) requires proof terms;
- Proof-function diagnostics provide the proposition, the gap, and a prompt for supplementary
  evidence.

**Basis**: D4; 011c §5.8; 027 §4.3.

**Acceptance**: New proof-term cases; Bool migration cases; unregistered Bool cases are rejected.

### R-15 Γ, Equality Bridge, and q

**Current state**: Γ in §12 is a flow-sensitive assumption set; the equality bridge in §12 uses Γ
constant equalities as q=0 slot evidence.

**Revision**:

- Materialize Γ into the kernel Γ’s Proof variables during elaboration; the kernel recognizes only
  variable references;
- Revise the q=0 strength declaration and four-source call-site evidence according to 011c §5.6:
  change q to an erasure/ownership read; retire call-site evidence obligations for ordinary
  bindings; retain the singleton/pinning rules for `n: N`;
- Retain path-condition joins/disjunctions and the assumption-kill rule;
- Preserve the behavior of existing accepted programs; regenerate the baseline in the same commit
  for Class D changes.

**Basis**: D1/D4; 011c §5.6; 027 §12.

**Acceptance**: Γ assumptions are auditable; q view/count cases; existing programs have zero drift.

## 4. SMT and Producers

### R-08 Prohibit `Unsat ⇒ Proved`

**Current state**: §8.1 already states “`Unsat ⇒ Proved` is prohibited”; implementation proceeds
through the adapters in §8.3.

**Revision**: Retain the clause; see §8.7 for acceptance.

**Basis**: §8.1; D11; the current `SMTResult::Unsat => Ok(())` in `predicate.rs`.

**Acceptance**: A producer with forged `unsat` cannot make an obligation pass; the kernel replays
`steps`.

### R-09 `sat` Models

**Current state**: §8.1 specifies that `sat` is only a candidate counterexample; §8.3 requires
conversion into a kernel-checkable refutation certificate.

**Revision**:

- Convert a `sat` model into a kernel-checkable counterexample/refutation certificate;
- Return `Unproven` for a model that has not been confirmed by the kernel, with a prompt to supply a
  counterexample;
- Add the translation-infidelity case (issue #561) to the adversarial checklist.

**Basis**: §8.1; D11.

**Acceptance**: A fake model does not cause a false rejection; a genuine counterexample is confirmed
by the kernel; an unconfirmed model reports Unproven.

### R-10 Proof-Producing Adapters

**Current state**: §8.3 designs the adapters; phase 1 uses conservative degradation.

**Revision**:

- Implement the adapter in phase 2: expand SMT’s `unsat` into a `ProofStep` sequence of registered
  rules;
- Add rules such as `linarith` to the `libraries` axiom-library manifest;
- Adapters are producers outside the TCB; replay their steps individually;
- `unsat` for an unregistered theory does not enter `Proved`.

**Basis**: §8.3; D7/D11.

**Acceptance**: Linear-arithmetic cases pass through the kernel via the adapter; cases involving
unregistered theories report Unproven; adapter errors are rejected.

### R-11 Conservative Degradation in Phase 1

**Current state**: §8.3 permits conservative degradation; design D7 recommends measuring before
degrading.

**Revision**:

- In phase 1, `unsat` is only a `ProducerHint`;
- Arithmetic fragments use direct kernel checking + registered proof libraries; a missing
  certificate always yields `Unproven`;
- Clearly specify the degradation scope, deadline, and user-visible diagnostics; Class D behavior
  changes require a decision.

**Basis**: D7; §8.3.

**Acceptance**: Phase 1 contains no blind trust of SMT; users can see degradation diagnostics;
switching to phase 2 has regression coverage.

### R-12 Budget/Replay

**Current state**: §8.4 has a producer budget table; the kernel has a hard cap on replay steps.

**Revision**:

- Keep the producer search budget independent of the kernel’s replay-step limit;
- Return `Unproven` when the budget is exceeded; diagnose it as a capability/budget limit;
- The kernel replay-step limit does not scale with the producer budget.

**Basis**: §8.4.

**Acceptance**: Over-budget cases; kernel step-limit cases; a one-line diagnostic summary.

### R-13 wasm Differences

**Current state**: §8.6 interprets wasm differences in terms of producer availability.

**Revision**: Retain; native/wasm kernel behavior is identical under the same signature; a producer
having one fewer search path affects only the acceptance rate.

**Basis**: §8.6.

**Acceptance**: The same signature yields the same conclusion; missing Z3 under wasm reports
Unproven with a reason.

### R-14 SMT Blind-Trust Branch

**Current state**: `try_implication`/`try_smt_solve` in `predicate.rs` blindly trust `Unsat`;
`ProofContext` has no `LogicSignature`; there is no `Certificate`.

**Revision**:

- Introduce `LogicSignature`/`Certificate`/`ProofTerm` representations;
- Have `ProofContext` carry the current signature and Γ;
- Change `try_implication`/`try_smt_solve` to produce candidate certificates;
- Make `Kernel::check` the sole exit for `Proved`;
- Confirm `Sat` counterexamples with the kernel;
- Register rules according to §8.3.

**Basis**: §8.3/§8.7; issue #561; D11.

**Acceptance**: The red-state test fails before the fix and passes afterward; existing valid
programs do not regress; Class D changes are registered in the same commit.

**Status**: The RFC contract has been implemented according to P0-03; the `predicate.rs` code fix
belongs to Design Outline P2-05 (SMT degradation) and parallel track D-07 (translation fidelity),
with acceptance in §8.7.

### R-19 Signature Hash and Libraries

**Current state**: `signature.hash` covers sorts/rules/axioms/libraries; certificates carry
`signature_hash`.

**Revision**:

- Retain the hash domain; include the proof-term mode in the same signature domain;
- Changing any library/manifest changes the signature; invalidate caches/certificates by hash;
- Built-in and user libraries are listed together, with no hidden trust roots.

**Basis**: §4.1.

**Acceptance**: Changing a library invalidates it; cross-signature reuse is rejected; a hash
mismatch yields Unproven.

### R-20 SMT Proof Format

**Current state**: SMT-LIB is the producer input; the adapter format is undecided.

**Revision**: Registered rules + adapter; decide the concrete format (Alethe or a proprietary step
format) during the implementation round; the kernel recognizes only registered rules.

**Basis**: §8.3; D11.

**Acceptance**: Format changes do not affect the kernel; unregistered rules are rejected.

## 5. Erasure, Σ, and Compatibility

### R-16 Dispatch

**Current state**: §11 automatically dispatches between CompileTime and Runtime modes according to
the source of free variables; Runtime mode conflicts with §3.4’s “a compile-time error if it cannot
be proved,” and the implementation does not contain this mode.

**Revision**:

- Remove automatic dispatch: the compiler does not switch modes according to the source of free
  variables and does not automatically insert runtime checks;
- When a free variable takes a runtime value, its obligation still enters the proof pipeline and
  receives a three-valued decision; if it cannot be proved, it is a compile-time error (§3.4);
- Runtime checks occur only through explicit construction; an explicit check is value-layer
  behavior, does not enter the certificate, and does not replace compile-time proof.

**Basis**: §3.4; §13 erasure model; 011c §5.7. Classified as F and decided.

**Acceptance**: The body contains no Runtime mode; a missing certificate reports `Unproven`.

### R-17 Erasure

**Current state**: §13 defines three categories of erasure: certificate/q=0/Σ witness.

**Revision**:

- Retain proof terms/certificates at compile time and erase them at runtime;
- Erase q=0 and Σ witnesses;
- Extend erasure to 011c’s TypeLevel/Proof elimination restrictions;
- Proof fields occupy no slots; source-level constructor arguments contain only data fields;

**Basis**: §13; 011c §5.7.

**Acceptance**: Proof fields occupy no slots; TypeLevel is erased.

### R-18 Σ and Space

**Current state**: §14 uses per-family `SortDecl.space` to classify evidence/data fields.

**Revision**:

- Use the space template (§4.1) as the sole criterion; compute record/Π structures and instantiate
  inductive-family templates;
- Handle `ExistsI`/`And`/`Acc` according to the singleton-elimination criterion in 011c §5.7;
- Retain proof/data field classification, data-only constructors, and witness erasure;
- Align cross-module evidence slots with the signature hash.

**Basis**: §14; 011c §5.1/§5.7.

**Acceptance**: `Box`/`Buf` cases; `ExistsI` large-elimination case; an unknown space is rejected.

### R-21 Process and Compatibility

**Current state**: RFC-027 has been accepted; implementation is in progress.

**Revision**:

- The user approved B; the RFC-027 body has been rewritten in place according to this checklist;
- Synchronize SPEC after the RFC revision is accepted; the RFC remains upstream of SPEC;
- Register Class D changes individually, preserve the behavior of existing accepted programs, and
  regenerate the baseline in the same commit;
- Review the 011c/027c drafts together with the 027 revisions; new semantic objects are carried by
  child RFCs;
- Retain the keyword set and the three rules.

**Basis**: Design Outline §9.1; RFC-039; D12.

**Acceptance**: Body/SPEC changes have a decision record; existing programs have zero drift;
child-RFC links are consistent.

### R-22 Testing and Acceptance

**Current state**: 027’s tests are scattered across proof/verdict/checker; there is no unified
adversarial checklist.

**Revision**:

- Adversarial tests: forged `context`, forged `GammaId`, forged `unsat`, fake models, unknown space,
  unregistered axioms, and cross-signature reuse;
- Mutation tests: removing any check must make the corresponding case fail;
- Regression: existing accepted programs + corpus differential testing;
- Class D: regenerate the baseline in the same commit and conduct a manual review;
- Diagnostics: the three elements of Unproven; Disproved counterexamples are verifiable.

**Basis**: Design Outline §11.1; RFC-036.

**Acceptance**: Zero false acceptances; red-state cases remain permanently in the suite; all gates
pass.

## 6. Obligation Completeness, Termination, and Translation Fidelity

This group was registered on 2026-12-12 following an obligation-loss audit. The clauses have been
rewritten in place; implementations with user-visible behavior changes have been decided (R-26). The
red-state cases are in `tests/integration/type_leak_audit.rs`; the category numbering (class 5
(a)–(f), class 6) is in the same file header.

### R-23 Completeness of Obligation Generation

**Current state**: Argument obligations are generated only at three statement positions. When an
obligation’s free variables take runtime values, or when there is more than one and the actual
arguments cannot be reduced to constants, the entire obligation is skipped.

**Minimal counterexample**: `divide: (a: Int, b: IsPositive(b)) -> Int`. When the function body is
directly `divide(x, y)`, E4018 is reported; written as `{ return divide(x, y) }` or
`v: Int = divide(x, y) + 1`, it passes without a diagnostic.
`f: (y: Int) -> Int = { z: NonNeg(y) = y; return z }` likewise passes (returning `-5` at runtime),
whereas a constant `y` reports E2030.

**Revision** (written into §3.4): Obligations arise when “actual arguments enter refined
parameters,” independently of syntactic position; unsupported shapes return `Unproven` and must not
be skipped.

**Basis**: §3.4 and §12.2. Classified as A (silent failure).

**Acceptance**: Class 5 (a)(b)(c) transitions from red to green, with assertions unchanged.

### R-24 Refined-Variable Self-Loop

**Current state**: The dependency graph excludes the variable itself when registering dependencies,
so assigning to a refined variable does not trigger revalidation.

**Minimal counterexample**: After `mut z: NonNeg(z) = 3`, `z = 0 - 5` passes without a diagnostic
(returning `-5` at runtime); by contrast, `s: Inv(i, s)` followed by `i = 7` reports E4018.

**Revision** (written into §6.1): Record a self-loop when a constraint’s free variables contain the
variable itself; after assignment, the variable’s own type constraint must be satisfied again.

**Basis**: The assignment rules in §6 and §3.4. Classified as A.

**Acceptance**: Class 5 (d) transitions from red to green.

### R-25 Loop-Exit Verification Conditions

**Current state**: The rule in §6 says that “the proof pipeline checks whether every assignment
preserves the type,” but the example proves an entire iteration instead. The two give opposite
conclusions for `s += arr[i]; i += 1`; assignments in the loop body are not actually revalidated.

**Minimal counterexample**: With `mut s: Inv(i, s) = 0`, the loop body `s = s + 5; i = i + 1` passes
without a diagnostic (returning `15` at runtime when `n = 3`, while the type claims `s == i`);
placing the same two assignments outside the loop reports E4018.

**Revision** (written into §6): The invariant is the conjunction of refined constraints at the loop
head that are affected by the loop body; each exit (back edge, `break`) has one verification
condition `Inv ∧ cond ⇒ wp(路径, Inv)`; `Inv` is not assumed inside the loop body.

**Basis**: The Floyd–Hoare loop rule; the while rule in 027c §6.1 has the same shape. The clause
change is Class F and was approved by the user.

**Acceptance**: Class 5 (e) transitions from red to green; positive cases such as `sum` with
multiple variable updates do not regress.

### R-26 Fail-Closed Termination Obligations

**Current state**: §6.8 requires separate certificates for decrease and well-foundedness, while §6.9
and RFC-027a “Diagnostics” state that “failure to infer well-foundedness does not directly cause
rejection”; the corpus `explicit_termination_measure.yx` uses this as a guard. When the loop
condition is `true`, the explicit measure is not decided.

**Minimal counterexample**: `while true { i = i + 1; i }` bound to `Terminates(0 - i)` (decrease
holds, but well-foundedness does not) or `Terminates(i)` (increasing) passes without a diagnostic;
neither terminates at runtime.

**Revision** (written into §6.9 and RFC-027a “Diagnostics” and “Stages and Acceptance”): Both
obligations must be `Proved`; if they cannot be proved, report an error with the checking direction;
platforms where the solver is unavailable are treated as unable to prove.

**Basis**: §6.8 and §12.2. 027a is a child RFC of the host, and the host’s language semantics
prevail.

**Acceptance**: The `while true` counterexample in class 5 (f) transitions from red to green;
`explicit_termination_measure.yx` is rewritten as a positive case with a lower-bound refinement and
supplemented with a negative case.

**Decision**: This is a user-visible behavior change (Class D/F)—programs previously accepted
because the “explicit measure could not be proved” now become compile-time errors; the diagnostic
code reuses E4021 (Q9).

### R-27 Path-Sensitive Measure Decisions

**Current state**: Strategies 3 and 4 treat a decreasing assignment in a conditional branch as if it
executed on every iteration.

**Minimal counterexample**: With `mut i: AtMost(10, i) = 10`, `while i > 0 { if c { i = i - 1 } }`
passes without a diagnostic (it does not terminate at runtime when `c` is false); by contrast, an
unconditional increment reports E4021.

**Revision** (written into “6.1 Design Principles”, §6.4, and §6.5): All four strategies propose
only candidate measures. There is one set of acceptance obligations—the measure is nonnegative when
the loop condition holds and strictly decreases on every path reaching a back edge.

**Basis**: RFC-027a “Obligation Generation” (every execution path). Classified as A.

**Acceptance**: The conditional-decrease counterexample in class 5 (f) transitions from red to
green.

### R-28 SMT Translation Fidelity

**Current state**: `/` is translated to SMT-LIB `div`, and `%` to `mod` (Euclidean division); in the
language, `/` truncates toward zero, while `%` is modulo and its result takes the sign of the
divisor.

**Minimal counterexample**: The predicate `{ a >= a / 2 }`, called through `take(x)` within the path
condition `-1 <= x <= 0`, is accepted (returning `-1` at runtime); in the language, `-1 / 2 = 0`, so
`-1 >= 0` is false.

**Revision** (written into §8.3): Translation fidelity is a prerequisite obligation for producers;
conduct dual tests for each operator against compile-time evaluation; do not translate an operator
whose semantics differ, and return `Unproven` for obligations containing it.

**Basis**: “Translation infidelity” in §8.1 discusses only false `sat` models; this item adds the
`unsat` side. Classified as B (silent mismatch). The modulo semantics of `%` were established by
RFC-011b; truncation toward zero for `/` was decided and written into the language reference (Q10).

**Acceptance**: Class 6 transitions from red to green; dual tests cover every arithmetic operator.

### R-29 Automatic Dispatch and Implementation-Status Annotations

**Current state**: The automatic dispatch and Runtime mode for “runtime representation” in §11 are
not implemented but are written as current rules; the quantified and bound-variable forms of
predicate bodies currently report E0010, but the body does not annotate this.

**Revision** (written into §11, “Runtime Representation”, “Backward Compatibility”, and “Syntax”):
Remove automatic dispatch; runtime checks occur only through explicit construction (R-16); annotate
the clauses currently in force (§3.4) and the parseable forms of predicate bodies; assign the two
predicate-body forms to Design Outline P4-01.

**Basis**: Design Outline §1.2.5 (the specification promises more than the implementation provides).
Classified as F (decided) and documentation.

**Acceptance**: The body distinguishes the target form from current behavior.

## 7. Implementation Mapping

| Step | Content                                | File/Interface                                   | Acceptance                          |
| ---- | -------------------------------------- | ------------------------------------------------ | ----------------------------------- |
| S1   | Four-argument entry point + Γ          | kernel entry point, `ProofContext`               | R-01/R-02 cases                     |
| S2   | Proof term + Certificate               | `Kernel::check`, certificate types               | R-03/R-06 cases                     |
| S3   | Unified CheckVerdict                   | `verdict.rs`, diagnostics                        | R-04 cases                          |
| S4   | Three-valued space/template            | `dependent_types.rs`, signature                  | R-05/R-18 cases                     |
| S5   | Proof functions                        | elaboration, proof executor                      | R-07 cases                          |
| S6   | SMT adapter/degradation                | `predicate.rs`, `libraries`                      | R-08–R-14 cases                     |
| S7   | Erasure/Σ/Γ                            | §13/§14/§12 implementation                       | R-15–R-18 cases                     |
| S8   | Documentation/SPEC                     | RFC body, SPEC                                   | R-21 record                         |
| S9   | Obligation completeness (R-23, R-24)   | `checker/refinement.rs`, `proof/dep_graph.rs`    | R-23/R-24 red-state cases           |
| S10  | Loop exits and termination (R-25–R-27) | `checker/refinement.rs`, `layers/termination.rs` | R-25–R-27 red-state cases           |
| S11  | SMT translation fidelity (R-28)        | `proof/smt/translate.rs`, `const_eval`           | R-28 red-state cases and dual tests |

The implementation order is S1→S8. S9–S11 do not depend on S1–S8 and proceed first on the current
pipeline (parallel track D of the Design Outline). The S6 adapter depends on S2/S3; S4 depends on
011c’s space rules; S7 depends on 011c’s erasure rules.

## 8. Decisions and Open Questions

**Approved**: The user selected B, and R-01–R-22 were all approved. The clauses for R-23–R-29 were
approved by the user and rewritten in place (registered on 2026-12-12); the implementation of R-26
and Q9–Q11 were decided. Q1–Q8 were implemented according to B; Q5 (format) and Q8
(compatibility-layer deadline) will be decided during the implementation round.

| #   | Question                                                 | Options                                                                                   | Recommendation                                                                                                                     | Status                        |
| --- | -------------------------------------------------------- | ----------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | ----------------------------- |
| Q1  | Entry-point argument order                               | Four arguments/compatible legacy three arguments                                          | Four arguments `(Γ, proof, proposition, signature)`                                                                                | Approved (B)                  |
| Q2  | Proof-function form                                      | Bool/proof term                                                                           | Proof term for new code; register Bool migrations                                                                                  | Approved (B)                  |
| Q3  | SMT degradation timing                                   | Immediate/measure first                                                                   | Measure first, then degrade                                                                                                        | Approved (B)                  |
| Q4  | SMT strategy                                             | Small kernel + certificate/verifying solver                                               | Small kernel + certificate by default                                                                                              | Approved (B)                  |
| Q5  | SMT proof format                                         | Alethe/proprietary step                                                                   | Decide during the implementation round; the kernel recognizes only registered rules                                                | Implementation-round decision |
| Q6  | Certificate caching                                      | Phase 1 within-tree/across-stage                                                          | Within-tree in phase 1; cache in phase 4                                                                                           | No (engineering)              |
| Q7  | Boundary with 027c                                       | 027 revision/child RFC                                                                    | Semantic objects go in 027c; kernel/certificates go in 027                                                                         | Approved (B)                  |
| Q8  | Legacy three-argument call sites                         | Delete immediately/compatibility layer                                                    | One-version compatibility layer; delete afterward                                                                                  | Implementation-round decision |
| Q9  | Diagnostic code for the hard well-foundedness obligation | Reuse E4021/general `Unproven` code/new code                                              | Reuse E4021 “termination cannot be proved”                                                                                         | Decided                       |
| Q10 | Negative-operand semantics for integer `/` and `%`       | Both truncate toward zero/both use floor/preserve current behavior and write it into SPEC | Preserve current behavior and write it into the language reference (`%` was established by RFC-011b; `/` previously had no clause) | Decided                       |
| Q11 | Whether to retain §11 automatic dispatch                 | Retain as a design goal/remove and unify with §3.4                                        | Remove it; runtime checks are handled by explicit construction                                                                     | Decided                       |

**Recommended implementation order**: S1/S2 first establish “actual Γ + proof

**Implementation progress status**: RFC-027 frontmatter’s `impl_percent` (40 as of 2026-12-12) is
estimated according to RFC-027’s “Implementation Strategy” phase table—the predicate surface
(syntax, call-site obligations, path conditions, Σ records) has been implemented; phase 1’s kernel
is only a prototype not yet connected to production, phase 2 (libraries and proof-producing
adapters) has not started, phase 3’s Σ has been implemented while loop-exit verification conditions,
hard termination obligations, and obligation completeness are not covered, and phase 4 is partially
implemented. term + the kernel as the sole exit”; S6 connects the adapter after S2; S4/S7 are
synchronized with 011c; the RFC body in S8 has been revised, and SPEC will be synchronized
afterward.
