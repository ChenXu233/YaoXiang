---
title: 'LLVM AOT Backend Integration Execution Plan'
description:
  'For compiler contributors: from a native Linux example to dual-backend equivalence acceptance,
  clarify shared IR prerequisites, runtime boundaries, and release conditions.'
---

# LLVM AOT Backend Integration Execution Plan

**First deliverable**: On Linux x86-64, compile a real YaoXiang source program into an ELF
executable. Run it on a comparable system without LLVM and the YaoXiang VM, where it must both
compute the correct result and identify the source location when an error occurs. Producing an LLVM
IR text file does not count as completion.

**Status: Batch 3 is underway (value evidence, the `Phi`-free CFG subset, and the multi-file project
entry point), while Batches 4.1 (the first runtime ABI, plus `String` equality/ordering), 4.2 (`Int`
bitwise operations and checked shifts), and 4.4 (module-level globals), 4.5 (`Float` scalars), 4.6
(console output and `string.len`), 5.1 (non-capturing closures), S6.2a (the non-empty env generated
by currying), S3.1 (reference-counted reclamation of closure environments), S3.2 (the first slice of
dynamic `String` ownership), S3.3 (reclamation of local slots), S3.4 (reclamation of closure env
fields and consumption of `Drop(Global)`), S3.5 (`Phi` single-use incoming transfers), S4.1 (the
first `Vec` container slice: literals, indexed reads/writes, `length`, element ownership, and E6003
out-of-bounds), S4.2 (the first `Dict` container slice: literals, key lookup/writes,
contains/`length`, E6008 missing-key, `String` key/value ownership, and aliasing), S4.3 (the first
`Tuple` container slice: literals, constant indices, and field ownership), and S4.4 (`Vec`/`Tuple`
content equality: same-typed `Vec`, same-shaped `Tuple`, `String` contents, and `Float` elements
matching VM bitwise equality), S4.5 (the first `Struct` container slice: constructor calls, 1–4
scalar fields, field reads/writes, parameter/return/`Phi`, and handle ownership) have been merged,
but release acceptance is incomplete. ** RFC-018 accepted the direction of LLVM ahead-of-time
compilation (AOT) and registered the build-artifact contract in Appendix B;
[tracking issue #134](https://github.com/ChenXu233/YaoXiang/issues/134) is the entry point for this
work. [RFC-039](../../rfc/accepted/039-compiler-architecture.md) separates backend selection from
the compiler refactoring: the prototype does not need to wait for the entire refactoring, and
production code generation must not take over the shared IR's SSA producer.

## Kanban

A checked box means that the deliverable has been merged and can be inspected; an unchecked box
means that work has not started or the release conditions have not been met. Status records only
facts that can be parsed from the repository: implementation commit short IDs, test names, and file
paths. The acceptance criteria for each batch are described below and are not repeated here.

### Construction Order

- [x] **Batch 1: Stabilize the build environment and isolate LLVM dependencies** (`c7dcf603`,
      `abeaca98`)——The optional Cargo feature `llvm` and its combination with Inkwell 0.11.0 have
      been merged; the CI composite action `.github/actions/setup-llvm/action.yml` installs and
      points to a locked LLVM toolchain and sets `LLVM_SYS_231_PREFIX` and
      `LLVM_SYS_231_STRICT_VERSIONING`; the `check-no-llvm` job verifies that the default path does
      not depend on LLVM and that native requests do not fall back to bytecode; the batch build tool
      `scripts/dev/scratch.py` has a `build` mode that supports `--features llvm`. A missing linker
      has an independent test case (`test_native_missing_linker_preserves_output`); an LLVM
      major-version mismatch is rejected at build time by `LLVM_SYS_231_STRICT_VERSIONING`.
- [x] **Batch 2: Deliver the first real source program** (`c7dcf603`)——The AOT-0/AOT-1 prototypes
      have been merged (`src/backends/llvm/`): `yx build --emit exe` takes the native path, while
      `--emit bytecode` takes the bytecode path; a bare `build` still generates `.42` by default.
      Acceptance criteria are in `tests/integration/native_aot.rs`. The prototype is limited to a
      single-file, straight-line scalar subset, and release acceptance is incomplete.
- [ ] **Batch 3: Connect the production shared IR and expand to control flow and multiple
      files**——3.1/3.2/3.3/3.4 have been closed (`151eaf3f`, `56e9da77`, `850841b2`, `3d389358`,
      `9a86e1d2`, `2f633910`, `1e27af37`, `e2501c3d`): Linux builds have been restored, and the AOT
      entry point has been connected to `verify_ssa`; single-file branches and loops without `Phi`
      have been emitted (break/continue, nested if/else, nested while, `Local` inside loops, and
      cross-block `Value` all produce the same results as the VM); the multi-file project entry
      point and file identity have been implemented (B-i: library API project entry point, CLI
      single-entry file); the rejection boundary for `Phi` and multi-predecessor `Local` joins has
      been closed by Batch 3.5 as emission (see “Supported Set and Rejection Boundaries”). The
      twenty-entry minimum equivalence ledger has an executable gate (machine-readable ledger +
      checker + CI job; see “Equivalence Ledger (Minimum Set, Twenty Entries)”). Acceptance criteria
      are in `tests/integration/native_aot.rs` and `src/backends/llvm/tests/analysis.rs`.
- [x] **Batch 3.5: `Phi` and `Local` join mapping** (`17882acb`, `5e26ea2b`)——Join values requiring
      `Phi` have changed from capability rejection to emission: `Phi` is pre-created at the
      beginning of a block, and incoming values are registered by predecessor block label; `Local`
      allocas are uniformly hoisted to the entry block, so multiple-predecessor writes followed by a
      join read are no longer rejected; `5e26ea2b` narrows an explicitly unknown incoming value to
      dispatch based on observability—dead joins are allowed (`undef` is unobservable), while live
      merged values are rejected with a source location (see “Supported Set and Rejection
      Boundaries”); the ledger entries phi-boundary / local-merge-boundary are now supported (see
      “Supported Set and Rejection Boundaries” and “Equivalence Ledger (Minimum Set, Twenty
      Entries)”). Acceptance criteria are in `tests/integration/native_aot.rs` and
      `src/backends/llvm/tests/analysis.rs`.
- [ ] **Batch 4: Link the native runtime, then add FFI and concurrency**——4.1 has been closed: the
      first runtime ABI, plus `String` equality/ordering (see “Runtime ABI Conventions (First
      Version)”); acceptance criteria `test_native_string_equality_matches_vm`,
      `test_native_string_ordering_matches_vm`, `test_native_string_phi_merge_compares_by_content`;
      4.2 has been closed: `Int` bitwise operations and checked shifts (an out-of-range shift
      reports E6007 at the same source location as the VM, does not silently wrap, and has the
      acceptance criterion `test_native_shift_out_of_range_matches_vm_diagnostic`); right-shift
      semantics follow the signed definition: `>>` lowers to `Sar` (emits `ashr`), while `Shr` is
      normalized to a logical right shift (emits `lshr`; the frontend does not currently produce it,
      acceptance criterion `test_native_shr_instruction_uses_logical_shift`); 4.4 has been closed:
      module-level `Int`/`Bool`/`String` globals (declaration, module-init writes, and reads/writes
      within functions all use the same type rules, acceptance criteria
      `test_native_global_scalars_match_vm` and `test_native_project_global_mutation_matches_vm`);
      4.5 has been closed: `Float` scalars (four arithmetic operations/`Neg`/floor modulo/six
      comparisons/locals/parameters/returns/`Phi`, with mixed-type operations rejected with a
      location, acceptance criteria `test_native_float_arithmetic_matches_vm`,
      `test_native_float_nan_and_infinity_match_vm`,
      `test_native_float_mixed_int_operands_are_rejected`); 4.6 has been closed:
      `std.io.print`/`println` (single `Int`/`Bool`/`String` argument) and `std.string.len`
      (code-point count), with stdout matching the VM byte for byte, acceptance criteria
      `test_native_println_stdout_matches_vm`, `test_native_string_len_matches_vm`; the same batch
      also fixed C-string materialization of string constants (embedded-NUL truncation), replacing
      it with a raw byte array, acceptance criteria `test_native_embedded_nul_stdout_matches_vm`,
      `test_native_embedded_nul_comparison_matches_vm`); 5.1 has been closed (Stage One of S6):
      non-capturing closures `{fnptr, envptr}` + the closure ABI with a hidden env parameter +
      indirect calls through `CallDyn`, acceptance criterion
      `test_native_non_capturing_closure_matches_vm`.
- [x] **S6.2a: Non-empty env generated by currying (AOT-6.1)**——`MakeClosure` copies the `env`
      operand by value into a **heap environment** (a `malloc` wrapper in the runtime,
      `__yx_rt_env_alloc`), the closure layer lays out the frame prefix `0..env.len()`, and IR
      parameters start at `env.len()`; `LoadUpvalue` reads fields using the same layout. The layout
      is derived from the existing type facts of the operands at the creation point
      (`Int`/`Bool`/`Float`/`String`), and all creation sites for the same closure target must agree
      bit for bit; `StoreUpvalue`/`CloseUpvalue` are rejected with a location (the curry environment
      is read-only), while spawn capture continues to use the existing rejection path (S9).
      Acceptance criteria `test_native_curry_env_matches_vm`,
      `test_native_expression_lambda_load_upvalue_matches_vm`; backend unit-test criteria
      `test_native_curry_env_layout_is_recorded`,
      `test_native_store_upvalue_is_rejected_with_position`,
      `test_native_closure_env_layout_mismatch_is_rejected`,
      `test_native_closure_env_function_value_is_rejected`. **Environment reclamation is continued
      by S3.1** (see
      「Closure Environment (Curry)」). Containers begin with S4.1 (the first `Vec` slice), and S4.4
      adds `Vec`/`Tuple` equality; resources, FFI, and concurrency have not started.

- [x] **S3.1: Reference-counted reclamation of closure environments**——A runtime object header
      (refcount/kind/size/destructor slot) and `__yx_rt_retain`/`__yx_rt_release`;
      `__yx_rt_env_alloc` now allocates with a header and returns the payload pointer; on the AOT
      side, R1 creation adopts the reference, R2 copies retain it, R3 returns transfer it, and R4
      `Drop(Value)` releases and removes it; `Drop(Local)` is not part of this slice (local-slot
      references only leak and are never released early); borrowed operands used by `Drop`/`Ret` are
      rejected with a location; `YX_RC_TRACE=1` is solely for test diagnostics (zero output when
      unset). Acceptance criteria `test_native_curry_env_is_freed_when_closure_dies`,
      `test_native_curry_env_copy_keeps_environment_alive`,
      `test_native_curry_env_passed_as_argument_is_not_freed_by_callee`,
      `test_native_closure_phi_edge_retain_is_released_exactly_once`,
      `test_native_rc_trace_is_silent_without_env_var`; backend unit-test criteria
      `test_native_drop_of_argument_operand_is_rejected`,
      `test_native_drop_of_constant_operand_is_rejected`,
      `test_native_ret_of_borrowed_closure_argument_is_rejected`,
      `test_native_ret_of_borrowed_closure_local_is_rejected`,
      `test_native_ret_of_owning_closure_value_is_accepted`; ledger entry `curry-env-release`.

- [x] **S3.2: First slice of dynamic `String` ownership**——`String + String` (the real concatenation
      path is `Instruction::Add`) emits the runtime function `__yx_rt_str_concat`: every
      concatenation performs a new allocation with an object header. Literals have the same 32-byte
      object header in the read-only section, and their count is an immortal sentinel
      (`retain`/`release` short-circuit **before any write**, so literals are never released). Copy
      points retain individually: `Move`/`Load`/`Store`, `Phi` incoming values, `LoadUpvalue`, and
      `String` environment fields of `MakeClosure`; a borrowed operand used by `Ret` is **copied**
      (RFC-009's Dup table: `String` is `Arc<str>`, which differs from the transfer/rejection rules
      for closure values); `Drop(Value)` releases. Other holders have independent release points:
      local slots (`Drop(Local)` in S3.3) and closure environment fields (the environment destructor
      in S3.4); the consumption path for `Drop(Global)` is implemented in S3.4, but lowering has no
      producer for it, so reclamation of global slots remains unsettled. Acceptance criteria
      `test_native_string_concat_matches_vm`, `test_native_string_concat_of_parameters_matches_vm`,
      `test_native_string_concat_return_of_borrowed_parameter_matches_vm`,
      `test_native_string_concat_is_freed_exactly_once`,
      `test_native_string_concat_copy_and_borrowed_return_survive_release`;
      `test_native_string_concat_empty_operand_is_a_new_allocation` uses the expression form +
      `YX_RC_TRACE` to pin down that 「concat always allocates anew」 (an empty operand also does
      not alias the operand pointer). Ledger entry `string-ownership`.

