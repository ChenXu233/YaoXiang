---
title:
  'RFC-027b: Interchangeable Formats for Certificates and Logic Signatures and the Kernel::check
  Verification Surface'
status: 'draft'
impl_status: 'not-started'
author: 'Chen Xu'
created: '2026-11-30'
updated: '2026-12-12'
issue: '#15'
---

# RFC-027b: Interchangeable Formats for Certificates and Logic Signatures and the Kernel::check Verification Surface

> **Contracts first; this round defines only the contract, not the implementation schedule.**
>
> This RFC is in `rfc/draft/`: under the status definitions in `rfc/index.md`, only “accepted”
> advances to the implementation phase. This document **does not constitute authorization to
> build**—under the routing in [RFC-039 D59](../accepted/039-compiler-architecture.md), implementing
> this contract falls under **Class F** (`Unproven` no longer passes silently, changing the
> observable behavior of programs that previously succeeded), and it must be adjudicated by the user
> before implementation; it must not be fixed incidentally during a refactor.
>
> Every contract in this RFC transcribes the shapes already specified by
> [RFC-027](../accepted/027-compile-time-evaluation-types.md) into implementable data definitions.
> Wherever RFC-027 has made a decision, this document only references it and does not reopen the
> question.

## Abstract

RFC-027 has established three first-class citizens at the root of the proof pipeline’s trust model:
the proof kernel `Kernel::check` (§4), the logic signature `LogicSignature` (§4.1), and the
certificate `Certificate` (§4.2), and it explicitly forbids `unsat ⇒ Proved` (§8.1). On the
production decision path, the corresponding types and decision entry points for these three names do
not exist (`src/middle/verification/` contains prototypes that are not connected to production): the
two decisions on the production path `src/frontend/core/sema/layers/predicate.rs` map
`SMTResult::Unsat` directly to `Ok(())`, and `Ok(())` is the `Proved` arm of
`ProofResult`—**trusting the solver outright**. RFC-027 §8.6 has faithfully recorded this gap and
stated that “this round defines only the contract.” This document follows through: it specifies
§4.1’s `LogicSignature` and §4.2’s `Certificate` as **interchangeable data with an encoding,
canonical bytes, and a hash algorithm**, specifies §4’s `Kernel::check` as a **signature-relative
decision surface**, and provides the target pipeline “producer submits a certificate → kernel
replays it → three-valued verdict” with contract text that can be checked and accepted item by item.
It also provides an adapter contract for SMT producers, a certificate cache key, and two
shortest-path certificate skeletons (the `linarith` step and the `Γ`-eq step).

## Motivation

### Decided by the Parent RFC; This Document Only Adds the “Interchange” Layer

RFC-027 specifies the trust model (§8), decision entry point (§4), signature data (§4.1),
certificate data (§4.2), and diagnostic shape (§12.3). These are **semantic-layer** decisions: what
constitutes a trusted root, what counts as one valid derivation step, and how Unproven is rendered.
To move any producer—SMT, tactic, proof search, or proof function—out of the trusted base, one more
**representation-layer** contract is needed:

- Certificates and signatures must be able to **persist to disk, be transmitted, and be compared
  byte-for-byte** (RFC-027 §13’s compile-time cache, RFC-029a’s L3 disk cache, and §4.1’s three
  cross-signature paths all presuppose “the same bytes”), but the textual forms in §4.1/§4.2 define
  no encoding;
- The **entry IDs of `rules`/`axioms`/`manifest` need a naming scheme that avoids collisions across
  libraries and projects**; otherwise a certificate reference to `(LibraryId, AxiomId)` (§4.1’s
  three cross-signature paths) cannot be parsed mechanically;
- The **budget boundary between a producer’s candidate certificate and kernel replay** must be
  expressed in bytes (§8.4’s replay-step limit and §12.3’s one-line budget summary are both measured
  by the length of `steps`).

### Current Gaps (Citing §8.6 and Adding the Repository’s Current State)

Each gap recorded in RFC-027 §8.6 was checked against the repository (rechecked on 2026-12-12):

