---
title:
  'RFC-027b: Exchangeable Format for Certificates and Logical Signatures and the Kernel::check
  Verification Surface'
status: 'Draft'
impl_status: 'not-started'
author: 'Chen Xu'
created: '2026-11-30'
updated: '2026-11-30'
issue: '#15'
---

# RFC-027b: Exchangeable Format for Certificates and Logical Signatures and the Kernel::check Verification Surface

> **Contracts first; this round defines only the contracts, not the implementation schedule.**
>
> This RFC is in `rfc/draft/`: under the status definitions in `rfc/index.md`, only “Accepted”
> enters the implementation stage. This document **does not authorize implementation**—under the
> triage in [RFC-039 D59](../accepted/039-compiler-architecture.md), implementing the contracts in
> this document belongs to **Class F** (`Unproven` no longer silently passes and changes the
> observable behavior of programs that previously succeeded) and requires an explicit user decision
> before implementation; it must not be fixed incidentally during a refactor.
>
> Every contract in this RFC transcribes shapes already specified by
> [RFC-027](../accepted/027-compile-time-evaluation-types.md) into implementable data definitions.
> Wherever RFC-027 has already settled a matter, this document only references it and does not
> reopen it.

## Summary

RFC-027 has established three first-class citizens at the trusted root of the proof pipeline: the
proof kernel `Kernel::check` (§4), the logical signature `LogicSignature` (§4.1), and the
certificate `Certificate` (§4.2). It also explicitly prohibits `unsat ⇒ Proved` (§8.1). None of the
corresponding types or decision entry points for these three names exists anywhere under `src/` in
the repository: two decision sites in the production path
`src/frontend/core/sema/layers/predicate.rs` map `SMTResult::Unsat` directly to `Ok(())`, and
`Ok(())` is the `Proved` arm of `ProofResult`—**bare trust in the solver**. RFC-027 §8.6 has
faithfully recorded this gap and stated that “this round defines only the contracts.” This document
takes up that statement: it defines the §4.1 `LogicSignature` and §4.2 `Certificate` as
**exchangeable data with an encoding, canonical bytes, and a hash algorithm**; defines the §4
`Kernel::check` as a **signature-relative verification surface**; and provides a contract for the
target pipeline “producer submits a certificate → kernel replays it → three-valued verdict” that can
be checked item by item. It also provides the adapter contract for SMT producers, the certificate
cache key, and skeletons for the two shortest-path certificates (the `linarith` step and the `Γ`-eq
step).

## Motivation

### The host RFC has settled the foundations; this document adds only the “exchangeable” layer

RFC-027 specified the trust model (§8), decision entry point (§4), signature data (§4.1),
certificate data (§4.2), and diagnostic shape (§12.3). These are **semantic-layer** decisions: what
constitutes a trusted root, what counts as a valid inference step, and how `Unproven` is rendered.
To move any producer—SMT, tactic, proof search, or proof function—truly outside the trusted
computing base, one **representation-layer** contract is still missing:

- Certificates and signatures must be **storable on disk, transmittable, and comparable byte for
  byte** (the compile-time cache in RFC-027 §13, the L3 disk cache in RFC-029a, and the three
  cross-signature paths in §4.1 all presuppose “the same bytes”), but the textual forms in §4.1/§4.2
  define no encoding;
- The **entry IDs** for `rules`/`axioms`/`manifest` need a naming convention that avoids collisions
  across libraries and projects; otherwise, a certificate reference to `(LibraryId, AxiomId)` (§4.1,
  cross-signature path) cannot be resolved mechanically;
- The **budget boundary** between the candidate certificate submitted by a producer and the kernel's
  replay must be expressed in bytes (the replay-step limit in §8.4 and the one-line budget summary
  in §12.3 both measure the length of `steps`).

### The current gap (quoting §8.6 and supplementing it with the repository's actual state)

The gap recorded in RFC-027 §8.6 still holds on the current `dev` branch. Item by item:

