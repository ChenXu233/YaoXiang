---
title:
  'RFC-027b: Interchange Formats for Certificates and Logical Signatures and the Kernel::check
  Verification Surface'
status: 'draft'
impl_status: 'not-started'
author: 'Chenxu'
created: '2026-11-30'
updated: '2026-12-12'
issue: '#15'
---

# RFC-027b: Interchange Formats for Certificates and Logical Signatures and the Kernel::check Verification Surface

> **Contracts first; this round defines only the contract, not the implementation schedule.**
>
> This RFC is in `rfc/draft/`: under the status definitions in `rfc/index.md`, only “accepted”
> advances to implementation. This document **does not constitute authorization to implement**—under
> the routing in [RFC-039 D59](../accepted/039-compiler-architecture.md), implementing this contract
> is **Class F** (`Unproven` no longer passes silently, changing the observable behavior of programs
> that previously succeeded), and requires user adjudication before implementation; it must not be
> fixed as an incidental part of a refactor.
>
> Every contract in this RFC turns shapes already specified in
> [RFC-027](../accepted/027-compile-time-evaluation-types.md) into implementable data definitions;
> for every part already settled by RFC-027, this document only references it and does not reopen
> the discussion.

## Summary

RFC-027 established three first-class citizens of the trusted proof pipeline: the proof kernel
`Kernel::check` (§4), the logical signature `LogicSignature` (§4.1), and the certificate
`Certificate` (§4.2), and explicitly prohibited `unsat ⇒ Proved` (§8.1). On the production decision
path, the corresponding types and decision entry point do not yet exist (`src/middle/verification/`
contains prototypes that are not wired into production). The two decisions in the production path
`src/frontend/core/sema/layers/predicate.rs` map `SMTResult::Unsat` directly to `Ok(())`; `Ok(())`
is the `Proved` arm of `ProofResult`—**trusting the solver directly**. RFC-027 §8.6 faithfully
records this gap and states that “this round defines only the contract.” This document follows that
statement: it specifies §4.1’s `LogicSignature` and §4.2’s `Certificate` as **interchangeable data
with an encoding, canonical bytes, and a hash algorithm**, specifies §4’s `Kernel::check` as a
**signature-relative verification surface**, and provides a contract text that can be accepted item
by item for the target pipeline “producer submits a certificate → kernel replays it → three-valued
adjudication.” It also defines the adapter contract for an SMT producer, the certificate cache key,
and two shortest-path certificate skeletons (a `linarith` step and a `Γ`-eq step).

## Motivation

### What the Parent RFC Has Settled; This RFC Adds Only the “Interchange” Layer

RFC-027 specified the trust model (§8), decision entry point (§4), signature data (§4.1),
certificate data (§4.2), and diagnostic shape (§12.3). These are **semantic-layer** decisions: what
the trust root is, what counts as one valid derivation step, and how `Unproven` is rendered. To move
any producer—SMT, tactic, proof search, or proof function—out of the trusted computing base, a
**representation-layer** contract is still needed:

- Certificates and signatures must be able to **be persisted, transmitted, and compared byte by
  byte** (RFC-027 §13’s compile-time cache, RFC-029a’s L3 disk cache, and §4.1’s three
  cross-signature paths all presuppose “the same bytes”), but the textual forms in §4.1/§4.2 do not
  define an encoding;
- The **entry IDs in `rules`/`axioms`/`manifest` need a naming scheme that cannot collide across
  libraries or projects**, or “a certificate references `(LibraryId, AxiomId)`” (§4.1’s three
  cross-signature paths) cannot be resolved mechanically;
- The **budget boundary between a producer’s candidate certificate and kernel replay must be
  expressed in bytes** (the replay-step limit in §8.4 and the one-line budget summary in §12.3 are
  both measured by the length of `steps`).

### Current Gaps (Referring to §8.6 and Adding the Repository’s Current State)

The gaps recorded in RFC-027 §8.6 were checked item by item (rechecked on 2026-12-12):

