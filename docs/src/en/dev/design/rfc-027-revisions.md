---
title: 'RFC-027 Revision Checklist (P0-03)'
description:
  'Item-by-item revisions to the Γ, kernel, SMT, and proof functions in RFC-027, with compatibility
  and acceptance mapping'
---

# RFC-027 Revision Checklist (P0-03)

> **Subject**:
> [RFC-027: Compile-Time Predicates and Unified Static Verification](../../rfc/accepted/027-compile-time-evaluation-types.md)
> (Accepted; implementation in progress).
>
> **Nature**: P0-03 deliverable; an item-by-item revision checklist. The user approved option B, and
> the RFC-027 text has been implemented according to this checklist; the checklist is retained as
> the acceptance basis. SPEC will be synchronized afterward.
>
> **Dependencies**: [RFC-011c draft](../../rfc/draft/011c-dependently-typed-core.md) §5.8,
> [RFC-027c draft](../../rfc/draft/027c-relation-specs.md) §8.5, and the
> [Design Outline](./verification.md) §9.2 and D1–D12.
>
> **Principle**: Prioritize modifications over additions; each item provides the current state,
> revision, rationale, compatibility, and acceptance criteria; new semantic objects are carried by
> 011c/027c, while 027 retains the kernel/certificate/producer contract.

## 1. Scope and Invariants

This checklist covers four groups of revisions:

| Group           | Contents                                                        | Basis                    |
| --------------- | --------------------------------------------------------------- | ------------------------ |
| Γ               | Kernel-entry context, path conditions, assumptions              | D1; 011c §5.8; 027c §8.5 |
| Kernel          | Proof terms/certificates, equality, space, erasure              | 011c §5.1–§5.11          |
| SMT             | Untrusted producers, proof-producing adapters, fallback, budget | 027 §8; D7/D11           |
| Proof functions | `ExplicitProof` to core proof term, Bool migration, trust       | D4; 027 §4.3             |

The revisions preserve the following invariants:

1. The kernel is the sole exit for `Proved`; producers are outside the TCB;
2. `unsat` does not constitute `Proved`; a `sat` model constitutes `Disproved` only after kernel
   confirmation;
3. The specification surface retains three rules; the keyword set remains unchanged;
4. The accepted contract of RFC-027 is retained; revisions are registered through the RFC process,
   and the body is rewritten in place after approval;
5. The behavior of previously accepted programs remains unchanged; D-class changes are recorded
   individually, and baselines are regenerated in the same commit.

## 2. Master Revision Table

