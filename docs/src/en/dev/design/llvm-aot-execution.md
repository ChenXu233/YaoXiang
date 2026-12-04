---
title: 'LLVM AOT Backend Integration Execution Plan'
description:
  'For compiler contributors: from a native Linux sample to dual-backend equivalence acceptance,
  with shared IR prerequisites, runtime boundaries, and release criteria.'
---

# LLVM AOT Backend Integration Execution Plan

**First deliverable**: On Linux x86-64, compile a real YaoXiang source program into an ELF
executable. Run it on a comparable system without LLVM or the YaoXiang VM, where it must both
compute the correct result and identify the source location when an error occurs. Producing an LLVM
IR text file alone does not count as completion.

**Status: Pending review; not scheduled.** [RFC-018](../../rfc/draft/018-llvm-aot-compiler.md) has
accepted the direction of ahead-of-time (AOT) compilation;
[tracking issue #134](https://github.com/ChenXu233/YaoXiang/issues/134) is the entry point for this
work. This document proposes a delivery order but does not register or start implementation tasks.
[RFC-039](../../rfc/accepted/039-compiler-architecture.md) separates backend selection from the
compiler refactoring: a prototype does not need to wait for the entire refactoring, but production
code generation must not take over the P7 SSA overhaul.

## Integration Point

The following table lists the facts that must be revalidated before implementation begins. Source
links are pinned to the same
[Git revision](https://github.com/ChenXu233/YaoXiang/commit/e64139dc3d10fb6e376ac6980a04a2ef2e296432);
they do not impose any future directory layout.

| Existing boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Implementation constraint                                                                                                                                                                                                                                                                                                                                                                                                 |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [Driver phase table](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/driver/program.rs): single-file programs are monomorphized after IR generation; multi-file programs first merge their IR, then process whole-program instantiation requests.                                                                                                                                                                                                                                                                                                                      | Obtain the final `ModuleIR` after compilation succeeds and all obligations have been discharged. Use the project's existing multi-file orchestration rather than introducing a separate parsing or type-checking pipeline. Do not invoke LLVM when the frontend fails.                                                                                                                                                    |
| The default output of the [build command](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/main.rs) is `.42`; the [bytecode generator](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/passes/codegen/mod.rs) consumes module IR; the [`Executor`](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/mod.rs) consumes bytecode and executes it.                                                                                                                           | Split bytecode and LLVM at the same module IR. LLVM must not infer types from `.42` or implement the bytecode execution interface.                                                                                                                                                                                                                                                                                        |
| [Slot generation](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir_gen.rs) uses `Int(64)` to fill temporary slots; the [IR verifier](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/verify.rs) interprets current jumps by flattened instruction index. The [modulo snapshot](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/tests/snapshots/tests/yaoxiang/01-syntax/basics/modulo_math.snap) stores a string and then an integer in the same slot. | A slot number is not a single-assignment value, and a filler type is not proof of a type. Passing `verify_loose` does not mean that arbitrary functions can be translated. The existing [snapshot normalizer](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/normalize.rs) is used only for printing and is not a compilation pass that eliminates stack instructions. |
| The [module IR](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir.rs) already carries initialization sequences, entry points, source files, FFI bindings, release instructions, and spawn execution plans; the [runtime interface](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/runtime/facade.rs) uses Rust task closures.                                                                                                                                                                             | Shared semantics remain determined by the original module. The native backend is responsible only for representation, calling conventions, and emission; neither Rust closures nor the VM's `RuntimeValue` are native binary interfaces (ABIs).                                                                                                                                                                           |

Choose the output artifact in the L1 orchestration layer, and manage Inkwell, LLVM modules,
optimization, and object files within L4's `backends::llvm`. L2/L3 must not introduce LLVM types,
and L4 must not inspect the AST or type checker. Do not prematurely invent a generic backend trait.
The initial batch excludes JIT compilation, cross-platform cross-compilation, switching the default
backend, and performance promises.

## What to Confirm Before Starting

| Decision point               | Recommended approach and cost                                                                                                                                                                                                                                                                                                       | Alternative approach and limits                                                                                                                                                                                                                                                                   |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| User-facing entry point      | Explicitly select LLVM in the existing build command, for example `yx build demo.yx --backend llvm` (**proposed syntax; currently unavailable**). Preserve the VM behavior of `yx run` and the default `.42`; return a clear error when an unenabled backend is selected. The cost is maintaining an additional artifact format.    | Changing the default directly would avoid writing an option, but existing scripts would receive a different format and require a new toolchain. This is a breaking change and is outside the scope of this plan.                                                                                  |
| Toolchain and first platform | Adopt Inkwell as specified by RFC-018 and initially target `x86_64-unknown-linux-gnu`. Enable the optional Cargo feature only on native hosts; pin and verify a compatible combination of Inkwell, its LLVM bindings, and the system LLVM. The existing Linux CI can be reused, but that does not establish support for other ABIs. | Expanding to multiple targets simultaneously can expose platform differences earlier, but the first error will be difficult to attribute to language translation, the runtime, or the platform ABI. Validate additional targets incrementally.                                                    |
| Relationship to P7           | Validate the toolchain on a decidable subset first; production control-flow translation waits for the shared type system and SSA. The cost is that the prototype explicitly rejects some legal programs.                                                                                                                            | Waiting until all P7 work is complete avoids temporary adaptations, but postpones discovery of linking and release risks until the supported scope expands. Do not independently restore the entire type system and SSA in the LLVM backend, because that would create a second set of semantics. |

Maintainers must first confirm the initial batch scope, CLI contract, and cross-task prerequisites,
and then register the work under the RFC-018 tracking item. The batch names below describe
dependency relationships only; they do not imply that the work has been approved or completed.

### Review Before Registering the Initial Tasks

Run the following read-only commands from the repository root. The first two identify the actual
compilation branch point and IR verification entry points; the last two confirm the build arguments
and test budget supported by the batch tooling. If the phase table or verification contract has
changed, update the task prerequisites first rather than copying this page's baseline revision.

```bash
git grep -n -e 'const SINGLE_FILE_STAGES' -e 'const MULTI_FILE_STAGES' -- src/driver/program.rs
git grep -n -e 'pub fn verify_loose' -e 'pub fn verify_ssa' -- src/middle/ir/verify.rs
python scripts/dev/scratch.py build --help
python scripts/dev/testsuite.py plan
```

## Implementation Order and Deliverables

**Dependencies**: Toolchain → native sample; after both the native sample and shared SSA are ready,
proceed to production code generation. Then establish the lifetimes of native values and resources
before integrating FFI and spawn. For each batch, the implementer delivers the artifacts and
reproduction steps, and an independent verifier reviews the exit criteria. Begin corpus differential
testing with the first executable rather than postponing it until immediately before release.

### 1. Stabilize the Build Environment and Isolate LLVM Dependencies

- **Implementation**: The build lead selects compatible versions and locks the dependencies. Record
  the host, target triple, LLVM version, system linker driver, and the locations and acquisition
  methods for the target runtime libraries. Use LLVM's `TargetMachine` to set the module's target
  triple and `DataLayout`. Do not derive object layout from the sizes of host Rust types.
- **Deliverable**: Two reproducible build pipelines. The LLVM-free pipeline builds the default CLI,
  VM, and Wasm Playground; the LLVM-enabled pipeline builds the optional backend. The
  [existing CI](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/.github/workflows/ci.yml)
  uses `--all-features`; those jobs explicitly provision the pinned LLVM and must not remove the
  feature merely to make the build pass.
- **Exit criteria**: The default build succeeds in an environment without LLVM; the LLVM-enabled
  environment can validate modules, emit object files, link, and run. Also exercise the failure
  modes for a missing linker and an LLVM major-version mismatch, and determine whether each failure
  is an environment error or a source-program error. The
  [batch build tool](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/scripts/dev/scratch.py)
  currently builds only the default engine; first register and approve explicit feature support,
  then validate the optional build according to the [measurement procedure](../HOWTO.md). Do not
  introduce a separate build command that bypasses the batch tooling.

### 2. Deliver the First Real Source Program Without Waiting for P7

- **Input**: Have the existing Driver compile a single-file script. Accept only data flow whose
  types can be determined from constants, known function signatures, and straight-line instructions.
  Support `Int`, `Bool`, direct calls, returns, top-level initialization, and the minimal assertion
  entry point needed to observe results. Do not promise general standard-library support.
- **Generation**: First use `verify_loose` to rule out structural errors, then check the type
  justification for each instruction against this subset. Declare functions before translating
  function bodies and module initialization. For a script, invoke only the initialization sequence;
  do not subsequently look up `main` by name. Perform LLVM module validation, object-file emission,
  and linking in that order. Deliver the final file only after linking succeeds; a failure must not
  overwrite the last successful artifact.
- **Positive and negative examples**: Have the script pass arguments to an arithmetic function, then
  compare the return value through the existing
  [`std.assert.assert` contract](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/std/assert.rs).
  It exits normally when the expected value is correct. When the expectation is deliberately made
  incorrect, both the VM and the native program report E6005 at the same source line. Resolve
  assertion symbols through the existing exported bindings; do not special-case the compiler based
  on the sample filename. Do not temporarily define a source program's function return value as the
  process exit code.
- **Stop conditions**: If the input contains undetermined types, an unverified indirect call, or an
  unsupported reachable instruction, the build must fail explicitly and identify the source. It must
  not produce a partial artifact or fall back to the VM. Do not skip code whose unreachability
  cannot be proven. A prototype failure defines a capability boundary and does not change whether
  the same program is valid in the VM.
- **Exit criteria**: Produce three results from the same source: VM, native O0, and native O2. Run
  the native artifact in an environment containing only the target platform's base libraries,
  without LLVM, the compiler, or a bytecode interpreter. Manually assembling an LLVM module,
  checking only for exit code 0, or merely retaining the `.ll` file cannot replace this validation.

### 3. Integrate the Production Shared IR and Extend Support to Control Flow and Multiple Files

**Judge prerequisites by artifacts, not dates.** Validate against the
[SSA design](../architecture/04-ssa.md) and the P7 implementation table: the compiler must actually
emit per-value types, distinguish writable storage from single-assignment temporaries, and represent
predecessors and join values; `verify_ssa` must pass on production IR containing branches and loops.
Where parameters quantified as zero or proof fields are involved, also validate the corresponding
erasure contract; do not treat all generic originals as erased. If any condition is missing, retain
only Batch 2 and do not broaden the supported claims.

1. Build the basic blocks first, then translate the instructions and supply the predecessor inputs
   for `phi`. Map SSA values directly to LLVM values, and use storage for addressable mutable
   locals. For stack instructions that remain reachable, verify stack depth and element types along
   control flow before eliminating them. Reject inconsistent predecessors rather than allowing
   invalid IR to reach the optimizer.
2. Declare call targets using their post-monomorphization signatures. The project uses the qualified
   names, global slots, and initialization order supplied by the orchestrator. Bin executes
   initialization first and then invokes the designated entry point; Script does not implicitly
   invoke `main`, even if it defines one. An error encountered during initialization of a dependent
   module uses that module's file identity rather than always being attributed to the entry file.
3. Use the same source to validate both branches, loop back-edges, direct generic calls across
   modules, import initialization order, and exactly one explicit invocation of `main` in a script.
   Use one erroneous input to validate the diagnostic file and line. Once the production path
   supersedes the prototype, remove the prototype-specific adaptations; do not retain two sets of
   instruction-translation logic.

### 4. Link the Native Runtime, Then Integrate FFI and Spawn

| Delivery slice                   | Implementation boundary                                                                                                                                                                                                                                                                                                                                    | Acceptance example                                                                                                                                                                                                                                                               |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Values, closures, and resources  | Statically link the required runtime through a narrow C ABI. Define string byte lengths and ownership, container layouts, closure environments, and responsible releasers. Consume IR operations such as `Drop`, `RcNew`, and `ArcNew`; do not redo ownership analysis in the backend. See: [Ownership Design](../../rfc/accepted/009-ownership-model.md). | A closure can still read captured values after leaving its defining scope; a moved value is not destroyed twice; normal return, early return, and `?` propagation each release resources exactly once in the prescribed order.                                                   |
| Foreign Function Interface (FFI) | Consume bindings and established signatures, distinguishing standard-library handlers from external C symbols. Convert parameters and return values according to the target ABI; do not treat Rust enum or closure layouts as C layouts. See: [FFI Core Mechanism](../../rfc/accepted/026-ffi-core-mechanism.md).                                          | Compile a C test library with a real signature using the same target toolchain, then round-trip a value between YaoXiang and C. Cover null pointers, string boundaries, and missing symbols; merely checking that a simple call does not crash is insufficient.                  |
| Spawn                            | Consume the `ExecutionPlan` carried by `Spawn` and `SpawnFromList`, and pass the task entry point, environment, and dependencies to the scheduler. Sequential code does not start the scheduler. See: [Runtime Architecture](../../rfc/accepted/008-runtime-concurrency-model.md), [Spawn Semantics](../../rfc/accepted/024-concurrency-model.md).         | Dependent tasks consume results in order, conflicting resources are not accessed concurrently, and task failures propagate to the caller. For tasks without dependencies, validate only the permitted outcomes; do not define semantics by one observed thread-scheduling order. |

Each slice starts with IR generated by the producer. If a required layout, type, or release fact is
missing, first create work at the layer that owns that fact; do not fill in the interface with a
guessed layout. The runtime ABI is an internal interface at this stage, with no promise of
compatibility for third-party code that users link themselves.

## How to Establish Backend Equivalence

The validation lead compares **VM / native O0 / native O2** on the same revision, target, and input.
Reuse the three expected-outcome categories from the
[corpus probe](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/examples/corpus_probe.rs):
normal behavior, compile errors, and runtime errors. Record compile exit status and run exit status
separately so that “failed to compile” is not misclassified as “failed at runtime as expected.” Do
not skip any supported corpus.

| Error to prevent                                            | Input and criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Integer semantics become LLVM defaults                      | Use function parameters to force runtime computation: `-7 % 3 == 2`, `7 % -3 == -2`; division by zero reports E6001, incrementing the maximum signed integer reports E6007, and dividing the minimum value by -1 follows the overflow diagnostic path. Do not emit `sdiv` without guards or treat bare `srem` as mathematical modulo. Existing comparisons: [Modulo](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/01-syntax/basics/modulo_math.yx), [Division by Zero](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/div_zero.yx), [Overflow](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/int_overflow.yx). |
| Optimization changes behavior                               | Compare the observable values and error paths of O0 and O2 separately against the VM. When expanding floating-point coverage, include NaN, signed zero, and mixed numeric operations; do not enable fast-math assumptions that would alter these results. Passing the LLVM verifier only establishes structural validity.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| Sequential or positional errors are masked by normalization | Compare exit codes, output, and the code, file, and line of structured diagnostics; do not compare translations, machine code, or the text of the entire LLVM IR. The existing probe sorts standard output line by line; use ordered event records or final-state assertions for ordered side effects such as initialization and destruction.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Mistaking “unsupported” for “passed”                        | For every scope expansion, record the supported corpus, expected-success count, expected-error count, unsupported features, and the corresponding implementation batch. A backend rejection of an already-supported item is a regression; do not remove the item from the set merely to make the gate green. If the frontend rejects a program, neither build path produces a file.                                                                                                                                                                                                                                                                                                                                                                                                                                               |

Continue to follow the snapshot, corpus, and resource-budget rules in the
[Equivalence Oracle](../architecture/07-equivalence-oracle.md) and
[Implementer's Manual](../HOWTO.md). Use controlled mutation to prove that key probes are effective;
for example, replacing mathematical modulo with truncated remainder must turn the negative-operand
cases red. When adding the native path, do not update the VM baseline merely because the AOT result
differs. If the language specification conflicts with the VM, record a minimal source program and
route it through D59; the backend must not adjudicate language semantics.

## Release and Rollback

- **Label prototypes, limited previews, and official support separately.** A prototype proves only a
  single-platform path. A preview's release notes list its supported scope and explicit rejections.
  Before officially supporting a target, reconcile each RFC-018 commitment item by item, including
  standard-library dependencies, reflection metadata, and runtime modes declared as supported;
  undelivered items do not count as complete.
- **Validate each target separately.** After Linux ELF passes, separately validate COFF for Windows
  x64 MSVC and Mach-O for macOS. On the corresponding system, actually compile, link, and run each
  target; check the architecture, dynamic-library dependencies, and FFI calling convention. Validate
  `x86_64-pc-windows-msvc` for Windows; record `x86_64-apple-darwin` and `aarch64-apple-darwin`
  separately for macOS. Record compilation time, artifact size, startup time, and execution time
  separately; make no speedup claims without measured values.
- **Actions on failure.** Roll back an unreleased slice by batch; do not release a platform that has
  not passed the gate, and retain the default VM build. A published explicit option must continue to
  produce clear diagnostics and must not silently switch back to bytecode. Changing the default
  artifact, changing the result of an existing successful program, publicly exposing an ABI, or
  changing a promised ABI each requires separate review.
- **Handoff evidence.** Each delivery links to a commit or PR and includes publicly reproducible
  source code, toolchain versions, the target triple, commands, and expected and actual results.
  Expand the supported scope only after an independent verifier reruns the positive and negative
  examples. Approval of the documentation does not approve scheduling or release.