- [x] **S3.3: Reclamation of local slots (`Drop(Local)` slot semantics)**——After #614, L3's release
      facts converged on a single source: every local slot has exactly one `Drop(Local)`, the
      boundary is the exit from the variable's scope (a for-loop iteration variable is reclaimed at
      the end of that iteration), and the same slot is never read after the Drop. L4 no longer
      performs 「exit-block / named / no-later-use-in-block」 filtering: every `Drop(Local)` is a
      release point, and the emission layer performs 「read slot value → `__yx_rt_release` → write
      zero to the slot」 for slots with an object header (String / closure values), while scalar
      slots are naturally no-ops. L4 retains only three upstream contract assertions: the frame
      prefix is not released, a slot has only one Drop, and the slot is not read after the Drop.
      Acceptance criteria: integration tests
      `test_native_string_concat_local_slot_is_released_exactly_once`,
      `test_native_curry_env_local_slot_is_released_exactly_once`,
      `test_native_local_slot_released_at_scope_exit_after_all_reads`,
      `test_native_string_literal_local_slot_is_not_zeroed`,
      `test_native_local_slot_in_loop_body_is_released_each_iteration`; seven backend unit tests
      (full release + duplicate Drop / read-before-Drop / parameter-slot rejection + non-exit /
      unnamed / Int accepted); ledger entry `local-slot-release`.

  **Batch 4 prerequisites (blocking, registered 2026-11-28)**:

  - [ ] The result type at a call site has not entered L3 (issue
        [#593](https://github.com/ChenXu233/YaoXiang/issues/593))——Blocks std/`println` and string
        comparison from participating in comparisons; downstream S3/S4/S5.
  - [ ] Closure instantiation types have not converged (issue
        [#590](https://github.com/ChenXu233/YaoXiang/issues/590))——Blocks closures/Fn values;
        downstream S6.
  - [ ] SSA temporary-value release facts are missing (issue
        [#591](https://github.com/ChenXu233/YaoXiang/issues/591))——Blocks ownership/`Drop`/RC,
        string ownership, and containers; downstream S3/S7.

- [x] **S3.4: Reclamation of closure environment fields and consumption of `Drop(Global)`**——A
      closure environment's `String` fields are references held by the environment object: the
      creation point retains them (starting in S3.2), and when the environment's count reaches zero,
      the **environment destructor** releases each field exactly once. The destructor is generated
      by the emission layer according to the environment layout—it releases only `String` fields;
      `Int`/`Bool`/`Float` fields do not participate in reference counting, and the destructor does
      not touch them—and is registered in the object header's destructor slot through
      `__yx_rt_env_alloc`'s second argument. `__yx_rt_release` invokes it only **when the ENV count
      reaches zero, before poisoning and freeing**: the destructor must read the fields in the
      payload, whereas poisoning would overwrite them with `0xDD`. A layout without `String` fields
      registers a null destructor, and the runtime entry does nothing for null;
      `__yx_rt_release(NULL)` and the null envptr of a non-capturing closure likewise do nothing.
      The destructor is cached by closure target, emitted only once per target, and has internal
      linkage; retain semantics at environment creation sites for `String` fields and at
      `LoadUpvalue` remain unchanged (a value read out is a new holder, while the field remains
      owned by the environment).

      This slice also changes the emission layer's handling of `Drop(Global)` from a silent no-op to consumption: a global slot with an object header performs 「read slot value → `__yx_rt_release` → write zero to the slot」, while scalar globals are no-ops. Writing zero turns 「reading a released global slot」 into a deterministic empty value (`String` is the empty string), with the same
      form as `Drop(Local)` (S3.3).

      **Zero producer sites**: lowering does not currently produce `Drop(Global)` (S3.3's release facts cover only
      `Drop(Local)`); this slice adds no producer and does not fabricate reachability—this consumption path is driven directly by synthetic IR acceptance criteria.
      **Global-slot reclamation therefore remains unsupported**: release facts for temporary values in module init are missing
      (issue [#591](https://github.com/ChenXu233/YaoXiang/issues/591)); owned strings created during init have only the retain at the write point and no corresponding `Drop(Value)`. Merely adding emission consumption of
      `Drop(Global)` cannot make the global-slot path satisfy `alloc == free`. The global-slot reclamation claim
      will be registered only after init release facts are implemented; this slice claims only that 「the `Drop(Global)` form is consumed correctly」.

      Acceptance criteria: integration `test_native_string_concat_in_closure_env_is_freed_exactly_once`
      (alloc == free == 2, live == 0, O0/O2),
      `test_native_curry_env_string_field_is_released_with_environment`,
      `test_native_closure_env_with_two_string_fields_is_released_exactly_once`,
      `test_native_closure_env_scalar_fields_are_not_released` (String and Int mixed,
      with the destructor touching only String fields),
      `test_native_curry_env_without_string_fields_is_not_released_extra`,
      `test_native_closure_env_copy_releases_fields_with_last_reference` (synthetic IR:
      fields are released with the final environment reference); synthetic IR acceptance criteria for `Drop(Global)`
      are `test_native_global_string_drop_is_released_and_zeroed` (reading the slot after zeroing yields the empty string) and
      `test_native_global_scalar_drop_is_no_op` (`Int`/`Bool` global Drops do not overwrite
      the slot; `Float` globals are outside the global boundary and are covered by the same type determination). Ledger entry
      `env-field-release`; `Drop(Global)` does not add a ledger entry—without a producer, registration would become
      an overclaim.

- [x] **S3.5: `Phi` single-use incoming transfer**——For a `String`-typed SSA value whose only use is
      a particular `Phi` incoming value, whose definition is within that predecessor block, whose
      predecessor block has only one successor, and whose edge is unconditional (`Jmp` points to the
      successor's first block, or falls through into the next block by layout), when the `Phi` is in
      that successor, the emission layer skips the R2 edge retain and directly transfers the
      reference held by the value to `Phi`; all other incoming values retain the original
      edge-retain semantics. The fact is computed by `FunctionAnalysis.phi_transfers` from the
      actual block graph and value table (whole-function use counts, definition blocks, block-level
      successors, and terminator instructions), and the emission layer only consumes this fact
      rather than duplicating a guard in two places. Before the fix, forms such as
      `pick(true, "a" + "b", "c" + "d")` produced alloc=2/free=1/live=1; acceptance criteria
      `test_native_string_concat_phi_single_use_true_arm_is_released_exactly_once`,
      `test_native_string_concat_phi_single_use_false_arm_is_released_exactly_once`,
      `test_native_string_concat_phi_single_use_computed_arms_is_released_exactly_once` assert
      alloc=2/free=2/live=0 under O0/O2; backend unit-test criteria cover positive cases (`Jmp` and
      fall-through edges) and four negative cases (the same value has another use, the definition is
      outside the predecessor block, the predecessor has multiple successors, and a `Closure`
      incoming value), and additionally pin down that 「the conditional branch target and
      fall-through edge are in the same block, leaving only one successor after block-level
      successor deduplication」 must not transfer. `Closure` is not included in this slice; the
      remaining phi-only boundary is described under 「Coverage Boundaries」. Ledger entry
      `string-ownership`.

- [x] **S4.1: First `Vec` container slice**——`Vec(T)` (T = `Int`/`Bool`/`Float`/`String`)
      list-literal construction (constant length), indexed reads/writes, `.length`, reference
      counting and aliasing, `String` element ownership, and E6003 out-of-bounds diagnostics. Type
      layer: the LLVM form of `ScalarType::Vec(element)` is a `ptr` handle (`owns_heap_object` is
      true, and its ownership semantics are the same as `String`: Shared); it can be used as a
      parameter, return value, and `Phi` merge value; nested `Vec`, `Dict`/`Set`/ struct elements,
      closure elements, container globals, and container closure envs are rejected with a location
      in the analysis layer. Emission layer: `AllocArray` accepts only constant lengths (list
      literals) and allocates a growable `Vec` (state block `data`/`len`/`cap`/`elem_size` plus a
      zero-initialized data area with capacity for at least 4 elements); `StoreIndex` follows the
      write-path check—`idx == len` is an append (at least 2× growth, `len += 1`, matching the VM's
      append), and negative indices or `idx > len` report E6003; when overwriting an existing slot,
      a `String` element first retains the new value and then releases the old value; `LoadIndex`
      follows the read-path check, and `String` elements are divided into owned/borrowed reads
      according to whether the value table has type evidence (see “Runtime ABI Conventions”);
      `StringLength` reads the state block's `len` for `Vec`; `Drop(Value/Local)`, R2 copies, and R3
      returns account for the container handle (a moved local slot receives one additional release
      at scope exit); `phi_transfers` includes a `Vec` single-use incoming value in the transfer.
      Runtime: the object header adds a container kind, `__yx_rt_vec_alloc`/`__yx_rt_vec_data`/
      `__yx_rt_vec_len`/`__yx_rt_vec_read_check`/`__yx_rt_vec_write_check`, and the container
      destructor for `Vec(String)`. Acceptance criteria
      `test_native_vec_int_literal_index_and_length_matches_vm`,
      `test_native_vec_bool_float_literal_matches_vm`,
      `test_native_vec_append_at_length_matches_vm`,
      `test_native_vec_repeated_append_grows_and_matches_vm`,
      `test_native_vec_append_through_parameter_alias_matches_vm`,
      `test_native_vec_alias_copy_releases_with_last_reference`,
      `test_native_vec_string_elements_are_released_exactly_once`,
      `test_native_vec_string_append_is_released_exactly_once`,
      `test_native_vec_borrowed_element_read_is_not_leaked`,
      `test_native_vec_string_element_returned_is_owned_exactly_once`,
      `test_native_vec_phi_single_use_transfer_releases_exactly_once`,
      `test_native_vec_index_out_of_bounds_matches_vm_diagnostic`,
      `test_native_vec_store_index_out_of_bounds_matches_vm_diagnostic`,
      `test_native_vec_store_index_beyond_length_is_rejected_with_location`,
      `test_native_vec_nested_container_is_rejected_with_location`,
      `test_native_vec_closure_env_is_rejected_with_location`,
      `test_native_std_list_push_matches_vm`, `test_native_container_global_is_rejected`; backend
      unit-test criteria cover the accepted scalar element set, `fn_signature`, ownership semantics,
      element boundaries (nested/`Dict`/`Set`/struct/ closure), container globals, container envs,
      non-constant lengths, the `String` path of `StringLength`, heterogeneous element writes,
      `Drop` of a borrowed index result, and load type and release facts for named slots. Ledger
      entry `vec-container`. Containers cover only **function-local** values; `Set`/`Range`, Struct
      as a container element, iteration/`contains`/nested containers, run-time-length construction,
      `std.list` library functions, container globals, and container closure envs are left for later
      slices.

- [x] **S4.2: First `Dict` container slice**——`Dict(K, V)` (K = `Int`/`Bool`/`String`, V =
      `Int`/`Bool`/`Float`/`String`) literal construction, reads/writes by key (insertion/update,
      with last-wins behavior for duplicate keys), `contains` (key-membership determination),
      `.length` (entry count), E6008 missing-key diagnostics, reference counting and aliasing, and
      `String` key/value ownership. Type layer: the LLVM form of `ScalarType::Dict` is a `ptr`
      handle (`owns_heap_object` is true, and its ownership semantics are the same as
      `String`/`Vec`: Shared), and it can be used as a parameter, return value, and `Phi` merge
      value; nested `Dict`, `Set`/struct, `Float` key, container global, and container closure env
      forms are rejected with a location in the analysis layer. `ContainerScalar` generalizes S4.1's
      `VecElement` into
      「the scalar set for container slots」, and the key/value positions of `Dict` share this list
      (the absence of `Float` from keys is a positional constraint, not a separate list). Emission
      layer: `NewDict` uses `__yx_rt_dict_alloc` + pairwise `__yx_rt_dict_insert` (an empty
      dictionary performs zero pair insertions); `LoadIndex` performs key lookup, and a missing key
      writes E6008 + the location of the current instruction at runtime; `StoreIndex` inserts or
      updates; `Contains` opens only the key-membership determination for `Dict`; `StringLength`
      reads the entry count for `Dict`; `Drop(Value/Local)`, R2 copies, R3 returns, and `Phi`
      single-use transfers account for the container handle. Keys/values are placed in stack slots
      **preallocated in the entry block** before calling runtime entries (one slot each for keys and
      values; even same-typed keys and values do not share one), and loop indices do not dynamically
      allocate an alloca on each iteration. `String` keys/values first retain the new value →
      overwrite → release the old value, and the entry area is released entry by entry by the
      container destructor when the count reaches zero. Runtime: the object header adds a `Dict`
      kind, the state block `data`/`len`/`cap`/`key_kind`/`value_kind`, linear
      lookup/insertion/update, `__yx_rt_dict_get`/`__yx_rt_dict_insert`/`__yx_rt_dict_contains`/
      `__yx_rt_dict_len`, and `__yx_rt_dict_destroy`. Acceptance criteria
      `test_native_dict_string_key_read_update_insert_matches_vm`,
      `test_native_dict_bool_float_values_match_vm`,
      `test_native_dict_contains_true_and_false_matches_vm`,
      `test_native_dict_duplicate_key_last_wins_matches_vm`,
      `test_native_dict_missing_key_matches_vm_diagnostic`,
      `test_native_dict_alias_copy_releases_with_last_reference`,
      `test_native_dict_string_values_are_released_exactly_once`,
      `test_native_dict_phi_transfer_releases_exactly_once`, plus synthetic IR tests
      `test_native_dict_int_key_ir_module_matches_expected_behavior`,
      `test_native_dict_empty_literal_ir_module_length_and_membership`,
      `test_native_dict_empty_literal_missing_key_reports_e6008`,
      `test_native_dict_owned_string_key_is_released_exactly_once`,
      `test_native_dict_float_key_ir_is_rejected_with_location`,
      `test_native_dict_nested_value_is_rejected_with_location`,
      `test_native_dict_global_is_rejected_with_location`,
      `test_native_dict_closure_env_is_rejected_with_location`,
      `test_native_std_dict_function_is_rejected_with_location`,
      `test_native_dict_length_field_is_frontend_rejected_like_vm`; backend unit-test criteria cover
      the accepted key/value sets, ownership semantics, `fn_signature`, `Dict`'s
      `LoadIndex`/`StoreIndex`/`Contains`/`StringLength`, type facts for empty dictionaries and
      named slots, borrowed index results, implicit-exit release, and located rejection of
      nested/`Float` keys/heterogeneous key-value pairs/globals/envs. Ledger entry `dict-container`.

      **Boundary**: In source code, dictionary-literal keys may only be string literals, and `{}` is an empty block rather than an empty dictionary
      (SPEC syntax §1.6.4, Plan B). `d.length` and `std.dict` currently have no AOT producers
      ——Int/Bool keys, empty dictionaries, entry-count reads, and ownership of owned `String` keys are driven directly by synthetic IR
      acceptance criteria through the emission layer; `d.length` field access is rejected by the frontend with E1053 (the VM and native
      build use the same diagnostic). `Set`/`Range`, iteration, nested containers (including Struct as a
      dictionary key/value), container globals, and container closure envs are left for later slices.

- [x] **S4.3: First `Tuple` container slice**——`Tuple` (1–4 `Int`/`Bool`/`Float`/`String` fields)
      literal construction, compile-time constant indices, parameters/returns/`Phi`, reference
      counting and aliasing, and `String` field ownership. Type layer: the LLVM form of
      `ScalarType::Tuple(TupleShape)` is a `ptr` handle (`owns_heap_object` is true, Shared
      ownership); `TupleShape` is the field shape shared by the analysis and emission layers, and
      field types do not have a separate list. Emission layer: `NewTuple` uses
      `__yx_rt_tuple_alloc` + field-by-field writes (`String` fields are retained); `LoadIndex`
      accepts only compile-time constant indices and performs a typed GEP according to the shape;
      `Drop(Value/Local)`, R2/R3, and `Phi` single-use transfers account for the handle; the runtime
      object header adds a `Tuple` kind, and the destructor releases `String` fields according to
      the shape before freeing. Acceptance criteria `test_native_tuple_arities_and_alias_match_vm`,
      `test_native_tuple_string_fields_are_released_exactly_once`,
      `test_native_tuple_parameter_and_return_match_vm`,
      `test_native_tuple_nested_field_is_rejected_with_location`,
      `test_native_tuple_global_is_rejected_with_location`; backend unit-test criteria cover
      shape/ownership/`fn_signature`, and located rejection of nested fields and constant
      out-of-bounds indices. Ledger entry `tuple-container`. Boundaries: run-time indices, nested
      Tuple, `Struct`/`Set`/`Dict` fields, and Tuple globals/closure envs are left for later slices;
      out-of-bounds source indices are rejected by the frontend with E1041.

- [x] **S4.4: `Vec`/`Tuple` content equality**——`Eq`/`Ne` for same-typed `Vec(T)` (T =
      `Int`/`Bool`/`Float`/ `String`) and same-shaped `Tuple` (1–4 fields of the same type). Type
      layer: equality is accepted only when both sides have exactly the same type (element
      types/field shapes agree bit for bit), and heterogeneous combinations are rejected with a
      location; `Dict` equality is not in the supported set (the VM reports an E6007 type mismatch
      at runtime for `Dict==Dict` of the same type), and container ordering comparisons
      (`<`/`<=`/`>`/`>=`) remain outside the supported set. Emission layer: `Vec` uses the runtime
      function `__yx_rt_vec_eq(ptr lhs, ptr rhs, i64 elem_kind)` (compare handles first, then
      lengths, and finally compare element by element according to element kind; `String` by content
      and `Float` by the VM deep_eq bit pattern); `Tuple` compares field by field according to the
      shape, short-circuiting when the handles are identical and requiring all fields to be equal
      for different handles; `String` fields are compared by content, while `Float` fields are
      `bitcast i64` and compared bitwise. Equality is read-only: it does not retain/release or
      allocate. Acceptance criteria `test_native_vec_equality_matches_vm`,
      `test_native_vec_equality_string_elements_are_released_exactly_once`,
      `test_native_tuple_equality_matches_vm`,
      `test_native_tuple_equality_string_fields_are_released_exactly_once`,
      `test_native_dict_equality_is_rejected_with_location`; backend unit-test criteria cover
      acceptance of `Vec`/`Tuple` equality and located rejection of `Dict` equality. Ledger entry
      `container-equality`. Boundaries: nested containers, container globals/closure envs,
      iteration, `Set`/`Range`, and Struct equality remain for later slices.

- [x] **S4.5: First `Struct` container slice**——Construction calls, field reads/writes,
      parameters/returns/`Phi`, and handle reference counting and aliasing for a `Struct` in the
      same module (1–4 data fields, restricted to `Int`/`Bool`/`Float`). Type layer: the LLVM form
      of `ScalarType::Struct(StructShape)` is a `ptr` handle (`owns_heap_object` is true, Shared
      ownership), and the field shape reuses `TupleShape`'s fixed-length field representation;
      `TypeRef("Point")` in a function signature is resolved to Struct using the module's type
      declaration table, and explicit unknown field reads in the value table are completed by the
      instruction form. Emission layer: constructors are synthesized in shared code by
      `lower::constructor`, pre-generated by the analysis layer, and emitted as ordinary internal
      functions; `CreateStruct` uses `__yx_rt_struct_alloc` + field-by-field writes;
      `LoadField`/`StoreField` perform typed GEPs according to the shape; local slots/returns/`Phi`
      account for Shared handles, and a constructor return is a transfer (no additional retain and
      no implicit exit release). Acceptance criteria
      `test_native_struct_construction_and_field_write_match_vm`,
      `test_native_struct_parameter_return_and_phi_match_vm`,
      `test_native_struct_alias_releases_with_last_reference`,
      `test_native_struct_string_field_is_rejected_with_location`,
      `test_native_struct_global_is_rejected`,
      `test_native_struct_equality_is_rejected_with_location`,
      `test_native_struct_nested_field_is_rejected_with_location`,
      `test_native_struct_as_vec_element_is_rejected_with_location`,
      `test_native_struct_closure_env_is_rejected_with_location`; backend unit-test criteria cover
      acceptance/rejection of field shapes. Ledger entry `struct-container`. Boundaries: `String`
      fields, method fields, generic Structs, nested Structs, Struct as a Vec/Dict/Tuple element,
      Struct globals/closure envs, run-time field indexing, and Struct equality/ordering comparisons
      remain for later slices.

### Platform Acceptance

- [ ] **Linux ELF (`x86_64-unknown-linux-gnu`)**——The prototype can produce an ELF (`TARGET_TRIPLE`
      in `src/backends/llvm/mod.rs`); production support has not been released, and the release
      gates have not been reconciled item by item against RFC-018.
- [ ] **Windows x64 MSVC COFF (`x86_64-pc-windows-msvc`)**——Not started; the optional feature
      currently covers only Linux x86-64.
- [ ] **macOS Mach-O (`x86_64-apple-darwin` and `aarch64-apple-darwin`)**——Not started.

### Prerequisites

- [x] **IR value contract (the shared IR's SSA producer)** (`b503138b`, `ba482c8d`, `bdda6d53`,
      `aeb4cbea`)——The producer now constructs SSA: it inserts `Phi` at the beginning of join blocks
      according to dominance frontiers, renames according to dominance relations, and records the
      true definition block in `ValueInfo.defining_block`; `verify_ssa` covers uniqueness of
      `Operand::Value` definitions, dominance of uses by their definitions, consistency of
      `defining_block`, and `Phi` input types; the gate `scripts/ci/check-ir-verifier.sh` runs
      `verify_loose`, `verify_ssa` over production corpora, and negative self-tests.
- [x] **SSA shape synchronization** (`151eaf3f`)——The IR's value shapes have converged (`Operand`
      variants consolidated + `Instruction::Phi` introduced): `Operand` in `src/middle/ir/ir.rs` now
      has only the Const, Value, Local, Arg, and Global variants; `src/backends/llvm/analysis.rs`
      and `src/backends/llvm/codegen.rs` no longer reference `Operand::Temp`, and the AOT entry
      point calls `verify_ssa`. Batch 3's prerequisites were empirically satisfied in the Linux+LLVM
      18.1.3 channel.
- [x] **Linux + LLVM 18.1 verification channel** (`c7dcf603`, `abeaca98`)——Merged in the same batch
      as Batch 1: CI pins the LLVM 18.1 toolchain, isolates the no-LLVM channel, and provides the
      batch-tree build switch `--features llvm`.

## Where It Connects

The following table records the facts to recheck when work starts. Source links are fixed to the
same
[Git revision](https://github.com/ChenXu233/YaoXiang/commit/e64139dc3d10fb6e376ac6980a04a2ef2e296432);
they are not requirements for a future directory layout.

| Existing boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Constraint on construction                                                                                                                                                                                                                                                                                                                                                                                                |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [Driver phase table](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/driver/program.rs): a single file is monomorphized after IR generation; multiple files are merged into IR first, after which whole-program instantiation requests are handled.                                                                                                                                                                                                                                                                                                                                  | Obtain the final `ModuleIR` after compilation succeeds and obligations are settled. Projects use the existing multi-file orchestration and do not start a separate parsing or type-checking pipeline. LLVM is not called when frontend processing fails.                                                                                                                                                                  |
| The default output of the [build command](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/main.rs) is `.42`; the [bytecode generator](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/passes/codegen/mod.rs) consumes module IR; [`Executor`](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/mod.rs) consumes bytecode and executes it.                                                                                                                                             | Let bytecode and LLVM diverge at the same module IR. LLVM does not infer types from `.42`, and it does not implement the bytecode execution interface.                                                                                                                                                                                                                                                                    |
| [Slot generation](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir_gen.rs) fills temporary slots with `Int(64)`; the [IR verifier](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/verify.rs) interprets the current jump by flattened instruction index. In the [modulo snapshot](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/tests/snapshots/tests/yaoxiang/01-syntax/basics/modulo_math.snap), the same slot first holds a string and later holds an integer. | A slot number is not a single-assignment value, and a placeholder type is not type proof. Passing `verify_loose` does not mean that arbitrary functions can be translated. The existing [snapshot normalizer](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/normalize.rs) is used only for printing and is not a compilation pass that eliminates stack instructions. |
| [Module IR](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir.rs) already carries initialization sequences, the entry point, source files, FFI bindings, release instructions, and a concurrency execution plan; the [runtime interface](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/runtime/facade.rs) uses Rust task closures.                                                                                                                                                                                     | Shared semantics continue to be determined by the original module. The native backend is responsible only for representation, calling conventions, and emission; Rust closures and the VM's `RuntimeValue` are not the native program's binary interface (ABI).                                                                                                                                                           |

It is recommended to select the artifact at the L1 orchestration layer and manage Inkwell, LLVM
modules, optimization, and object files within L4's `backends::llvm`. L2/L3 do not introduce LLVM
types; L4 does not inspect the AST or type checker. Do not invent a generic backend trait in
advance. The first batch does not include JIT compilation, cross-compilation, switching the default
output of a bare `build`, or performance promises.

## What to Confirm Before Starting

| Decision point                | Recommended approach and cost                                                                                                                                                                                                                                                                                                            | Alternative approach and boundaries                                                                                                                                                                                                                                                                            |
| ----------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Toolchain and first platform  | Follow RFC-018 by adopting Inkwell and initially selecting `x86_64-unknown-linux-gnu`. Enable the optional Cargo feature only on native hosts; pin and verify a compatible combination of Inkwell, its LLVM bindings, and the system LLVM. Existing Linux CI can be reused, but that does not justify announcing support for other ABIs. | Rolling out multiple targets simultaneously can expose platform differences earlier, but the first error is then difficult to distinguish as coming from language translation, the runtime, or the platform ABI. Accept each target afterward.                                                                 |
| Relationship to the shared IR | First validate the toolchain on a decidable subset; formal control-flow translation waits for shared types and SSA. The cost is that the prototype explicitly rejects some valid programs.                                                                                                                                               | Waiting for the entire shared IR refactoring before starting avoids temporary adaptations, but postpones linking and release risk until the supported surface expands. Do not choose to restore the entire type system and SSA independently in the LLVM backend: that would create a second set of semantics. |

Subsequent batches continue to be registered and accepted according to their dependencies, without
treating the AOT-0/AOT-1 native subset as the full RFC capability.

### Build Artifact Contract

RFC-018 Appendix B registers the terminal state of build artifacts. `--emit exe` enters the
prototype's native path, while `--emit bytecode` explicitly generates `.42`; a bare `build`
continues to default to `.42` until the release gates are met. `--backend llvm` is not used as a
long-term user interface.

| Command form                         | Behavior after the default switch                                                                     |
| ------------------------------------ | ----------------------------------------------------------------------------------------------------- |
| `yx build demo.yx`                   | Generates a host-native executable; when `-o` is omitted, the output uses the same name as the input. |
| `yx build demo.yx --emit exe`        | Explicitly generates a host-native executable.                                                        |
| `yx build demo.yx --emit bytecode`   | Generates `.42`; when `-o` is omitted, the input extension is replaced with `.42`.                    |
| `yx run demo.yx` or `yx run demo.42` | Retains the existing VM behavior; bytecode continues to be identified by its content magic number.    |

The native path's `--opt-level` currently accepts only `O0` and `O2`: the default `O0` preserves
existing behavior, while `O2` runs LLVM `default<O2>`. This option is effective only with
`--emit exe`; combining it with `--emit bytecode` produces an explicit error and is not silently
ignored. `O1`/`O3`/`Auto` belong to the complete optimization-level system in
[RFC-031](../../rfc/draft/031-optimization-levels.md), are not implemented, and are not accepted by
the CLI.

Migration takes place in two steps:

1. The first batch implements `--emit exe` and `--emit bytecode`, while a bare `build` temporarily
   retains `.42` as the default. Tests, benchmarks, and documentation in the repository that require
   bytecode switch to explicit `--emit bytecode`; VM and AOT benchmarks use independent artifact
   declarations and data sequences.
2. After the native backend reaches the release gates for the target platform, a bare `build`
   defaults to `exe`. When an engine without LLVM receives a native-build request, it reports an
   explicit error and does not fall back to bytecode. After the default switch, an old command that
   does not explicitly specify `--emit` and uses a `.42` suffix for `-o` reports an error and asks
   the user to add `--emit bytecode`; it does not generate a native file named `.42`.

The default artifact and the engine's default Cargo feature are accepted separately. After the
default switch, official release engines must provide LLVM; development builds without LLVM can
still use the VM and explicit bytecode builds.

### Review Before Implementation and Expansion

Run the following read-only commands from the repository root. The first two identify the actual
compilation divergence point and IR verification entry point; the last two check the build arguments
and test budget supported by the batch tool. If the phase table or verification contract has
changed, update the task prerequisites first rather than copying this page's baseline revision
verbatim.

    git grep -n -e 'const SINGLE_FILE_STAGES' -e 'const MULTI_FILE_STAGES' -- src/driver/program.rs
    git grep -n -e 'pub fn verify_loose' -e 'pub fn verify_ssa' -- src/middle/ir/verify.rs
    python scripts/dev/scratch.py build --help
    python scripts/dev/testsuite.py plan

## Productionization Path: Close the Value Contract First, Then Deliver Batches

Productionization means that, within the declared supported set, the native artifact and the VM have
equivalent observable behavior (values, diagnostic codes/files/lines, ordering, and resource
lifetimes); builds are reproducible on the declared targets; and unsupported forms are explicitly
rejected without producing an artifact. Acceptance is based on contracts and gates, not on whether
“a batch can run.”

Productionization depends on four invariants:

- **Sufficient representation**: The IR can express constructs accepted by the frontend.
- **Deterministic semantics**: Each operand's definition point, type, and storage location are
  uniquely determined by the contract; consumers do not infer them independently.
- **Faithful execution**: The native artifact and the VM are observably equivalent within the
  supported set.
- **Verifiable evidence**: Every layer boundary has executable acceptance criteria, and production
  claims include red/green evidence and a supported-set ledger.

The second invariant, the value contract, has closed on the producer side (`b503138b`, `ba482c8d`,
`bdda6d53`, `aeb4cbea`; closure is described under “Phases and Dependencies,” Phase 0): the producer
inserts `Phi` at the beginning of join blocks according to dominance frontiers and renames according
to dominance relations; `ValueInfo.defining_block` records the true definition block; the
`verify_ssa` definition-uniqueness criterion is attached to `Operand::Value`, and it also covers
dominance of uses by their definitions, consistency of `defining_block`, and `Phi` input types; the
gate `scripts/ci/check-ir-verifier.sh` runs `verify_loose`, `verify_ssa` over production corpora,
and negative self-tests.

There are three remaining gaps, each pointing to a later phase:

- **Incomplete type coverage on the lowering side**: Of 9586 values in production corpora, 2403 have
  explicitly unknown types (25.1%; recorded in `b503138b`); the unknowns are concentrated in call,
  field, index, and container-construction forms; completion of type evidence belongs to Phase 1.
- **Undefined values can only be materialized as explicit unknown `Load Void`**: Both the
  whole-function zero-definition case and partially undefined predecessors are materialized as an
  entry-block `Load Void` (with explicitly unknown type) by the producer. This is semantically
  equivalent, but type evidence is missing; it belongs to Phase 1.
- **`translator` has no `Const` source**: `OperandResolver::to_reg` accepts only slot-like operands
  (`Local` / `Arg` / `Value`), so a `Move` source cannot be `Operand::Const`. The producer therefore
  does not inline constants into SSA values—constants remain in IR as `Operand::Const` and are
  consumed separately by the native backend; evidence for the native path consuming constants
  belongs to Phase 1. AOT must not reconstruct SSA or types in the L4 backend (see “What to Confirm
  Before Starting”), so these three gaps are addressed in their respective layers rather than by
  creating another set of semantics in the native backend.

### Phases and Dependencies

| Phase                                                                         | Content                                                                                                       | Entry condition                                    | Release evidence                                                                                                                                                                |
| ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0 Value contract (**closed**: `b503138b`, `ba482c8d`, `bdda6d53`, `aeb4cbea`) | SSA construction, verifier completion, baseline regeneration (see the following section)                      | Completion of the shared IR's SSA shape transition | `verify_ssa` is fully green over production corpora; snapshots and corpus baselines are changed in the same commit and manually reviewed; VM and `.42` behavior does not change |
| 1 AOT core                                                                    | Value/type evidence, CFG and `Phi` mapping, multiple files and entry identity, equivalence ledger (Batch 3)   | Phase 0                                            | VM and native O0/O2 produce the same results within the supported set; rejection boundaries are verifiable                                                                      |
| 2 Runtime                                                                     | Values/containers/closures/resources, checked arithmetic and assertions, FFI, concurrency (Batch 4)           | Phase 1                                            | Corresponding corpora and error codes are equivalent                                                                                                                            |
| 3 Targets and linking                                                         | Linux ELF, Windows x64 MSVC COFF, macOS (see “Release and Rollback”)                                          | Phase 2                                            | Each target is compiled, linked, and run on real hardware; artifacts do not depend on LLVM or the VM                                                                            |
| 4 Evidence and release                                                        | Supported-set ledger, controlled mutation, reconciliation against RFC-018 Appendix B, default-artifact switch | Phase 3                                            | Claims and ledger agree; no scale or performance promises are made without measured values                                                                                      |

Phase 0 has landed; starting with Batch 3.5, AOT consumes production `Phi` and `Local` joins
(commits `17882acb`, `5e26ea2b`) and no longer rejects programs requiring merged values. The
supported and rejected sets for Phase 1 and Batch 4 are registered in the following section; every
newly compilable form must include both a positive acceptance criterion and a located rejection
criterion.

### Supported Set and Rejection Boundaries (Equivalence Ledger)

The compilable forms of Phase 1 and Batch 4 (4.1, 4.2) are registered in the same ledger through
executable acceptance criteria; forms outside the supported set must be explicitly rejected with a
source location, and silent fallback is prohibited. Acceptance criteria are divided between
`tests/integration/native_aot.rs` for integration criteria and `src/backends/llvm/tests/analysis.rs`
for backend unit criteria. This section lists each boundary; the minimum delivery boundary of the
equivalence ledger is given by the ledger table at the end of the section.

**Supported set**:

- Single-file scripts or multi-file projects; `Int`, `Bool`, `Float`, `String`, `Void` scalars and
  direct calls.
- Module-level globals (Batch 4.4): `Int`/`Bool`/`String` globals are materialized by type in the
  entry block (`String` remains a `{ptr, len}` borrowed view with no allocator), module init writes
  them in IR order, and they can be read and written within functions, visible across functions and
  compilation units; initialization order matches the VM (a later global's initialization can read
  the preceding global's value). Module-init temporary registers are allocated by `next_temp_reg`,
  reused across statements, and have no declared type: in straight-line init, the emission layer
  allocates storage for **each write** (`temp_locals`), while named slots are still validated under
  the rule of one type per slot; init containing control flow retains the existing rejection when
  the type changes and does not guess a type based on one path. Acceptance criteria
  `test_native_global_scalars_match_vm`, `test_native_global_writes_from_function_match_vm`,
  `test_native_project_global_mutation_matches_vm`.
- `String` equality and ordering (Batch 4.1): `Eq`/`Ne`/`Lt`/`Le`/`Gt`/`Ge` accept two sides that
  are both `String`, with semantics defined as lexicographic ordering over UTF-8 bytes (which agrees
  with code-point ordering for valid UTF-8), and content equality is not pointer equality; the
  runtime entry and value shape are described under “Runtime ABI Conventions (First Version).”
  Acceptance criteria `test_native_string_equality_matches_vm`,
  `test_native_string_ordering_matches_vm`, `test_native_string_compare_through_return_matches_vm`,
  and the synthetic IR merged-value criterion `test_native_string_phi_merge_compares_by_content`;
  backend unit criteria `test_native_string_equality_comparison_is_accepted`,
  `test_native_string_ordering_comparison_is_accepted`.
- Dynamic `String` ownership (S3.2): `String + String` creates a **new string** (the VM's
  `exec_binary_op` `(String, String)` branch first copies the left side and then pushes the right
  side), and AOT emits the runtime function `__yx_rt_str_concat`; literals and owned strings both
  have an object header (see “String Layout”), copy points retain, and `Drop(Value)` releases.
  Reclamation boundaries: the value path releases exactly once; after #614, local slots with an
  object header are released exactly once at scope exit by `Drop(Local)` (S3.3), while scalar slots
  are no-ops; closure environment fields are released exactly once by the environment destructor
  when the environment count reaches zero (S3.4); `Drop(Global)` releases and zeroes a global slot
  with an object header (S3.4), but lowering has no producer for this form, so global-slot
  reclamation **remains unsupported** (see “Heap Object Header and Reference Counting” release
  facts). Acceptance criteria `test_native_string_concat_local_slot_is_released_exactly_once`,
  `test_native_string_concat_in_closure_env_is_freed_exactly_once`.
- Local-slot release (S3.3 / #614): The sole fact for `Drop(Local)` is guaranteed by L3 (exactly one
  per slot, at scope exit, with no subsequent read); L4 performs 「read slot value →
  `__yx_rt_release` → write zero」 for every Drop on a slot with an object header, while scalar
  slots are no-ops. L4 local assertions: the frame prefix is not released, a duplicate Drop on the
  same slot is rejected, and reads after a Drop are rejected. Coverage: straight-line / curry / loop
  body / scope exit; boundaries: parameter slots, duplicate Drops, and reads after a Drop are
  rejected; module-level global slots (`Drop(Global)` consumption is described in S3.4) and env
  fields (S3.4 reclaims them through the environment destructor) are outside this release fact.
  Acceptance criteria `test_native_string_concat_local_slot_is_released_exactly_once`,
  `test_native_curry_env_local_slot_is_released_exactly_once`,
  `test_native_local_slot_released_at_scope_exit_after_all_reads`,
  `test_native_local_slot_in_loop_body_is_released_each_iteration`; backend unit criteria
  `test_native_double_local_drop_is_rejected`, `test_native_parameter_slot_drop_is_rejected`,
  `test_native_drop_then_local_read_is_rejected`.
- `Int` bitwise operations and checked shifts (Batch 4.2): `And`/`Or`/`Xor` accept two `Int`
  operands and process them bit by bit in two's complement, without value-range checks;
  `Shl`/`Shr`/`Sar` accept two `Int` operands, and the shift amount is first truncated to `u32`
  (matching the VM's `b as u32`), with a shift instruction emitted only for `< 64`; an out-of-range
  value enters a run-time failure block with a location (E6007, with the same code and location as
  the VM), and value overflow is not an error (bits shifted out are discarded). The three variants
  map according to semantics: `Shl` emits `shl`, `Sar` emits `ashr` (signed `>>`; the frontend
  lowers `>>` to `Sar`), and `Shr` emits `lshr` (logical right shift; the frontend does not
  currently produce it). Acceptance criteria `test_native_int_bitwise_matches_vm`,
  `test_native_shift_left_matches_vm`, `test_native_shift_right_matches_vm`,
  `test_native_shift_out_of_range_matches_vm_diagnostic`,
  `test_native_shift_amount_truncates_like_vm`, plus synthetic IR tests
  `test_native_sar_instruction_uses_arithmetic_shift` and
  `test_native_shr_instruction_uses_logical_shift`, all run once under O0 and once under O2; backend
  unit criteria `test_native_int_bitwise_operands_are_accepted`,
  `test_native_shift_operands_are_accepted`,
  `test_native_shift_mixed_operand_is_rejected_with_location`.
- `Float` scalars (Batch 4.5): `Add`/`Sub`/`Mul`/`Div` accept two `Float` operands and directly emit
  `fadd`/`fsub`/`fmul`/`fdiv`; `Neg` emits `fneg`; `%` is **floor modulo** (the result takes the
  sign of the divisor), using the runtime entry `__yx_rt_floor_mod_f64` rather than LLVM `frem`'s
  truncating semantics (`-7.5 % 2.0` yields `0.5`, whereas `frem` would yield `-1.5`); all six
  comparisons align with VM IEEE/Rust semantics: `Eq`/`Lt`/`Le`/`Gt`/`Ge` use ordered predicates,
  while `Ne` must use the **unordered** `UNE` (`NaN != NaN` is true, whereas ordered `ONE` would
  evaluate to false); `Float` locals, parameters, returns, and `Phi` merges are within the supported
  set. Acceptance criteria `test_native_float_arithmetic_matches_vm`,
  `test_native_float_nan_and_infinity_match_vm`; mixed Int×Float operations are described under the
  rejection boundaries.
- Console output and string length (Batch 4.6): `std.io.print` / `std.io.println` accept a
  **single** `Int`/`Bool`/`String` argument, and `std.string.len` accepts `String` and returns
  `Int`; all three are allowlisted, and argument and return types are checked entirely against IR
  facts (the value table's `ValueInfo.ty`). The display format matches the VM's
  `format_value_with_prefix` (`src/std/io.rs`) byte for byte: `Int` in decimal, `Bool` as
  `true`/`false`, `String` as raw UTF-8 bytes (using the explicit length, not a NUL terminator), and
  `println` appends exactly one `\n`; multiple-argument concatenation and `Float` arguments are
  described under the rejection boundaries; `std.string.len` uses the **code-point count** semantics
  (`native_len` in `src/std/string.rs`, finalized as D1/D2 in #385), not the UTF-8 byte count.
  Acceptance criteria `test_native_println_stdout_matches_vm` (byte-for-byte comparison of VM and
  O0/O2 stdout), `test_native_string_len_matches_vm`.
- Non-capturing closures (Batch 5.1, Stage One of S6): `MakeClosure` (`env` empty) + indirect
  `CallDyn` calls. The value shape is `{ fnptr, envptr }` (`envptr` is null for a non-capturing
  closure), and the closure function ABI has one additional hidden `env` pointer in the **first
  position**; a non-capturing function body does not read it. The target function is identified by
  being referenced by `MakeClosure` (not by a name prefix); its signature comes from
  `FunctionIR.params/return_type`, while the call site's argument and return types come from
  `ValueInfo.ty`'s `MonoType::Fn`. Coverage: a closure used as an argument, nested calls such as
  `h(h(x))`, all four `Int`/`Bool`/ `String`/`Void` signatures, and a closure result participating
  in stdout. Acceptance criterion `test_native_non_capturing_closure_matches_vm`; backend unit
  rejection criterion `test_native_native_function_value_is_rejected`.
- Non-empty env generated by currying (S6.2a): The wrapper layer copies the `MakeClosure` `env`
  operand by value into a heap environment, lays the closure frame's prefix `0..env.len()` out from
  env, and places IR parameters at `env.len()..` (the same layout convention as `FnView::env_len` in
  `src/middle/ir/verify.rs`, and consistent with the VM's `final_args = env + args` and
  `Frame::with_args`). The layout is taken bit for bit from existing type facts at the creation
  point—value-table `ValueInfo.ty`, a typed slot, or a constant—and accepts only
  `Int`/`Bool`/`Float`/`String` (a `String` field is `{ ptr, len }`); all creation sites for the
  same closure target must agree bit for bit, and anything unavailable or outside this set is
  rejected with a location rather than guessed. Coverage: `f(10)(10) == 20`, three-level currying
  and partial application, a curried value used as an argument, all four env field types, two
  curried instances not contaminating each other, and byte-for-byte identical stdout. Acceptance
  criterion `test_native_curry_env_matches_vm`; the same `LoadUpvalue` path in expression-position
  lambdas is pinned by `test_native_expression_lambda_load_upvalue_matches_vm`; backend unit
  criteria `test_native_curry_env_layout_is_recorded`,
  `test_native_store_upvalue_is_rejected_with_position`,
  `test_native_load_upvalue_outside_env_is_rejected`,
  `test_native_closure_env_layout_mismatch_is_rejected`,
  `test_native_closure_env_function_value_is_rejected`.
- Closure environment reclamation (S3.1 / S3.4): The heap environment generated by currying is a
  reference-counted object with an object header—the creation point adopts one reference, copy
  points retain, `Drop(Value)` releases, and the runtime frees it when the count reaches zero; a
  local slot's `Drop(Local)` releases exactly once at scope exit according to #614's sole fact
  (S3.3); `String` fields held by the environment are released exactly once, field by field, by the
  environment destructor when the count reaches zero (S3.4; see “Closure Environment (Curry)”).
  Coverage: the direct call chain `add(10)(10)`, a curried value used as an argument (the callee
  borrows and the caller releases), releasing the source after a `Move` and then using the copy,
  named-slot reclamation, and `String` fields reclaimed with the environment (including two fields
  and a copy followed by the final reference); acceptance criteria
  `test_native_curry_env_is_freed_when_closure_dies`,
  `test_native_curry_env_copy_keeps_environment_alive`,
  `test_native_curry_env_passed_as_argument_is_not_freed_by_callee`,
  `test_native_curry_env_local_slot_is_released_exactly_once`,
  `test_native_curry_env_string_field_is_released_with_environment`,
  `test_native_closure_env_with_two_string_fields_is_released_exactly_once`,
  `test_native_curry_env_without_string_fields_is_not_released_extra`,
  `test_native_closure_env_copy_releases_fields_with_last_reference`, the boundary probe
  `test_native_local_slot_in_loop_body_is_released_each_iteration`, and the silent-diagnostic
  criterion `test_native_rc_trace_is_silent_without_env_var`.
- `Vec` containers (S4.1): `Vec(T)` (T = `Int`/`Bool`/`Float`/`String`) supports list-literal
  construction (the length must be constant), indexed reads/writes (`xs[i]` / `xs[i] = v`),
  `.length` (element count), and **growable append** (writing `idx == len`). The value shape is a
  pointer handle to the container state block (LLVM `ptr`; state block
  `data`/`len`/`cap`/`elem_size`): copies share the state block, in-place writes and appends are
  visible through aliases; copies retain, `Drop(Value)`/`Drop(Local)` release, and the elements are
  released one by one by the container destructor when the count reaches zero; a borrowed `Ret` is a
  copy, while an owning `Ret` is a transfer. `Vec` can be used as a parameter, return value, and
  `Phi` merge value; `Bool`/`Float` elements follow the same path as scalars. When an index result
  is **explicitly unknown** in the value table (lowering's forward type inference does not cover
  index forms), the element type is supplied by the instruction form (`Vec(T)`'s T), and a `String`
  element is read only as a **borrow**—IR has no `Drop(Value)` release fact for this value; when it
  appears in a transfer position such as `Ret` or a `Phi` single-use incoming value, it still
  acquires its own reference. Acceptance criteria
  `test_native_vec_int_literal_index_and_length_matches_vm`,
  `test_native_vec_bool_float_literal_matches_vm`,
  `test_native_vec_alias_copy_releases_with_last_reference`,
  `test_native_vec_string_elements_are_released_exactly_once`,
  `test_native_vec_borrowed_element_read_is_not_leaked`,
  `test_native_vec_string_element_returned_is_owned_exactly_once`,
  `test_native_vec_phi_single_use_transfer_releases_exactly_once`,
  `test_native_vec_index_out_of_bounds_matches_vm_diagnostic`.
- `Dict` containers (S4.2): `Dict(K, V)` (K = `Int`/`Bool`/`String`, V =
  `Int`/`Bool`/`Float`/`String`) supports dictionary-literal construction, reads/writes by key
  (missing key inserts, matching key updates, and duplicate keys are last-wins), `contains`
  (`k in d` is key-membership determination), and `.length` (entry count). The value shape is a
  pointer handle to the container state block (LLVM `ptr`; state block
  `data`/`len`/`cap`/`key_kind`/`value_kind`): copies share the entry area, and in-place writes are
  visible through aliases; copies retain, `Drop(Value)`/`Drop(Local)` release, and `String`
  keys/values are released entry by entry by the container destructor when the count reaches zero; a
  borrowed `Ret` is a copy, while an owning `Ret` is a transfer. `Dict` can be used as a parameter,
  return value, and `Phi` merge value; `Bool`/`Float` values follow the same path as scalars. A
  missing key on read reports E6008 (`key not found: {key}`, with the same message convention as the
  VM's `format!("{}", key)`), together with the source location of the instruction. When an index
  result is explicitly unknown in the value table, its type is supplied by the instruction form
  (`Dict(K, V)`'s V), and a `String` value is read only as a **borrow** (IR has no `Drop(Value)`
  release fact for this value); when it appears in a transfer position such as `Ret` or a `Phi`
  single-use incoming value, it still acquires its own reference. Acceptance criteria
  `test_native_dict_string_key_read_update_insert_matches_vm`,
  `test_native_dict_bool_float_values_match_vm`,
  `test_native_dict_contains_true_and_false_matches_vm`,
  `test_native_dict_duplicate_key_last_wins_matches_vm`,
  `test_native_dict_missing_key_matches_vm_diagnostic`,
  `test_native_dict_alias_copy_releases_with_last_reference`,
  `test_native_dict_string_values_are_released_exactly_once`,
  `test_native_dict_phi_transfer_releases_exactly_once`; Int/Bool keys, empty dictionaries,
  `.length`, and owned `String` keys that are unreachable in source code are covered by synthetic IR
  acceptance criteria (see the boundary description under
  「Container (Dict)」).
- Straight-line instructions; branches and loops without `Phi` (`Jmp`, `JmpIf`, `JmpIfNot` are
  emitted according to `BasicBlock`), with acceptance criteria
  `test_native_no_phi_branch_executes_both_edges`, `test_native_no_phi_loop_matches_vm`.
- `Phi` merges: A production SSA `Phi` is emitted at the beginning of the LLVM block, with incoming
  values registered by predecessor edge according to the IR block label; the types of the
  destination and known inputs are taken from `ValueInfo.ty`. Explicitly unknown inputs skip
  known-type comparison under the same contract as the production `resolve_phi_type`, and whether
  they are allowed is determined by an observability criterion: when the merged value has no use
  point (a dead join; the production `while` short-circuit accumulator's loop-head `Phi` is of this
  kind), `undef` is unobservable, and the emission layer materializes it according to the
  destination type; when the merged value is used (live), it is rejected with a location as
  described under the rejection boundaries. Acceptance criteria
  `test_native_phi_short_circuit_merge_matches_vm`, `test_native_if_value_merge_matches_vm`,
  `test_native_while_merge_value_matches_vm`, `test_native_nested_merge_value_matches_vm`, and
  backend unit criteria `test_native_phi_accepts_known_merge_type`,
  `test_native_phi_dead_unknown_incoming_is_allowed`. Run-time failures inside a `Phi` merge use the
  same diagnostic code and location as the VM, with acceptance criterion
  `test_native_phi_failure_path_matches_vm_diagnostic`.
- `Local` merges: AllocAs are uniformly hoisted to the function entry block, branches emit only
  stores, and reads after a join are equivalent to VM frame-slot semantics; multiple writes to the
  same `Local` in predecessor blocks followed by a read after the join are no longer rejected, with
  acceptance criterion `test_native_local_multi_arm_merge_matches_vm` and backend unit criterion
  `test_native_local_multi_predecessor_write_is_allowed`; the single-predecessor `Phi` criterion for
  synthetic IR is `test_native_phi_module_builds_and_runs`.
- Positive control-flow cases (real Driver source files, with the native O0/O2 exit codes and stdout
  compared item by item against the VM): break/continue `test_native_break_continue_matches_vm`,
  nested if/else `test_native_nested_if_else_matches_vm`, nested while
  `test_native_nested_while_matches_vm`, a `Local` update inside a loop
  `test_native_loop_local_update_matches_vm`, and direct cross-block `Value` use
  `test_native_cross_block_value_matches_vm`.
- Failure paths: Within supported contexts, run-time failures use the same diagnostic code and
  location as the VM—division by zero inside a loop
  `test_native_loop_division_by_zero_matches_vm_diagnostic` (E6001), and straight-line overflow
  `test_native_add_overflow_reports_source` (E6007).
- `Operand::Value` used as an instruction destination and read back:
  `test_native_value_destination_readback`.
- The type of `Operand::Value` comes from `ValueInfo.ty`; `Local` retains storage semantics, and
  `Arg`/`Global` are unchanged.
- Multi-file projects (entry point and merge): The library API `build_native_project_with_options`
  reuses the orchestration layer's discovery, merging, and initialization ordering; the CLI form
  `build <entry.yx> --emit exe` uses the project path when it finds a `yaoxiang.toml` by walking
  upward from the entry point, and retains the single-file path when no project root is found (B-i).
  Multi-file fixtures (cross-file constants, subdirectory modules, init order) produce the same
  results as the VM in both CLI and API forms, with acceptance criteria
  `test_native_multifile_use_constant_cli_and_api`,
  `test_native_multifile_subdirectory_module_cli_and_api`,
  `test_native_multifile_init_order_cli_and_api`.
- Entry identity: The module first executes `__yx_module_init`, then invokes the Bin entry point
  according to `ModuleIR.entry_function`; when a `Script`'s `entry_function` is empty, `main` is not
  implicitly called.
- File identity: Functions select their true file paths according to `function_files`, and module
  init according to `init_file_ids`; located diagnostics and run-time errors point to the true
  files, with acceptance criteria `test_native_multifile_dependency_init_diagnostic_uses_real_file`,
  `test_native_multifile_dependency_function_diagnostic_uses_real_file`.

**Rejection boundaries**:

- Structural rejection of `Phi` itself (the remaining boundary after Batch 3.5 narrowed it): a
  destination that is not an SSA value, a destination whose type is explicitly unknown or
  unsupported, inconsistent known input types, an incoming value that is not an SSA value or
  constant (`Local`/`Arg`/`Global` inputs require a predecessor-exit load and are outside the
  mapping surface), no incoming values (no predecessor block), and a `Phi` not grouped at the
  beginning of a block are all explicitly rejected with a source location; backend unit criteria
  `test_native_phi_unknown_destination_is_rejected`,
  `test_native_phi_known_type_mismatch_is_rejected`, `test_native_phi_local_incoming_is_rejected`,
  `test_native_phi_entry_block_without_incoming_is_rejected`. A fallback failure from the LLVM
  verifier is likewise wrapped in an AOT-owned diagnostic and does not expose the original LLVM
  text.
- Live `Phi` incoming value with an explicitly unknown type: When an explicitly unknown input enters
  a merged value used (live) by any instruction in the function, materializing `undef` according to
  the destination type would turn the VM frame slot's default Void into an observable undefined
  value, equivalent to the `Local` case of 「a read point where the slot was never written on some
  path」. The build is rejected with the `Phi`'s source location and produces no artifact; the
  diagnostic names the value id and explains the Void/undef boundary. A Void merged value has no
  LLVM phi form and does not materialize `undef`, so it is outside this criterion. The integration
  criterion is `test_native_live_unknown_incoming_phi_is_rejected_with_location` (asserting that the
  diagnostic contains a source location and that the failed build produces no artifact); the backend
  unit criterion is `test_native_phi_live_unknown_incoming_is_rejected`.
- `Local` read point never written: When a read point has never written the slot on some reachable
  path (the VM frame slot defaults to Void, and a typed alloca cannot materialize it), it is
  explicitly rejected with a source location; backend unit criterion
  `test_native_local_read_without_write_on_path_is_rejected`. Sequential writes and repeated writes
  in loops are legal, with backend unit criteria `test_native_local_sequential_write_is_allowed`,
  `test_native_local_loop_repeated_write_is_allowed`.
- Explicitly unknown values and synthetic malformed IR: A value whose type is explicitly unknown,
  `TypeRef("?")`, or unsupported (such as `Float(64)`) produces an unsupported error carrying the
  value id and original type. Synthetic multiple definitions fail first at the `verify_ssa` entry
  point; this is a lower-side type-coverage gap, and completion belongs to lower rather than AOT
  inference or silent Void. Acceptance criteria are `test_native_explicit_unknown_value_is_rejected`
  (one integration and one backend unit criterion),
  `test_native_multi_definition_value_is_rejected`, and
  `test_native_unsupported_value_type_is_rejected`; a failed build does not overwrite the previous
  artifact, with acceptance criterion `test_native_rejected_synthetic_ir_preserves_previous_output`.
- `std` calls (Batch 4.6 narrowed): Only three allowlisted functions (`std.io.print`,
  `std.io.println`, `std.string.len`) can be compiled; all other `std` calls (such as
  `std.string.chars`, `std.io.read_line`) are explicitly rejected with a source location and name
  the target, with acceptance criterion `test_native_std_call_outside_allowlist_is_rejected`. The
  allowlist also has boundaries: `print`/`println` accept only a **single** `Int`/`Bool`/`String`
  argument (the VM's multi-argument form concatenates with a single space and is not yet in the
  supported set), while `Float` arguments and multiple arguments are rejected with a location, with
  acceptance criterion `test_native_std_print_unsupported_arguments_are_rejected`.
  `std.assert.assert` retains the existing hard rule (`Bool` or `(Bool, String)`, returning `Void`).
- A `Script` defines `main` but never calls it: Rejected explicitly at build time (with an AOT
  capability-boundary diagnostic containing `source:line:column`, and no artifact is produced); the
  message explains that 「the `Script` defines `main` but does not call it, and AOT does not
  implicitly call it」 and points to using a Bin project or removing the unused `main`; the
  integration criterion is `test_native_script_unused_main_is_rejected`. A `Script` without `main`
  can still be built (`test_native_script_without_main_still_builds`), while explicit calls to
  `main` from a `Script` and Bin project entry points are unaffected
  (`test_native_project_bin_entry_function_is_called`).
- String operations outside the `String` supported set: `StringGetChar` (`s[i]`) has a producer and
  is rejected with a location; `StringConcat`/`StringFromInt`/`StringFromFloat` currently have no
  producers in the production side and fall into the wildcard rejection branch—they are not
  reachable forms of real programs, so this document does not describe them as the rejection
  surface. Concatenation accepts only `String + String`: `-`/`*`/`/`/`%` have no string semantics
  and are still rejected with a location through the numeric branch. Mixed-type comparisons
  (`String` versus `Int`, for example) are likewise rejected with a location. Acceptance criteria
  `test_native_string_operation_outside_slice_is_rejected`,
  `test_native_string_mixed_comparison_is_rejected_with_location`,
  `test_native_string_subtract_is_rejected_with_location`.
- Container rejection boundaries (S4.1/S4.2): Construction other than list literals (run-time
  lengths, the `Vec(T)()` `len = n` path, and list-comprehension `push`) is rejected with a
  location; nested `Vec`, `Dict`/`Set`/struct, and closure elements are rejected with a location in
  element position (`container slot type must be Int, Bool, Float or String`); empty or
  heterogeneous list literals are rejected with a location when the element type cannot be proven;
  nested dictionary keys/values, `Set`/struct/ closure keys and values, `Float` keys, heterogeneous
  keys/values, and an untyped empty dictionary are rejected with a location at the construction
  point; `Contains` opens only the key-membership determination for `Dict` (`in` on a `Vec` is
  rejected with a location); container globals (described in the preceding item), container closure
  env fields, indexing and field access for `Set`/`Range`, the `String` byte-count path of
  `StringLength`, heterogeneous element/key-value writes, and `Drop` of a borrowed index result are
  all rejected with a location, without silently guessing types or silently falling back; `std.dict`
  library functions are rejected with a location at the call site. Container equality opens only
  same-typed `Vec(T)` and same-shaped `Tuple`; `Dict` equality, heterogeneous/differently shaped
  container equality, and container ordering comparisons are rejected with a location (the VM
  reports a run-time E6007 for same-typed `Dict==Dict`, and AOT does not treat that as successful
  semantics). Acceptance criteria `test_native_vec_nested_container_is_rejected_with_location`,
  `test_native_vec_closure_env_is_rejected_with_location`,
  `test_native_container_global_is_rejected`,
  `test_native_dict_nested_value_is_rejected_with_location`,
  `test_native_dict_float_key_ir_is_rejected_with_location`,
  `test_native_dict_global_is_rejected_with_location`,
  `test_native_dict_closure_env_is_rejected_with_location`,
  `test_native_std_dict_function_is_rejected_with_location`,
  `test_native_dict_length_field_is_frontend_rejected_like_vm`,
  `test_native_dict_equality_is_rejected_with_location`; backend unit criteria cover the remaining
  forms.
- Struct rejection boundaries (S4.5): The first slice accepts only **1–4 Int/Bool/Float data
  fields**. `String` fields, method fields, generic Structs, zero fields, or more than 4 data fields
  are rejected with a location at the construction point; nested Structs, a Struct used as a
  Vec/Dict/Tuple element, Struct globals/closure envs, and run-time field indexing are likewise
  rejected; Struct `Eq`/`Ne` and ordering comparisons do not use S4.4 and remain rejected with a
  location in the analysis layer. Acceptance criteria
  `test_native_struct_string_field_is_rejected_with_location`,
  `test_native_struct_global_is_rejected`, `test_native_struct_equality_is_rejected_with_location`,
  `test_native_struct_nested_field_is_rejected_with_location`,
  `test_native_struct_as_vec_element_is_rejected_with_location`; backend unit criteria cover
  field-shape acceptance/rejection.
- Mixed Int×Float arithmetic (Batch 4.5): Operands must have the same type. The VM promotes `Int` to
  `f64` at the typecheck layer (RFC-011b widening), but IR does not contain an explicit widening
  instruction, so AOT cannot identify the promotion point from IR. It therefore rejects
  `Int + Float` and similar forms with a location instead of guessing semantics (acceptance
  criterion `test_native_float_mixed_int_operands_are_rejected`, whose test case also confirms that
  the VM side can run).
- Closure environment boundaries (the remaining forms after S6.2a narrowed the scope):
  - **Read-only**: `StoreUpvalue` is rejected with a location—the curry environment is a value
    capture, and writes would require mutable-capture semantics that this slice does not guess;
    `CloseUpvalue` is likewise rejected with a location (the heap environment has no stack slot to
    close). Acceptance criterion `test_native_store_upvalue_is_rejected_with_position`.
  - **Layout cannot be proven**: The env operand has no existing type fact (an untyped slot), or its
    type falls outside `Int`/`Bool`/`Float`/ `String` (such as a function value `Closure`),
    resulting in rejection with the creation-point location; the integration criterion is
    `test_native_curry_function_env_is_rejected`, and the backend unit criterion is
    `test_native_closure_env_function_value_is_rejected`.
  - **Inconsistent sites**: When two creation points for the same closure target give different env
    lengths or different bit-for-bit types, the second site is rejected with a location and names
    both layouts (the hidden env ABI has only one layout); backend unit criterion
    `test_native_closure_env_layout_mismatch_is_rejected`.
  - **No environment to read**: A `LoadUpvalue` in an ordinary function without a hidden env is
    rejected as out of bounds with a location, and the diagnostic accurately states
    「this function's environment has 0 fields」; backend unit criterion
    `test_native_load_upvalue_outside_env_is_rejected`.
  - **Nested environments**: The inner lambda's env operand comes from the outer lambda's
    `LoadUpvalue` result, whose `ValueInfo.ty` is explicitly unknown. L4 does not backfill the
    value-table type from the env layout (that would guess on behalf of the producer), so it is
    rejected with a location; backend unit criterion
    `test_native_load_upvalue_unknown_destination_is_rejected`.
  - **Direct call to a capturing closure**: A capturing closure's function value can only be invoked
    through `CallDyn` (with `envptr` coming from the function value itself), so a **direct** `Call`
    to a capturing closure is rejected with a location.
  - The `MakeClosure` target is not a closure function in the current module (such as a `std.*`
    native function value): rejected with a location.

  `spawn` capture (the other source of a non-empty env) is not in this slice's supported set: a
  `Spawn` instruction in the containing function continues to be rejected with a location under the
  existing
  「outside the straight-line AOT-1 subset」 rule, and the env layout for a `spawn` closure belongs
  to S9.

- Borrowed operands used by `Drop`/`Ret` (S3.1 narrowed): A `Drop` applied to a borrowed operand
  (`Arg`/`Const`, with no producer), or a type with an object header (`Closure`) using a borrowed
  `Arg`/`Local` as `Ret`, is rejected with a location—the former would release a reference that does
  not exist, and the latter would transfer a reference not owned by the callee (R3). A scalar
  borrowed `Ret` (such as `Ret %0` of type `Int`) is outside the ownership surface and retains its
  existing semantics. Backend unit criteria `test_native_drop_of_argument_operand_is_rejected`,
  `test_native_drop_of_constant_operand_is_rejected`,
  `test_native_ret_of_borrowed_closure_argument_is_rejected`,
  `test_native_ret_of_borrowed_closure_local_is_rejected`, and the counterexample
  `test_native_ret_of_owning_closure_value_is_accepted`.
- Unsupported global types (Batch 4.4, narrowed by 4.5): Container globals, closures, and resources
  are still rejected with a location and produce no artifact; they do not silently fall back to
  `Void`. A `Float` **global** is still rejected (4.5 only added `Float` to the scalar supported
  set, and module-level f64 materialization has not been accepted): the only actually reachable
  rejection is at the instruction that **writes the global**, with a location (acceptance criterion
  `test_native_unsupported_global_type_is_rejected`, whose test case asserts the initializer's
  `file:line`). A separate defensive rejection by global name exists at the global-seeding site, but
  the language requires top-level globals to have initial values, so a form that is
  「declared but never read or written」 cannot currently be created and is not a reachable path.
  **Container globals** (S4.1) are rejected with a location in the analysis layer (acceptance
  criterion `test_native_container_global_is_rejected`): the temporary slot of a list literal is
  typed by the global declaration type, so the rejection lands on the `Store` instruction that
  writes the global slot and carries that write's true location—containers are run-time-length heap
  handles and have no static-storage form.
- Missing slot pointer (Batch 4.3 closure: complete the evidence + non-`Void` hard failure): `Void`
  is the only scalar with no LLVM form (backend unit criterion
  `test_only_void_scalar_has_no_llvm_form`), and the analysis layer allows only `Void`/`Int`/
  `Bool`/`Float`/`String`; the other four slot types receive allocas in the entry block, and global
  slots are materialized by `declare_globals`—— so a 「missing slot pointer」 can only mean `Void`.
  Reads from a `Void` slot are materialized as `Void` by **type**, under the same rule as
  `Const(ConstValue::Void)`, and do not rely on a missing-pointer fallback (integration criterion
  `test_native_void_slot_reads_are_explicit`; acceptance criterion for reads of a declared `Int`
  global `test_native_declared_int_global_read_is_materialized`). A missing pointer for a non-`Void`
  slot is a broken emission-layer invariant: `bail!` names the slot and type, the build fails and
  produces no artifact, and it no longer silently materializes `Void`. An undeclared global slot is
  rejected at the `verify_ssa` gate for exceeding the slot range and names the slot (acceptance
  criterion `test_native_undeclared_global_read_is_rejected`)——the emission layer never receives
  this read.

**The nature of L4's own criteria (L3 ruling)**: After Batch 3.5, this property is jointly borne by
`check_local_read_definitions` in `src/backends/llvm/analysis.rs` (a self-built reachable-block CFG,
predecessor table, and must-def set fixed point), the `Phi` type-evidence check (the destination and
known inputs use `ValueInfo.ty`, while explicitly unknown inputs skip known-type comparison under
the same contract as the production `resolve_phi_type`), and the `Phi` observability criterion
(described below). This is a **supported-set determination**—determining whether a program is within
the AOT supported set and providing a located rejection, not reconstructing SSA or types: it does
not generate `Phi` or rename values, and `Local` merges are implemented by the emission layer
hoisting allocas to the entry block. The criteria do not cross layers.

**Conservative upper bound of the observability criterion (commit `5e26ea2b`)**: `live` uses a
whole-function upper bound—a `Phi` destination is considered live if it appears in the
`use_operands` of any instruction in the function (including an incoming value of another
`Phi`)——without reachability analysis. The trade-off is to reject rather than silently materialize
an unprovable VM frame-slot default as `undef`; the cost is a false-rejection surface—a dead `phi`
chain (referenced as an incoming value of another dead `Phi`) and use points in unreachable blocks
are counted as live and rejected, even though `undef` is actually unobservable. Future review
condition: if a real program (production corpus or user program) is falsely rejected by this upper
bound, change `live` to a reachability-aware set of use points; the current production dead-join
form (the `while` short-circuit accumulator's loop-head `Phi`, with no use points) is unaffected.

**L3 ruling (recorded 2026-11-27 when Batch 3.5 closed)**: This set of merge criteria remains
L4-owned and is not promoted to L3 in this batch—the production SSA and `verify_ssa` in
`src/middle/` do not consume it, and L4 does not output the determination interface back to L3. The
factual basis is that in implementation commit `17882acb`, `check_local_read_definitions` is called
only by `src/backends/llvm/analysis.rs`; the `Phi` type check reads only `ValueInfo.ty` and
`is_explicit_unknown_type`, two definitions already present in L3. Future review point: if another
backend (such as the bytecode or Wasm channel) needs the same supported-set determination, first
decide the interface form for moving the criterion into L3, then move it; L3 itself does not acquire
any new merge criterion because of this batch.

**Registry entries (reviewed 2026-11-26)**:

- **Project configuration is obtained through two chains**: The CLI reads compiler configuration
  from the project root's `yaoxiang.toml` and then passes it into the project's native build; the
  library API accepts compiler configuration directly from the caller, and the library side does not
  read the TOML. The two chains converge at the same location (the configuration parameter of
  `build_native_project_with_options`), so the project native path and the `run`/`check` chains read
  the same upper bound.
- **`--emit bytecode` remains single-file semantics**: The project entry point applies only to
  `--emit exe`; the bytecode path always builds a single file and does not merge a project.
- **The guarantee that a `Script` does not implicitly call `main` consists of two parts**: The
  emission layer invokes the Bin entry point according to `ModuleIR.entry_function`, and does not
  call `main` when a `Script`'s `entry_function` is empty; the analysis layer then rejects a
  `Script` that 「defines `main` but is unreachable」. Together, these ensure that a `Script` with
  an uncalled `main` does not silently exit 0.
- **The assert allowlist is a hard rule**: The analysis layer hard-checks the argument shape of
  `std.assert.assert` (`Bool` or `(Bool, String)`), and the return type is owned directly by the
  analyzer (`Void`); no other unknown value is inferred.
- **L4's instruction-form type rules**: Three kinds of values are explicitly unknown in the value
  table, but their types are uniquely determined by the **instruction form** and owned by the L4
  analyzer: the return type of `std.assert` (`Void`), the result type of `LoadIndex` (container
  element/value type), and the return type of `Contains` (`Bool` predicate); `LoadIndex` also has a
  borrowing rule (when the value table has no release fact, read-only consumption is a borrow; see
  “Container (Vec)” and “Container (Dict)”). What is added is only an analysis-layer **copy** (the
  value-type/borrow sets of `FunctionAnalysis`); it does not write back to IR or reconstruct SSA;
  all other explicitly unknown values continue to be rejected, and the gap belongs to completion of
  lower-side type coverage.

**Equivalence ledger (minimum set, twenty entries)**:

| #   | Entry                                                              | Status             | Acceptance criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Decision guarded                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| --- | ------------------------------------------------------------------ | ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Branch without `Phi`                                               | Closed             | `test_native_no_phi_branch_executes_both_edges`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Supported-set declaration: a branch without `Phi` is within the supported set, and both conditional edges must be emitted                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 2   | Loop without `Phi` and `Local` storage                             | Closed             | The executable ledger pins both acceptance criteria: `test_native_no_phi_loop_matches_vm`, `test_native_loop_local_update_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | `Local` retains storage semantics: sequential writes and repeated writes in loops are legal                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 3   | Multi-file init order                                              | Closed             | `test_native_multifile_init_order_cli_and_api`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Entry identity: the module first executes `__yx_module_init`, then invokes the Bin entry point                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 4   | Division by zero inside a loop (E6001)                             | Closed             | `test_native_loop_division_by_zero_matches_vm_diagnostic`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Failure paths use the same diagnostic code and location as the VM                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 5   | `Phi` mapping                                                      | Closed             | `test_native_phi_short_circuit_merge_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | `Phi` merges emit incoming values by predecessor edge, type evidence comes from `ValueInfo.ty`, short-circuit joins produce the same result as the VM, and supported programs are not silently rejected                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 6   | Merged `Local`                                                     | Closed             | `test_native_local_multi_arm_merge_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Multi-arm writes and a read after the join are carried by an entry-block alloca, producing the same result as VM frame-slot semantics without exposing LLVM text                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 7   | Explicitly unknown type                                            | Closed (rejection) | `test_native_explicit_unknown_value_is_rejected`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Unknown types are not silently guessed or silently treated as Void                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 8   | `String` equality and ordering                                     | Closed             | `test_native_string_equality_matches_vm`, `test_native_string_ordering_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Content equality is not pointer equality; all six operators use UTF-8 byte lexicographic ordering, with the empty string, prefixes, and multibyte characters as boundaries; merged values still compare by content through `Phi`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 9   | Console stdout                                                     | Closed             | `test_native_println_stdout_matches_vm`, `test_native_embedded_nul_stdout_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Output matches the VM byte for byte: three display forms for `Int`/`Bool`/`String`, `print` does not append a newline, `println` appends one `\n`, and a constant containing an embedded NUL is output in full according to its explicit length                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 10  | Non-capturing closure                                              | Closed             | `test_native_non_capturing_closure_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | `{fnptr, envptr=null}` value shape + closure ABI with a hidden env parameter; use as an argument, nested calls, four signatures, and the same results as the VM                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 11  | Curry with a non-empty env                                         | Closed             | `test_native_curry_env_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | The env is copied by value into a heap environment + the frame prefix `0..env.len()` is laid out from env + `LoadUpvalue` reads fields using the same layout; all four field types (`Int`/`Bool`/`Float`/`String`), three-level currying, and two isolated instances produce the same results under the VM and O0/O2                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 12  | Curry environment reclamation                                      | Closed             | `test_native_curry_env_is_freed_when_closure_dies`, `test_native_curry_env_copy_keeps_environment_alive`, `test_native_curry_env_passed_as_argument_is_not_freed_by_callee`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Runtime object header + R1 creation adopts / R2 copy retains / R3 return transfers / R4 `Drop(Value)` releases and removes; one allocation and exactly one reclamation in covered forms; local slots are released at scope exit according to #614's sole fact (S3.3)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 13  | Dynamic `String` ownership                                         | Closed             | `test_native_string_concat_matches_vm`, `test_native_string_concat_of_parameters_matches_vm`, `test_native_string_concat_return_of_borrowed_parameter_matches_vm`, `test_native_string_concat_is_freed_exactly_once`, `test_native_string_concat_phi_single_use_true_arm_is_released_exactly_once`, `test_native_string_concat_phi_single_use_false_arm_is_released_exactly_once`, `test_native_string_concat_phi_single_use_computed_arms_is_released_exactly_once`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Every `String + String` performs a new allocation; a `Phi` single-use incoming `String` value transfers its reference under S3.5 (without retaining again); literals have an immortal-sentinel header in the read-only section; copy points (including `LoadUpvalue` and environment `String` fields) retain, and a borrowed `Ret` is copied; the value path releases exactly once; local slots are released at scope exit according to #614's sole fact (S3.3), environment fields are released by the environment destructor under S3.4, and global-slot reclamation remains unsettled                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 14  | Local-slot release                                                 | Closed             | `test_native_string_concat_local_slot_is_released_exactly_once`, `test_native_curry_env_local_slot_is_released_exactly_once`, `test_native_local_slot_released_at_scope_exit_after_all_reads`, `test_native_string_literal_local_slot_is_not_zeroed`, `test_native_local_slot_in_loop_body_is_released_each_iteration`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | After #614, the sole fact for `Drop(Local)` is exactly one per slot, at scope exit, with no subsequent read; L4 no longer filters and performs read value → release → write zero for slots with an object header, while scalar slots are no-ops. L4 only asserts that the frame prefix is not released, duplicate Drops are rejected, and reads after a Drop are rejected; writing zero turns 「reading a released slot」 from a UAF into a deterministic empty value                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 15  | Closure env field release                                          | Closed             | `test_native_string_concat_in_closure_env_is_freed_exactly_once`, `test_native_curry_env_string_field_is_released_with_environment`, `test_native_closure_env_with_two_string_fields_is_released_exactly_once`, `test_native_closure_env_scalar_fields_are_not_released`, `test_native_curry_env_without_string_fields_is_not_released_extra`, `test_native_closure_env_copy_releases_fields_with_last_reference`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | The environment object holds one reference to a `String` field: the creation point retains it, and when the count reaches zero the environment destructor releases each field exactly once (touching only `String` fields and leaving scalar fields untouched); the destructor runs before poisoning and freeing; a layout without `String` fields registers a null destructor; fields are released with the **final** environment reference. alloc == free, live == 0                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 16  | Container `Vec` literals, indexing, and growable append            | Closed             | `test_native_vec_int_literal_index_and_length_matches_vm`, `test_native_vec_bool_float_literal_matches_vm`, `test_native_vec_append_at_length_matches_vm`, `test_native_vec_repeated_append_grows_and_matches_vm`, `test_native_vec_append_through_parameter_alias_matches_vm`, `test_native_vec_alias_copy_releases_with_last_reference`, `test_native_vec_string_elements_are_released_exactly_once`, `test_native_vec_string_append_is_released_exactly_once`, `test_native_vec_borrowed_element_read_is_not_leaked`, `test_native_vec_string_element_returned_is_owned_exactly_once`, `test_native_vec_phi_single_use_transfer_releases_exactly_once`, `test_native_vec_index_out_of_bounds_matches_vm_diagnostic`, `test_native_vec_store_index_out_of_bounds_matches_vm_diagnostic`, `test_native_vec_store_index_beyond_length_is_rejected_with_location`, `test_native_vec_nested_container_is_rejected_with_location`, `test_native_vec_closure_env_is_rejected_with_location`, `test_native_std_list_push_is_rejected_with_location`, `test_native_container_global_is_rejected` | Supported-set declaration: `Vec(Int/Bool/Float/String)` list literals (constant length) + indexed reads/writes + `.length` + **growable append** (writing `idx == len`: at least 2× growth, `len += 1`, visible through aliases) are within the supported set and produce the same values as the VM; container handles share the state block, copies retain, and `Drop`/the container destructor release exactly once (alloc == free, live == 0); growth does not change the container object's count; `String` elements are accounted for by the container holder, and an index result with no release fact in the value table is read as a borrow; reads with `idx >= len`, writes with `idx > len`, and negative indices use E6003 with the same code as the VM (the VM's element-write diagnostic lacks a source location, while the native side still has one); nested containers, container globals, container closure envs, and run-time lengths are rejected with a location; `std.list.push`/`std.list.append` are expanded by lowering into an end write and therefore produce the same results as the VM (decision of 2026-12-16, replacing the original 「`std.list` library-function call site is rejected with a location」 clause), while the remaining `std.list` library functions are still rejected with a location |
| 17  | Container `Dict` literals, key lookup/writes, and contains         | Closed             | `test_native_dict_string_key_read_update_insert_matches_vm`, `test_native_dict_bool_float_values_match_vm`, `test_native_dict_contains_true_and_false_matches_vm`, `test_native_dict_duplicate_key_last_wins_matches_vm`, `test_native_dict_missing_key_matches_vm_diagnostic`, `test_native_dict_alias_copy_releases_with_last_reference`, `test_native_dict_string_values_are_released_exactly_once`, `test_native_dict_phi_transfer_releases_exactly_once`, `test_native_dict_int_key_ir_module_matches_expected_behavior`, `test_native_dict_empty_literal_ir_module_length_and_membership`, `test_native_dict_empty_literal_missing_key_reports_e6008`, `test_native_dict_owned_string_key_is_released_exactly_once`, `test_native_dict_float_key_ir_is_rejected_with_location`, `test_native_dict_nested_value_is_rejected_with_location`, `test_native_dict_global_is_rejected_with_location`, `test_native_dict_closure_env_is_rejected_with_location`, `test_native_std_dict_function_is_rejected_with_location`, `test_native_dict_length_field_is_frontend_rejected_like_vm`    | Supported-set declaration: dictionary literals for `Dict(Int/Bool/String, Int/Bool/Float/String)` + reads/writes by key (missing key inserts, matching key updates, duplicate keys are last-wins) + `contains` (key membership) + `.length` (entry count) are within the supported set and produce the same values as the VM; a missing key uses E6008 with the same code and line as the VM (message `key not found: {key}`); container handles share the state block, copies retain, and `Drop`/the container destructor release exactly once (alloc == free, live == 0); `String` keys/values are accounted for by the container holder (insert retains, update first retains the new value and then releases the old value, and the destructor releases each entry), and a `String` value with no release fact in the value table is read as a borrow; nested `Dict`, `Float` keys, container globals, container closure envs, `std.dict` library functions, and `d.length` field access are rejected with a location or the same code; Int/Bool keys, empty dictionaries, and entry-count reads that are unreachable in source code are driven directly by synthetic IR acceptance criteria through the emission layer                                                                                                            |
| 18  | Container `Tuple` literals, constant indices, and field ownership  | Closed             | `test_native_tuple_arities_and_alias_match_vm`, `test_native_tuple_string_fields_are_released_exactly_once`, `test_native_tuple_parameter_and_return_match_vm`, `test_native_tuple_nested_field_is_rejected_with_location`, `test_native_tuple_global_is_rejected_with_location`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Supported-set declaration: `Tuple` literals (1–4 `Int`/`Bool`/`Float`/`String` fields), compile-time constant indices, and parameters/returns/`Phi` are within the supported set, and field values match the VM; tuple handles share a fixed field area, copies retain, and `Drop`/the tuple destructor release exactly once (alloc == free, live == 0); `String` fields are accounted for by the tuple holder; nested Tuple, Struct/Set/Dict fields, run-time indices, Tuple globals, and Tuple closure envs are rejected with a location; source out-of-bounds indices are rejected by the frontend with E1041, while synthetic IR constant out-of-bounds indices are rejected with a location in the analysis layer                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 19  | Container `Vec`/`Tuple` equality                                   | Closed             | `test_native_vec_equality_matches_vm`, `test_native_vec_equality_string_elements_are_released_exactly_once`, `test_native_tuple_equality_matches_vm`, `test_native_tuple_equality_string_fields_are_released_exactly_once`, `test_native_dict_equality_is_rejected_with_location`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Supported-set declaration: `Eq`/`Ne` for same-typed `Vec(T)` (T = `Int`/`Bool`/`Float`/`String`) and same-shaped `Tuple` (1–4 fields of the same type) are within the supported set and produce the same values as the VM; handles are compared first (the same object is always equal), followed by element/field comparison; `String` is compared by content and `Float` by the VM container deep_eq bit pattern (`NaN == NaN`, `0.0 != -0.0`); equality is read-only and neither retains/releases nor allocates, and `String` element/field reclamation remains the container destructor's responsibility; `Dict` equality (run-time E6007 in the VM), heterogeneous/differently shaped equality, and container ordering comparisons are rejected with a location; nested containers, container globals/closure envs, and iteration remain for later slices                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 20  | Container `Struct` construction, field reads/writes, and ownership | Closed             | `test_native_struct_construction_and_field_write_match_vm`, `test_native_struct_parameter_return_and_phi_match_vm`, `test_native_struct_alias_releases_with_last_reference`, `test_native_struct_string_field_is_rejected_with_location`, `test_native_struct_global_is_rejected_with_location`, `test_native_struct_equality_is_rejected_with_location`, `test_native_struct_nested_field_is_rejected_with_location`, `test_native_struct_as_vec_element_is_rejected_with_location`, `test_native_struct_closure_env_is_rejected_with_location`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Supported-set declaration: construction, field reads/writes, parameters/returns/`Phi`, and handle ownership for a `Struct` in the same module with 1–4 `Int`/`Bool`/`Float` data fields are within the supported set and produce the same values as the VM; constructors are synthesized in shared code by `lower::constructor`, and AOT pre-generates internal functions; `CreateStruct` uses `__yx_rt_struct_alloc`, and `LoadField`/`StoreField` perform typed GEPs according to the shape; handles are Shared, aliases/copies retain, local slots/returns/`Phi` are reclaimed according to release facts, and constructor returns are transfers; `String`/method/generic/zero-or->4 fields, nested Structs, a Struct as a Vec/Dict/Tuple element, closure envs, run-time field indexing, and Struct equality/ordering comparisons are rejected with a location; Struct globals are rejected during module analysis                                                                                                                                                                                                                                                                                                                                                                                                                 |

These twenty entries are the minimum delivery boundary of the equivalence ledger: **supported
entries must not be removed to make the result green**—the supported set only grows, and a green
result must not be obtained by removing a supported entry.

The executable ledger is the machine-readable `tests/aot-ledger.json`, reconciled by
`scripts/ci/check-aot-ledger.py` and integrated into CI's LLVM job: the ledger's target is the
integration-test target `native_aot`, and the twenty entry IDs and statuses are mechanically checked
against expectations embedded in the script; the ledger stores only IDs, statuses, and
acceptance-criterion names. **The decision text has this table as its sole source.** Backend unit
criteria (such as sequential writes and repeated writes in loops being legal, and single-arm merges
having only synthetic-IR-level evidence) are outside the ledger target and remain under “Supported
Set.”

**Ruling (2026-11-26)**:

- **B-i (entry form)**: The library API gains a project/multi-file entry point, while the CLI
  retains a single-entry file. A project native build follows the orchestration layer's discovery,
  merging, and initialization order (see “Supported Set”).
- **D (equivalence-ledger convention)**: Less is more——the ledger retains only the entries necessary
  to cover key decisions and rejection boundaries and does not use fixture count as a defense; the
  ledger provides the twenty-entry minimum set in the table above.

### 0. Closing the Value Contract (the Shared IR's SSA Producer)

This phase belongs to the shared IR's SSA producer, not to the AOT backend. Code locations:

- `src/middle/ir/`: dominance relations, SSA construction, and `verify_ssa` criteria;
- `src/middle/lower/`: `finalize_code_body` invokes construction after block splitting and before
  value-slot allocation;
- `src/backends/llvm/` consumes only verified IR and does not reconstruct SSA.

Three work units (implemented, commits `b503138b` / `ba482c8d` / `bdda6d53` / `aeb4cbea`):

- **SSA construction** (`construct_ssa` in `src/middle/ir/ssa.rs`): Performs SSA construction for
  every multiply defined or cross-block non-dominated `Operand::Value`——computes the dominator tree
  and dominance frontiers, inserts `Phi` at the beginning of join blocks, and renames according to
  dominance relations (new value numbering; `defining_block` records the true block label). `Locals`
  retain storage semantics; `Const`/`Arg`/`Global` are unchanged; initialization paths without a
  value table are skipped. The result satisfies: every `Operand::Value` has a single definition;
  every use is dominated by its definition; `Phi` incoming values cover every predecessor and are
  ordered by predecessor label.
- **Verifier completion** (`src/middle/ir/verify.rs`): The `verify_ssa` definition-uniqueness
  criterion is attached to `Operand::Value` ——`Locals` are storage, and a linear-scan allocator
  reuses slots by live interval, so multiple writes to the same slot are a legal form; a uniqueness
  requirement for `Locals` would conflict with slot-reuse semantics. At the same time, it includes
  criteria for “a value use is dominated by its definition” and consistency of `defining_block`,
  while retaining the use-before-def dominance check for named slots. The gate
  `scripts/ci/check-ir-verifier.sh` runs three criteria: `verify_loose` over all corpora,
  `verify_ssa` over production corpora, and negative self-tests (synthetic malformed IR must be
  rejected).
- **Baseline regeneration**: IR snapshots and corpus differential baselines are regenerated in the
  same commit, and the diff is manually reviewed; the `translator`'s `Phi` expansion semantics do
  not change, and VM and `.42` behavior is guaranteed by corpus differentials.

**Release evidence**: `verify_ssa` is fully green over production corpora; snapshot and corpus diffs
have been manually reviewed; local gates pass; every `Operand::Value` has a single definition and
all uses are dominated.

**Boundaries**: This phase does not change language semantics, add user-visible behavior, or alter
the storage semantics of `Locals`, and it does not reconstruct SSA in L4. Dominance-frontier
handling in unreachable blocks and on back edges is covered by unit tests; full snapshot drift
caused by rebuilding the value table is expected and is reviewed manually under the
baseline-regeneration process.

**Decision (2026-11-25)**: The value contract uses full SSA, constructed by the producer; the AOT
branch carries this work, with the code placed in the middle layer. The shared IR's “shape
transition” does not itself include a production `Phi`; closure of the production `Phi` is described
under “Phases and Dependencies,” Phase 0.

## Construction Order and Deliverables

**Dependencies**: Toolchain → native example; after both the native example and shared SSA are
satisfied, proceed to production code generation. Next determine native value and resource
lifetimes, then add FFI and concurrency. Each batch is delivered by an implementer with artifacts
and reproduction steps, and an independent verifier reviews its release conditions. Corpus
differentials begin with the first executable and are not deferred until immediately before release.

### 1. Stabilize the Build Environment and Isolate LLVM Dependencies

- **Implementation**: The build lead selects and pins compatible versions. Record the host, target
  triple, LLVM version, system link driver, target runtime-library location, and acquisition method.
  Use LLVM's `TargetMachine` to set the target triple and `DataLayout` for the module; object layout
  must not use the sizes of host Rust types.
- **Deliverable**: Two reproducible build channels. The no-LLVM channel builds the default CLI, VM,
  and Wasm Playground; the LLVM channel builds the optional backend. The
  [existing CI](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/.github/workflows/ci.yml)
  uses `--all-features`; these jobs explicitly prepare the pinned LLVM and do not remove the feature
  merely to make the build pass.
- **Pinned combination**: Inkwell 0.11.0, LLVM 23.1, target `x86_64-unknown-linux-gnu`; system `cc`
  compiles and links the minimal C ABI runtime in `src/backends/llvm/runtime.c`. `YAOXIANG_CC` can
  select another C driver. Official builds set `LLVM_SYS_231_STRICT_VERSIONING=YES` to reject a
  mismatched LLVM major version. The batch tool uses `python scripts/dev/scratch.py build <batch>`
  and `python scripts/dev/scratch.py build <batch> --features llvm` to select the default engine and
  LLVM engine respectively.
- **Release**: A no-LLVM environment can complete the default build; an environment with LLVM can
  verify modules, generate object files, link, and run. Also verify the two failure modes of a
  missing linker and an LLVM major-version mismatch, distinguishing environment errors from
  source-program errors.

### 2. Deliver the First Real Source Program Without Waiting for the Shared IR's SSA Refactoring

- **Input**: Have the existing Driver compile a single-file script. Accept only data flow whose
  types can be determined from constants, known function signatures, and straight-line instructions.
  Support `Int`, `Bool`, direct calls, returns, top-level initialization, and the minimal assertion
  entry needed to observe results. No general standard-library support is promised.
- **Generation**: First use `verify_ssa` to exclude structural errors, then check the type basis for
  each instruction against the subset. Declare functions first, then translate function bodies and
  module initialization. For scripts, invoke only the initialization sequence; do not search for
  `main` again by name. In order, perform LLVM module verification, object-file emission, and
  linking. Deliver the final file only after linking succeeds; a failure does not overwrite the last
  successful artifact.
- **Commands**: Enter the native path through `yx build demo.yx --emit exe`, and retain the existing
  bytecode path through `--emit bytecode`. This batch does not flip the default value of a bare
  `build`.
- **Positive and negative examples**: Have the script pass arguments to an arithmetic function and
  compare the return value through the existing
  [`std.assert.assert` contract](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/std/assert.rs).
  A correct expectation exits normally; after deliberately changing the expectation, both the VM and
  the native program report E6005 at the same source line. Assertion symbols are resolved through
  existing export bindings and are not special-cased in the compiler by sample filename. A source
  program's function return value is not temporarily defined as the process exit code.
- **Stopping condition**: If the input contains an unknown type, an unproven indirect call, or a
  reachable unsupported instruction, the build fails explicitly and identifies the source without
  producing a partial artifact or falling back to the VM. A segment of code is not skipped when it
  cannot be proven unreachable. A prototype failure is a capability boundary and does not change
  whether the same program is valid in the VM.
- **Release**: Obtain VM, native O0, and native O2 results from the same source. Run the native
  artifact in an environment containing only the target system's basic libraries; it carries neither
  LLVM, a compiler, nor a bytecode interpreter. Hand-assembling LLVM modules, checking only for exit
  code 0, or merely saving `.ll` files cannot replace this validation.

### 3. Connect the Production Shared IR and Expand to Control Flow and Multiple Files

**Prerequisites are determined by artifacts, not dates.** Check against the SSA design and
architecture document: the compiler genuinely produces per-value types, distinguishes writable
storage from single-assignment temporary values, and represents predecessor and merge values;
`verify_ssa` passes on production IR containing branches and loops. When quantities, parameters, or
proved fields are involved, also check the corresponding erasure contracts; do not treat every
generic original as already erased. If any condition is missing, retain Batch 2 and do not expand
the support declaration.

1. First construct basic blocks, then translate instructions and complete each `phi`'s predecessor
   inputs. Map SSA values directly to LLVM values, and use storage for addressable mutable locals.
   For still-reachable stack instructions, verify stack depth and element types along the
   control-flow path before elimination; reject inconsistent predecessors rather than allowing
   invalid IR to enter the optimizer.
2. Declare call targets using their monomorphized signatures. Projects use the qualified names,
   global slots, and initialization order provided by the orchestrator. Bin executes initialization
   first and then invokes the designated entry point; Script does not implicitly call `main` even if
   it defines one. Errors in dependency-module initialization use that module's file identity rather
   than always being attributed to the entry file.
3. Validate both branch paths, loop back edges, direct cross-module generic calls, imported
   initialization order, and exactly one explicit call to `main` from a script using the same
   source. Use one erroneous input to validate the diagnostic file and line. The production path
   removes prototype-specific adaptations after covering the prototype and does not retain two
   instruction translators.

### 4. Link the Native Runtime, Then Add FFI and Concurrency

| Delivery slice                   | Implementation boundary                                                                                                                                                                                                                                                                                                                                     | Acceptance example                                                                                                                                                                                                                                                        |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Values, closures, and resources  | Statically link the required runtime through a narrow C ABI. Define string byte length and ownership, container layout, closure environments, and release parties. Consume the IR's `Drop`, `RcNew`, `ArcNew`, and similar operations; do not redo ownership analysis in the backend. Basis: [ownership design](../../rfc/accepted/009-ownership-model.md). | A closure still reads a captured value after leaving its defining scope; a moved value is not destroyed twice; normal returns, early returns, and `?` propagation release their respective resources exactly once in the contracted order.                                |
| Foreign-function interface (FFI) | Consume bindings and known signatures, distinguishing standard-library handlers from external C symbols. Convert arguments and return values according to the target ABI; do not treat Rust enum or closure layouts as C layouts. Basis: [FFI core mechanism](../../rfc/accepted/026-ffi-core-mechanism.md).                                                | Compile a C test library with a real signature using the same target toolchain, and pass values back and forth between YaoXiang and C. Cover null pointers, string boundaries, and missing symbols; merely checking that a simple call does not crash is insufficient.    |
| Concurrency                      | Consume the `ExecutionPlan` carried by `Spawn` and `SpawnFromList`, and pass the task entry point, environment, and dependencies to the scheduler. Sequential code does not start a scheduler. Basis: [runtime architecture](../../rfc/accepted/008-runtime-concurrency-model.md), [concurrency semantics](../../rfc/accepted/024-concurrency-model.md).    | Dependent tasks consume results in order, conflicting resources are not accessed concurrently, and task failures propagate to the caller. For independent tasks, accept only the permitted results and do not define one particular thread-scheduling order as semantics. |

Each slice starts from IR generated by the producer. If a necessary layout, type, or release fact is
missing, open work in the layer that owns that fact first; do not fill the interface with a guessed
layout. The runtime ABI is treated as an internal interface at this stage and does not promise
compatibility for third-party user linking.

## Runtime ABI Conventions (First Version, Internal Interface)

This section fixes the calling convention between the compiler and the native runtime. Equivalence
criteria observe only behavior—exit codes, standard output, and structured diagnostic codes and
locations; internal representations may therefore evolve, but function signatures must not change
for the current slice: later slices use the extension positions reserved here. The design basis is
RFC-018 §4's instruction translation table (`String` is `{ ptr, len }`) and the C-marshalling
direction in [RFC-026](../../rfc/accepted/026-ffi-core-mechanism.md).

### Value Kinds and Passing Conventions

| Language value | LLVM representation | Passing convention | Notes                                                                                                                                                                                             |
| -------------- | ------------------- | ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Void`         | None                | Occupies no slot   | No return value and no parameters                                                                                                                                                                 |
| `Bool`         | `i1`                | By value           | Zero-extended to `i64` before entering the runtime                                                                                                                                                |
| `Int`          | `i64`               | By value           | See checked arithmetic entries below                                                                                                                                                              |
| `String`       | `{ i8*, i64 }`      | By value           | `ptr` is the address of the first UTF-8 byte, and `len` is the byte count                                                                                                                         |
| `Vec(T)`       | `ptr`               | By value           | Address of the container state block (`data`/`len`/`cap`/`elem_size`); the 32-byte object header precedes it; element type `T` accepts only four scalars (S4.1)                                   |
| `Dict(K,V)`    | `ptr`               | By value           | Address of the container state block (`data`/`len`/`cap`/`key_kind`/`value_kind`); the 32-byte object header precedes it; K accepts only `Int`/`Bool`/`String`, and V accepts four scalars (S4.2) |

The two fields of `String` are split and passed by value to runtime entries (`i8*, i64`), rather
than passing the aggregate: the runtime is C and does not depend on LLVM struct-passing conventions.

### String Layout

- `len` is the UTF-8 byte count, not the code-point count.
- Strings are not NUL-terminated, and their contents may contain zero bytes; the runtime always
  handles them using the explicit length and prohibits NUL-delimited operations such as `strlen` /
  `strcmp` / `printf("%s")`. The end-to-end criterion for this contract is constant output
  containing an embedded NUL (`test_native_embedded_nul_stdout_matches_vm`): replacing
  `__yx_rt_print_str`'s `fwrite(ptr, 1, len)` with `fputs(ptr)` makes it fail.
- Reachable forms containing NUL include both **raw NUL bytes** in source code and the two **escape
  spellings** `\0` / `\u{0}`: the frontend's `decode_escape` `0` arm and its `u{...}` code-point
  decoding both turn them into actual NUL bytes that enter IR (`string.len("a\u{0}b")` is 3 in both
  the VM and AOT, and the output is `61 00 62 0a`). All three spellings' bytes are carried by the
  same `{ptr, len}` materialization path; L4 materializes from IR facts and does not distinguish how
  the literal was spelled in source code. Acceptance criteria
  `test_native_embedded_nul_stdout_matches_vm` and `test_native_embedded_nul_comparison_matches_vm`
  use the raw-byte spelling to pin down this path (VM and AOT both output `61 00 62 0a`).
- `String` has two sources: static literals (global constants in the read-only section with process
  lifetime) and owned strings (heap allocations from `__yx_rt_str_concat`).
- **Both sources have a 32-byte object header** (S3.2): the header immediately precedes the payload,
  the value shape remains `{ ptr, len }`, and the handle used by `retain`/`release` is always `ptr`.
  A literal's header is in the read-only section and its count is the immortal sentinel
  `UINT64_MAX`; both entries short-circuit and return **before any write**——literals are never
  released and never cause a write to a read-only page.
- Literals are materialized as **raw byte arrays** (without a NUL terminator and without using NUL
  as a boundary): `len` in `{ptr, len}` is the true byte count, and a constant containing an
  embedded NUL is written in full. Batch 4.6 fixed precisely `build_global_string_ptr` (the C-string
  path), which truncated at the first NUL while `len` still used `str::len()`, producing an existing
  mismatch between length and stored bytes; acceptance criteria
  `test_native_embedded_nul_stdout_matches_vm`, `test_native_embedded_nul_comparison_matches_vm`.
- Ownership is a **compile-time fact**: the IR's release plan determines who releases at which
  statement boundary, and L4 filters only by whether release is provable and does not redo ownership
  analysis; runtime ownership markers are not carried in values.
- There are two user-visible length conventions, which must not be mixed: the `StringLength`
  instruction returns the byte count for `String` (and the element/entry count for containers);
  `std.string.len` and the built-in `len` return the code-point count for `String`. The caller
  chooses according to semantics; the ABI does not unify them.

### Heap Object Header and Reference Counting (S3.1 / S3.2 / S3.3 / S3.4)

- Every heap object allocated by the runtime has a 32-byte header before its payload: `refcount`,
  `kind`, `size`, and a destructor-function pointer. The value shape does not change——the caller
  receives the payload pointer and the header precedes it; four fixed-width u64 header fields keep
  the payload 16-byte aligned. `kind` currently has seven diagnostic tags: closure environment (1),
  owned string (2), literal (3), `Vec` container (4), `Dict` container (5), `Tuple` (6), and
  `Struct` (7); **the sole criterion for immortality is the count sentinel
  `UINT64_MAX`**——`retain`/`release` return upon seeing it before any write (a literal's header is
  in the read-only section, so writing it would crash). The destructor slot is non-null for four
  object classes: closure environments (the emission layer generates a function that 「releases
  `String` fields one by one」 according to the env layout), `Vec(String)` containers (the runtime's
  `__yx_rt_vec_string_destroy` releases elements one by one; see “Container (Vec)”), `Dict`
  containers (the runtime's `__yx_rt_dict_destroy` releases each entry according to the key/value
  kinds in the state block; see “Container (Dict)”), and `Tuple` (generated by the emission layer
  according to the shape, releasing only `String` fields; see “Container (Tuple)”). Owned strings
  and literals register NULL, and `release` does nothing for NULL.
- `__yx_rt_env_alloc` returns a payload pointer with refcount = 1 (the creation point adopts it);
  `__yx_rt_vec_alloc` returns a state-block pointer with the same refcount = 1 (the data area is
  allocated separately and moved during growth); `__yx_rt_retain` takes one reference;
  `__yx_rt_release` releases one reference and, when the count reaches zero, first invokes the
  destructor and then poisons and frees (the destructor must read `String` fields/elements in the
  payload, and poisoning would overwrite them with `0xDD`). Both entries do nothing for null (a
  non-capturing closure's `envptr` is null), so creation and release points need not branch on
  whether capture occurred.
- All ownership-consumption rules on the AOT side are implementation-level ABI accounting; the sole
  source of release points remains the IR's `Drop` facts (S3.4 releases environment fields through
  the environment destructor when the count reaches zero and does not add an IR release point);
  after #614, L4 no longer filters `Drop(Local)` and does not add release points:
  - **R1 creation immediately holds the reference**: `MakeClosure` allocates the env (refcount = 1),
    and writing the destination adopts it without retaining again.
  - **R2 copy immediately retains**: Before writing a value with an object header into a new
    location, `Move`/`Load`/`Store` retains it; parameter binding (a `Local` destination, an `Arg`
    source) is a borrow and does not add a holder; a `Phi` incoming value is retained when its edge
    is registered (except for the single-use transfer described below), and the insertion point is
    before the predecessor block's **terminator instruction** (a basic block cannot contain
    instructions after its terminator, or module `verify` fails). Closure-typed `Phi` has no
    producer in the real Driver (a closure value either lands in a local slot or is transferred as
    an argument/return value), and the order and count of edge retains are pinned by the synthetic
    IR criterion `test_native_closure_phi_edge_retain_is_released_exactly_once`: each of the two
    incoming values takes one edge, alloc = free = 2, and live = 0; removing the edge retain would
    turn the source definition's `Drop` into a double release, while placing the retain after the
    terminator would make the entire module invalid. Reading an operand itself does not retain.
    Starting with S3.2, `String` uses the same accounting and adds two previously absent holders:
    the `String` read by `LoadUpvalue` (a new value holder) and a `String` environment field of
    `MakeClosure` (an environment-object holder)——without these, the source value's `Drop(Value)`
    would leave the environment field dangling.
  - **R2 container-exit release (S4.1/S4.2)**: When a container value's binding/argument/return is
    recorded as a **Move** by the ownership layer, the source slot no longer enters the release plan
    (there is no `Drop(Local)` for it in this function). The AOT calling ABI is a **borrow** (the
    callee does not own arguments; R2/R3 both use copy/duplicate semantics), so this reference is
    still released by the caller at scope exit: the emission layer performs one 「read slot value →
    release → write zero」 on every `Ret` path for a slot that is outside the frame prefix, has type
    `Vec`/`Dict`, and has no `Drop(Local)` fact (`implicit_local_releases`). These slots are
    zero-initialized in the entry block, and `release(null)` does nothing on paths where they were
    never written. Frame-prefix slots (parameters / env) are borrowed references from the caller and
    are never released here. Acceptance criteria
    `test_native_vec_alias_copy_releases_with_last_reference` and
    `test_native_vec_string_element_returned_is_owned_exactly_once` (alloc == free, live == 0). This
    is consistent with the contract at the head of release.rs: when release points are insufficient,
    the backend tightens them further according to IR facts.
  - **R2 `Phi` single-use incoming transfer exception (S3.5, including `Vec` starting in S4.1 and
    `Dict` starting in S4.2)**: When the source value of a `Phi` incoming value is a `String`,
    `Vec`, or `Dict` and all four guards hold, the emission layer **skips the R2 retain for that
    edge** and directly transfers the reference held by the source value to the `Phi`. The four
    guards are: ① the value's type is `String`/`Vec`/`Dict`, and its only use in the whole function
    is this incoming value (`Drop`, `Ret`, call arguments, and uses by other `Phi` values all count
    as uses); ② the value is defined within the incoming value's predecessor block; ③ the
    predecessor block has only one successor, and that edge is unconditional (the predecessor ends
    with `Jmp` to the successor's first block, or falls through into the next block by layout——the
    `if` else arm is the latter: there is no `Jmp` instruction at the block's end); and ④ the `Phi`
    is in that successor block. After the transfer, the source value has no use point in the
    function and therefore has no copy requiring release; incoming values not matched by these
    guards retain the original edge-retain semantics (the source value's reference still has a
    release point). `Closure`-typed incoming values are not included in this exception.
  - **R3 return immediately transfers**: The callee's `Ret` transfers the reference to the caller,
    and the `Call`/`CallDyn` destination adopts it. Borrowed operands have two conventions: a
    closure value (transfer semantics) used by `Ret` is rejected with a location because it would
    transfer a reference not owned by the callee; a `String` (RFC-009's Dup table: `Arc<str>`) and a
    `Vec`/`Dict` container handle used by `Ret` are **copies**: the emission layer retains first and
    then transfers, and the caller adopts its own reference (a container handle is a shared heap
    object, following the same convention as `String`; if the source slot has already been moved
    out, see the preceding container-exit release rule).
  - **R4 release immediately removes**: `Drop(Value)` releases the reference held by that value and
    removes the value from the emission layer's value table (the IR guarantees that it is not read
    afterward; another read fails loudly). `Drop(Local)` follows #614's sole fact (exactly one per
    slot, at scope exit, with no subsequent read) and releases and zeroes a slot with an object
    header (S3.3); `Drop(Global)` has the same form as a local slot——read slot value → release →
    write zero to the slot, while scalar globals are no-ops (S3.4). An env field is not a `Drop`
    form: `String` fields are released by the environment destructor when the environment count
    reaches zero (S3.4); a container's element/entry area is released by the container destructor
    when the count reaches zero (S4.1/S4.2; see “Container (Vec)” and “Container (Dict)”).
- **Test diagnostic channel**: When `YX_RC_TRACE=1` is set, the runtime writes one line to stderr
  `yx-rc: alloc=<n> free=<n> live=<n>`, and reports an error and exits for a duplicate release or a
  retain on an already released object; it also poisons the payload after release. With the variable
  unset, it produces zero output. This channel serves only acceptance criteria, does not change
  stdout or the exit code, and is not an external contract.
- **Coverage boundaries**: The allocation surface covers closure environments, owned strings, `Vec`
  containers (S4.1), and `Dict` containers (S4.2). After #614, local slots with an object header are
  reclaimed by `Drop(Local)` at scope exit, frame-prefix Drops are rejected by analysis-layer
  criterion D1, and scalar slots are no-ops; starting with S3.4, closure-environment `String` fields
  are reclaimed with the environment, and the consumption path for `Drop(Global)` has also landed.
  **Global-slot reclamation remains unsupported**: lower does not produce `Drop(Global)` (there are
  zero production sites), and release facts for module-init temporary values are missing (issue
  [#591](https://github.com/ChenXu233/YaoXiang/issues/591)) ——an owned string created during init
  has only the retain at the write point and no `Drop(Value)`; merely adding emission consumption of
  `Drop(Global)` cannot make the global-slot path satisfy `alloc == free`. Conservative gaps
  involving dead defs, wrapped values, and `Ret` anchors still leak only and never release early.
  The phi-only gap has converged only on edges matched by S3.5's four guards: a value defined
  outside the predecessor block, a predecessor with multiple successors or a conditional edge (only
  one block-level successor after deduplicating a conditional branch), a value used by multiple
  `Phi` values, and `Closure`-typed incoming values still follow R2 retain and leak (they leak only
  and do not release early); this document does not claim that every phi-only leak is fixed. The
  reclamation claim is that 「value paths (including `Phi` single-use edges matched by S3.5), local
  slots (S3.3), env fields (S3.4), and containers (S4.1/S4.2: handle paths and element/entry areas
  according to their respective release facts/container destructors) are reclaimed according to
  their respective release facts; global slots and container globals remain unsettled」. Known
  container-side boundaries: `Vec`'s growable append (writing `idx == len`) and `Dict`'s
  key-membership `contains` are supported; iteration/nested containers, run-time-length
  construction, `std.list` and `std.dict` library functions, and `d.length` field access are not in
  the supported set (library functions are rejected with a location at the call site); a `String`
  index result explicitly unknown in the value table is read as a borrow (IR has no release fact),
  and acquires its own reference only in a transfer position; conservative gaps involving dead defs
  and wrapped values still 「leak only, without releasing early」.

### Closure Value (Batch 5.1 Stage One / S6.2a Capture)

- The in-memory shape of a function value is `{ i8* fnptr, i8* envptr }` (the `{ ptr, ptr }`
  struct); a non-capturing closure's `envptr` is null.
- The closure function ABI has one additional hidden `env` pointer (`ptr`) in the **first
  position**, and its remaining parameters and return type are the same as for an ordinary function;
  a non-capturing function body does not read it.
- `CallDyn` does the following: extract the two fields, pass `envptr` as the first argument and the
  remaining arguments by value, and perform an indirect call through the function pointer in
  `fnptr`; the return type comes from the target value table/slot type.
- The environment layout (S6.2a) uses the same convention as `FnView::env_len` in
  `src/middle/ir/verify.rs`: the closure layer's frame prefix `0..env.len()` is laid out from the
  env, and IR parameters occupy `env.len()..env.len() + params.len()`; `LoadUpvalue(i)` reads
  `env[i]`. This agrees bit for bit with the VM's `final_args = env + args` (`Frame::with_args` lays
  arguments into `slots[0..]`), so both backends read the same slots.
- The layout has only one source, the creation point: the existing type facts of each
  `MakeClosure.env` operand (the value table's `ValueInfo.ty`, a typed slot, or a constant), with
  usable field types `Int`/`Bool`/`Float`/`String` (a `String` field is `{ ptr, len }`, copied by
  value as a borrowed view). All creation points for the same closure target must agree bit for bit;
  otherwise they are rejected with a location.

### Closure Environment (Curry)

- **Heap environment**: When `MakeClosure` executes, it calls `__yx_rt_env_alloc` to allocate a
  structure typed by the layout (literal structures such as `{ i64 }`, `{ i1 }`, `{ f64 }`, and
  `{ i8*, i64 }`), then stores the env operands **one by one by value**, and the function value
  holds only that pointer. Byte size is obtained from the target data layout's `store size`, not
  manually calculated offsets; the module carries the target triple and data layout before emission,
  so the two do not calculate separate ABIs.
- **Allocation failure** causes `__yx_rt_env_alloc` to write directly to stderr and exit with code
  1——returning null would allow subsequent field writes to pass through a null pointer, producing
  silently incorrect values.
- **Reclamation (S3.1 / S3.4)**: The environment is a reference-counted object with an object
  header. The creation point adopts one reference (refcount = 1), copy points retain, `Drop(Value)`
  releases, and the runtime frees it when the count reaches zero. Accounting rules (R1–R4) are
  described under “Runtime ABI Conventions (First Version)” → “Heap Object Header and Reference
  Counting.”
- **Field reclamation (S3.4)**: A `String` field held by the environment is one reference owned by
  the environment object. The creation point retains once when storing the field; when the
  environment count reaches zero, the runtime first invokes the **environment destructor** (the
  `void(ptr)` in the object header's destructor slot), and the destructor releases each `String`
  field exactly once before poisoning and freeing. The destructor is generated by the emission layer
  according to the env layout, cached by closure target, emitted only once per target, and has
  internal linkage; a layout without `String` fields registers a null destructor, and the runtime
  entry does nothing for null. `Int`/`Bool`/`Float` fields do not participate in reference counting,
  and the destructor does not touch them. A value read by `LoadUpvalue` remains a new holder (retain
  remains unchanged).
- **Local-slot reclamation boundary (S3.3 / #614)**: L3's sole release fact guarantees exactly one
  `Drop(Local)` per slot, at scope exit, with no subsequent read on any path; L4 no longer filters
  and releases + zeroes slots with an object header, while scalar slots are no-ops; local assertions
  are D1 no frame-prefix release, D2 one Drop per slot, and D3 no read after Drop. Writing zero is a
  fallback: if the upstream fact is broken, reading a released slot degenerates to a deterministic
  empty value rather than a dangling-pointer UAF.
- **Read-only**: The curry environment has no write path, so `StoreUpvalue`/`CloseUpvalue` are
  rejected with a location (see rejection boundaries).
- **Cross-invariant with String (S3.4 implemented)**: A `String` field is copied by value as a
  borrowed view and at the same time is one reference owned by the environment object——environment
  creation retains every `String` field, and the environment destructor releases them; the two must
  be paired: omitting retain leaves the environment field dangling after release, and omitting
  release prevents the count from reaching zero. Literal fields short-circuit on both sides because
  of the immortal sentinel.
- Acceptance criteria: `test_native_curry_env_matches_vm` (VM and O0/O2 exit codes and stdout are
  byte-for-byte identical); `test_native_curry_env_is_freed_when_closure_dies`,
  `test_native_curry_env_copy_keeps_environment_alive`,
  `test_native_curry_env_passed_as_argument_is_not_freed_by_callee` (alloc == free);
  `test_native_curry_env_local_slot_is_released_exactly_once` (a named local slot is released
  exactly once), `test_native_curry_env_string_field_is_released_with_environment` (a `String` field
  is reclaimed with the environment),
  `test_native_closure_env_with_two_string_fields_is_released_exactly_once` (each of two fields is
  released once), `test_native_curry_env_without_string_fields_is_not_released_extra` (an
  environment with no fields is not released extra times),
  `test_native_closure_env_copy_releases_fields_with_last_reference` (synthetic IR: fields are
  released with the final environment reference),
  `test_native_local_slot_in_loop_body_is_released_each_iteration` (the loop body is released on
  each iteration, providing a contrast with the still-leaking global-slot path);
  `test_native_expression_lambda_load_upvalue_matches_vm` pins the same `LoadUpvalue` value-reading
  path.

### Container (`Vec`, S4.1)

- **Value shape**: `Vec(T)` is a **container-state-block** pointer handle (LLVM `ptr`). A 32-byte
  object header precedes the state block (`data`/`len`/`cap`/`elem_size`) (`kind` = container), and
  the element data area is allocated separately. Neither length nor data pointer is part of the
  value shape: the handle is a shared heap object, and copying merely copies the pointer (R2
  retain); append/growth changes the same state block, so **all aliases see** the new length and
  data address. Growth reallocates the data area, and the emission layer retrieves `data` from the
  state block on every index (`__yx_rt_vec_data`) instead of caching an address by value. T accepts
  only the four scalars `Int`/`Bool`/`Float`/`String`; nested containers, `Dict`/`Set`/struct, and
  closure elements are rejected with a location in the analysis layer, and their layouts are not
  guessed.
- **Allocation**: `AllocArray` accepts only a **constant length** (list literals), and the emission
  layer obtains the element's store size from the target data layout and calls
  `__yx_rt_vec_alloc(elem_size, len, destroy)`. Initial capacity is at least 4 elements (or `len`
  when larger), and the data area is zero-initialized as a whole (calloc), so an empty `Vec(String)`
  element is `{ NULL, 0 }`. The header's `size` is the **state-block byte count**; the element count
  is provided only by the state block's `len` ——the runtime does not store another length in the
  header. Destructor slot: scalar containers register `__yx_rt_vec_destroy` (free the data area),
  and `Vec(String)` registers `__yx_rt_vec_string_destroy` (release each element + free the data
  area).
- **Indexing and append**: The read path checks `0 <= idx < len` (`__yx_rt_vec_read_check`), and the
  write path checks `0 <= idx <= len` (`__yx_rt_vec_write_check`); `idx == len` is an
  **append**——the runtime grows by at least 2× (zeroing the new capacity range), increments
  `len += 1`, and then writes the value, producing the same result as the VM's `StoreElement` for
  `List` append. Negative indices, reads with `idx >= len`, and writes with `idx > len` all use
  E6003, and failure diagnostics compare only the E code, file, and line. Writing an existing slot
  is an **in-place write** (visible through aliases): a `String` element first retains the new
  value, overwrites, and then releases the old value; the old value in an appended slot is a
  zero-initialized null, so release does nothing; scalar elements are written directly. Reading a
  `String` element creates a **new holder** (R2 retain), paired with the `Drop(Value)` inserted by
  lower for the index result.
- **Borrowing rule (index results explicitly unknown in the value table)**: Lower's forward type
  inference does not cover index forms, so `LoadIndex`'s `ValueInfo.ty` is often explicitly unknown,
  and IR therefore has no `Drop(Value)` release fact for it. The analysis layer supplies the element
  type from the instruction form (`instruction_typed_values`) and marks a `String` result consumed
  only by reads as borrowed (`borrowed_index_results`)——reading does not retain, and consumption
  points treat it as borrowed; read-only consumption (comparison / printing / length / writing into
  another holder, where that holder retains) therefore neither leaks nor requires a fabricated
  release point. When it appears in a transfer position (`Ret` under R3 or a `Phi` single-use
  incoming value), it still acquires its own reference; a `Drop` of a borrowed result is rejected
  with a location.
- **Length**: `StringLength` returns the element count for `Vec` (consistent with the design
  document's “two user-visible length conventions”; the `String` byte-count path has no producer in
  this slice and is rejected with a location).
- **Reclamation**: The handle path and element area are accounted for separately according to
  release facts——copies retain; `Drop(Value)` / `Drop(Local)` release and cause the container
  destructor to release each element when the count reaches zero; a borrowed `Ret` is a copy, and an
  owning `Ret` is a transfer. A moved local slot has no `Drop(Local)` fact (the ownership layer
  records the move as 「the source slot has been handed off」), while the AOT calling ABI is a
  borrow——such slots receive one additional release at scope exit from the emission layer (see “Heap
  Object Header and Reference Counting” → R2 container-exit release), and slots are zero-initialized
  in the entry block. The `Phi` single-use incoming transfer rule (S3.5) applies equally to `Vec`.
  Acceptance criteria `test_native_vec_string_elements_are_released_exactly_once`,
  `test_native_vec_borrowed_element_read_is_not_leaked`,
  `test_native_vec_string_element_returned_is_owned_exactly_once`,
  `test_native_vec_phi_single_use_transfer_releases_exactly_once` assert `alloc == free` and
  `live == 0` under O0/O2.
- **Coverage boundaries**: The allocation surface covers only list literals and container
  construction (constant length); **growable append is supported** (writing `idx == len`, growing by
  at least 2×, visible through aliases). Iteration/`contains`/nested containers, run-time length
  construction (`Vec(T)()` with `len = n`), container globals, and container closure envs are left
  for later slices. `std.list`'s `push`/`append` have been expanded directly at the call point since
  lowering (b4635bfe0) into an end write (`StringLength` + `StoreIndex`), so IR no longer produces a
  protocol Call; AOT executes it through the existing 「write `idx == len`」
  path with the same result as the VM (decision of 2026-12-16: the supported set changes from
  located rejection to equivalent execution, replacing the original rejection clause); the remaining
  `std.list` library functions and the instruction-level growable-append boundary are unchanged, and
  source code can still directly write `xs[xs.length] = v`.

### Container (`Dict`, S4.2)

- **Value shape**: `Dict(K, V)` is a **container-state-block** pointer handle (LLVM `ptr`). A
  32-byte object header precedes the state block (`data`/`len`/`cap`/`key_kind`/`value_kind`)
  (`kind` = `Dict`, 5), and the entry area is allocated separately. Neither length nor entry pointer
  is part of the value shape: the handle is a shared heap object, and copying merely copies the
  pointer (R2 retain); insertion/update changes the same state block, so **all aliases see** the new
  entry. K accepts only `Int`/`Bool`/`String`, and V accepts `Int`/`Bool`/`Float`/`String`; nested
  containers, aggregates, closure keys/values, and `Float` keys are rejected with a location in the
  analysis layer, and their layouts are not guessed.
- **Entry layout**: The entry area is a contiguous sequence of `[key slot][value slot]` records,
  whose slot widths are determined solely by kind tags (`Int`/`Bool`/`Float` are 8 bytes, and
  `String` is a 16-byte `{ptr, len}`), and the entry stride = key-slot width + value-slot width. The
  layout is a **single source of truth** in the runtime: the emission layer does not GEP into the
  entry area and instead places keys/values in **stack slots preallocated in the entry block** (one
  each for keys and values——the key and value of `Dict(String, String)` do not share a slot even
  when they have the same type, or a later value would overwrite an earlier key) before passing
  pointers to runtime entries. Loop indices do not dynamically allocate an `alloca` on each
  iteration.
- **Kind tags** (a cross-ABI constant table, with the emission layer's
  `ContainerScalar::runtime_slot_tag` and the runtime's `YX_DICT_SLOT_*` matching value by value):
  `Int` = 0, `Bool` = 1, `Float` = 2, `String` = 3. Key positions contain only 0/1/3, and value
  positions contain 0..3.
- **Allocation and capacity**: `__yx_rt_dict_alloc(key_kind, value_kind)` allocates the state block
  and a **zero-initialized** entry area with capacity for at least 4 entries (calloc). The
  destructor registers `__yx_rt_dict_destroy` (release each entry according to the key/value kinds
  in the state block, then free the entry area). Insertion at the capacity limit grows by at least
  2×, and the new capacity range is zeroed.
- **Lookup/insertion/update**: Linear lookup compares keys according to key kind——`Int`/`Bool` read
  back 8 bytes for comparison, while `String` compares `{ptr, len}` **contents** (the same
  convention as the VM's HashMap key equality, without looking at addresses). Inserting a missing
  key retains the new key/value; when an existing key matches, it **first retains the new value,
  overwrites, and then releases the old value** (new and old being the same object produces a
  net-zero count and does not self-release). Duplicate keys are last-wins. A missing-key read
  reports E6008 `key not found: {key}` + a location (using the same convention as the VM's
  `format!("{}", key)`: Int in decimal, Bool as true/false, and String as raw bytes), and exits with
  code 1.
- **contains and length**: `Contains` opens only Dict key-membership determination (true on a hit /
  false on a miss, with no error; a null handle behaves as an empty dictionary); `StringLength`
  returns the entry count for Dict.
- **Reclamation**: The handle path and entry area are accounted for separately according to release
  facts——copies retain; `Drop(Value)` / `Drop(Local)` release and cause the container destructor to
  release keys/values entry by entry when the count reaches zero; a borrowed `Ret` is a copy, and an
  owning `Ret` is a transfer. A moved local slot receives one additional release at scope exit from
  the emission layer. The `Phi` single-use incoming transfer rule applies equally to `Dict`.
  Acceptance criteria `test_native_dict_string_values_are_released_exactly_once`,
  `test_native_dict_owned_string_key_is_released_exactly_once`,
  `test_native_dict_alias_copy_releases_with_last_reference`,
  `test_native_dict_phi_transfer_releases_exactly_once` assert `alloc == free` and `live == 0` under
  O0/O2.
- **Source-level boundaries**: A dictionary literal's keys may only be string literals (the parser's
  Dict grammar), and `{}` is an empty block rather than an empty dictionary (SPEC syntax §1.6.4,
  Plan B; an empty dictionary uses `std.dict.new()`, while `std.dict` is not in this slice);
  `d.length` field access is rejected by the frontend with E1053. Therefore Int/Bool keys, empty
  dictionaries, entry-count reads, and owned `String` keys are driven directly by **synthetic IR**
  acceptance criteria through the emission layer:
  `test_native_dict_int_key_ir_module_matches_expected_behavior`,
  `test_native_dict_empty_literal_ir_module_length_and_membership`,
  `test_native_dict_empty_literal_missing_key_reports_e6008`,
  `test_native_dict_owned_string_key_is_released_exactly_once`,
  `test_native_dict_float_key_ir_is_rejected_with_location`.
- **Coverage boundaries**: Iteration, nested containers, run-time-length construction, container
  globals, and container closure envs are left for later slices; `std.dict` library functions
  (`get`/`set`/`len`, etc.) are not in the supported set——the call point is rejected with a location
  in the analysis layer.

### Container (`Tuple`, S4.3)

- **Value shape**: `Tuple(...)` is a payload pointer handle to a fixed field area (LLVM `ptr`); the
  32-byte object header has `kind` = `Tuple` (6), and the field area is arranged according to the
  field order of `TupleShape`. There are 1–4 fields, accepting only `Int`/`Bool`/`Float`/`String`;
  nested Tuple and Struct/Set/Dict fields are rejected with a location in the analysis layer.
- **Type table**: `TupleShape` is the same value in the analysis and emission layers
  (`[ContainerScalar; 4]` plus a length), and field types do not have a second list; field layout
  uses the target data layout's store size rather than a manually calculated ABI.
- **Allocation and destruction**: `__yx_rt_tuple_alloc(bytes, destroy)` allocates a 32-byte header +
  zero-initialized field area, and returns a payload pointer with refcount = 1; `destroy` is an
  emission-layer-generated `void(ptr)` that releases each `String` field exactly once before the
  count reaches zero, poisoning, and freeing; layouts without `String` fields register null. A
  `String` field is retained before its value is stored by `NewTuple` (R2), paired with the
  destructor's release.
- **Indexing**: `LoadIndex` accepts only compile-time constant indices; lower places literal indices
  into `Load` temporary values, and the analysis layer accepts both direct constants and recorded
  constant definitions. Source-level out-of-bounds indices are rejected by the frontend with E1041;
  synthetic IR constant out-of-bounds indices are rejected with a location in the analysis layer
  (tuple fields are heterogeneous, so a run-time index cannot determine the result type).
- **Reclamation and boundaries**: Handles follow R1–R4 accounting; the `Drop(Value/Local)`, R2 copy,
  R3 return, and `Phi` single-use incoming transfer rules apply equally to Tuple. A Tuple used as a
  parameter/return value is within the supported set; Tuple globals, Tuple closure envs, and
  run-time indexing are rejected with a location. Acceptance criteria
  `test_native_tuple_arities_and_alias_match_vm`,
  `test_native_tuple_string_fields_are_released_exactly_once`,
  `test_native_tuple_parameter_and_return_match_vm`,
  `test_native_tuple_nested_field_is_rejected_with_location`,
  `test_native_tuple_global_is_rejected_with_location`.

### Container (`Struct`, S4.5)

- **Value shape**: `Struct` is a payload pointer handle to a fixed field area (LLVM `ptr`); the
  32-byte object header has `kind` = `Struct` (7), and the field area is arranged according to the
  order of `StructShape`. The first slice accepts 1–4 `Int`/`Bool`/`Float` data fields; `String`
  fields, method fields, generic Structs, nested Structs, and zero or more than 4 fields are
  rejected with a location at the construction point. `StructShape` reuses `TupleShape`'s
  fixed-length field representation, while the object kind distinguishes the two.
- **Constructor**: The IR shape of a construction call `Point(...)` is a `Call` to the type name;
  the analysis layer uses the shared builder in `middle/lower/constructor.rs` to pre-generate a
  `Load -> CreateStruct -> Ret` `FunctionIR`, registers its signature, and emits it as an ordinary
  internal function. A constructor return is a **transfer** of the new object: `Ret` does not retain
  as a borrow, and the exit does not perform an implicit container-slot release.
- **Type resolution**: `TypeRef("Point")` in a function signature is resolved to Struct using the
  module's type declaration table (`struct_shapes`); an explicitly unknown field read in the value
  table is completed by the `LoadField` instruction form in `instruction_typed_values`. Automatic
  borrowing wraps a field-write receiver as `Ref<Struct>`, and the analysis layer performs a
  transparent mapping only for Struct.
- **Allocation and destruction**: `__yx_rt_struct_alloc(bytes)` allocates a 32-byte header +
  zero-initialized field area, and returns a payload pointer with refcount = 1; the first slice has
  only scalar fields, so the destructor slot is NULL and the payload and header are freed directly
  when the count reaches zero.
- **Field reads/writes**: The `field` in `LoadField`/`StoreField` is a run-time data index (lower
  has already converted it using `runtime_field_index`); a typed GEP is performed according to the
  shape. Field reads/writes only operate in place on the shared handle and do not create a new
  object.
- **Reclamation and boundaries**: Handles follow R1–R4 accounting; the `Drop(Value/Local)`, R2 copy,
  R3 return, and `Phi` single-use incoming transfer rules apply equally to Struct. A Struct used as
  a parameter/return value and as a `Phi` merge value is within the supported set; Struct globals
  are rejected during module analysis; closure envs, use as a Vec/Dict/Tuple element, and
  equality/ordering comparisons are rejected with a location in the analysis layer. See the nine
  criteria under “Construction Order” S4.5; backend unit criteria cover field-shape
  acceptance/rejection.

### Comparison, Floating-Point, and Console Entry Points (Batch 4.1 / 4.5 / 4.6 and S4.4 Implemented)

| Entry                        | Signature                                          | Semantics                                                                                                                                                                                                                                                                                                                                             |
| ---------------------------- | -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `__yx_rt_str_eq`             | `i64(i8*, i64, i8*, i64)`                          | Returns 1 when lengths are equal and bytes are equal byte by byte; otherwise 0                                                                                                                                                                                                                                                                        |
| `__yx_rt_str_cmp`            | `i64(i8*, i64, i8*, i64)`                          | Returns -1 / 0 / 1 according to UTF-8 byte lexicographic order                                                                                                                                                                                                                                                                                        |
| `__yx_rt_floor_mod_f64`      | `f64(f64, f64)`                                    | Floor modulo: the sign follows the divisor (`fmod` + sign correction)                                                                                                                                                                                                                                                                                 |
| `__yx_rt_print_i64`          | `void(i64, i64)`                                   | Decimal output; appends `\n` when the second argument is nonzero                                                                                                                                                                                                                                                                                      |
| `__yx_rt_print_bool`         | `void(i64, i64)`                                   | Outputs `true`/`false`; appends `\n` when the second argument is nonzero                                                                                                                                                                                                                                                                              |
| `__yx_rt_print_str`          | `void(i8*, i64, i64)`                              | Outputs raw UTF-8 bytes according to the explicit length; appends `\n` when the third argument is nonzero                                                                                                                                                                                                                                             |
| `__yx_rt_str_len_codepoints` | `i64(i8*, i64)`                                    | Code-point count (the convention of `std.string.len`)                                                                                                                                                                                                                                                                                                 |
| `__yx_rt_str_concat`         | `ptr(i8*, i64, i8*, i64)`                          | Owned-string concatenation: performs a new allocation with an object header and returns the payload pointer; **always allocates anew** (even an empty operand does not reuse an operand pointer, or releasing the result would free the operand's buffer as well); allocation failure writes to stderr and exits with code 1                          |
| `__yx_rt_env_alloc`          | `ptr(i64, ptr)`                                    | Allocates with a header and returns a payload pointer with refcount = 1; the second argument is the environment destructor `void(ptr)` (releases only `String` fields according to the layout, or null when there are no `String` fields); failure writes to stderr and exits with code 1                                                             |
| `__yx_rt_retain`             | `void(ptr)`                                        | Takes one reference (object header refcount +1); does nothing for null                                                                                                                                                                                                                                                                                |
| `__yx_rt_release`            | `void(ptr)`                                        | Releases one reference (when the count reaches zero, first invokes the destructor, then poisons and frees); does nothing for null                                                                                                                                                                                                                     |
| `__yx_rt_vec_alloc`          | `ptr(i64 elem_size, i64 len, ptr destroy)`         | Container allocation: 32-byte header + state block (data/len/cap/elem_size) + a zero-initialized data area with **capacity for at least 4 elements**, returning a state-block pointer with refcount = 1; the third argument is the container destructor; failure writes to stderr and exits with code 1                                               |
| `__yx_rt_vec_data`           | `ptr(ptr handle)`                                  | Element-data pointer: growth moves the data area, and each call site retrieves it again for every index instead of caching it; returns null for null                                                                                                                                                                                                  |
| `__yx_rt_vec_len`            | `i64(ptr handle)`                                  | Element count = the state block's `len`; returns 0 for a null handle                                                                                                                                                                                                                                                                                  |
| `__yx_rt_vec_read_check`     | `void(ptr handle, i64 index, location)`            | Read-path check `0 <= index < len`: on an out-of-bounds access, writes `error[E6003]` + the source location and exits with code 1; returns normally within range                                                                                                                                                                                      |
| `__yx_rt_vec_write_check`    | `void(ptr handle, i64 index, location)`            | Write-path check `0 <= index <= len`: when `index == len`, grows by at least 2× and increments `len += 1` (the VM's append semantics); negative indices and `index > len` write E6003 + a location and exit with code 1                                                                                                                               |
| `__yx_rt_vec_destroy`        | `void(ptr handle)`                                 | Scalar-container destructor: frees the data area (the data area is not a managed object)                                                                                                                                                                                                                                                              |
| `__yx_rt_vec_string_destroy` | `void(ptr handle)`                                 | `Vec(String)` container destructor: releases each element exactly once when the count reaches zero, then frees the data area (registered in the object header)                                                                                                                                                                                        |
| `__yx_rt_vec_eq`             | `i64(ptr lhs, ptr rhs, i64 elem_kind)`             | Vec content equality: compares handles first, then lengths, and finally compares elements one by one according to element kind; returns 1 when equal and 0 otherwise. `String` is compared by content and `Float` by the VM deep_eq bit pattern; `elem_kind` shares one table with Dict's slot tags                                                   |
| `__yx_rt_dict_alloc`         | `ptr(i64 key_kind, i64 value_kind)`                | Dictionary allocation: 32-byte header + state block (data/len/cap/key_kind/value_kind) + a zero-initialized entry area with **capacity for at least 4 entries**, returning a state-block pointer with refcount = 1; the destructor internally registers `__yx_rt_dict_destroy`; failure writes to stderr and exits with code 1                        |
| `__yx_rt_dict_get`           | `ptr(ptr handle, i64 key_kind, ptr key, location)` | Performs a linear key lookup and returns the value-slot address; a missing key writes `error[E6008] key not found: {key}` + the source location and exits with code 1; a null handle is treated as a missing key (key_kind is supplied by the call site to format the key)                                                                            |
| `__yx_rt_dict_insert`        | `void(ptr handle, ptr key, ptr value)`             | Inserts or updates (duplicate keys are last-wins): `String` keys/values are retained in the entry area (the update path first retains the new value → overwrites → releases the old value); a null handle writes to stderr and exits with code 1                                                                                                      |
| `__yx_rt_dict_contains`      | `i64(ptr handle, ptr key)`                         | Key-membership determination: 1 on a hit / 0 on a miss; returns 0 for a null handle and does not release the key                                                                                                                                                                                                                                      |
| `__yx_rt_dict_len`           | `i64(ptr handle)`                                  | Entry count = the state block's `len`; returns 0 for a null handle                                                                                                                                                                                                                                                                                    |
| `__yx_rt_dict_destroy`       | `void(ptr handle)`                                 | Dictionary destructor: when the count reaches zero, releases each entry according to the key/value kinds in the state block (only `String` participates in reference counting), then frees the entry area (registered in the object header)                                                                                                           |
| `__yx_rt_tuple_alloc`        | `ptr(i64 bytes, ptr destroy)`                      | Tuple allocation: 32-byte header + a zero-initialized field area arranged according to the shape, returning a payload pointer with refcount = 1; the second argument is an emission-layer-generated `void(ptr)` destructor (releases only `String` fields, or null when there are no `String` fields); failure writes to stderr and exits with code 1 |
| `__yx_rt_struct_alloc`       | `ptr(i64 bytes)`                                   | Struct allocation (S4.5 first slice): 32-byte header + a zero-initialized field area arranged according to the shape, with kind = Struct; the first slice has only scalar fields, so the destructor slot is NULL; failure writes to stderr and exits with code 1                                                                                      |

- All six `String` comparison operators use these two entries: `Eq`/`Ne` compare the result of
  `__yx_rt_str_eq` with 0, while `Lt`/`Le`/`Gt`/`Ge` compare the result of `__yx_rt_str_cmp` with 0.
- The semantics are **content** comparison: comparison reads only the bytes pointed to by
  `{ptr, len}` and does not inspect addresses.
- Pointer identity is **not observable** at the language level: starting with S3.2, each literal is
  a read-only global with a 32-byte object header (the header must immediately precede the payload,
  so it is no longer a mergeable `.rodata.str1.1` string constant), and each owned string receives a
  separate allocation——two `String` values with identical contents may have different addresses.
  Equality and ordering always use the runtime's content-comparison entries
  (`__yx_rt_str_eq`/`__yx_rt_str_cmp`), with acceptance criteria
  `test_native_string_equality_matches_vm` and `test_native_string_phi_merge_compares_by_content`.
- Container equality (S4.4): `Vec` uses `__yx_rt_vec_eq`; `Tuple` is compared field by field by the
  emission layer (short-circuiting for identical handles and requiring all fields to be equal for
  different handles). `String` elements/fields are compared by content; `Float` elements/fields are
  compared by the VM container deep_eq bit pattern (`NaN == NaN`, `0.0 != -0.0`), which differs from
  scalar `Float` IEEE `fcmp` semantics. `Dict` equality remains outside the supported set.
- `Int` and `Bool` comparisons are still emitted directly as LLVM `icmp` and do not pass through the
  runtime; `Float` comparisons use `fcmp`, with `Ne` using unordered `UNE` and the others using
  ordered predicates, so `NaN` compares unequal to every value (including itself) and all four
  ordering comparisons are false——matching the VM's Rust `f64` comparison semantics item by item.
- `__yx_rt_floor_mod_f64` uses `fmod`; at build time it is compiled by the system C toolchain and
  **explicitly links `-lm`**: it does not depend on the target environment's default library
  combination. A `NaN` input or a zero divisor returns `NaN`, matching the VM's
  `crate::util::arith::floor_mod_f64`.
- The VM-side `exec_compare` `String` branch uses Rust `str` comparison (byte order), and this
  section's entries produce the same result.

### Error ABI (Current State)

- A runtime entry that may fail receives a location at the end of its arguments:
  `i8* file, i64 file_len, i64 line, i64 column`.
- The observable failure surface is fixed as: `error[E%04llu]: message`, ` --> file:line:column`,
  and exit code 1. Equivalence criteria compare only the E code, file, and line, not the translated
  message.
- Batch 4.1 adds no new error channel and introduces no `trap` instruction; when later slices unify
  failure entries, the observable surface remains unchanged.
- The authoritative source of error codes is `src/util/diagnostic/codes/`; the runtime aligns by
  code and location and does not copy diagnostic wording.

### Reserved Space for Later Slices

The following shapes are fixed in this section and are implemented by their respective slices;
changing these shapes is an external contract change and requires separate review.

- **Containers**: A shared heap object has a header (kind, length, reference count), copies share
  it, and in-place writes are visible through aliases; inline value semantics must not be used.
  Layout facts come from `TypeDeclBody.fields` and `ValueInfo.ty`. **S4.1 implemented the first
  slice of `Vec(T)`** (list literals, indexed reads/writes, growable append, `.length`, element
  ownership; see “Container (`Vec`)”); **S4.2 implemented the first slice of `Dict(K, V)`**
  (literals, key lookup/writes, `contains`, `.length`, E6008 missing keys, `String` key/value
  ownership, and aliasing; see “Container (`Dict`)”); **S4.3 implemented the first slice of
  `Tuple`** (1–4 scalar/`String` fields, constant indices, field ownership; see “Container
  (`Tuple`)”); **S4.4 implemented container equality** (`Vec`/`Tuple` `Eq`/`Ne`); **S4.5 implemented
  the first slice of `Struct`** (1–4 `Int`/`Bool`/`Float` data fields, construction calls, field
  reads/writes, parameters/returns/`Phi`, handle ownership). `Set`/`Range`, iteration/nested
  containers, `std.list`/`std.dict` library functions, container globals, and container closure envs
  are left for later slices. The IR for struct constructors (`Load`/`CreateStruct`/`Ret`) has been
  consolidated into the single synthesis point in `middle/lower/constructor.rs`: the bytecode
  translator consumes that `FunctionIR`, and AOT pre-generates the same blocks during analysis into
  an internal constructor emission; S4.5's Struct value type has been connected. The synthesis
  itself is no longer written separately by each backend's translator.
- **Promoting constructors into IR (Approach A, an independent refactoring batch, deferred)**:
  Approach B currently only consolidates synthesis logic into `middle/lower/constructor.rs`, and
  constructors are still not formal functions in `ModuleIR`. If a third consumer appears,
  constructors need to participate in IR-level optimization/snapshots, or other backends also need
  to consume `Struct`, open a separate project to promote constructors into first-class IR function
  bodies; first decide the representation (`TypeDecl` carries the constructor body, or type metadata
  is moved out of `FunctionBody` and the constructor becomes an independent `Code` function with
  rewritten call targets). This refactoring is not packed into the Struct type slice, nor is half of
  an IR representation pre-embedded in B's commits.
- **Closures**: The `{ fnptr, envptr }` ABI and hidden env-pointer ABI have been fixed by Batch 5.1
  and S6.2a (see “Closure Value” and “Closure Environment (Curry)”). Environment release has landed
  in S3.1; the environment layout for `spawn` capture remains unsettled (belongs to S9; the current
  `Spawn` instruction itself is rejected).
- **FFI**: An independent C ABI conversion layer performs marshalling according to the target ABI;
  Rust enum and closure layouts are not treated as C layouts. The current VM's C mechanism
  implements only `() -> i32` and requires the library to be preloaded, and real signatures have no
  equivalent oracle on the VM side.
- **Concurrency**: Begin with sequential execution——`Spawn` with an empty closure list is a
  degenerate instruction (with the same semantics as the VM's Embedded mode), and the target is a
  single-threaded executor consuming `ExecutionPlan`; the thread scheduler is decided separately.
- **Ownership and release**: Closure environments (S3.1), owned strings (S3.2), local slots
  reclaimed according to #614's sole release fact (S3.3), closure-environment fields (S3.4), and
  containers (S4.1) have landed; emission consumption of `Drop(Global)` has also landed (S3.4), but
  lower has no producer and global-slot reclamation remains unsupported. Global slots, container
  globals, and `spawn` capture-environment release remain unsettled (see “Heap Object Header and
  Reference Counting”). AOT does not claim that the remaining forms release resources according to
  the contract.

### Relationship to Other Documents

This section is the sole authority for the runtime interface, and the measured entry point in
`src/backends/llvm/runtime.c` follows this section. Platform ABIs and release gates are described in
RFC-018 Appendix B and “Release and Rollback.”

## How to Determine Backend Equivalence

The validation lead compares **VM / native O0 /native O2** at the same revision, for the same target
and the same input. Reuse the three categories of expectations in the
[corpus probe](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/examples/corpus_probe.rs):
normal behavior, compile errors, and run-time errors. Record compilation and run exit statuses
separately so that “it did not compile” is not misclassified as “it ran and failed as expected.”
Supported corpora must not be skipped.

| Error to prevent                                 | Input and determination                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Integer semantics become LLVM's default behavior | Use function arguments to create run-time calculations: `-7 % 3 == 2`, `7 % -3 == -2`; division by zero reports E6001, adding one to the maximum signed integer reports E6007, and dividing the minimum value by -1 uses the overflow diagnostic. Do not emit `sdiv` without protection or treat bare `srem` as mathematical modulo. Ready-made comparisons: [modulo](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/01-syntax/basics/modulo_math.yx), [division by zero](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/div_zero.yx), and [overflow](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/int_overflow.yx). |
| Optimization changes behavior                    | Compare O0 and O2 observable values, error paths, and the VM separately. When expanding to floating point, include NaN, signed zero, and mixed numeric operations; do not enable fast-math assumptions that change these results. Passing the LLVM verifier only shows structural validity.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Normalization hides ordering or location errors  | Compare exit codes, output, and structured diagnostic codes, files, and lines; do not compare translated messages, machine code, or the text of the entire LLVM IR. Existing probes sort standard output by line; ordered side effects such as initialization and destruction require ordered event records or final-state assertions separately.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Mistaking “unsupported” for “passed”             | Every expansion records supported corpora, expected success counts, expected error counts, unsupported features, and their corresponding construction batches. A backend rejection of an already supported item is a regression; it must not be removed from the set merely to make the gate green. If the frontend has rejected a program, neither build path produces a file.                                                                                                                                                                                                                                                                                                                                                                                                                                                        |

Retain the equivalence criteria and the snapshot, corpus, and resource-budget rules from the
[implementer's guide](../HOWTO.md). Use controlled mutation to prove that key probes are effective,
for example by replacing mathematical modulo with truncated remainder, which must make the
negative-operand cases fail. When the native path is added, do not update the VM baseline merely
because the AOT result differs. If the language specification conflicts with the VM, record a
minimal source program and route it according to D59; do not have the backend adjudicate language
semantics independently.

## Release and Rollback

- **Prototypes, limited previews, and production support are labeled separately.** A prototype
  proves only a single-platform path. A preview lists its supported range and explicit exclusions in
  the release notes. Before formally supporting a target, reconcile each promised item in RFC-018,
  including standard-library dependencies, reflection metadata, and declared runtime modes;
  undelivered items do not count as complete.
- **Accept each target individually.** After Linux ELF passes, separately verify Windows x64 MSVC
  COFF and macOS Mach-O. Compile, link, and run on the corresponding actual system for each target;
  inspect architecture, dynamic-library dependencies, and FFI calling conventions. Windows verifies
  `x86_64-pc-windows-msvc`; macOS records `x86_64-apple-darwin` and `aarch64-apple-darwin`
  separately. Record compilation time, artifact size, startup time, and run time individually; make
  no speedup claims without measured values.
- **Action on failure.** An unpublished slice rolls back by batch; do not release a platform that
  has not passed its gates, and retain bytecode as the default until the migration conditions under
  “Build Artifact Contract” are met. An explicitly published option continues to produce a clear
  diagnostic and must not secretly switch back to bytecode. The default artifact switches according
  to the decided migration sequence; changing the result of an existing successful program, a
  publicly exposed ABI, or a promised ABI still requires separate review.
- **Handover evidence.** Each batch delivery links its commits or PR, publicly reproducible source,
  toolchain versions, target triple, commands, and expected/actual results. An independent verifier
  reruns positive and negative cases before the supported range is expanded. Approval of the
  document does not approve the schedule or release.