| ID   | Clause                                             | Current state                                                    | Revision                                                                                                         | Decision/Category         | Acceptance                                                                       |
| ---- | -------------------------------------------------- | ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ------------------------- | -------------------------------------------------------------------------------- |
| R-01 | §4 `Kernel::check` input                           | Three arguments: signature/certificate/proposition               | Four arguments: `(Γ, proof, proposition, signature)`; `Γ` is the real type context                               | D1; D class               | Bogus assumptions are rejected; call sites missing Γ fail to compile             |
| R-02 | §4.2 `ProofStep.context`                           | Certificate carries Γ, with no reconciliation against the real Γ | Remove the field; assumptions come only from Γ; `Assumption` is a variable reference                             | D1; D class               | A forged `[P]` cannot prove `P`                                                  |
| R-03 | §4.2 `EvidenceRef::ExplicitProof`                  | Stores `AstNodeId`                                               | Store a core proof term; the kernel checks it directly                                                           | D4; D class               | Proof functions are type-checked; Bool execution is explicitly registered        |
| R-04 | §4.1 `CheckVerdict` / implementation `ProofResult` | A three-valued type and `Result<(), ProofFailure>` coexist       | Unify the success payload as `CheckVerdict<C>`; unify the failure side as `ProofFailure`                         | B/D; implementation       | Each obligation follows only one decision path                                   |
| R-05 | §4.1 `SortSpace`                                   | Two values, `Proof`/`Data`, per family                           | Three values, `Data`/`Proof`/`TypeLevel`, plus a space template; unresolved spaces are errors                    | D; D class                | Decisions for `And`/`ExistsI`/`Acc` agree with 011c                              |
| R-06 | §4 `Certificate` and proof term                    | Certificate-step-oriented                                        | Internal proofs use proof terms; retain `Certificate` for external lemma/axiom libraries                         | D; D class                | Both forms use the same kernel; there is no second checker                       |
| R-07 | §4.3 proof functions                               | `ExplicitProof` + Bool execution                                 | Return a core proof term for the proposition; retain Bool only as migration compatibility and register the trust | D4; D class               | New code requires a proof term; the migration checklist is auditable             |
| R-08 | §8.1 prohibition of `Unsat ⇒ Proved`               | Already specified                                                | Retain; see §8.7 for acceptance                                                                                  | Retain                    | A forged unsat does not pass                                                     |
| R-09 | §8.1 `sat` models                                  | Directly constructs `Disproved`                                  | Convert the model into a kernel-checkable counterexample/certificate; return `Unproven` if unconfirmed           | D; D class                | A bogus model does not cause a false rejection                                   |
| R-10 | §8.3 proof-producing adapter                       | Design                                                           | Implement in phase 2; register rules such as `linarith` in the signature                                         | D7/D11                    | Every step produced by the adapter passes through the kernel                     |
| R-11 | §8.3 phase 1 fallback                              | Conservative fallback permitted                                  | Use `unsat` only as a `ProducerHint`; always return `Unproven` when a certificate is missing                     | D7; requires adjudication | No blind trust of SMT in phase 1                                                 |
| R-12 | §8.4 budget/replay                                 | Producer budget                                                  | Set a hard kernel replay-step limit independently of the producer budget                                         | B; implementation         | Exceeding the budget reports `Unproven`; the kernel does not time out            |
| R-13 | §8.6 wasm differences                              | Interpreted by decision precision                                | Interpret according to producer availability; keep the signature and kernel consistent                           | Documentation             | native/wasm produce the same conclusion for the same signature                   |
| R-14 | SMT blind-trust branch                             | `predicate.rs` blindly trusts SMT                                | Replace with a candidate certificate + `Kernel::check`; confirm `Sat` through the kernel                         | B (fix)                   | The red-state test turns red before the fix and green afterward; §8.7 acceptance |
| R-15 | §12 Γ/equality bridge                              | Path conditions + q=0 evidence                                   | Materialize Γ as proof variables; revise q according to 011c §5.6; retain `n: N` pinning                         | D1/D4; D class            | Γ assumptions are verifiable; zero drift in previously accepted programs         |
| R-16 | §11 dispatch                                       | CompileTime/Runtime                                              | Retain both modes; clearly define the division of labor between proof terms and runtime checks                   | B/D                       | A runtime check is not treated as a proof                                        |
| R-17 | §13 erasure                                        | Three categories: certificate/q=0/witness                        | Extend to type/index/Proof/TypeLevel; align with 011c §5.7                                                       | B/D                       | Proof fields consume no slots; TypeLevel is erased                               |
| R-18 | §14 Σ/space                                        | Per-family `SortDecl.space`                                      | Use a space template; distinguish proof/data fields; use the 011c forms for `ExistsI`, etc.                      | D; D class                | Dependency-record field classification agrees with 011c                          |
| R-19 | §4.1 signature hash/libraries                      | Covers sorts/rules/axioms/libraries                              | Retain; include proof-term forms in the same hash domain                                                         | B                         | Changing a library or rule changes the signature                                 |
| R-20 | §8.3 SMT proof format                              | SMT-LIB input                                                    | Register rules + adapters; an `unsat` result for an unregistered theory does not enter `Proved`                  | Requires adjudication (Q) | An unregistered-theory case remains Unproven                                     |
| R-21 | RFC process/compatibility                          | 027 accepted                                                     | The user approved B; the body has been implemented; SPEC will be synchronized afterward                          | Process                   | Body changes have an adjudication record                                         |
| R-22 | Acceptance/testing                                 | Scattered                                                        | Four groups: adversarial/mutation/regression/baseline; regenerate D-class baselines in the same commit           | B                         | No false acceptance; all gates are green                                         |

## 3. Γ and the Kernel

### R-01 Kernel Entry

**Current state**: The §4 entry point is
`Kernel::check(signature, certificate, proposition) -> CheckVerdict<Certificate>`. The certificate
carries `ProofStep.context`, and the kernel replays the certificate's steps.

**Revision**: Standardize the entry point as:

```text
Kernel::check(Γ, proof, proposition, signature) -> CheckVerdict<Checked>
```

- `Γ` is the real type context: variable bindings + Proof type assumptions; path conditions are
  materialized by elaboration into Γ variables;
- `proof` accepts two forms: a core proof term and a `Certificate`; a `Certificate` is a step
  encoding for external lemma/axiom libraries;