| Gap recorded in §8.6                                                            | Current `dev` state                                                                                                              | Determination |
| ------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| `try_implication` / `try_smt_solve` map `SMTResult::Unsat` directly to `Ok(())` | `src/frontend/core/sema/layers/predicate.rs`, two sites (`Unsat => Some(Ok(()))` and `Unsat => Ok(())`)                          | Holds         |
| `ProofContext` has no `LogicSignature` field                                    | `src/frontend/core/sema/proof/context.rs`: fields are `env / assumptions / dep_graph / budget / dep_env`, matching §8.6 verbatim | Holds         |
| `Certificate` / `LogicSignature` have no representation                         | Neither name occurs anywhere in the `.rs` files under `src/`                                                                     | Holds         |

### Trigger

The direction was initiated by [#15](https://github.com/ChenXu233/YaoXiang/issues/15): external
whitepaper research aligned “a prover produces only independently checkable certificates ⇒ the
prover is moved out of the TCB” with this repository's untrusted producer model in RFC-027,
confirming that the outstanding work lies in the fact that “RFC-027 specified three layers, while
the code has not implemented a single one.” Following the “host + child RFC” convention
(027a/029a/026b), the outstanding work is recorded here as a child RFC of 027.

## Proposal

### 0. Contract boundary: what this document specifies and what it does not

| Specifies                                                                                           | Does not specify                                                                                                                                                                 |
| --------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Data and decision contracts for `Certificate` / `LogicSignature` / `ProofLibrary` / `Kernel::check` | Implementation schedule, WBS registration, or error-code registration (the existing `E4023`/`E2031` split is sufficient)                                                         |
| Canonical encoding, canonical serialization, content hashing, and signature relativity              | Key distribution, signer organizations, or publication-audit processes (this repository has no such entities, so specifying them would create promises that cannot be fulfilled) |
| Producer output contract, including the SMT adapter, and the minimal `linarith`/`gamma-eq` rule set | New syntax or source-level annotations (certificates are compiler artifacts and are not handwritten by users)                                                                    |
| Certificate cache key and the distinction between “independent replay” and “accepting an artifact”  | wasm/native differences (RFC-027 §8.7 already settled this: decision behavior is identical; only producer availability differs)                                                  |

### 1. Terminology and the boundaries of existing concepts

| Concept                            | Usage in this document                                                                                                  | Boundary from existing concepts                                                                                                                                                                                                                                  |
| ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Certificate `Certificate`          | The shape from RFC-027 §4.2 plus the encoding in §2 of this document. **A compiler artifact**, not handwritten by users | A different layer from `EvidenceRef` (the reference slot in §4.2): `EvidenceRef` points to explicit evidence, whereas a certificate carries a replay sequence                                                                                                    |
| Logical signature `LogicSignature` | The shape from RFC-027 §4.1 plus the encoding in §2 of this document                                                    | Unrelated to a function signature (the parameter information in `signature.rs`) and to RFC-014's package `manifest`—a library manifest is a `ProofLibrary` entry defined in this document                                                                        |
| proof library                      | The carrier of logical signatures, persisted as `*.yxlib`                                                               | A different thing from RFC-014's **tool library** (an executable package): the former is consumed by the kernel, the latter by the linker. A single library directory may carry both (“tool library / theorem library” are two readings of the carrying surface) |
| Certificate record                 | The `*.yxcert` persisted after the annotation in §6                                                                     | Not `Proved`: the annotation field exists once persisted, while the decision itself occurs only in the kernel                                                                                                                                                    |

The word “signature” already has two existing uses in this repository (RFC-013's diagnostic
signature surface and parameter extraction in `signature.rs`). This document always qualifies the
logical signature as `LogicSignature` and never uses “signature” alone.

### 2. Canonical encoding and content hashing

Certificates, signatures, and library manifests must all be comparable and reproducible byte for
byte (the cache key in RFC-027 §13 and signature relativity in §4.1 both presuppose bytes). This
document pins the encoding to the same algorithm already adopted by RFC-014a:

```text
Certificate {
    v            : 1                        // Format version, uint8, 1 in this document
    signature_hash : ContentHash           // Must == LogicSignature.hash
    proposition  : encoded Term             // A term in the unified term world, encoded according to this document
    steps        : [encoded ProofStep]      // Encoded individually in the field order defined in §4.2
    evidence_refs: [encoded EvidenceRef]
    note         : Option<String>           // Artifact note; not part of any hash input
}
```

- **Encoding**: canonical serialization means fields in definition order, variants in discriminant
  order, and map keys sorted bytewise; field and variant order therefore determines byte order. The
  integer and term encoding rules are registered in this section (and fixed in their initial form
  during the implementation round), with no format tag bits. Certificates and signatures do not use
  self-describing formats such as CBOR or JSON—the encoding freedom of self-describing formats would
  break the caching and auditing premise that “the same data must produce the same bytes.”
- **Canonical bytes**: every hash input uses canonical bytes; hashing noncanonical bytes is
  forbidden. Intra-section whitespace and map ordering do not enter the hash—`hash` must remain
  unchanged after fields or map keys are reordered.
- **Content hash**: SHA-256, represented as lowercase hexadecimal. The input convention for
  `ContentHash` is registered separately for each hash domain (what is hashed and in what order) and
  does not depend on filesystem paths or the compiler version. The repository's dependency tree
  already includes the `sha2` crate (the same package checksum used by RFC-014a), so the
  implementation requires no new dependency.
- **`note` is excluded from the hash**: an artifact note (a human-readable explanation) is not a
  verification input; it enters the file but not the hash, separating the audit surface from the
  content surface. Every other certificate field enters the hash.

The **semantic** fields of `ProofStep` / `EvidenceRef` are those specified in RFC-027 §4.2 (`rule` /
`premises` / `context` / `conclusion` / `subst`; `ProducerHint` is not executed by the kernel).
There is only one encoding rule: semantics remain unchanged, and bytes are deterministic. This
document does not rename any field.

### 3. `ProofLibrary`: library manifests and the entry namespace

The `LibraryRef { kind, id, manifest, hash }` from RFC-027 §4.1 requires a concrete manifest shape
and naming rules for entry IDs:

```text
ProofLibrary（落盘 *.yxlib）
    v          : 1
    id         : LibraryId              // See below
    entries    : [LibraryEntry]         // Map keys sorted in encoding order

LibraryId   = "@" <org> "/" <name>      // org and name use ASCII lowercase letters, digits, '-', and '_'; '-' cannot appear at the beginning or end
AxiomId     = LibraryId "/" <entry>     // entry uses the same character set
ProofId     = LibraryId "/" <entry>

LibraryEntry =
    | axiom(    id: AxiomId,    prop: encoded Term,             note: Option<String> )
    | rule(     id: RuleId,     rule: encoded InferenceRule   )     // InferenceRule from RFC-027 §4.1
    | proof(    id: ProofId,    prop: encoded Term, cert: encoded Certificate )
```

- **Namespace**: `LibraryId` begins with `@`, making it lexically separate from RFC-014's package
  namespace (which has no `@`). The same name `std` denotes a tool library in the package namespace
  and a compiler-distributed proof library in the library namespace (RFC-027 §4.1: builtin libraries
  are also ordinary `LibraryRef`s); neither namespace resolves names in the other.
- **Builtin and user libraries are peers**: a builtin library (such as `@std/linarith`) is not a
  trust root hard-coded into the kernel. Trust derives from “that signature and its `libraries` list
  being adopted for the current compilation” (the original wording in RFC-027 §4.1); the kernel
  admits no step merely because the library was distributed with the compiler.
- **A `proof` entry carries its certificate**: a named proof is “a proposition + the checked
  certificate for that proposition.” The two are distributed and hashed together in the same library
  entry. The consumer replays it in `check`—the library hash can prove only that the entry has not
  been tampered with, not that the proof within it holds. Whether it holds is decided only by the
  consumer's kernel under the consumer's signature.
- **Library hash ≠ decision**: the content hash of a `ProofLibrary` covers the canonical bytes of
  `v/id/entries`. It guards against tampering, not against incorrectness. The fact that the
  certificate in a `proof` entry supplied by the library author passed `check` under the author's
  signature is registered with the entry (§6), but this does not constitute a promise for any other
  signature.

### 4. `Kernel::check`: verification-surface contract

RFC-027 §4 has already defined the entry-point shape and purity. This document adds the **mechanical
contract for the verification surface**:

- **Verify the hash before replaying**: the first step of `check` verifies that
  `certificate.signature_hash == signature.hash`; on a mismatch it returns `Unproven` immediately
  and does not attempt a “roughly compatible” fallback (the mechanical expression of the principle
  in RFC-027 §4.1).
- **Replay performs four checks per step** (§4.2 already defined the four matters; this document
  fixes their failure classification): the step's `rule` is not registered, its `premises` cannot be
  resolved, its result differs from `conclusion` after substitution (equality is determined by the
  pure decision procedure in §12.1), or the final step's conclusion differs from `proposition`—if
  any check fails, the result is `Unproven(reason=BeyondKernel, with step number)`. The step number
  is supplied with the `Unproven` reason to support the evidence-supplementation hint in §12.3.
- **Replay budget**: if `steps.len()` exceeds the replay limit in §8.4, the result is
  `Unproven(reason=BudgetExceeded)`. The budget is expressed in bytes: both the total encoded
  certificate length (excluding `note`) and the number of steps have hard caps, and an over-limit
  certificate is rejected. This prevents an oversized candidate certificate from exhausting the
  kernel and becoming a new resource-attack surface.
- **The kernel does not read artifact notes**: `note` and `ProducerHint` are the only two fields or
  variants that the kernel does not read. Decision behavior is independent of their presence,
  content, and size.
- **Pure function**: the same `(signature, certificate, proposition)` must always produce the same
  verdict. The kernel does not read the clock, file paths, or solver state (the mechanical
  expression of the original wording in RFC-027 §4). The verification surface invokes no producer.

### 5. Producer output contract: candidate-certificate shape and budget

RFC-027 §8.2 has established that “a producer has exactly one output contract.” This document pins
down the output data:

```text
CandidateCertificate = Certificate + producer_meta
producer_meta = {
    producer   : enum { Smt, Tactic, Search }   // Observability tag; not used in the decision
    hints      : [bytes]                        // Stored in EvidenceRef::ProducerHint; not executed by the kernel
    budget     : { searched_steps, elapsed_ms } // Receipt for the §8.4 table; supports the one-line §12.3 summary
}
```

- **Every output is a candidate**: anything returned by a producer is a `CandidateCertificate`;
  `steps` may be empty (in which case `check` necessarily returns `Unproven`—without a replayable
  sequence, there is no `Proved`). There is no channel through which a producer's return value is
  treated directly as a verdict. During implementation, the two `Unsat => Ok(())` sites recorded in
  §8.6 must be changed to “expand `unsat` through a proof-producing adapter into `steps`,” exactly
  matching repair direction ② in RFC-027 §8.6.
- **Legal destinations for `unsat`**: ① expand it into a sequence of `ProofStep`s under registered
  rules (§8.3); ② if expansion fails, attach it to the candidate certificate only as a
  `ProducerHint`, and terminate the obligation as `Unproven` (diagnostic shape in §12.3). There is
  no third path.
- **Budget receipt**: `budget` is the producer's self-report. It enters only diagnostics and logs;
  it enters no hash and does not participate in the decision. The kernel's only requirement
  regarding the search process is “submit a candidate”; it does not trust the producer's account of
  that process.

### 6. Certificate flow and “independent replay vs accepting an artifact”

RFC-027 §13 has established that “certificates are retained at compile time and erased at runtime.”
This document adds the contract for **cross-compilation flow** (RFC-029a's L3 cache is its host, and
the key is defined in this section):

```text
*.yxcert = Certificate + 检查备注
检查备注 = {
    verdict    : enum { Proved }            // Only certificates with a Proved verdict may be persisted
    checked_at_signature : ContentHash      // == certificate.signature_hash
}
```

- **Persistence is the annotation**: a `*.yxcert` records only the fact that “this certificate was
  accepted by a kernel check under this signature”; it does not promise that the proposition is
  true.
- **Acceptance ≠ verification**: the only conditions for loading a certificate from disk and using
  it directly as `Proved` are that the current signature's hash is byte-for-byte identical to the
  certificate's `signature_hash`, and that the certificate has previously passed `check` with a
  `Proved` verdict under the same signature hash. Changing the signature—even by one byte in one
  library entry—means that the cache key misses and the flow returns to the producer to search for a
  candidate (the cache-side expression of “a hash mismatch directly yields `Unproven`” from RFC-027
  §4.1). The deductive boundary between **independent replay** (checking it again in the current
  process) and **accepting an artifact** (reading someone else's `*.yxcert`) is therefore
  mechanically distinguishable: the former trusts the current process's kernel, while the latter
  trusts “the signature hash declared by the artifact's writer + collision resistance of the hash.”
  The two trust roots must never be conflated. Any path that bypasses `check` and treats a `yxcert`
  directly as `Proved` violates §4, and the implementation must contain no such path.
- **Cache key**: `signature_hash + proposition encoding + certificate encoding` (the three-component
  key from RFC-027 §13, with this document adding “encoding means bytes”). If the key is incomplete
  (any component is missing), the write is rejected, in keeping with the “reject writes when the key
  is incomplete” principle in RFC-029a §2.
- **No runtime trace**: certificates and signatures do not enter the runtime layout and do not
  produce runtime code (the original wording of RFC-027 §13, unchanged here).

### 7. Shortest-path certificate skeletons: `linarith` and `gamma-eq`

§8.3 already requires a “proof-producing adapter to expand `unsat` into `ProofStep`s under
registered rules.” This document provides skeletons for the first two rules as the **minimal
acceptance samples** for the adapter and registry surfaces. The semantics of the rules themselves
are registered by the signature; this document does not redefine linear arithmetic:

- **`@std/linarith`**: registers inference rules for the linear-arithmetic fragment (the
  verification step for Farkas-style certificates). The shape of a certificate step is “a set of
  linear inequalities and coefficients → the concluding inequality.” Each step can be independently
  rechecked by the kernel under the registered rules using **exact rational arithmetic**. SMT proof
  artifacts (Z3 proof objects / PC-style formats) are translated into this shape by an adapter; the
  translation itself is an untrusted producer (§5).
- **`@std/gamma-eq`**: registers inference steps for `Γ` equality bridges (the constant equality
  facts from RFC-027 §12 are cited as premises). The shape of a certificate step is “reference one
  `Γ` fact + perform a substitution → the conclusion.” The kernel rechecks the legality of the
  substitution and the equality of the conclusion.
- **Registration is an allowlist**: every step produced by an adapter must match a rule ID
  registered in the signature's `libraries` list; artifacts from unregistered theories can never
  enter the `Proved` path (the original wording of §8.3). Theories beyond the two skeletons
  (nonlinearity, quantifiers, and floating point) are not on the initial allowlist, and adapters
  must not generate steps for them.

### 8. Diagnostics and failure surface

- Decision failures retain the existing shape and code positions from RFC-027 §12.3 (`E4023` general
  fallback / `E2031` dedicated to the refinement channel / `E4019` equality/falsity decisions), with
  **no new error codes**.
- The `reason` for `Unproven` gains two concrete forms: a replay failure carries the **step number**
  (which step failed, and which of the four checks failed); a budget overrun carries a **byte
  count** (the one-line budget-summary format in §12.3: “replay limit N steps, certificate M
  steps”). Both parameterize the existing `reason` field and do not change the diagnostic shape.
- Silently accepting `Unproven` and degrading it to ICE are forbidden (the original wording of
  RFC-027 §12.2); this document does not change that.

### 9. Cross-reference table against the host provisions

| Item in this document             | Host basis (RFC-027)                                                                         | Relationship                                                         |
| --------------------------------- | -------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| §2 Canonical encoding and hashing | §4.1/§4.2 data shapes; §13 cache key “containing signature_hash + proposition + certificate” | Pins “the same certificate” to bytes                                 |
| §3 `ProofLibrary`                 | §4.1 `LibraryRef{kind,id,manifest,hash}` and list semantics                                  | Concrete manifest shape and namespace                                |
| §4 `Kernel::check` contract       | §4 entry point and purity; §4.2 four checks; §8.4 replay limit                               | Mechanical failure classification and budget metric                  |
| §5 Producer output                | §8.1/§8.2 untrusted-producer and output contracts; §8.6 repair direction ②                   | Encoded form of the output data                                      |
| §6 Flow and cache key             | §13 retention/erasure; §4.1 hash mismatch yields `Unproven`                                  | Separates trust roots for independent replay and artifact acceptance |
| §7 Skeleton rules                 | §8.3 rule registration and conservative degradation                                          | Initial minimal acceptance samples                                   |
| §8 Diagnostics                    | §12.2/§12.3; RFC-013's `E4023`/`E2031` split                                                 | No new code positions                                                |

## Trade-offs

### Advantages

- **The outstanding work now has a mechanically comparable acceptance surface**: the “target
  pipeline” in §8.6 has, for the first time, an item-by-item mechanical contract (bytes, hashes,
  step numbers, and budgets). The red/green criteria for the implementation round can be derived
  directly from this document rather than inferred from prose.
- **Trust roots can no longer be ambiguous**: “the signature's `libraries` list is adopted for this
  compilation” becomes a mechanical fact—a mismatched signature hash yields `Unproven`, and an
  incomplete cache key causes the write to be rejected. There is no room for discretionary
  interpretation when implementing this.
- **Cross-signature reuse now has a criterion**: the three cross-signature paths in §4.1 (term
  translation / bridging axioms / re-verification) acquire parseable identifiers (`AxiomId` /
  `ProofId`) in this document. “Reuse `certA` by replacing its hash” is no longer expressible at the
  byte level.
- **No new user syntax**: certificates, signatures, and libraries are all compiler/tooling
  artifacts. The `axiom`/`rule`/`proof` entries in a `*.yxlib` target library authors (package
  authors), not the language grammar.

### Disadvantages and risks

- **Accepting this contract necessarily turns a batch of current tests red**: once the
  `Unsat => Ok(())` path is replaced, programs that previously passed whenever SMT returned `unsat`
  become `Unproven` compile errors for fragments not covered by the adapter. This is the established
  direction of the host §8.6, but the timing, batching, and prior-regression surface for changes to
  externally visible behavior are subject to D59 Class F adjudication, which this document does not
  presuppose.
- **The adapter's workload centers on “translation fidelity”**: verification of the `linarith`
  skeleton uses exact rational arithmetic, while translating Z3 proof objects (trail/PC-style
  formats) is a separate engineering effort. Under this model, a translation error no longer results
  in a false pass (`check` returns `Unproven` on the spot), but the proportion of provable programs
  will initially fall before it rises.
- **`*.yxlib`/`*.yxcert` introduce two new file forms**: they are carriers for signatures and
  certificates and follow RFC-014's package-distribution surface. The package manager needs a new
  “library-entry validation” section, which this document does not develop (it is recorded as a
  follow-up integration point for RFC-014a).
- **Canonical encoding is a hard commitment**: once user libraries are persisted, field order,
  integer and term encoding, and SHA-256 can no longer be changed (evolution is possible only
  through the version field `v`). This document places `v` first in every kind of data to preserve
  an evolution path, but the initial form is still a one-way door.

### Alternatives

- **Open a separate RFC for the whitepaper as a whole**: rejected by the research in #15. Its main
  body is a third-party ecosystem survey, its landing points are covered by RFC-027, and the
  repository has no entities that could fulfill the signature/key layer.
- **Do not build an exchangeable layer; only change `Unsat => Ok(())` to “conservative
  degradation”**: this is the conservative-degradation path in §8.3. It shuts down bare SMT trust,
  but certificates still have no byte representation—the compile-time cache in §13, RFC-029a's L3
  cache, and the three cross-signature paths in §4.1 all remain unsupported, and “the same
  certificate” remains incomparable. This is feasible as a transitional step, but insufficient as
  the terminal state.
- **Use a self-describing encoding such as JSON/CBOR for certificates**: the encoding freedom of
  such formats (key order, whitespace, and numeric representation) breaks “the same data must
  produce the same bytes.” Supporting it would require an additional canonicalization rule set,
  effectively rebuilding the constraints in §2 by a roundabout route and introducing a second source
  of truth for encoding.
- **Retain certificates at runtime for runtime auditing**: this directly conflicts with RFC-027
  §13's erasure model and changes both the runtime layout and runtime behavior. The host rejected
  it, and this document does not revive it.

## Non-goals

- Do not change any semantics already settled by RFC-027: the three-valued algebra, untrusted
  producers, the equality definition (§12.1), the erasure model (§13), `Γ` and q=0 evidence,
  dispatch criteria, or the three cross-signature paths.
- Do not add language syntax, annotation bits, or user-level keywords. The forms for supplying
  explicit evidence remain proof functions (§4.3) and library entries.
- Do not perform key management, organize signers, conduct publication audits, or track artifact
  provenance—these socio-technical entities do not exist in this repository, and specifying them
  would create promises that cannot be fulfilled. The “check annotation” in a `*.yxcert` records
  only the fact of a kernel verdict and contains no cryptographic signature.
- Do not set an implementation schedule, break the work into WBS items, or register error codes; the
  existing code positions are sufficient.
- Do not promise “proof strength equivalent to Lean”: the unified term world and fully developed Π/Σ
  are on the RFC-039 D62 roadmap. This document only paves the way at the certificate-representation
  layer.

## Stages and acceptance criteria (skeleton; to be refined after adjudication)

- [ ] User decision: whether the contracts in this document enter `accepted/` (Class F;
      implementation scheduling is adjudicated separately)
- [ ] Implement the `Certificate` / `LogicSignature` types and make `ProofContext` carry the current
      signature (repair direction ① in §8.6)
- [ ] Change the two `Unsat => Ok(())` sites in `predicate.rs` to the producer output contract (§5),
      closing the trust-without-evidence path
- [ ] Implement `Kernel::check` and make it the sole `Proved` output path (including repair
      direction ③ in §8.6: `Sat` counterexamples are confirmed through `check`)
- [ ] Implement canonical encoding + SHA-256 + the evolution version field; add tests that pin the
      property that the same data produces the same bytes
- [ ] Register the `@std/linarith` and `@std/gamma-eq` skeleton rules and provide minimal adapter
      samples (red first, then green)
- [ ] Integrate the certificate cache key with RFC-029a's L3 cache, rejecting writes when the key is
      incomplete
- [ ] Classify corpus / IR snapshot drift item by item (baseline regeneration and manual review for
      the Class F implementation round, following the AGENTS.md criteria)

## References

- #15 (the issue that initiated this RFC: feasibility study for the trusted-base design RFC)
- RFC-027 (host: §4 kernel and signature, §4.2 certificates, §8 producer, §8.6 gap record, §12
  equality and diagnostics, §13 erasure and caching)
- RFC-027a (sister child RFC: termination measure—a precedent for the mechanism layer and a
  structurally analogous host + child RFC split)
- RFC-013 (error-code registry: the existing `E4023`/`E2031`/`E4019` split; this document adds no
  code positions)
- RFC-014a (package format and SHA-256 checksum precedent; follow-up integration point for the
  `*.yxlib` distribution surface)
- RFC-029a (L3 disk cache: host for the certificate cache key, with the same incomplete-key
  rejection principle)
- RFC-039 D59 / D62 (error-type triage and the unified term world; implementation of this document
  belongs to Class F)