| Gap recorded in §8.6                                                            | Current development status                                                                                                                                                                                                                                                  | Assessment                                                              |
| ------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `try_implication` / `try_smt_solve` map `SMTResult::Unsat` directly to `Ok(())` | Two locations in `src/frontend/core/sema/layers/predicate.rs` (`Unsat => Some(Ok(()))` and `Unsat => Ok(())`)                                                                                                                                                               | Confirmed                                                               |
| `ProofContext` has no `LogicSignature` field                                    | `src/frontend/core/sema/proof/context.rs`: its fields are `env / assumptions / dep_graph / budget / dep_env`, exactly matching the §8.6 list                                                                                                                                | Confirmed                                                               |
| `Certificate` / `LogicSignature` have no representation                         | `src/middle/verification/` contains prototypes of `Certificate` / `LogicSignature` / `VerificationKernel::check` (exported via `pub mod`, with no production call sites); neither name has a representation in the production decision path under `src/frontend/core/sema/` | Partially confirmed: prototypes exist but are not wired into production |

### Trigger

This work was initiated by [#15](https://github.com/ChenXu233/YaoXiang/issues/15): research on an
external white paper connected “a prover produces only independently checkable certificates ⇒ the
prover is moved out of the TCB” with this repository’s RFC-027 untrusted-producer model, confirming
that the outstanding work lay in the fact that “027 specifies three layers, while the code has
none.” Following the repository’s “parent + child RFC” convention (027a/029a/026b), the outstanding
work is recorded as a child RFC of 027.

## Proposal

### 0. Contract Boundary: What This RFC Defines and What It Does Not

| Included                                                                                            | Not included                                                                                                                                                                |
| --------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Data and decision contracts for `Certificate` / `LogicSignature` / `ProofLibrary` / `Kernel::check` | Implementation scheduling, WBS registration, or error-code registration (the existing split between `E4023`/`E2031` is sufficient)                                          |
| Canonical encoding, canonical serialization, content hashing, and signature relativity              | Key distribution, signer organizations, or publication-audit processes (this repository has no such entities, and documenting them would create promises it cannot fulfill) |
| Producer exit contract (including the SMT adapter) and minimal rule set `linarith`/`gamma-eq`       | New syntax or source-level annotations (certificates are compiler artifacts and are not handwritten by users)                                                               |
| Certificate cache key and annotation of “independent replay vs. accepting an artifact”              | wasm/native differences (RFC-027 §8.7 already settled this: decision behavior is identical; only producer availability differs)                                             |

### 1. Terminology and the Boundaries of Existing Concepts

| Concept                            | Usage in this RFC                                                                                                    | Boundary from existing concepts                                                                                                                                                                                                                                                          |
| ---------------------------------- | -------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Certificate `Certificate`          | The shape from RFC-027 §4.2 plus the encoding in §2 of this RFC. A **compiler artifact** that users do not handwrite | It is a different layer from `EvidenceRef` (the reference slot in §4.2): `EvidenceRef` points to explicit evidence, whereas a certificate carries a replay sequence                                                                                                                      |
| Logical signature `LogicSignature` | The shape from RFC-027 §4.1 plus the encoding in §2 of this RFC                                                      | Unrelated to a “function signature” (parameter information in `signature.rs`) and to RFC-014’s package `manifest`; a library manifest here is a `ProofLibrary` entry                                                                                                                     |
| Proof library                      | The carrier for logical signatures, persisted as `*.yxlib`                                                           | It is a different thing from RFC-014’s **tool library** (an executable package): the former is consumed by the kernel, while the latter is consumed by the linker. A single library directory may carry both (“tool library / theorem library” are two readings of the carrying surface) |
| Certificate record                 | A certificate persisted as `*.yxcert` after the §6 note is added                                                     | It is not `Proved`: once the note is persisted it exists, but adjudication occurs only in the kernel                                                                                                                                                                                     |

The word “signature” already has two uses in this repository (RFC-013’s diagnostic signature surface
and formal-parameter extraction in `signature.rs`). This RFC always qualifies `LogicSignature` with
`Logic` and never uses “signature” unqualified.

### 2. Canonical Encoding and Content Hashing

Certificates, signatures, and library manifests must be comparable byte by byte and reproducible
(RFC-027 §13’s cache key and §4.1’s signature relativity both presuppose bytes). This RFC pins down
the encoding using the same algorithm already adopted by RFC-014a:

```text
Certificate {
    v            : 1                        // format version, uint8; this document uses 1
    signature_hash : ContentHash           // must be == LogicSignature.hash
    proposition  : encoded Term             // term in the unified term world, encoded under this document's rules
    steps        : [encoded ProofStep]      // encoded one by one in the field order of §4.2
    evidence_refs: [encoded EvidenceRef]
    note         : Option<String>           // artifact note; not an input to any hash
}
```

- **Encoding**: canonical serialization places fields in definition order, variants in discriminant
  order, and map keys in bytewise order; field and variant order is the byte order. Integer and term
  encoding rules are registered in this section and fixed by the first implementation; no format tag
  bits are introduced. Certificates and signatures do not use self-describing formats such as CBOR
  or JSON—the encoding freedom of self-describing formats would undermine the caching and auditing
  premise that “the same data must produce the same bytes.”
- **Canonical bytes**: every hash input uses canonical bytes, and hashing noncanonical bytes is
  forbidden. In-section whitespace and map order do not enter the hash: `hash` must remain unchanged
  after fields or map keys are reordered.
- **Content hash**: SHA-256, represented as lowercase hexadecimal. The input convention for
  `ContentHash` is registered separately for each hash domain (what is hashed and in what order),
  and does not depend on filesystem paths or the compiler version. This repository’s dependency tree
  already includes the `sha2` crate (the same package checksum used by RFC-014a), so implementation
  requires no new dependency.
- **`note` is not hashed**: the artifact note (a human-readable explanation) is not a verification
  input; it enters the file but not the hash, separating the audit surface from the content surface.
  Every other certificate field enters the hash.

The **semantic** fields of `ProofStep` / `EvidenceRef` are as specified in RFC-027 §4.2 (`rule` /
`premises` / `conclusion` / `subst`; `ProducerHint` is not executed by the kernel). A certificate
does not carry `context`: assumptions come only from the entry `Γ`, and `Assumption` steps reference
members of `Γ` (host revision list R-02). There is only one encoding rule: semantics remain
unchanged, while bytes are deterministic. This RFC does not rename any fields.

### 3. `ProofLibrary`: Library Manifest and Entry Namespace

RFC-027 §4.1’s `LibraryRef { kind, id, manifest, hash }` requires a concrete manifest shape and a
naming scheme for entry IDs:

```text
ProofLibrary（落盘 *.yxlib）
    v          : 1
    id         : LibraryId              // see below
    entries    : [LibraryEntry]         // map keys sorted in encoded order

LibraryId   = "@" <org> "/" <name>      // org and name use ASCII lowercase letters, digits, '-', and '_', with no leading or trailing '-'
AxiomId     = LibraryId "/" <entry>     // entry uses the same character set
ProofId     = LibraryId "/" <entry>

LibraryEntry =
    | axiom(    id: AxiomId,    prop: encoded Term,             note: Option<String> )
    | rule(     id: RuleId,     rule: encoded InferenceRule   )     // InferenceRule from RFC-027 §4.1
    | proof(    id: ProofId,    prop: encoded Term, cert: encoded Certificate )
```

- **Namespace**: `LibraryId` starts with `@` and is lexically separate from RFC-014’s package
  namespace (which has no `@`). The same name `std` therefore denotes a tool library in the package
  namespace and a proof library distributed with the compiler in the library namespace (RFC-027
  §4.1: built-in libraries are also ordinary `LibraryRef`s); neither namespace resolves names in the
  other.
- **Built-in and user libraries are treated alike**: a built-in library (such as `@std/linarith`) is
  not a hard-coded trust root of the kernel. Trust derives from “that signature and its `libraries`
  list being adopted by this compilation” (RFC-027 §4.1’s original wording), and the kernel does not
  admit any step merely because its library was distributed with the compiler.
- **A `proof` entry carries its own certificate**: a named proof means “a proposition plus a checked
  certificate for that proposition”; the two are distributed and hashed together in one library
  entry. The consumer replays it in `check`. The library hash can prove only that the entry was not
  tampered with, not that its proof is valid; validity is adjudicated solely by the consumer’s
  kernel under the consumer’s signature.
- **Library hash ≠ adjudication**: the content hash of a `ProofLibrary` covers the canonical bytes
  of `v/id/entries`. It provides tamper resistance, not correctness. The fact that the author’s
  signature accepted the certificate in a `proof` entry is recorded with the entry (§6), but this
  does not constitute a commitment to any other signature.

### 4. `Kernel::check`: Verification-Surface Contract

RFC-027 §4 already defined the entry-point shape and purity. This RFC adds the **mechanical contract
for the verification surface**:

- **Verify the hash before replaying**: the first step of `check` verifies that
  `certificate.signature_hash == signature.hash`; a mismatch immediately yields `Unproven`, with no
  attempt at “rough compatibility” (the mechanical form of RFC-027 §4.1’s principle).
- **Replay consists of four checks per step**: the four matters fixed in §4.2, with failure
  classification pinned down by this RFC. A step’s `rule` is not registered, its `premises` cannot
  be resolved, the result after substitution differs from its `conclusion` (equality is decided
  purely per §12.1), or the final conclusion differs from `proposition`—any of these yields
  `Unproven(reason=BeyondKernel, with step number)`. The step number is supplied as part of the
  `Unproven` reason, supporting the additional-evidence hints in §12.3.
- **Replay budget**: if `steps.len()` exceeds the replay limit in §8.4, the result is
  `Unproven(reason=BudgetExceeded)`. The budget is accounted in bytes: both the total encoded
  certificate length (excluding `note`) and the number of steps have hard limits, and exceeding
  either causes rejection, preventing a “huge candidate certificate that exhausts the kernel” from
  becoming a new resource surface.
- **The kernel does not read artifact notes**: `note` and `ProducerHint` are the only two
  fields/variants the kernel does not read. Decision behavior is independent of their presence,
  content, and size.
- **Pure function**: the same `(Γ, proof, proposition, signature)` must produce the same verdict. It
  does not read the clock, filesystem paths, or solver state (the mechanical form of RFC-027 §4’s
  original wording). The verification surface does not invoke any producer.

### 5. Producer Exit Contract: Candidate Certificate Shape and Budget

RFC-027 §8.2 established that “a producer has exactly one exit contract.” This RFC pins down the
data returned through that exit:

```text
CandidateCertificate = Certificate + producer_meta
producer_meta = {
    producer   : enum { Smt, Tactic, Search }   // observational tag; does not participate in adjudication
    hints      : [bytes]                        // stored in EvidenceRef::ProducerHint; not executed by the kernel
    budget     : { searched_steps, elapsed_ms } // receipt for the §8.4 table; supports the one-line §12.3 summary
}
```

- **The output is a candidate**: anything returned by a producer is a `CandidateCertificate`. Its
  `steps` may be empty (in which case `check` necessarily yields `Unproven`: without a replayable
  sequence, there is no `Proved`). There is no channel that treats a producer’s return value
  directly as a decision result. During implementation, the two `Unsat => Ok(())` locations recorded
  in §8.6 are refactored to “expand unsat through a proof-producing adapter into `steps`,” matching
  repair direction ② in RFC-027 §8.6 verbatim.
- **Valid destinations for `unsat`**: ① expansion by an adapter into a sequence of `ProofStep`s
  using registered rules (§8.3); ② if expansion fails, it is attached to the candidate certificate
  only as a `ProducerHint`, and the obligation must terminate as `Unproven` (diagnostic shape
  §12.3). There is no third destination.
- **Budget receipt**: `budget` is a producer’s self-report and enters only diagnostics and logs; it
  enters no hash and does not participate in adjudication. The kernel’s only requirement of the
  search process is that it “submit a candidate”; the kernel does not trust its self-report.

### 6. Certificate Flow and “Independent Replay vs. Accepting an Artifact”

RFC-027 §13 established that “certificates are retained at compile time and erased at runtime.” This
RFC adds the contract for **cross-compilation flow** (hosted by RFC-029a’s L3 cache, whose key
definition is given in this section):

```text
*.yxcert = Certificate + 检查备注
检查备注 = {
    verdict    : enum { Proved }            // only certificates recorded as Proved may be persisted
    checked_at_signature : ContentHash      // == certificate.signature_hash
}
```

- **Persistence is the note**: a `*.yxcert` records only the fact that “this certificate was
  accepted by a kernel check under this signature”; it is not a promise that the proposition is
  true.
- **Acceptance ≠ verification**: a certificate loaded from disk does not become `Proved` merely
  because of its note; it passes through this process’s `check` again. It becomes `Proved` only if
  the current signature’s hash is byte-for-byte identical to the certificate’s `signature_hash` and
  replay succeeds. Changing the signature—even by one byte of one library entry—yields `Unproven`
  and returns to the producer to find a new candidate (the cache-side form of RFC-027 §4.1’s “hash
  mismatch immediately yields `Unproven`”). The note answers only “is this certificate worth loading
  for replay?” It is a cache hint, not a basis for adjudication: whoever persisted it may forge or
  tamper with the note and certificate content, and adjudication occurs only in the kernel. `check`
  is deterministic replay and costs the same as the first replay; skipping replay hands decision
  authority to whoever persisted the file. Any path that bypasses `check` and treats a `yxcert`
  directly as `Proved` violates §4, and implementations must contain no such path.
- **Cache key**: `signature_hash + proposition encoding + certificate encoding` (the three-part key
  from RFC-027 §13, with this RFC adding “encoding means bytes”). A key missing any component is
  refused entry, following the same “refuse write when the key is incomplete” principle as RFC-029a
  §2.
- **No runtime traces**: certificates and signatures do not enter the runtime layout and do not
  generate runtime code (RFC-027 §13’s original wording, unchanged here).

### 7. Shortest-Path Certificate Skeletons: `linarith` and `gamma-eq`

§8.3 already requires a “proof-producing adapter to expand unsat into ProofSteps using registered
rules.” This RFC defines skeletons for the first two rules as the **minimum acceptance samples** for
the adapter and registration surfaces. The rule semantics themselves are registered by the
signature; this RFC does not redefine linear arithmetic:

- **`@std/linarith`**: registers inference rules for the linear-arithmetic fragment (verification
  steps for Farkas-like certificates). A certificate step has the form “a set of linear inequalities
  and coefficients → a conclusion inequality”; each step can be independently rechecked by the
  kernel using exact rational arithmetic according to the registered rules. SMT proof artifacts (Z3
  proof objects / PC-style formats) are translated into this form by an adapter, and the translation
  itself is an untrusted producer (§5).
- **`@std/gamma-eq`**: registers inference steps for the `Γ` equality bridge (constant equality
  facts from RFC-027 §12 are cited as premises). A certificate step has the form “cite one `Γ`
  fact + apply substitution → conclusion”; the kernel rechecks the legality of the substitution and
  the equality with the conclusion.
- **Registration is an allowlist**: every step produced by an adapter must match a rule ID
  registered in the signature’s `libraries`. Artifacts from unregistered theories can never enter
  the `Proved` path (§8.3’s original wording). Theories beyond the two skeletons (nonlinearity,
  quantifiers, and floating point) are not in the initial allowlist, and the adapter must not
  generate steps for them. Integer `/` and `%` are also excluded: SMT-LIB’s `div`/`mod` use
  Euclidean semantics, and whether they agree with language evaluation depends on SPEC’s rules for
  negative operands. Until those rules are specified, obligations containing them terminate as
  `Unproven` (RFC-027 §8.3).

### 8. Diagnostics and Failure Surface

- Decision failures follow the existing shape and code slots in RFC-027 §12.3 (`E4023` as the
  general fallback / `E2031` for the refinement-specific path / `E4019` for false equality), **with
  no new error codes**.
- The `reason` of `Unproven` is extended with two mechanical values: a replay failure carries the
  **step number** (which step and which of the four checks failed); a budget overrun carries the
  **measured byte count** (the one-line summary convention in §12.3: “replay limit N steps,
  certificate M steps”). Both parameterize the existing “reason” field and do not change the
  diagnostic shape.
- Silently passing `Unproven` and downgrading it to an ICE (RFC-027 §12.2’s original wording) are
  forbidden and unchanged here.

### 9. Cross-Reference Table Against the Parent RFC’s Provisions

| Provision in this RFC             | Parent basis (RFC-027)                                                                       | Relationship                                                           |
| --------------------------------- | -------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| §2 Canonical encoding and hashing | §4.1/§4.2 data shapes; §13 cache key “containing signature_hash + proposition + certificate” | Pins “the same certificate” to bytes                                   |
| §3 `ProofLibrary`                 | §4.1’s `LibraryRef{kind,id,manifest,hash}` and list semantics                                | Concrete manifest shape and namespace                                  |
| §4 `Kernel::check` contract       | §4 entry point and purity; §4.2’s four checks; §8.4 replay limit                             | Mechanizes failure classification and budget accounting                |
| §5 Producer exit                  | §8.1/§8.2 untrusted-producer and exit contracts; §8.6 repair direction ②                     | Encoded form of the exit data                                          |
| §6 Flow and cache key             | §13 retention/erasure; §4.1 hash mismatch immediately yields `Unproven`                      | Separates the trust roots of independent replay and accepted artifacts |
| §7 Skeleton rules                 | §8.3 rule-registration translation and conservative fallback                                 | First minimum acceptance samples                                       |
| §8 Diagnostics                    | §12.2/§12.3; RFC-013’s division of responsibility between E4023/E2031                        | No new code slots                                                      |

## Trade-offs

### Advantages

- **The outstanding work now has a mechanically comparable acceptance surface**: the “target
  pipeline” in §8.6 has, for the first time, an itemized mechanical contract (bytes, hashes, step
  numbers, budgets). The red/green criteria for the implementation round can be derived directly
  from this document rather than inferred from prose.
- **The trust root can no longer be ambiguous**: “the signature’s `libraries` list is adopted by
  this compilation” changes from an assertion into a mechanical fact. A signature-hash mismatch
  yields `Unproven`, an incomplete cache key causes the write to be refused, and implementers have
  no room for interpretation.
- **Cross-signature reuse now has criteria**: RFC-027 §4.1’s three cross-signature paths (term
  translation / bridging axioms / re-proving) acquire parseable names (`AxiomId` / `ProofId`), and
  “reuse `certA` with a different hash” cannot be expressed at the byte level.
- **No new user syntax**: certificates, signatures, and libraries are compiler/tool-side artifacts.
  The `axiom`/`rule`/`proof` entries in `*.yxlib` target library authors (package authors), not the
  language grammar.

### Drawbacks and Risks

- **Accepting this contract ⇒ necessarily turning a batch of current tests red**: once the
  `Unsat => Ok(())` path is replaced, programs that previously passed whenever SMT returned unsat
  will become `Unproven` compile errors in fragments not covered by the adapter. This is the
  direction already established by the parent RFC in §8.6, but **the timing, batching, and
  prior-regression surface for changing externally visible behavior** are Class F decisions under
  D59 and are not presupposed here.
- **The adapter’s workload centers on “translation fidelity”**: rechecking a `linarith` skeleton
  uses exact rational arithmetic, while translating Z3 proof artifacts (trail/PC-style formats) is a
  separate engineering surface. Translation errors no longer pass spuriously under this model
  (`check` immediately yields `Unproven`), but the proportion of provable obligations will first
  decrease and then increase.
- **`*.yxlib`/`*.yxcert` introduce two new file forms**: they are carriers for signatures and
  certificates and follow RFC-014’s package-distribution surface. The package manager will need a
  “library entry validation” section, which is not expanded here (it is recorded as a follow-up
  integration point for RFC-014a).
- **Canonical encoding is a hard commitment**: once a user library has been persisted, field order,
  integer and term encoding, and SHA-256 cannot be changed (evolution is possible only through the
  version field `v`). This RFC places `v` first in each kind of data to preserve an evolution path,
  but the initial form remains a one-way gate.

### Alternatives

- **Opening a separate RFC for the white paper as a whole**: rejected by the #15 research—the main
  body is a survey of a third-party ecosystem, its landing points are already covered by RFC-027,
  and this repository has no entities that could fulfill the signing/key layer.
- **Omitting the interchange layer and merely changing `Unsat => Ok(())` to a “conservative
  fallback”**: this is §8.3’s conservative-fallback path. It can disable direct trust in SMT, but
  certificates still have no byte-level form—RFC-027 §13’s compile-time cache, RFC-029a’s L3, and
  §4.1’s three cross-signature paths all remain unsupported, and “the same certificate” cannot be
  compared. This is feasible as a **transitional step**, but insufficient as the terminal state.
- **Using a self-describing encoding such as JSON/CBOR for certificates**: encoding freedom (key
  order, whitespace, numeric representation) would undermine “the same data must produce the same
  bytes,” require an additional normalization rule set, amount to an indirect reimplementation of
  §2’s constraints, and introduce a second source of truth for encoding.
- **Retaining certificates at runtime for runtime auditing**: this directly conflicts with RFC-027
  §13’s erasure model and changes both runtime layout and runtime behavior. The parent RFC rejected
  it, and this RFC does not revive it.

## Non-Goals

- Do not change any semantics already settled by RFC-027: the three-valued algebra, untrusted
  producers, the equality definition (§12.1), the erasure model (§13), `Γ` and `q=0` evidence,
  dispatch criteria, or the three cross-signature paths.
- Do not add language syntax, annotation bits, or user-level keywords. The form in which users
  supply explicit evidence remains the proof function (§4.3) and library entries.
- Do not perform key management or define signer organizations, publication audits, or artifact
  provenance—these sociotechnical entities do not exist in this repository, and documenting them
  would create promises that cannot be fulfilled. The “inspection note” in `*.yxcert` records only a
  kernel verdict and contains no cryptographic signature.
- Do not define an implementation schedule, break work into WBS items, or register error codes (the
  existing code slots are sufficient).
- Do not promise “proof strength equivalent to Lean”: a unified term world and full Π/Σ calculus are
  on the RFC-039 D62 roadmap; this RFC only prepares the certificate representation layer for them.

## Stages and Acceptance (Skeleton; To Be Refined After Adjudication)

- [ ] User adjudication: whether this contract should enter `accepted/` (Class F; implementation
      scheduling requires separate adjudication)
- [ ] Land the `Certificate` / `LogicSignature` types, with `ProofContext` carrying the current
      signature (§8.6 repair direction ①)
- [ ] Refactor the two `Unsat => Ok(())` locations in `predicate.rs` into the producer exit (§5),
      closing the direct-trust path
- [ ] Land `Kernel::check` and make it the sole `Proved` exit (including §8.6 repair direction ③:
      Sat counterexamples confirmed through `check`)
- [ ] Land canonical encoding + SHA-256 + the evolution version field, with tests pinning down “the
      same data produces the same bytes”
- [ ] Register the `@std/linarith` and `@std/gamma-eq` skeleton rules + a minimum adapter sample
      (red before green)
- [ ] Integrate the certificate cache key into RFC-029a’s L3 and refuse writes when the key is
      incomplete
- [ ] Classify corpus / IR snapshot drift item by item (the Class F implementation round’s baseline
      regeneration and manual review follow the AGENTS.md wording)

## Related Documents

- #15 (the project issue for this RFC: trusted-base design and RFC feasibility research)
- RFC-027 (parent: §4 kernel and signature, §4.2 certificate, §8 producer, §8.6 gap record, §12
  equality and diagnostics, §13 erasure and caching)
- RFC-027a (sibling child RFC: termination measure—a precedent at the mechanism level, with the same
  isomorphic decomposition into parent + child RFCs)
- RFC-013 (error-code registry: the existing division of responsibility among E4023/E2031/E4019;
  this RFC adds no code slots)
- RFC-014a (package format and SHA-256 checksum precedent; follow-up integration point for the
  `*.yxlib` distribution surface)
- RFC-029a (L3 disk cache: host of the certificate cache key, following the same “refuse write when
  the key is incomplete” principle)
- RFC-039 D59 / D62 (error-type routing and the unified term world; implementation of this RFC is
  Class F)