- `proposition` is the type of the proof; `signature` provides sorts/rules/axioms/libraries/hash;
- The parameter order in this checklist is authoritative; 011c §5.8, 027c §8.5, and Design Outline
  §4.9 are synchronized accordingly;
- `check` remains a pure, deterministic, search-free function; exhausted fuel/step count returns
  failure.

**Rationale**: Design Outline D1; 011c §5.8; 027c §8.5; the current `context` in §4.2 is not
reconciled against the real Γ.

**Acceptance**:

1. A certificate carrying `[P]` cannot prove `P` (an `Assumption` absent from Γ is rejected);
2. The conclusion for the same proof changes after assumptions are added to or removed from Γ;
3. A kernel call missing Γ does not compile;
4. Moving a proof across signatures is rejected (the hash does not match).

### R-02 Remove `ProofStep.context`

**Current state**: §4.2 `ProofStep` carries `context: Γ`, allowing a certificate to carry its own
assumptions; the kernel replays the certificate without reconciling it against the real Γ.

**Revision**:

- Remove `ProofStep.context`;
- Change `GammaId` in `premises` to a Γ variable reference;
- Change the `Assumption` rule to “reference a variable in Γ” and no longer obtain assumptions from
  the certificate;
- A certificate needs only steps + conclusion + signature_hash; the entry point supplies the context
  through Γ.

**Rationale**: D1; §4.2; 011c §5.1, “Γ has only one form of variable binding.”

**Acceptance**: Four cases are rejected: a forged `context`, a forged `GammaId`, removal of a real
assumption, and replacement of Γ.

### R-03 `ExplicitProof` to Proof Term

**Current state**: §4.2 defines `EvidenceRef = ExplicitProof(AstNodeId)`; §4.3 describes proof
functions as “a class of proof terms,” but their representation stops at an AST node ID.

**Revision**:

- `ExplicitProof` carries a core proof term (011c's `Term`); `AstNodeId` is retained only for
  diagnostics/source location;
- Elaboration converts proof functions into core terms; the kernel checks them according to 011c's
  rules;
- Retain the `Bool` execution form as migration compatibility: register the trust assumption and
  migration checklist in the signature; new code requires a proof term for the proposition;
- Proof terms and `Certificate` use the same entry point and the same kernel.

**Rationale**: D4; 011c §5.8; 027 §4.3.

**Acceptance**: A proof function with the wrong type is rejected; unregistered Bool execution is
rejected; the migration checklist is auditable.

### R-04 Unify `CheckVerdict` and `ProofResult`

**Current state**: §4.1 defines the three-valued `CheckVerdict<C>`; the implementation defines
`ProofResult = Result<(), ProofFailure>` (`verdict.rs`); the two coexist.

**Revision**:

- Retain `CheckVerdict<C>` as the public type;
- Use `Checked` as the success payload (a kernel-validated proof/certificate); unify the failure
  side as `ProofFailure` (Disproved/Unproven, etc.);
- Implement `ProofResult` as an alias/adapter for `Result<C, ProofFailure>`, without retaining a
  second set of decision semantics;
- The diagnostic layer recognizes only one failure taxonomy.

**Rationale**: Design Outline §9.2; the current `verdict.rs`.

**Acceptance**: Each obligation follows only one path; three-valued diagnostics remain
distinguishable; behavior is unchanged after migrating old call sites.

### R-05 Expand `SortSpace` to Three Values + a Template

**Current state**: §4.1 defines `SortSpace = Proof/Data`; `SortDecl.space` is registered per family.

**Revision**:

- Expand the space values to `Data/Proof/TypeLevel` (011c §5.1);
- Expand `SortDecl.space` from a per-family constant into a **space template**: constants
  (`Vec`=Data, `Eq`=Proof) and parameterized forms (the join of the actual arguments of `And`/`Or`);
- Compute the space of record/Π types from their fields/return type; instantiate inductive families
  from the template;
- Treat an unresolved space as an error; the `Unknown` placeholder exists only during elaboration;
- Handle `And(P,Q)` (with P/Q in Proof), `ExistsI`, and `Acc` according to the singleton-elimination
  criterion in 011c §5.7.

**Rationale**: 011c §5.1/§5.4/§5.7; the current two-valued `SortSpace` implementation
(`dependent_types.rs`).

**Acceptance**: Space decisions for `And`/`Or`/`ExistsI`/`Acc` agree with the 011c cases; unknown
spaces are rejected.

### R-06 Two Forms: `Certificate` and Proof Term

**Current state**: §4 primarily uses `Certificate` steps; §4.1's `LibraryRef` supports axiom/proof
libraries.

**Revision**:

- Internal proofs use core proof terms; retain `Certificate` for external lemma/axiom libraries (SMT
  adapters and lemmas produced by tactics);
- An external lemma is a `lemma(id)` constant; the proposition is in the signature; the evidence is
  a core term or certificate;
- Replay certificates according to registered rules; the kernel checks both forms without creating a
  second checker;
- Retain the certificate's `signature_hash`/`proposition`/`steps`; obtain the context from the entry
  point's Γ.

**Rationale**: 011c §5.8; 027 §4.2; 027c §8.5.

**Acceptance**: Internal proofs, external lemmas, and SMT lemmas all pass through the same kernel;
unregistered axioms are rejected.

### R-07 Proof Functions

**Current state**: §4.3 makes proof functions explicit evidence; in the implementation, Bool proof
functions are executed by an interpreter.

**Revision**:

- Proof functions return the proposition type; elaboration produces a core proof term;
- Retain Bool execution as migration compatibility: register the trust assumption and migration
  checklist, and schedule its removal;
- New code (from P2 onward) requires a proof term;
- Proof-function diagnostics provide the proposition, the gap, and hints for supplying evidence.

**Rationale**: D4; 011c §5.8; 027 §4.3.

**Acceptance**: A new proof-term case; a Bool-migration case; rejection of unregistered Bool use.

### R-15 Γ, Equality Bridge, and q

**Current state**: Γ in §12 is a flow-sensitive assumption set; the equality bridge in §12 uses
equalities between Γ constants as q=0 slot evidence.

**Revision**:

- Materialize Γ into the kernel's Γ as Proof variables during elaboration; the kernel recognizes
  only variable references;
- Revise the q=0 strength declaration and four-source call-site evidence according to 011c §5.6: q
  becomes an erasure/ownership reading; call-site evidence obligations for ordinary bindings are
  retired; the single-value/pinning rules for `n: N` are retained;
- Retain path-condition joins/disjunctions and assumption-kill rules;
- Preserve the behavior of previously accepted programs; regenerate D-class baselines in the same
  commit.

**Rationale**: D1/D4; 011c §5.6; 027 §12.

**Acceptance**: Γ assumptions are verifiable; q readout/counting cases are covered; previously
accepted programs exhibit zero drift.

## 4. SMT and Producers

### R-08 Prohibit `Unsat ⇒ Proved`

**Current state**: §8.1 already specifies the prohibition of `Unsat ⇒ Proved`; implementation
proceeds according to the adapter in §8.3.

**Revision**: Retain the clause; see §8.7 for acceptance.

**Rationale**: §8.1; D11; the current `predicate.rs` has `SMTResult::Unsat => Ok(())`.

**Acceptance**: A producer with a forged `unsat` cannot make an obligation pass; the kernel replays
the `steps`.

### R-09 `sat` Models

**Current state**: §8.1 specifies that `sat` is only a candidate counterexample; §8.3 requires
converting it into a kernel-checkable refutation certificate.

**Revision**:

- Convert a `sat` model into a kernel-checkable counterexample/refutation certificate;
- Return `Unproven` for an unconfirmed model, with a prompt to supply a counterexample;
- Add the translation-distortion case (issue #561) to the adversarial list.

**Rationale**: §8.1; D11.

**Acceptance**: A bogus model does not cause a false rejection; a genuine counterexample is
confirmed by the kernel; an unconfirmed model reports Unproven.

### R-10 Proof-Producing Adapter

**Current state**: §8.3 designs the adapter; phase 1 uses conservative fallback.

**Revision**:

- Implement the adapter in phase 2: expand an SMT `unsat` result into a sequence of `ProofStep`s
  using registered rules;
- Register rules such as `linarith` in the axiom-library manifest under `libraries`;
- The adapter is a producer outside the TCB; replay its steps one by one;
- An `unsat` result for an unregistered theory does not enter `Proved`.

**Rationale**: §8.3; D7/D11.

**Acceptance**: Linear-arithmetic cases pass through the adapter and the kernel; unregistered-theory
cases remain Unproven; erroneous adapter output is rejected.

### R-11 Conservative Fallback in Phase 1

**Current state**: §8.3 permits conservative fallback; Design D7 recommends measuring before
introducing fallback.

**Revision**:

- Use a phase 1 `unsat` result only as a `ProducerHint`;
- Handle arithmetic fragments through direct kernel checking + registered proof libraries; always
  return `Unproven` when a certificate is missing;
- Specify the fallback scope, expiry, and user-visible diagnostic; D-class behavior changes require
  adjudication.

**Rationale**: D7; §8.3.

**Acceptance**: No blind trust of SMT in phase 1; users see fallback diagnostics; the phase 2 switch
has regression coverage.

### R-12 Budget/Replay

**Current state**: §8.4 has a producer-budget table and a hard limit on kernel replay steps.

**Revision**:

- Keep the producer search budget independent of the kernel replay-step limit;
- Return `Unproven` when the budget is exceeded; diagnose a capability-boundary/budget reason;
- Do not scale the kernel replay-step limit with the producer budget.

**Rationale**: §8.4.

**Acceptance**: An over-budget case; a kernel-step-limit case; a one-line diagnostic summary.

### R-13 wasm Differences

**Current state**: §8.6 interprets wasm differences according to producer availability.

**Revision**: Retain this interpretation; under the same signature, native/wasm kernel behavior is
identical; a producer missing one search path affects only the acceptance rate.

**Rationale**: §8.6.

**Acceptance**: The same signature yields the same conclusion; when Z3 is unavailable under wasm,
report Unproven with the reason.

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

**Acceptance**: The red-state test turns red before the fix and green afterward; previously valid
programs do not regress; D-class changes are registered in the same commit.

**Status**: The RFC contract has been implemented according to P0-03; the `predicate.rs` fix awaits
P4; see §8.7 for acceptance.

### R-19 Signature Hash and Libraries

**Current state**: `signature.hash` covers sorts/rules/axioms/libraries; the certificate carries
`signature_hash`.

**Revision**:

- Retain the hash domain; include proof-term forms in the same signature domain;
- Changing any library/manifest changes the signature; invalidate caches/certificates by hash;
- List builtin and user libraries on equal footing, with no hidden trust roots.

**Rationale**: §4.1.

**Acceptance**: Changing a library invalidates the signature; cross-signature reuse is rejected; a
hash mismatch yields Unproven.

### R-20 SMT Proof Format

**Current state**: SMT-LIB is the producer input; the adapter format is undecided.

**Revision**: Register rules + adapters; decide the concrete format (Alethe or a custom step format)
during the implementation round; the kernel recognizes only registered rules.

**Rationale**: §8.3; D11.

**Acceptance**: A format change does not modify the kernel; unregistered rules are rejected.

## 5. Erasure, Σ, Dispatch, and Compatibility

### R-16 Dispatch

**Current state**: §11 has the CompileTime/Runtime modes; runtime checks and proof terms have
separate responsibilities.

**Revision**:

- CompileTime: the producer submits a candidate certificate → the kernel checks it;
- Runtime: insert a value-level check and inject refinement facts into Γ;
- Runtime checks are runtime behavior and do not enter certificates; proof terms are erased;
- Both modes share the same Γ/proposition semantics.

**Rationale**: §11; 011c §5.7.

**Acceptance**: A runtime check does not masquerade as a proof; CompileTime without a certificate
reports Unproven; Γ injection is verifiable.

### R-17 Erasure

**Current state**: §13 defines three erasure categories: certificate/q=0/Σ witness; Runtime checks
are retained.

**Revision**:

- Retain proof terms/certificates at compile time and erase them at runtime;
- Erase q=0 and Σ witnesses;
- Extend erasure to 011c's TypeLevel/Proof elimination restrictions;
- Proof fields consume no slots; source-level constructor arguments contain only data fields;
- Retain runtime checks, but do not include them in certificates.

**Rationale**: §13; 011c §5.7.

**Acceptance**: Proof fields consume no slots; TypeLevel is erased; runtime-check cases are covered.

### R-18 Σ and Space

**Current state**: §14 uses per-family `SortDecl.space` to classify evidence/data fields.

**Revision**:

- Use the space template (§4.1) as the sole criterion; compute record/Π structures and instantiate
  inductive families from templates;
- Handle `ExistsI`/`And`/`Acc` according to the singleton-elimination criterion in 011c §5.7;
- Retain proof/data field classification, data-only constructors, and witness erasure;
- Align cross-module evidence slots with the signature hash.

**Rationale**: §14; 011c §5.1/§5.7.

**Acceptance**: `Box`/`Buf` cases; an `ExistsI` large-elimination case; rejection of unknown spaces.

### R-21 Process and Compatibility

**Current state**: RFC-027 has been accepted; implementation is in progress.

**Revision**:

- The user approved B; the RFC-027 body has been rewritten in place according to this checklist;
- Synchronize SPEC after the RFC revision is accepted; the RFC remains upstream of SPEC;
- Register D-class changes individually, preserve the behavior of previously accepted programs, and
  regenerate baselines in the same commit;
- Review the 011c/027c drafts and the 027 revisions together; carry new semantic objects in child
  RFCs;
- Retain the keyword set and the three rules.

**Rationale**: Design Outline §9.1; RFC-039; D12.

**Acceptance**: Body/SPEC changes have an adjudication record; previously accepted programs exhibit
zero drift; child-RFC links are consistent.

### R-22 Testing and Acceptance

**Current state**: RFC-027's tests are scattered across proof/verdict/checker; there is no unified
adversarial list.

**Revision**:

- Adversarial tests: forged `context`, forged `GammaId`, forged `unsat`, bogus models, unknown
  spaces, unregistered axioms, and cross-signature reuse;
- Mutation testing: removing one check must cause the corresponding case to fail;
- Regression: previously accepted programs + corpus differential testing;
- D-class: regenerate the baseline in the same commit and conduct a manual review;
- Diagnostics: provide all three elements of Unproven; make the Disproved counterexample verifiable.

**Rationale**: Design Outline §11.1; RFC-036.

**Acceptance**: Zero false acceptances; red-state cases remain permanently enabled; all gates are
green.

## 6. Implementation Mapping

| Step | Contents                    | File/Interface                     | Acceptance      |
| ---- | --------------------------- | ---------------------------------- | --------------- |
| S1   | Four-argument entry + Γ     | Kernel entry, `ProofContext`       | R-01/R-02 cases |
| S2   | Proof term + Certificate    | `Kernel::check`, certificate types | R-03/R-06 cases |
| S3   | Unify `CheckVerdict`        | `verdict.rs`, diagnostics          | R-04 cases      |
| S4   | Three-valued space/template | `dependent_types.rs`, signature    | R-05/R-18 cases |
| S5   | Proof functions             | Elaboration, proof executor        | R-07 cases      |
| S6   | SMT adapters/fallback       | `predicate.rs`, `libraries`        | R-08–R-14 cases |
| S7   | Erasure/Σ/Γ                 | §13/§14/§12 implementations        | R-15–R-18 cases |
| S8   | Documentation/SPEC          | RFC body, SPEC                     | R-21 record     |

Implementation proceeds in the order S1→S8; the S6 adapter depends on S2/S3; S4 depends on 011c's
space rules; S7 depends on 011c's erasure rules.

## 7. Decisions and Open Questions

**Approved**: The user selected B; R-01–R-22 were all approved; Q1–Q8 are implemented according to
B, while Q5 (format) and Q8 (compatibility-layer expiry) are decided during the implementation
round.

| #   | Question                      | Options                                         | Recommendation                                                                      | Status               |
| --- | ----------------------------- | ----------------------------------------------- | ----------------------------------------------------------------------------------- | -------------------- |
| Q1  | Entry parameter order         | Four arguments/compatibility with the old three | Four arguments `(Γ, proof, proposition, signature)`                                 | Approved (B)         |
| Q2  | Proof-function form           | Bool/proof term                                 | Proof term for new code; register Bool migration                                    | Approved (B)         |
| Q3  | SMT fallback timing           | Immediately/after measurement                   | Measure first, then introduce fallback                                              | Approved (B)         |
| Q4  | SMT strategy                  | Small kernel + certificate/verifying solver     | Small kernel + certificate by default                                               | Approved (B)         |
| Q5  | SMT proof format              | Alethe/custom step                              | Decide during the implementation round; the kernel recognizes only registered rules | Implementation round |
| Q6  | Certificate cache             | Within-tree in phase 1/across phases            | Within-tree in phase 1; cache in phase 4                                            | No (engineering)     |
| Q7  | Boundary with 027c            | 027 revisions/child RFC                         | Semantic objects go in 027c; kernel/certificates go in 027                          | Approved (B)         |
| Q8  | Old three-argument call sites | Delete immediately/compatibility layer          | Keep the compatibility layer for one release; delete it afterward                   | Implementation round |

**Recommended implementation order**: S1/S2 first establish the combination of the real Γ, a proof
term, and the kernel as the sole exit; S6 connects the adapter after S2; S4/S7 are synchronized with
011c; the S8 RFC body has been revised, and SPEC will be synchronized afterward.
