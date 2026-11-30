---
title: 'LLVM AOT Backend Integration Execution Plan'
description:
  'For compiler contributors: from a native Linux sample to dual-backend equivalence acceptance,
  clarifying shared IR prerequisites, runtime boundaries, and release criteria.'
---

# LLVM AOT Backend Integration Execution Plan

**First deliverable**: On Linux x86-64, compile a real YaoXiang source program into an ELF
executable. Run it on a comparable system without LLVM and the YaoXiang VM; it must compute the
correct results and identify the source location when an error occurs. Producing an LLVM IR text
file does not count as completion.

**Status: Pending review; not scheduled.** [RFC-018](../../rfc/accepted/018-llvm-aot-compiler.md) has
approved the direction of ahead-of-time (AOT) compilation;
[tracking issue #134](https://github.com/ChenXu233/YaoXiang/issues/134) is the entry point for this
work. This document proposes a delivery sequence; it does not register or start implementation
tasks. [RFC-039](../../rfc/accepted/039-compiler-architecture.md) separates backend selection from
the compiler refactoring: a prototype does not need to wait for the entire refactoring to finish,
and production code generation must not take over the P7 SSA work.

## Where It Fits

The following table lists the facts that must be revalidated before work begins. Source links are
pinned to the same
[Git revision](https://github.com/ChenXu233/YaoXiang/commit/e64139dc3d10fb6e376ac6980a04a2ef2e296432);
they are not a requirement for any future directory layout.

| Existing boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Constraint on implementation                                                                                                                                                                                                                                                                                                                                                                                        |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [Driver stage table](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/driver/program.rs): a single file is monomorphized after IR generation; multiple files are merged into IR first, after which whole-program instantiation requests are processed.                                                                                                                                                                                                                                                                                                                                                | Obtain the final `ModuleIR` after compilation succeeds and all obligations have been discharged. Use the existing multi-file orchestration; do not create a separate parsing or type-checking pipeline. Do not invoke LLVM when the frontend fails.                                                                                                                                                                 |
| The default output of the [build command](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/main.rs) is `.42`; the [bytecode generator](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/passes/codegen/mod.rs) consumes module IR; the [`Executor`](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/mod.rs) consumes and executes bytecode.                                                                                                                                                            | Branch bytecode and LLVM at the same module IR. LLVM must not infer types from `.42` or implement a bytecode execution interface.                                                                                                                                                                                                                                                                                   |
| [Slot generation](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir_gen.rs) uses `Int(64)` to fill temporary slots; the [IR verifier](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/verify.rs) interprets the current jump according to the flattened instruction index. In the [modulo snapshot](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/tests/snapshots/tests/yaoxiang/01-syntax/basics/modulo_math.snap), the same slot first holds a string and later holds an integer. | A slot number is not a single-assignment value, and the filler type is not proof of a type. Passing `verify_loose` does not mean that arbitrary functions can be translated. The existing [snapshot normalizer](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/normalize.rs) is only for printing; it is not a compiler pass that eliminates stack instructions. |
| [Module IR](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir.rs) already carries the initialization sequence, entry point, source file, FFI bindings, release instructions, and spawn execution plan; the [runtime interface](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/runtime/facade.rs) uses Rust task closures.                                                                                                                                                                                                               | Shared semantics remain defined by the original module. The native backend is responsible only for representation, calling conventions, and emission; Rust closures and the VM's `RuntimeValue` are not the native program's binary interface (ABI).                                                                                                                                                                |

Select the artifact at the L1 orchestration layer, and manage Inkwell, LLVM modules, optimization,
and object files within L4's `backends::llvm`. L2/L3 must not introduce LLVM types, and L4 must not
query the AST or type checker. Do not invent a generic backend trait in advance. The initial scope
excludes JIT compilation, cross-platform cross-compilation, default backend switching, and
performance promises.

## Pre-Work Confirmations

| Decision point               | Recommended approach and cost                                                                                                                                                                                                                                                                                                          | Alternative and boundaries                                                                                                                                                                                                               |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Public-facing entry point    | Explicitly select LLVM in the existing build command, for example `yx build demo.yx --backend llvm` (**proposed syntax; currently unavailable**). Preserve the VM behavior of `yx run` and the default `.42`; return an explicit error when a disabled backend is selected. The cost is maintaining a second artifact format.          | Changing the default directly would avoid implementing an option, but existing scripts would receive a different format and would require a new toolchain. This is a breaking change and is out of scope for this plan.                  |
| Toolchain and first platform | Follow RFC-018 by using Inkwell and initially selecting `x86_64-unknown-linux-gnu`. Enable the optional Cargo feature only on native hosts; pin and validate a compatible combination of Inkwell, the LLVM version it binds, and the system LLVM. The existing Linux CI can be reused, but this does not imply support for other ABIs. | Rolling out multiple targets simultaneously exposes platform differences earlier, but the first failure is difficult to attribute to language translation, the runtime, or the platform ABI. Validate each subsequent target separately. |
| Relationship with P7         | Validate the toolchain first on a determinable subset; defer production control-flow translation until shared types and SSA are available. The cost is that the prototype explicitly rejects some valid programs.                                                                                                                      | Waiting for all of P7 avoids temporary adaptations, but defers linking and release risks until support is expanded. Do not restore the entire type system and SSA within the LLVM backend: that would create a second set of semantics.  |

Maintainers must first confirm the initial scope, CLI contract, and cross-task prerequisites, then
register the work under the RFC-018 tracking item. This does not consume any numbers from the
[RFC-039 work breakdown](../architecture/09-execution-wbs.md). The batch names below describe
dependencies only; they do not indicate approval or completion.

### Review Before Registering the Initial Tasks

Run the following read-only commands from the repository root. The first two identify the actual
compilation branch point and IR verification entry point; the last two confirm the build arguments
and test budget supported by the batch tooling. If the stage table or verifier contract has changed,
update the task prerequisites first; do not copy this page's baseline revision.

```bash
git grep -n -e 'const SINGLE_FILE_STAGES' -e 'const MULTI_FILE_STAGES' -- src/driver/program.rs
git grep -n -e 'pub fn verify_loose' -e 'pub fn verify_ssa' -- src/middle/ir/verify.rs
python scripts/dev/scratch.py build --help
python scripts/dev/testsuite.py plan
```

## Implementation Sequence and Deliverables

**Dependency order**: Toolchain → native sample; after both the native sample and shared SSA are
complete, proceed to production code generation. Thereafter, first establish the lifetimes of native
values and resources, and then add FFI and spawn support. For each batch, the implementer delivers
the artifacts and reproduction steps, and an independent reviewer checks the release criteria.
Differential corpus testing starts with the first executable rather than being deferred until
immediately before release.

### 1. Stabilize the Build Environment and Isolate LLVM Dependencies

- **Implementation**: The build owner selects compatible versions and locks the dependencies. Record
  the host, target triple, LLVM version, system linker driver, and the locations of and methods for
  obtaining the target runtime libraries. Use LLVM's `TargetMachine` to set the module's target
  triple and `DataLayout`; do not derive object layout sizes from host Rust types.
- **Deliverable**: Two reproducible build paths. The path without LLVM builds the default CLI, VM,
  and Wasm Playground; the path with LLVM builds the optional backend. The
  [existing CI](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/.github/workflows/ci.yml)
  uses `--all-features`; those jobs explicitly provision the pinned LLVM, and the feature must not
  be removed merely to make them pass.
- **Release criteria**: A default build succeeds in an environment without LLVM; an environment with
  LLVM can validate the module, generate an object file, link, and run the result. Also verify
  failures for a missing linker and an LLVM major-version mismatch, ensuring that environment errors
  can be distinguished from source program errors. The
  [batch build tool](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/scripts/dev/scratch.py)
  currently builds only the default engine; first register and approve explicit feature support,
  then validate the optional build according to the [measurement procedure](../HOWTO.md), without
  creating a separate build command that bypasses the batch tooling.

### 2. Deliver the First Real Source Program Without Waiting for P7

- **Input**: Have the existing Driver compile a single-file script. Accept only data flow whose
  types can be determined from constants, known function signatures, and straight-line instructions.
  Support `Int`, `Bool`, direct calls, returns, top-level initialization, and the minimal assertion
  entry point needed to observe results. Do not promise general standard library support.
- **Generation**: First use `verify_loose` to rule out structural errors, then check the type
  justification for each instruction in this subset. Declare functions before translating their
  bodies and the module initialization. For scripts, call only the initialization sequence; do not
  look up `main` again by name. Run LLVM module validation, object-file emission, and linking in
  sequence. Deliver the final file only after linking succeeds; a failure must not overwrite the
  last successful artifact.
- **Positive and negative cases**: Have the script pass arguments to an arithmetic function, then
  compare the return value through the existing
  [`std.assert.assert` contract](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/std/assert.rs).
  It should exit normally when the expectation is correct; after deliberately changing the expected
  value, both the VM and native program should report E6005 at the same source line. Resolve the
  assertion symbol through the existing exported binding; do not special-case it in the compiler
  based on the sample filename. Do not temporarily define the source program's function return value
  as the process exit code.
- **Stop conditions**: If the input contains an unknown type, an unproven indirect call, or an
  unsupported reachable instruction, the build must fail explicitly and identify the source; do not
  produce a partial artifact or fall back to the VM. Do not skip code unless its unreachability can
  be proven. A prototype failure represents a capability boundary and does not change whether the
  same program is valid in the VM.
- **Release criteria**: Produce VM, native O0, and native O2 results from the same source. Run the
  native artifact in an environment containing only the target system's base libraries; it must not
  carry LLVM, the compiler, or a bytecode interpreter. Hand-assembling an LLVM module, checking only
  for exit code 0, or saving only a `.ll` file cannot replace this validation.

### 3. Connect the Production Shared IR and Extend Support to Control Flow and Multiple Files

**Prerequisites depend on artifacts, not dates.** Check the implementation against the
[SSA design](../architecture/04-ssa.md) and the P7 work breakdown: the compiler must actually
produce per-value types, distinguish writable storage from single-assignment temporaries, and
represent predecessors and join values; `verify_ssa` must pass on production IR containing branches
and loops. When zero-quantifier parameters or proof fields are involved, also check the
corresponding erasure contract; do not treat all generic artifacts as erased. If any prerequisite is
missing, retain only the scope of batch 2 and do not broaden the support declaration.

1. First construct basic blocks, then translate instructions and complete the predecessor inputs for
   `phi`. Map SSA values directly to LLVM values, and use storage for addressable mutable locals.
   For stack instructions that remain reachable, check stack depth and element types along the
   control-flow path before eliminating them; reject inconsistent predecessors rather than allowing
   invalid IR to enter the optimizer.
2. Declare call targets according to their monomorphized signatures. Use the qualified names, global
   slots, and initialization order provided by the orchestrator. Bin first executes initialization
   and then calls the designated entry point; Script does not implicitly call `main`, even if it
   defines one. Errors during initialization of a dependency module must use that module's file
   identity rather than always being attributed to the entry file.
3. Use the same source to validate both branches, loop back edges, direct generic calls across
   modules, import initialization order, and a script calling `main` explicitly exactly once. Use
   one erroneous input to validate the diagnostic file and line. Once the production path covers the
   prototype, remove prototype-specific adaptations; do not retain two instruction translators.

### 4. Link the Native Runtime, Then Add FFI and Spawn Support

| Delivery slice                   | Implementation boundary                                                                                                                                                                                                                                                                                                                                                                       | Acceptance sample                                                                                                                                                                                                                                                       |
| -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Values, closures, and resources  | Statically link the required runtime through a narrow C ABI. Define the byte length and ownership of strings, container layouts, closure environments, and the party responsible for releasing resources. Consume IR operations such as `Drop`, `RcNew`, and `ArcNew`; do not repeat ownership analysis in the backend. Basis: [ownership design](../../rfc/accepted/009-ownership-model.md). | A closure still reads its captured value after leaving the defining scope; a moved value is not destroyed twice; resources under normal returns, early returns, and `?` propagation are each released exactly once in the prescribed order.                             |
| Foreign function interface (FFI) | Consume bindings and known signatures, distinguishing standard library handlers from external C symbols. Convert arguments and return values according to the target ABI; do not treat Rust enum or closure layouts as C layouts. Basis: [FFI core mechanism](../../rfc/accepted/026-ffi-core-mechanism.md).                                                                                  | Compile a C test library with a real signature using the same target toolchain, then round-trip values between YaoXiang and C. Cover null pointers, string boundaries, and missing symbols; validating only a simple call without a crash is insufficient.              |
| Spawn                            | Consume the `ExecutionPlan` carried by `Spawn` and `SpawnFromList`, and pass task entry points, environments, and dependencies to the scheduler. Sequential code does not start the scheduler. Basis: [runtime architecture](../../rfc/accepted/008-runtime-concurrency-model.md), [spawn semantics](../../rfc/accepted/024-concurrency-model.md).                                            | Dependent tasks consume results in order, conflicting resources are not accessed concurrently, and task failures propagate to the caller. For independent tasks, validate only the permitted outcomes; do not define semantics by one observed thread scheduling order. |

Each slice starts from the IR produced by its producer. If a required layout, type, or release fact
is missing, create work in the layer that owns that fact; never fill the interface with a guessed
layout. At this stage, the runtime ABI is treated as an internal interface, with no compatibility
guarantee for third-party components linked by users.

## Determining Backend Equivalence

The validation owner compares **VM / native O0 /native O2** at the same revision, for the same
target and input. Reuse the three categories of expectations from the
[corpus probe](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/examples/corpus_probe.rs):
normal behavior, compile errors, and runtime errors. Record compile exit status and runtime exit
status separately so that “failed to compile” is not mistakenly counted as “failed to run as
expected.” No supported corpus item may be skipped.

| Error to prevent                                        | Input and verdict                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Integer semantics become LLVM defaults                  | Use function parameters to force runtime calculations: `-7 % 3 == 2`, `7 % -3 == -2`; division by zero reports E6001, adding one to the maximum signed integer reports E6007, and dividing the minimum value by -1 follows the overflow diagnostic path. Do not emit `sdiv` without protection or treat bare `srem` as mathematical modulo. Existing controls: [modulo](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/01-syntax/basics/modulo_math.yx), [division by zero](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/div_zero.yx), [overflow](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/int_overflow.yx). |
| Optimization changes behavior                           | Compare the observable values and error paths of O0 and O2 separately against the VM. When expanding floating-point support, include NaN, signed zero, and mixed numeric operations; do not enable fast-math assumptions that would change these results. Passing the LLVM verifier only establishes structural validity.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Ordering or location errors are masked by normalization | Compare exit codes, output, and the code, file, and line of structured diagnostics; do not compare translated output, machine code, or the text of the complete LLVM IR. The existing probe sorts standard output line by line; use ordered event records or final-state assertions for ordered side effects such as initialization and destruction.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Mistaking “unsupported” for “passing”                   | For every expansion, record the supported corpus, expected success count, expected error count, unsupported features, and their corresponding implementation batches. A backend rejection of a supported item is a regression; do not remove it from the set merely to make the gate green. When the frontend rejects a program, neither build path produces a file.                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |

Follow the snapshot, corpus, and resource-budget rules in the
[equivalence criteria](../architecture/07-equivalence-oracle.md) and
[implementer's guide](../HOWTO.md). Use controlled mutations to prove that critical probes are
effective; for example, replace mathematical modulo with a truncating remainder, in which case the
negative-operand cases must fail. When the native path is added, do not update the VM baseline
merely because the AOT result differs. If the language specification conflicts with the VM, record a
minimal source program and route it through D59; do not have the backend adjudicate language
semantics.

## Release and Rollback

- **Label prototypes, restricted previews, and production support separately.** A prototype proves
  only a single-platform pipeline. A preview must list its supported scope and explicit exclusions
  in the release notes. Before officially supporting a target, reconcile each commitment in RFC-018,
  including standard library dependencies, reflection metadata, and every declared runtime mode;
  undelivered items do not count as complete.
- **Validate each target separately.** After Linux ELF passes, separately validate COFF for Windows
  x64 MSVC and Mach-O for macOS. Compile, link, and run each target on its corresponding system;
  inspect the architecture, dynamic library dependencies, and FFI calling convention. Validate
  `x86_64-pc-windows-msvc` for Windows; record `x86_64-apple-darwin` and `aarch64-apple-darwin` for
  macOS separately. Record compilation time, artifact size, startup time, and runtime time
  separately; make no speedup claims without measured results.
- **Actions on failure.** Roll back unpublished slices at batch granularity; do not release a
  platform that has not passed its gates, and retain the default VM build. A published explicit
  option must continue to produce clear diagnostics and must not silently switch back to bytecode.
  Changing the default artifact, changing the results of an existing successful program, exposing an
  ABI externally, or changing an already promised ABI each require separate review.
- **Handover evidence.** Associate each batch delivery with a commit or PR, publicly reproducible
  source code, toolchain versions, target triple, commands, and expected and actual results. An
  independent validator must rerun the positive and negative cases before support is expanded.
  Approval of the documentation does not constitute approval of the schedule or release.
