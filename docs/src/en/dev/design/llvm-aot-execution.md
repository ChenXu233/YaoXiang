---
title: 'LLVM AOT Backend Integration Execution Plan'
description:
  'For compiler contributors: from a native Linux example to dual-backend equivalence validation,
  with explicit shared IR prerequisites, runtime boundaries, and release criteria.'
---

# LLVM AOT Backend Integration Execution Plan

**First deliverable**: On Linux x86-64, compile a real YaoXiang source program into an ELF
executable. Running it on a comparable system without LLVM or the YaoXiang VM must both produce
correct results and identify the source location when an error occurs. Generating LLVM IR text does
not count as completion.

**Status: Pending review; not scheduled.** The LLVM ahead-of-time (AOT) direction has been accepted
in [RFC-018](../../rfc/draft/018-llvm-aot-compiler.md);
[tracking issue #134](https://github.com/ChenXu233/YaoXiang/issues/134) is the entry point for this
work. This document proposes a delivery sequence and neither registers nor starts implementation
tasks. [RFC-039](../../rfc/accepted/039-compiler-architecture.md) separates backend selection from
compiler refactoring: the prototype need not wait for the entire refactoring, while production code
generation must also not take over P7's SSA overhaul.

## Where to Integrate

The following table lists the facts to recheck before work begins. The source links are pinned to
the same
[Git revision](https://github.com/ChenXu233/YaoXiang/commit/e64139dc3d10fb6e376ac6980a04a2ef2e296432);
they do not prescribe a future directory layout.

| Existing boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Constraint on implementation                                                                                                                                                                                                                                                                                                                                                                                         |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [Driver phase table](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/driver/program.rs): For a single file, monomorphization runs after IR generation; for multiple files, IR is merged first, after which whole-program instantiation requests are handled.                                                                                                                                                                                                                                                                                                                  | Extract the final `ModuleIR` after compilation succeeds and obligations have been discharged. The project follows its existing multi-file orchestration and must not introduce a separate parsing or type-checking pipeline. Do not invoke LLVM when the frontend fails.                                                                                                                                             |
| The default output of the [build command](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/main.rs) is `.42`; the [bytecode generator](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/passes/codegen/mod.rs) consumes module IR; [`Executor`](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/mod.rs) consumes bytecode and executes it.                                                                                                                                      | Branch bytecode and LLVM at the same module IR. LLVM must not infer types from `.42` or implement the bytecode execution interface.                                                                                                                                                                                                                                                                                  |
| [Slot generation](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir_gen.rs) uses `Int(64)` to fill temporary slots; the [IR verifier](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/verify.rs) interprets current jumps by flattened instruction index. In the [modulo snapshot](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/tests/snapshots/tests/yaoxiang/01-syntax/basics/modulo_math.snap), the same slot first stores a string and then an integer. | A slot number is not a single-assignment value, and the padding type is not proof of a type. Passing `verify_loose` does not mean that arbitrary functions can be translated. The existing [snapshot normalizer](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/normalize.rs) is only for printing; it is not a compiler pass that eliminates stack instructions. |
| [Module IR](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir.rs) already carries the initialization sequence, entry point, source file, FFI bindings, release instructions, and spawn execution plan; the [runtime interface](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/runtime/facade.rs) uses Rust task closures.                                                                                                                                                                                        | Shared semantics continue to be determined by the original module. The native backend is responsible only for representation, calling conventions, and emission; neither Rust closures nor the VM's `RuntimeValue` is the native program's binary interface (ABI).                                                                                                                                                   |

Select the output at the L1 orchestration layer, and manage Inkwell, LLVM modules, optimization, and
object files inside L4's `backends::llvm`. L2/L3 introduce no LLVM types; L4 does not query the AST
or type checker. Do not invent a generic backend trait upfront. The first batch excludes JIT,
cross-platform cross-compilation, default-backend switching, and performance promises.

## What to Confirm Before Starting

| Decision point               | Recommended approach and cost                                                                                                                                                                                                                                                                                                      | Alternative and boundaries                                                                                                                                                                                                                                                      |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Public entry point           | Explicitly select LLVM in the existing build command, for example `yx build demo.yx --backend llvm` (**proposed syntax, currently unavailable**). Preserve `yx run`'s VM behavior and the default `.42`; return a clear error when an unenabled backend is selected. The cost is maintaining one additional artifact.              | Changing the default directly could eliminate one option, but existing scripts would receive a different format and require a new toolchain. This is a breaking change, which this plan excludes.                                                                               |
| Toolchain and first platform | Use Inkwell in accordance with RFC-018 and initially select `x86_64-unknown-linux-gnu`. Enable the optional Cargo feature only on native hosts; pin and validate a compatible combination of Inkwell, its LLVM bindings, and the system LLVM. Existing Linux CI can be reused, but that does not establish support for other ABIs. | Rolling out multiple targets at once may expose platform differences earlier, but the first failure is difficult to distinguish between language translation, the runtime, and the platform ABI. Accept subsequent targets one by one.                                          |
| Relationship to P7           | First validate the toolchain on a decidable subset; formal control-flow translation waits for shared types and SSA. The cost is that the prototype explicitly rejects some legal programs.                                                                                                                                         | Waiting until all P7 work is complete avoids temporary adaptations, but defers linking and release risks until scope expansion reveals them. Do not choose to reconstruct the entire type and SSA system inside the LLVM backend: that would produce a second set of semantics. |

Maintainers first confirm the first batch's scope, CLI contract, and cross-task prerequisites, then
register the work under the RFC-018 tracking item. The batch names below describe only dependency
relationships; they do not imply that the batches have been approved or completed.

### Review Before Registering the First Batch of Tasks

Run the following read-only commands from the repository root. The first two locate the actual
compilation branch point and IR verification entry point; the latter two verify the build arguments
and test budget supported by the batch tooling. If the phase table or verification contract has
changed, update the task prerequisites first instead of copying this page's baseline revision.

```bash
git grep -n -e 'const SINGLE_FILE_STAGES' -e 'const MULTI_FILE_STAGES' -- src/driver/program.rs
git grep -n -e 'pub fn verify_loose' -e 'pub fn verify_ssa' -- src/middle/ir/verify.rs
python scripts/dev/scratch.py build --help
python scripts/dev/testsuite.py plan
```

## Implementation Sequence and Deliverables

**Dependency chain**: toolchain → native example; once both the native example and shared SSA are
available, proceed to production code generation. Thereafter, establish the lifetime of native
values and resources first, then integrate FFI and spawn. For each batch, the implementer delivers
the artifacts and reproduction steps, and an independent verifier reviews the sign-off criteria.
Corpus differential testing starts with the first executable and is not deferred until immediately
before release.

### 1. Lock Down the Build Environment and Isolate LLVM Dependencies

- **Implementation**: The build owner selects compatible versions and locks the dependencies. Record
  the host, target triple, LLVM version, system linker driver, and the locations and acquisition
  methods for the target runtime libraries. Use LLVM's `TargetMachine` to set the target triple and
  `DataLayout` for the module; do not derive the object layout from the sizes of host Rust types.
- **Deliverable**: Two reproducible build paths. The path without LLVM builds the default CLI, VM,
  and Wasm Playground; the path with LLVM builds the optional backend. The
  [existing CI](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/.github/workflows/ci.yml)
  uses `--all-features`; these jobs explicitly provision the pinned LLVM rather than removing the
  feature to make the build pass.
- **Sign-off**: An environment without LLVM can complete the default build; an environment with LLVM
  can validate the module, emit an object file, link, and run. Also test the two failures—a missing
  linker and an LLVM major-version mismatch—and distinguish environment errors from source program
  errors. The
  [batch build tool](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/scripts/dev/scratch.py)
  currently builds only the default engine; first register and approve explicit feature support,
  then validate the optional build according to the [measurement procedure](../HOWTO.md), and do not
  create another build command that bypasses the batch tool.

### 2. Deliver the First Real Source Program Without Waiting for P7

- **Input**: Have the existing Driver compile a single-file script. Accept only data flow whose
  types can be determined from constants, known function signatures, and straight-line instructions.
  Support `Int`, `Bool`, direct calls, returns, top-level initialization, and the minimal assertion
  entry point needed to observe results. Do not promise general standard library support.
- **Generation**: First use `verify_loose` to rule out structural errors, then check the type
  justification for this subset instruction by instruction. Declare functions first, then translate
  function bodies and module initialization. For scripts, call only the initialization sequence; do
  not look up `main` again by name. Run LLVM module validation, object-file emission, and linking in
  that order. Deliver the final file only after linking succeeds; a failure must not overwrite the
  last successful artifact.
- **Positive and negative examples**: Have the script pass an argument to an arithmetic function,
  then compare the return value through the existing
  [`std.assert.assert` contract](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/std/assert.rs).
  Exit normally when the expected result is correct; when the expected result is deliberately made
  incorrect, both the VM and the native program report E6005 at the same source line. Resolve the
  assertion symbol through the existing export binding; do not special-case the compiler by the
  sample file name. Do not temporarily define a source program's function return value as the
  process exit code.
- **Stop conditions**: If the input contains an unknown type, an unproven indirect call, or an
  unsupported reachable instruction, the build must fail explicitly and identify the source. Do not
  generate a partial artifact or fall back to the VM. Do not skip a code region unless its
  unreachability can be proved. A prototype failure is a capability boundary and does not change
  whether the same program is valid on the VM.
- **Sign-off**: Produce three results from the same source: VM, native O0, and native O2. Run the
  native artifact in an environment containing only the target system's base libraries, without
  LLVM, the compiler, or a bytecode interpreter. Hand-assembled LLVM modules, checking only for exit
  code 0, or saving only `.ll` cannot substitute for this validation.

### 3. Integrate Production Shared IR and Extend to Control Flow and Multi-File Programs

**Prerequisites depend on artifacts, not dates.** Check against the
[SSA design](../architecture/03-ir-and-criteria.md) and the P7 work table: the compiler genuinely emits
per-value types, distinguishes writable storage from single-assignment temporaries, and represents
predecessor and join values; `verify_ssa` passes on production IR containing branches and loops.
When parameters or proof fields involve a zero quantifier, also check the corresponding erasure
contract; do not treat all generic-origin artifacts as erased. If any condition is missing, retain
only Batch 2 and do not broaden the support claims.

1. First create basic blocks, then translate instructions and complete the predecessor inputs for
   `phi`. Map SSA values directly to LLVM values, and use storage for addressable mutable locals.
   For still-reachable stack instructions, check stack depth and element types along the control
   flow before eliminating them; reject inconsistencies across predecessors and do not allow invalid
   IR to reach the optimizer.
2. Declare call targets using the post-monomorphization signature. The project uses the qualified
   name, global slot, and initialization order provided by the orchestrator. Bin first performs
   initialization and then invokes the designated entry point; Script does not implicitly invoke
   `main`, even if it defines one. Errors during initialization of a dependency module use that
   module's file identity, rather than always being attributed to the entry file.
3. Use the same source to validate both branches, a loop back edge, a direct cross-module generic
   call, import initialization order, and exactly one explicit invocation of `main` by a script. Use
   one erroneous input to verify the diagnostic file and line. After the production path covers the
   prototype, remove prototype-specific adaptations; do not retain two sets of instruction
   translation.

### 4. Link the Native Runtime, Then Integrate FFI and Spawn

| Delivery slice                   | Implementation boundary                                                                                                                                                                                                                                                                                                                                 | Acceptance example                                                                                                                                                                                                                                                                    |
| -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Values, closures, and resources  | Statically link the required runtime through a narrow C ABI. Define the byte length and ownership of strings, container layout, closure environment, and releaser. Consume IR operations such as `Drop`, `RcNew`, and `ArcNew`; do not redo ownership analysis in the backend. Based on: [ownership design](../../rfc/accepted/009-ownership-model.md). | A closure can still read its captured value after leaving its defining scope; a moved value is not destroyed twice; resources from a normal return, an early return, and `?` propagation are each released exactly once in the agreed order.                                          |
| Foreign Function Interface (FFI) | Consume bindings and established signatures, distinguishing standard library handlers from external C symbols. Convert arguments and return values according to the target ABI; do not treat the layout of a Rust enum or closure as the C layout. Based on: [FFI core mechanism](../../rfc/accepted/026-ffi-core-mechanism.md).                        | Compile a C test library with a real signature using the same target toolchain; pass values back and forth between YaoXiang and C. Cover null pointers, string boundaries, and missing symbols; merely checking that a simple call does not crash is not enough.                      |
| Spawn                            | Consume the `ExecutionPlan` carried by `Spawn` and `SpawnFromList`, and pass the task entry point, environment, and dependencies to the scheduler. Sequential code does not start the scheduler. Based on: [runtime architecture](../../rfc/accepted/008-runtime-concurrency-model.md), [spawn semantics](../../rfc/accepted/024-concurrency-model.md). | Tasks with dependencies consume results in order; conflicting resources are not accessed concurrently; task failures propagate to the caller. For tasks without dependencies, verify only the permitted results; do not define one observed thread scheduling order as the semantics. |

Start each slice from producer-generated IR. If a required layout, type, or release fact is missing,
first open work in the layer that owns that fact; never fill in the interface with a guessed layout.
Treat the runtime ABI as an internal interface at this stage, and make no promise of compatibility
with third-party components that users link themselves.

## How to Establish Equivalence Between the Two Backends

The validation lead compares **VM / native O0 / native O2** at the same revision, for the same
target and input. Reuse the three categories of expected outcomes from the
[corpus probe](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/examples/corpus_probe.rs):
normal behavior, compile errors, and runtime errors. Record compile exit status and run exit status
separately, so that “failed to compile” is not miscounted as “failed at runtime as expected”. Do not
skip any supported corpus.

| Error to guard against                                      | Input and determination                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ----------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Integer semantics become LLVM defaults                      | Use function arguments to force runtime computation: `-7 % 3 == 2`, `7 % -3 == -2`; division by zero reports E6001, adding one to the maximum signed integer reports E6007, and dividing the minimum signed value by -1 follows the overflow diagnostic path. Do not emit `sdiv` without protection or treat a bare `srem` as mathematical modulo. Existing comparisons: [modulo](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/01-syntax/basics/modulo_math.yx), [division by zero](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/div_zero.yx), [overflow](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/int_overflow.yx). |
| Optimization changes behavior                               | Compare the observable values and error paths of O0 and O2 separately against the VM. When expanding floating-point coverage, add NaN, signed zero, and mixed numeric operations; do not enable fast-math assumptions that change these outcomes. Passing the LLVM verifier establishes only structural validity.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| Sequential or positional errors are masked by normalization | Compare exit codes, output, and the code, file, and line of structured diagnostics; do not compare translations, machine code, or the text of an entire LLVM IR. The existing probe sorts standard output line by line; use ordered event records or final-state assertions for ordered side effects such as initialization and destruction.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Mistaking “unsupported” for “passed”                        | On each scope expansion, record the supported corpus, expected-success count, expected-error count, unsupported features, and the corresponding implementation batch for each. A backend rejection of an already supported item is a regression; the item must not be removed from the set merely to turn the gate green. If the frontend rejects a program, neither build path produces a file.                                                                                                                                                                                                                                                                                                                                                                                                                                               |

Continue to follow the snapshot, corpus, and resource-budget rules in the
[equivalence criteria](../architecture/03-ir-and-criteria.md) and the
[implementer's handbook](../HOWTO.md). Use controlled mutation to prove that critical probes are
effective—for example, replace mathematical modulo with a truncated remainder; the negative-operand
case must fail. When adding the native path, do not update the VM baseline merely because the AOT
result differs. If the language specification conflicts with the VM, record a minimal source program
and route it for semantic correction; do not let the backend adjudicate language semantics on its
own.

## Release and Rollback

- **Mark prototypes, limited previews, and formal support separately.** A prototype proves only the
  single-platform path. A preview lists its supported scope and explicit exclusions in the release
  notes. Before formally supporting a target, check every commitment in RFC-018 item by item,
  including standard library dependencies, reflection metadata, and the runtime modes claimed as
  supported; an undelivered item does not count as complete.
- **Accept each target separately.** After Linux ELF passes, separately validate COFF for Windows
  x64 MSVC and Mach-O for macOS. On each corresponding system, actually compile, link, and run;
  inspect architecture, dynamic library dependencies, and FFI calling conventions. Validate
  `x86_64-pc-windows-msvc` for Windows; record `x86_64-apple-darwin` and `aarch64-apple-darwin` for
  macOS separately. Record compilation time, artifact size, startup time, and execution time
  separately; make no speedup claims without measured values.
- **Actions on failure.** Roll back an unreleased slice by batch; do not release a platform that has
  not passed the gate, and retain the default VM build. A released explicit option must continue to
  produce clear diagnostics and must not silently switch back to bytecode. Review separately any
  change to the default artifact, the results of existing successful programs, a newly public ABI,
  or a promised ABI.
- **Handover evidence.** Associate each batch delivery with a commit or PR, publicly reproducible
  source, toolchain versions, target triple, commands, and expected/actual results. An independent
  verifier reruns the positive and negative examples before support is expanded. Passing
  documentation review does not approve scheduling or release.