| Gap Recorded in §8.6                                                            | Current Development State                                                                                                                                                                                                                                                      | Verdict                                                                   |
| ------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------- |
| `try_implication` / `try_smt_solve` map `SMTResult::Unsat` directly to `Ok(())` | `src/frontend/core/sema/layers/predicate.rs` in two places (`Unsat => Some(Ok(()))` and `Unsat => Ok(())`)                                                                                                                                                                     | Confirmed                                                                 |
| `ProofContext` has no `LogicSignature` field                                    | `src/frontend/core/sema/proof/context.rs`: the fields are `env / assumptions / dep_graph / budget / dep_env`, exactly matching the list in §8.6                                                                                                                                | Confirmed                                                                 |
| `Certificate` / `LogicSignature` have no representation                         | `src/middle/verification/` contains prototypes of `Certificate` / `LogicSignature` / `VerificationKernel::check` (exported via `pub mod`, with no production call sites); the two names have no representation on the production decision path under `src/frontend/core/sema/` | Partially confirmed: prototypes exist but are not connected to production |

### Trigger

The direction was initiated by [#15](https://github.com/ChenXu233/YaoXiang/issues/15): external
white-paper research matched the proposition “a prover produces only independently checkable
certificates ⇒ the prover is moved out of the TCB” against this repository’s untrusted-producer
model in RFC-027, confirming that the outstanding work lay in the fact that “RFC 027 specified three
layers, but the code has none.” Following the “parent + child RFC” convention (027a/029a/026b), the
outstanding work is documented as a child RFC of 027.

## Proposal

### 0. Contract Boundary: What This Document Specifies and Does Not Specify

| Specified                                                                                           | Not Specified                                                                                                                                                               |
| --------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Data and decision contracts for `Certificate` / `LogicSignature` / `ProofLibrary` / `Kernel::check` | Implementation schedule, WBS registration, error-code registration (the existing `E4023`/`E2031` split is sufficient)                                                       |
| Canonical encoding, canonical serialization, content hashing, signature relativity                  | Key distribution, signer organization, publication audit processes (this repository has no such entities, so documenting them would make promises that cannot be fulfilled) |
| Producer output contract (including the SMT adapter) and minimal rule set `linarith`/`gamma-eq`     | New syntax or source-level annotations (certificates are compiler artifacts and are not written by users)                                                                   |
| Certificate cache key and the distinction between “independent replay” and “accepted artifact”      | wasm/native differences (RFC-027 §8.7 already decided this: decision behavior is identical; only producer availability differs)                                             |

### 1. Terminology and the Boundaries of Existing Concepts

| Concept                          | Usage in This Document                                                                                              | Boundary with Existing Concepts                                                                                                                                                                                                                                              |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Certificate `Certificate`        | The shape from RFC-027 §4.2 plus the encoding in §2 of this document. A **compiler artifact**, not written by users | At a different layer from `EvidenceRef` (the reference slot in §4.2): `EvidenceRef` points to explicit evidence, whereas a certificate carries a replay sequence                                                                                                             |
| Logic signature `LogicSignature` | The shape from RFC-027 §4.1 plus the encoding in §2 of this document                                                | Unrelated to a “function signature” (parameter information in `signature.rs`) and to RFC-014’s package `manifest`—the library manifest is a `ProofLibrary` entry defined by this document                                                                                    |
| Proof library                    | The carrier of a logic signature, persisted as `*.yxlib`                                                            | Not the same thing as RFC-014’s **tool library** (an executable package): the former is consumed by the kernel, while the latter is consumed by the linker. One library directory can carry both (“tool library / theorem library” are two readings of its carrying surface) |
| Certificate record               | The `*.yxcert` persisted after a certificate receives the note described in §6                                      | Not `Proved`: the note field exists once persisted to disk, while the verdict occurs only in the kernel                                                                                                                                                                      |

The word “signature” already has two established uses in this repository (RFC-013’s diagnostic
signature surface and formal-parameter extraction in `signature.rs`). This document always qualifies
`LogicSignature` with `Logic` and never uses an unqualified “signature” for this concept.

### 2. Canonical Encoding and Content Hashing

Certificates, signatures, and library manifests—all three data categories—must be comparable
byte-for-byte and reproducible (RFC-027 §13’s cache key and §4.1’s signature relativity both
presuppose bytes). This document pins down the encoding using the same algorithm already adopted by
RFC-014a:

```text
Certificate {
    v            : 1                        // Format version, uint8; 1 in this document
    signature_hash : ContentHash           // Must == LogicSignature.hash
    proposition  : encoded Term             // A term in the unified term world, encoded according to this document's encoding rules
    steps        : [encoded ProofStep]      // Each encoded in the field order from §4.2
    evidence_refs: [encoded EvidenceRef]
    note         : Option<String>           // Artifact note; not an input to any hash
}
```

- **Encoding**: Canonical serialization = fields in definition order, variants in discriminant
  order, and map keys sorted by byte order; field order and variant order are the byte order.
  Integer encoding and term encoding rules are registered in this section (to be fixed in the first
  implementation round), with no format tag bits. Certificates and signatures do not use
  self-describing formats such as CBOR or JSON—the encoding freedom of self-describing formats would
  break the “same data must yield the same bytes” premise required for caching and auditing.
- **Canonical bytes**: Every hash input uses canonical bytes; hashing noncanonical bytes is
  forbidden. Section-local whitespace and map ordering do not enter the hash—`hash` must remain
  unchanged after fields or map keys are reordered.
- **Content hash**: SHA-256, represented as lowercase hexadecimal. The input convention for
  `ContentHash` is registered for each hash domain (what is hashed and in what order) and does not
  depend on filesystem paths or the compiler version. This repository’s dependency tree already
  includes the `sha2` crate (the same one used for RFC-014a’s package checksums), so the
  implementation does not need to introduce a new dependency.
- **`note` is not hashed**: The artifact note (a human-readable explanation) is not a verification
  input. It is stored in the file but not in the hash, separating the audit surface from the content
  surface. Every other certificate field enters the hash.

The **semantic** fields of `ProofStep` / `EvidenceRef` are governed by RFC-027 §4.2 (`rule` /
`premises` / `conclusion` / `subst`; `ProducerHint` is not executed by the kernel). A certificate
does not carry a `context`: assumptions come only from the entry `Γ`, and an `Assumption` step
references a member of `Γ` (parent revision list R-02). There is only one encoding rule: semantics
remain unchanged, and bytes are deterministic. This document does not assign new names to fields.

### 3. `ProofLibrary`: Library Manifest and Entry Namespace

RFC-027 §4.1’s `LibraryRef { kind, id, manifest, hash }` requires a concrete manifest shape and
naming rules for entry IDs:

```text
ProofLibrary（落盘 *.yxlib）
    v          : 1
    id         : LibraryId              // See below
    entries    : [LibraryEntry]         // Map keys are sorted in encoding order

LibraryId   = "@" <org> "/" <name>      // org and name use ASCII lowercase letters, digits, '-', and '_'; '-' cannot appear first or last
AxiomId     = LibraryId "/" <entry>     // entry uses the same character set
ProofId     = LibraryId "/" <entry>

LibraryEntry =
    | axiom(    id: AxiomId,    prop: encoded Term,             note: Option<String> )
    | rule(     id: RuleId,     rule: encoded InferenceRule   )     // InferenceRule from RFC-027 §4.1
    | proof(    id: ProofId,    prop: encoded Term, cert: encoded Certificate )
```

- **Namespace**: `LibraryId` starts with `@`, making it lexically distinct from RFC-014’s package
  namespace (which has no `@`). The same name, `std`, denotes a tool library in the package
  namespace and a compiler-distributed proof library in the library namespace (RFC-027 §4.1:
  built-in libraries are also ordinary `LibraryRef`s); neither namespace resolves names into the
  other.
- **Built-in and user libraries are listed together**: Built-in libraries (such as `@std/linarith`)
  are not hard-coded trust roots of the kernel. Trust comes from “that signature and its `libraries`
  list are adopted by this compilation” (RFC-027 §4.1’s original wording), and the kernel does not
  admit any step merely because its library was distributed with the compiler.
- **A `proof` entry carries its certificate**: A named proof is “a proposition + a checked
  certificate for that proposition,” and the two are distributed and hashed together. The consumer
  replays it in `check`—the library hash can prove only that the entry was not tampered with, not
  that its proof is valid. Validity is determined solely by the consumer’s kernel according to the
  consumer’s signature.
- **Library hash ≠ verdict**: The content hash of a `ProofLibrary` covers the canonical bytes of
  `v/id/entries`. It protects against tampering, not incorrectness. The fact that a library author’s
  `proof` entry has a certificate that passed the check under the author’s signature is recorded
  with the entry (§6), but this does not constitute a promise for any other signature.

### 4. `Kernel::check`: Verification-Surface Contract

RFC-027 §4 already defines the entry-point shape and purity. This document adds the **mechanical
contract for the verification surface**:

- **Check the hash first, then replay**: The first step of `check` verifies that
  `certificate.signature_hash == signature.hash`; a mismatch immediately yields `Unproven`, with no
  attempt at a “roughly compatible” match (the mechanical form of RFC-027 §4.1’s principle).
- **Replay consists of four checks per step** (§4.2 already established the four properties; this
  document fixes their failure classification): the step’s `rule` is not registered, its `premises`
  cannot be resolved, the result after substitution differs from its `conclusion` (equality is
  determined by the pure decision in §12.1), or the final-step conclusion differs from
  `proposition`—any failure ⇒ `Unproven(reason=BeyondKernel, with step number)`. The step number is
  included with the `Unproven` reason to support the supplemental-evidence guidance in §12.3.
- **Replay budget**: If `steps.len()` exceeds the replay limit in §8.4 ⇒
  `Unproven(reason=BudgetExceeded)`. The budget is byte-based: both the total encoded certificate
  length (excluding `note`) and the number of steps have hard limits, and exceeding either limit
  results in immediate rejection—preventing an oversized candidate certificate from exhausting the
  kernel and becoming a new resource-exhaustion surface.
- **The kernel does not read artifact notes**: `note` and `ProducerHint` are the only two
  fields/variants the kernel does not read. Decision behavior is independent of their presence,
  contents, and size.
- **Pure function**: The same `(Γ, proof, proposition, signature)` must produce the same verdict;
  the kernel does not read clocks, file paths, or solver state (the mechanical form of RFC-027 §4’s
  original wording). The decision surface does not call any producer.

### 5. Producer Output Contract: Candidate Certificate Shape and Budget

RFC-027 §8.2 established that a producer has exactly one output contract. This document fixes the
output data:

```text
CandidateCertificate = Certificate + producer_meta
producer_meta = {
    producer   : enum { Smt, Tactic, Search }   // Observation label; does not participate in the verdict
    hints      : [bytes]                        // Stored in EvidenceRef::ProducerHint; not executed by the kernel
    budget     : { searched_steps, elapsed_ms } // Receipt for the §8.4 table; supports the one-line §12.3 summary
}
```

- **The output is a candidate**: Anything returned by a producer is a `CandidateCertificate`;
  `steps` may be empty (in which case `check` necessarily returns `Unproven`—without a replayable
  sequence, there is no `Proved`). There is no channel through which a producer’s return value can
  directly serve as a verdict. During implementation, the two `Unsat => Ok(())` locations recorded
  in §8.6 are changed to “expand unsat through a proof-producing adapter into `steps`,” exactly
  matching RFC-027 §8.6’s repair direction ②.
- **Legal destinations for `unsat`**: ① The adapter expands it into a sequence of `ProofStep`s using
  registered rules (§8.3); ② If expansion fails, it is used only as a `ProducerHint` attached to the
  candidate certificate, and the obligation is closed as `Unproven` (diagnostic shape in §12.3).
  There is no third path.
- **Budget receipt**: `budget` is self-reported by the producer and enters only diagnostics and
  logs. It enters no hash and does not participate in the verdict—the kernel’s only requirement on
  the search process is “submit a candidate”; it does not trust the producer’s account.

### 6. Certificate Flow and “Independent Replay vs. Accepted Artifact”

RFC-027 §13 established that certificates are retained at compile time and erased at runtime. This
document adds the contract for **cross-compilation flow** (RFC-029a’s L3 cache is its host, and this
section defines the key):

```text
*.yxcert = Certificate + 检查备注
检查备注 = {
    verdict    : enum { Proved }            // Only certificates with a Proved verdict may be persisted
    checked_at_signature : ContentHash      // == certificate.signature_hash
}
```

- **Persistence records only a note**: A `*.yxcert` records only the fact that “this certificate was
  accepted by a kernel check under this signature”; it is not a promise that the proposition is
  true.
- **Acceptance ≠ verification**: A certificate loaded from disk does not become `Proved` because it
  has a note. It must pass through this process’s `check` again: the current signature’s hash must
  be byte-for-byte identical to the certificate’s `signature_hash`, and replay must pass, before
  `Proved` can be returned. Changing the signature—even by one byte in one library entry—⇒
  `Unproven`, at which point the producer searches for another candidate (the cache aspect of
  RFC-027 §4.1’s “hash mismatch immediately yields Unproven”). The note answers only “is this
  certificate worth loading and replaying?” It is a cache hint, not a basis for the verdict: whoever
  writes the file can forge or tamper with the note and certificate, while the verdict occurs only
  in the kernel. `check` is a deterministic replay whose cost is the same as on the first run;
  skipping replay transfers decision authority to whoever wrote the file. Any path that bypasses
  `check` and directly treats a `yxcert` as `Proved` violates §4, and no such path may exist in the
  implementation.
- **Cache key**: `signature_hash + proposition encoding + certificate encoding` (the original
  three-part key from RFC-027 §13, with this document adding “encoding means bytes”). An incomplete
  key—any missing component—results in rejection of the write, following the same principle as
  RFC-029a §2’s “reject writes when the key is incomplete.”
- **No runtime trace**: Certificates and signatures do not enter the runtime layout and do not
  generate runtime code (RFC-027 §13’s original wording, unchanged here).

### 7. Shortest-Path Certificate Skeletons: `linarith` and `gamma-eq`

§8.3 already requires a proof-producing adapter to expand unsat into `ProofStep`s under registered
rules. This document provides skeletons for the first two rules as the **minimal acceptance
samples** for the adapter and registration surfaces. The semantics of the rules themselves are
registered by the signature and are not redefined here for linear arithmetic:

- **`@std/linarith`**: Registers derivation rules for the linear-arithmetic fragment (verification
  steps for Farkas-style certificates). The shape of a certificate step is “a set of linear
  inequalities and coefficients → a concluding inequality,” and each step can be checked
  independently by the kernel using **exact rational arithmetic** under the registered rules. SMT
  proof artifacts (Z3 proof objects / PC-style formats) are translated into this shape by an
  adapter, and the translation itself is an untrusted producer (§5).
- **`@std/gamma-eq`**: Registers derivation steps for the `Γ` equality bridge (referencing
  constant-equality facts from RFC-027 §12 as premises). The shape of a certificate step is
  “reference one `Γ` fact + perform a substitution → conclusion,” and the kernel checks the legality
  of the substitution and the equality of the conclusion.
- **Registration is an allowlist**: Every step produced by an adapter must match a rule ID
  registered in the signature’s `libraries`; artifacts from unregistered theories can never enter
  the `Proved` path (§8.3’s original wording). Theories beyond the two skeletons (nonlinearity,
  quantifiers, floating point) are not in the initial list, and the adapter must not generate steps
  for them. Integer `/` and `%` are not included either: SMT-LIB’s `div`/`mod` use Euclidean
  semantics, and whether these agree with language evaluation depends on SPEC’s rules for negative
  operands; until those rules are specified, obligations containing them are closed as `Unproven`
  (RFC-027 §8.3).

### 8. Diagnostics and Failure Surface

- Decision failures follow RFC-027 §12.3’s existing shape and code assignments (`E4023` as the
  general fallback / `E2031` for the refinement-specific channel / `E4019` for equality
  falsification), and **no new error codes are added**.
- The `reason` field of `Unproven` gains two mechanized forms: replay failure carries a **step
  number** (which step and which of the four checks failed), while budget overrun carries a
  **counted byte volume** (using §12.3’s one-line summary wording: “replay limit N steps,
  certificate M steps”). Both merely parameterize the existing “reason” field and do not change the
  diagnostic shape.
- Silently allowing `Unproven` through and downgrading it to an ICE are forbidden (RFC-027 §12.2’s
  original wording), and this document does not change that.

### 9. Cross-Reference Table with the Parent RFC

| Item in This Document             | Parent RFC Basis (RFC-027)                                                                       | Relationship                                                           |
| --------------------------------- | ------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------- |
| §2 Canonical encoding and hashing | §4.1/§4.2’s data shapes; §13’s cache key “containing signature_hash + proposition + certificate” | Pins “the same certificate” to bytes                                   |
| §3 `ProofLibrary`                 | §4.1’s `LibraryRef{kind,id,manifest,hash}` and list semantics                                    | Concrete manifest shape and namespace                                  |
| §4 `Kernel::check` contract       | §4’s entry point and purity; §4.2’s four checks; §8.4’s replay limit                             | Mechanized failure classification and budget accounting                |
| §5 Producer output                | §8.1/§8.2’s untrusted-producer and output contracts; §8.6’s repair direction ②                   | Encoded form of the output data                                        |
| §6 Flow and cache key             | §13’s retention/erasure; §4.1’s immediate Unproven on hash mismatch                              | Separates the trust roots of independent replay and accepted artifacts |
| §7 Skeleton rules                 | §8.3’s translation-rule registration and conservative fallback                                   | Initial minimal acceptance samples                                     |
| §8 Diagnostics                    | §12.2/§12.3; RFC-013’s E4023/E2031 split                                                         | No new code assignments                                                |

## Trade-offs

### Advantages

- **The outstanding work now has a mechanically comparable acceptance surface**: §8.6’s “target
  pipeline” has, for the first time, an item-by-item mechanical contract (bytes, hashes, step
  numbers, and budgets). The red/green criteria for the implementation round can be derived directly
  from this document rather than from prose.
- **The trust root can no longer be ambiguous**: “The signature’s `libraries` list is adopted by
  this compilation” changes from an assertion into a mechanical fact—a signature-hash mismatch
  yields `Unproven`, an incomplete cache key results in rejection of the write, and implementers
  have no room for discretion.
- **Cross-signature reuse now has a criterion**: §4.1’s three cross-signature paths (translation of
  terms / bridging axioms / re-proof) acquire parseable names (`AxiomId` / `ProofId`) in this
  document, and “reuse certA with a changed hash” is no longer expressible at the byte level.
- **No new user syntax is introduced**: Certificates, signatures, and libraries are
  compiler/tool-side artifacts. The `axiom`/`rule`/`proof` entries of `*.yxlib` are intended for
  library authors (people writing packages), not for the language grammar.

### Drawbacks and Risks

- **Accepting this contract necessarily turns a batch of existing tests red**: Once the
  `Unsat => Ok(())` path is replaced, programs that previously passed whenever SMT returned unsat
  become `Unproven` compile errors for fragments not covered by the adapter. This is the established
  direction of parent RFC §8.6, but **the timing of the externally visible behavior change, its
  batching, and which regressions run first** are D59 Class F adjudications that this document does
  not presume.
- **Adapter effort centers on “translation fidelity”**: Checking the `linarith` skeleton requires
  exact rational arithmetic, and translating Z3 proof objects (trail/PC-style formats) is an
  independent engineering effort. Under this document’s model, translation distortion can no longer
  result in a false pass (`check` immediately returns `Unproven`), but the proportion of provable
  obligations will initially decrease before increasing.
- **`*.yxlib`/`*.yxcert` introduce two new file forms**: They carry signatures and certificates and
  follow RFC-014’s package-distribution surface. The package manager will need a new “library entry
  validation” section, which this document does not elaborate (recorded as a follow-up integration
  point for RFC-014a).
- **Canonical encoding is a hard commitment**: Once user libraries are persisted to disk, field
  order, integer and term encoding, and SHA-256 cannot be changed (evolution is possible only
  through the version field `v`). This document places `v` in the first field of every data category
  to preserve an evolution path, but the first version remains a one-way gate.

### Alternatives

- **Open a separate RFC for the whole white-paper effort**: Rejected by the #15 research—the main
  body is a third-party ecosystem survey, its landing points are covered by RFC-027, and this
  repository has no entities that could fulfill the signing/key layer.
- **Do not add an interchange layer; only change `Unsat => Ok(())` to “conservative fallback”**:
  This is §8.3’s conservative-fallback path. It can shut off bare-trust SMT, but certificates still
  have no byte-level form—RFC-027 §13’s compile-time cache, RFC-029a’s L3, and §4.1’s three
  cross-signature paths all remain unsupported, and “the same certificate” cannot be compared. It is
  feasible as an **interim step**, but insufficient as the final state.
- **Use a self-describing encoding such as JSON/CBOR for certificates**: Encoding freedom (key
  order, whitespace, and numeric representation) would break “the same data must yield the same
  bytes,” requiring an additional set of normalization rules and effectively recreating this
  document’s §2 constraints by a detour while introducing a second source of truth for encoding.
- **Retain certificates at runtime for runtime auditing**: This directly conflicts with RFC-027
  §13’s erasure model and changes both the runtime layout and runtime behavior. It was rejected by
  the parent RFC and is not revived here.

## Non-Goals

- Do not change any semantics already decided by RFC-027: three-valued algebra, untrusted producers,
  equality definition (§12.1), the erasure model (§13), `Γ` and q=0 evidence, or the three
  cross-signature paths.
- Do not add language syntax, annotation bits, or user-level keywords. The form in which users
  supply explicit evidence remains the proof function (§4.3) and library entries.
- Do not perform key management, establish signer organizations or publication audits, or track
  artifact provenance—these socio-technical entities do not exist in this repository, and
  documenting them would make promises that cannot be fulfilled. The “check note” in `*.yxcert`
  records only the fact of a kernel verdict and contains no cryptographic signature.
- Do not set an implementation schedule, break the work into WBS items, or register error codes (the
  existing assignments are sufficient).
- Do not promise “proof strength comparable to Lean”: a unified term world and full Π/Σ bodies are
  on the RFC-039 D62 roadmap; this document only paves the way at the certificate representation
  layer.

## Stages and Acceptance (Skeleton, to Be Refined After Adjudication)

- [ ] User adjudication: whether this contract enters `accepted/` (Class F; the implementation
      schedule is adjudicated separately)
- [ ] Implement the `Certificate` / `LogicSignature` types, and have `ProofContext` carry the
      current signature (§8.6 repair direction ①)
- [ ] Refactor the two `Unsat => Ok(())` locations in `predicate.rs` into producer outputs (§5),
      closing the bare-trust channel
- [ ] Implement `Kernel::check` and make it the only route to `Proved` (including §8.6 repair
      direction ③: Sat counterexamples confirmed through `check`)
- [ ] Implement canonical encoding + SHA-256 + the evolution version field, with tests pinning the
      property that the same data yields the same bytes
- [ ] Register the `@std/linarith` and `@std/gamma-eq` skeleton rules + minimal adapter samples (red
      first, then green)
- [ ] Integrate the certificate cache key with RFC-029a L3, rejecting writes when the key is
      incomplete
- [ ] Classify corpus / IR snapshot drift item by item (baseline regeneration and manual review for
      the Class F implementation round, following AGENTS.md)

## Related

- #15 (the issue that initiated this RFC: trusted-base design RFC feasibility study)
- RFC-027 (parent RFC: §4 kernel and signature, §4.2 certificates, §8 producer, §8.6 gap record, §12
  equality and diagnostics, §13 erasure and caching)
- RFC-027a (sister sibling RFC: termination measure—a precedent at the mechanism layer; the parent +
  child RFC split is structurally analogous)
- RFC-013 (error-code registry: the existing E4023/E2031/E4019 split; this document adds no code
  assignments)
- RFC-014a (package format and SHA-256 checksum precedent; follow-up integration point for the
  `*.yxlib` distribution surface)
- RFC-029a (L3 disk cache: host for the certificate cache key, following the same principle of
  rejecting writes when the key is incomplete)
- RFC-039 D59 / D62 (error-type routing and the unified term world; this RFC’s implementation is
  Class F)
