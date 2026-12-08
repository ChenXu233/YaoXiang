---
title: 'P0-05 Specification-Implementation Cross-Reference Matrix'
description:
  'Type system spec features × specification sections × implementation locations × status × target
  phase'
---

# P0-05 Specification-Implementation Cross-Reference Matrix

> **Input**: P0-04 [type-leak audit](./type-leak-audit.md); design outline §1.2.5, §10.2c.
>
> **Status legend**: Implemented = usable end to end and tested; Partial = has representation/local
> tests but lacks end-to-end acceptance; Spec only = the specification has a section, but the
> implementation has no acceptance; Unverified = no evidence was obtained in this round.  
> This matrix does not call for code fixes; “Target” only indicates a phase and does not imply that
> the work has been scheduled.

## 1. Matrix

| #   | Feature                                         | Specification     | Implementation Evidence                                     | Status      | Target    | Gap/Direction                                                                               |
| --- | ----------------------------------------------- | ----------------- | ----------------------------------------------------------- | ----------- | --------- | ------------------------------------------------------------------------------------------- |
| 1   | Never / Void                                    | §2.2              | `MonoType::Never` / `Void`; runtime `RuntimeValue::Void`    | Implemented | —         | Retain                                                                                      |
| 2   | Primitive types (Bool/Int/Float/Char)           | §2.1              | `MonoType` primitive variants; width fields                 | Implemented | P1        | The D2 width policy remains undecided                                                       |
| 3   | Record types / default values                   | §3.1              | `StructBody` / `StructFieldInfo`; default-value tests       | Implemented | —         | The evidence field cannot have a default value; see §14                                     |
| 4   | Interface types / dynamic dispatch              | §3.2; RFC-011a    | Interface instantiation, enum group generation, vtable      | Implemented | —         | Retain                                                                                      |
| 5   | Tuple types                                     | §3.3              | `Tuple` type and runtime handle                             | Partial     | P0.7      | End-to-end matrix test cases are missing                                                    |
| 6   | Functions / return                              | §3.5; RFC-010a    | `Fn` / `DepFn`; return semantics                            | Implemented | —         | IR lowering for `DepFn`: see P0-04 T3                                                       |
| 7   | Generics / monomorphization                     | §4.1–§4.3         | monomorphizer / substitute                                  | Implemented | —         | Retain                                                                                      |
| 8   | Generic constraints (`T: Add`)                  | §5                | Constraint solving and interface table                      | Partial     | P0.7 B-01 | End-to-end coverage is missing for record fields, cross-module use, and nesting             |
| 9   | Associated types                                | §6.1              | `MonoType::AssocType`; substitute/solver tests              | Partial     | P0.5      | Normalization and projection rules are missing                                              |
| 10  | GAT                                             | §6.2              | No end-to-end evidence                                      | Spec only   | P0.5/011c | Incorporate 011c or explicitly defer it                                                     |
| 11  | Compile-time value parameters / constant arrays | §7                | `ParamSlot::Const`; q=0 erasure tests                       | Implemented | —         | Retain the `n: N` pinning                                                                   |
| 12  | Conditional type `If`                           | §8.1              | `ConstExpr::If` exists; no type-level end-to-end evidence   | Spec only   | P0.5/011c | Distinguish it from const conditional evaluation                                            |
| 13  | Type families                                   | §8.2              | `DependentTypeEnv` / `TypeFamily` / `TypeFamilyExport`      | Partial     | P0.5      | Incorporate 011c; end-to-end coverage is missing                                            |
| 14  | Dependent record Σ / evidence                   | §8.3; RFC-027 §14 | `record_model` / `EvidenceSlot` / `FieldPath`; E1114/E1115  | Partial     | P0.6      | Cross-module, generic, and type-level usage have tests, but full matrix coverage is missing |
| 15  | Assert refinement                               | §8.4              | `std::assert` / `AssertModule`; compile_time_evidence tests | Implemented | —         | Retain                                                                                      |
| 16  | Terminates                                      | §8.5; RFC-027a    | Measure extraction, SMT decision, E4021/E4022               | Partial     | P0.6      | Binary forms, SCC, and lexicographic ordering are not implemented                           |
| 17  | Union / Intersection                            | §9                | `MonoType::Union` / `Intersection`; solver tests            | Partial     | P0.7      | Runtime normalization and the diagnostic matrix are missing                                 |
| 18  | Function overloading                            | §10.1; RFC-011b   | Overload resolution and operator table                      | Implemented | —         | Retain                                                                                      |
| 19  | Platform specialization                         | §10.2             | parser supports `[P: X86_64]`; no end-to-end evidence       | Spec only   | P0.7      | Target platform semantics are undefined                                                     |
| 20  | Move / Dup / Clone                              | §11               | Ownership/borrowing/clone tests                             | Partial     | P0.7      | Immutability interactions with Σ witnesses are not covered by the matrix                    |
| 21  | Borrow tokens                                   | §12; RFC-009a     | Token ZST, conflict detection                               | Implemented | —         | Retain                                                                                      |
| 22  | Type unions/intersections and width             | §9.1–§9.2; D2     | Width fields exist; arithmetic is width-insensitive         | Partial     | P1/D2     | D2 requires a user decision; add red-state data first                                       |

## 2. Conclusion

- **Implemented end to end**: primitives, records, interfaces, functions, generics, compile-time
  value parameters, Assert, the primary Terminates forms, overloading, and borrow tokens.
- **Partial**: constraints, associated types, type families, Σ, Union/Intersection, Move/Dup/Clone,
  and width; the common gap is “has representation/local tests but lacks end-to-end acceptance.”
- **Spec only**: GAT, conditional types, and platform specialization; these must be incorporated
  under §10.2c, deferred, or deleted, and cannot remain outside the matrix.
- **P0-04 leak-item mapping**: T1/T2/T3 correspond to IR/bytecode type boundaries; T6 corresponds to
  space; T7 corresponds to #10/#12/#13/#19 in this matrix.

## 3. Next Steps

1. Add end-to-end matrix test cases for each “Partial” item (§10.2c B-01/B-02);
2. Provide an acceptance/deferral decision for each “Spec only” item in 011c or an RFC revision;
3. Add red-state data for the D2 width policy before submitting it to the user for a decision;
4. Use this matrix as input to the P0-06 canonical/legacy inventory.
