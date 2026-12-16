---
title: 'LLVM AOT Backend Integration Execution Plan'
description:
  'For compiler contributors: from native Linux examples to dual-backend equivalence acceptance,
  clarifying shared IR prerequisites, runtime boundaries, and release criteria.'
---

# LLVM AOT Backend Integration Execution Plan

**First deliverable**: On Linux x86-64, compile a real YaoXiang source program into an ELF
executable. Run it on a comparable system without LLVM and the YaoXiang VM; it must both compute the
correct result and identify the source location when an error occurs. Producing an LLVM IR text file
does not count as completion.

**Status: batch 3 is underway (value evidence, the `Phi`-free CFG subset, and the multi-file project
entry point), while batches 4.1 (the first runtime ABI and `String` equality/ordering), 4.2 (`Int`
bitwise operations and checked shifts), and 4.4 (module-level globals), 4.5 (`Float` scalars), 4.6
(console output and `string.len`), 5.1 (non-capturing closures), S6.2a (the non-empty env generated
by curry), S3.1 (reference-counted reclamation of closure environments), S3.2 (the first slice of
dynamic `String` ownership), S3.3 (local-slot reclamation), S3.4 (reclamation of closure env fields
and consumption of `Drop(Global)`), S3.5 (`Phi` single-use incoming transfer), S4.1 (the first `Vec`
container slice: literals, indexed reads/writes, `length`, element ownership, and E6003
out-of-bounds), S4.2 (the first `Dict` container slice: literals, key lookup/write,
contains/`length`, E6008 missing key, `String` key/value ownership and aliasing), S4.3 (the first
`Tuple` container slice: literals, constant indices, and field ownership), and S4.4 (content
equality for `Vec`/`Tuple`: same-type `Vec`, same-shape `Tuple`, `String` content, and `Float`
elements using the VM's bitwise equality), S4.5 (the first `Struct` container slice: constructor
calls, 1–4 scalar fields, field reads/writes, parameters/returns/`Phi`, and handle ownership) have
been merged, but release acceptance is incomplete. **RFC-018 has accepted the direction of LLVM
ahead-of-time compilation (AOT) and registered the build-artifact contract in Appendix B;
[tracking issue #134](https://github.com/ChenXu233/YaoXiang/issues/134) is the entry point for this
work. [RFC-039](../../rfc/accepted/039-compiler-architecture.md) separates backend selection from
compiler refactoring: the prototype need not wait for the entire refactoring to finish, but
production code generation must not take over the shared IR's SSA production side.

## Kanban

A checked item means that its deliverable has been merged and can be inspected; an unchecked item
means that work has not started or has not met its release conditions. The status records only facts
that can be parsed from the repository: short implementation commit IDs, test names, and file paths.
The acceptance criteria for each batch are stated below; this section does not repeat them.

### Construction order

- [x] **Batch 1: Fix the build environment and isolate the LLVM dependency** (`c7dcf603`,
      `abeaca98`) — the combination of the optional Cargo feature `llvm` and Inkwell 0.11.0 has been
      merged; the CI composite action `.github/actions/setup-llvm/action.yml` installs and points to
      the locked LLVM toolchain, and sets `LLVM_SYS_231_PREFIX` and
      `LLVM_SYS_231_STRICT_VERSIONING`; the `check-no-llvm` job verifies that the default channel
      does not depend on LLVM and that native requests do not fall back to bytecode; the batch build
      tool `scripts/dev/scratch.py` supports `build --features llvm` via `--features llvm`. A
      missing linker has an independent test case (`test_native_missing_linker_preserves_output`);
      an LLVM major-version mismatch is rejected at build time by `LLVM_SYS_231_STRICT_VERSIONING`.
- [x] **Batch 2: Deliver the first real source program** (`c7dcf603`) — the AOT-0/AOT-1 prototypes
      have been merged (`src/backends/llvm/`): `yx build --emit exe` takes the native path, while
      `--emit bytecode` takes the bytecode path; a bare `build` still generates `.42` by default.
      The criteria are in `tests/integration/native_aot.rs`. The prototype is limited to a
      single-file, straight-line scalar subset; release acceptance is incomplete.
- [ ] **Batch 3: Connect the production shared IR and extend support to control flow and multiple
      files** — 3.1/3.2/3.3/3.4 have been closed out (`151eaf3f`, `56e9da77`, `850841b2`,
      `3d389358`, `9a86e1d2`, `2f633910`, `1e27af37`, `e2501c3d`): Linux builds have been restored,
      and the AOT entry point has been connected to `verify_ssa`; single-file branches and loops
      without `Phi` have been emitted (break/continue, nested if/else, nested while, `Local` inside
      loops, and cross-block `Value` all produce the same results as the VM); the multi-file project
      entry point and file identity have been implemented (B-i: library API project entry point, CLI
      single entry file); the rejection boundary for `Phi` and multi-predecessor `Local` joins has
      been narrowed by batch 3.5 to emission (see “Support set and rejection boundaries”). The
      twenty-item minimum equivalence ledger now has an executable gate (machine-readable ledger +
      checker + CI job; see “Equivalence ledger (minimum set, twenty items)”). The criteria are in
      `tests/integration/native_aot.rs` and `src/backends/llvm/tests/analysis.rs`.
- [x] **Batch 3.5: `Phi` and `Local` join mapping** (`17882acb`, `5e26ea2b`) — join values that
      require `Phi` have moved from capability rejection to emission: `Phi` is pre-created at the
      start of a block, and incoming values are registered by predecessor block label; the `Local`
      alloca is uniformly hoisted to the entry block, so multi-predecessor write–join reads are no
      longer rejected; `5e26ea2b` narrows an explicitly unknown incoming value to dispatch based on
      observability—dead joins are allowed (`undef` is unobservable), while live merged values are
      rejected with a location (see “Support set and rejection boundaries”); the phi-boundary /
      local-merge-boundary ledger entries were changed to supported (see “Support set and rejection
      boundaries” and “Equivalence ledger (minimum set, twenty items)”). The criteria are in
      `tests/integration/native_aot.rs` and `src/backends/llvm/tests/analysis.rs`.
- [ ] **Batch 4: Link the native runtime, then add FFI and spawn** — 4.1 has been closed out: the
      first runtime ABI and `String` equality/ordering (see “Runtime ABI convention (first
      version)”); the criteria are `test_native_string_equality_matches_vm`,
      `test_native_string_ordering_matches_vm`, and
      `test_native_string_phi_merge_compares_by_content`; 4.2 has been closed out: `Int` bitwise
      operations and checked shifts (an out-of-range shift reports E6007 at the same source location
      as the VM, without silently wrapping; the criteria are
      `test_native_shift_out_of_range_matches_vm_diagnostic`); right-shift semantics follow the
      signed definition: `>>` lowers to `Sar` (emits `ashr`), while `Shr` maps to a logical right
      shift (emits `lshr`; the frontend does not currently produce it, and the criterion is
      `test_native_shr_instruction_uses_logical_shift`); 4.4 has been closed out: module-level
      `Int`/`Bool`/`String` globals (declarations, module-init writes, and reads/writes within
      functions all use the same type rules; the criteria are `test_native_global_scalars_match_vm`
      and `test_native_project_global_mutation_matches_vm`); 4.5 has been closed out: `Float`
      scalars (four arithmetic operations/`Neg`/floor modulo/six
      comparisons/locals/parameters/returns/`Phi`; mixed types are rejected with a location, and the
      criteria are `test_native_float_arithmetic_matches_vm`,
      `test_native_float_nan_and_infinity_match_vm`, and
      `test_native_float_mixed_int_operands_are_rejected`); 4.6 has been closed out:
      `std.io.print`/`println` (a single `Int`/`Bool`/`String` argument) and `std.string.len`
      (code-point count), with stdout byte-for-byte identical to the VM; the criteria are
      `test_native_println_stdout_matches_vm` and `test_native_string_len_matches_vm`; the same
      batch also fixed C-string materialization of string constants (truncation at an embedded NUL),
      replacing it with a raw byte array; the criteria are
      `test_native_embedded_nul_stdout_matches_vm` and
      `test_native_embedded_nul_comparison_matches_vm`); 5.1 has been closed out (stage one of S6):
      non-capturing closures `{fnptr, envptr}` + the closure ABI with a hidden env parameter +
      indirect `CallDyn`; the criterion is `test_native_non_capturing_closure_matches_vm`.
- [x] **S6.2a: non-empty env generated by curry (AOT-6.1)** — `MakeClosure` copies the `env`
      operands by value into a **heap environment** (a `malloc` wrapper in the runtime's
      `__yx_rt_env_alloc`), the closure layer lays out the frame prefix `0..env.len()` through the
      hidden env pointer, and IR parameters start at `env.len()`; `LoadUpvalue` reads fields using
      the same layout. The layout is derived from the existing type facts of the operands at the
      creation site (`Int`/`Bool`/`Float`/`String`), and all creation sites for the same closure
      target must match bit for bit; `StoreUpvalue`/`CloseUpvalue` are rejected with a location (the
      curry environment is read-only), while spawn capture still follows the existing rejection path
      (S9). The criteria are `test_native_curry_env_matches_vm` and
      `test_native_expression_lambda_load_upvalue_matches_vm`; the backend unit criteria are
      `test_native_curry_env_layout_is_recorded`,
      `test_native_store_upvalue_is_rejected_with_position`,
      `test_native_closure_env_layout_mismatch_is_rejected`, and
      `test_native_closure_env_function_value_is_rejected`. **Environment reclamation continues in
      S3.1** (see “Closure environment (curry)”). Containers begin in S4.1 (`Vec`, first slice), and
      S4.4 adds `Vec`/`Tuple` equality; resources, FFI, and spawn have not started.
- [x] **S3.1: Reference-counted reclamation of closure environments** — runtime object headers
      (refcount/kind/size/destructor slot) and `__yx_rt_retain`/`__yx_rt_release`;
      `__yx_rt_env_alloc` now allocates with a header and returns a payload pointer; on the AOT
      side, R1 creation adopts the reference, R2 copying retains it, R3 return transfers it, and R4
      `Drop(Value)` releases and consumes it; `Drop(Local)` is not part of this slice (local-slot
      references only leak and are not released early); borrowed operands used as `Drop`/`Ret` are
      rejected with a location; `YX_RC_TRACE=1` is test-only diagnostics (zero output when unset).
      The criteria are `test_native_curry_env_is_freed_when_closure_dies`,
      `test_native_curry_env_copy_keeps_environment_alive`,
      `test_native_curry_env_passed_as_argument_is_not_freed_by_callee`,
      `test_native_closure_phi_edge_retain_is_released_exactly_once`, and
      `test_native_rc_trace_is_silent_without_env_var`; the backend unit criteria are
      `test_native_drop_of_argument_operand_is_rejected`,
      `test_native_drop_of_constant_operand_is_rejected`,
      `test_native_ret_of_borrowed_closure_argument_is_rejected`,
      `test_native_ret_of_borrowed_closure_local_is_rejected`, and
      `test_native_ret_of_owning_closure_value_is_accepted`; ledger entry `curry-env-release`.

- [x] **S3.2: First slice of dynamic `String` ownership** — `String + String` (the real
      concatenation path is `Instruction::Add`) emits the runtime `__yx_rt_str_concat`: every
      concatenation allocates a new object with a header. Literals carry the same 32-byte object
      header in the read-only section, and their count is the immortal sentinel (`retain`/ `release`
      short-circuit **before any write**, so literals are never released). Each copy point retains:
      `Move`/`Load`/`Store`, `Phi` incoming values, `LoadUpvalue`, and string environment fields of
      `MakeClosure`; a borrowed operand used as `Ret` is a **copy** (RFC-009's duplication table:
      `String` is an `Arc<str>`, with different transfer/rejection rules from closure values);
      `Drop(Value)` releases. Other holders have independent release points: local slots
      (`Drop(Local)` in S3.3) and closure environment fields (the environment destructor in S3.4);
      the consumption surface for `Drop(Global)` landed in S3.4, but lowering still has no producer
      for it, so global-slot reclamation remains unsettled. The criteria are
      `test_native_string_concat_matches_vm`, `test_native_string_concat_of_parameters_matches_vm`,
      `test_native_string_concat_return_of_borrowed_parameter_matches_vm`,
      `test_native_string_concat_is_freed_exactly_once`, and
      `test_native_string_concat_copy_and_borrowed_return_survive_release`;
      `test_native_string_concat_empty_operand_is_a_new_allocation` uses the expression form +
      `YX_RC_TRACE` to pin down “concat always allocates anew” (even an empty operand does not alias
      an operand pointer). Ledger entry `string-ownership`.

- [x] **S3.3: Local-slot reclamation (`Drop(Local)` slot semantics)** — after #614, L3's release
      facts converged into a single source of truth: every local slot has exactly one `Drop(Local)`,
      the boundary is the variable's scope exit (a for-loop iteration variable belongs to the end of
      that iteration), and no path reads the same slot after the Drop. L4 no longer performs “exit
      block / named / no later use in block” filtering: every `Drop(Local)` is a release point, and
      the emission layer applies “read slot value → `__yx_rt_release` → write zero to the slot” for
      slots with object headers (String / closure values); scalar slots are naturally no-ops. L4
      retains only three upstream contract assertions: the frame prefix is not released, a slot has
      only one Drop, and the slot is not read after the Drop. Criteria: integration
      `test_native_string_concat_local_slot_is_released_exactly_once`,
      `test_native_curry_env_local_slot_is_released_exactly_once`,
      `test_native_local_slot_released_at_scope_exit_after_all_reads`,
      `test_native_string_literal_local_slot_is_not_zeroed`, and
      `test_native_local_slot_in_loop_body_is_released_each_iteration`; seven backend units (full
      release + duplicate Drop / read-before-Drop / parameter-slot rejection + non-exit / unnamed /
      Int accepted); ledger entry `local-slot-release`.

  **Batch 4 prerequisites (blocking, registered on 2026-11-28)**:

  - [ ] Call-result types have not entered L3 (issue
        [#593](https://github.com/ChenXu233/YaoXiang/issues/593)) — blocks std/`println` and
        participation in string comparisons; downstream S3/S4/S5.
  - [ ] Closure instantiation types have not converged (issue
        [#590](https://github.com/ChenXu233/YaoXiang/issues/590)) — blocks closure/Fn values;
        downstream S6.
  - [ ] SSA temporary-value release facts are missing (issue
        [#591](https://github.com/ChenXu233/YaoXiang/issues/591)) — blocks ownership/`Drop`/RC,
        string ownership, and containers; downstream S3/S7.

- [x] **S3.4: Reclamation of closure environment fields and consumption of `Drop(Global)`** — string
      fields of a closure environment are references held by the environment object: the creation
      point retains them (starting in S3.2), and when the environment's count reaches zero, the
      **environment destructor** releases each field exactly once. The destructor is generated by
      the emission layer from the env layout—it releases only `String` fields; `Int`/`Bool`/`Float`
      fields do not participate in reference counting, and the destructor does not touch them—and is
      registered through the second argument of `__yx_rt_env_alloc` in the object header's
      destructor slot. `__yx_rt_release` calls it only when the **ENV count reaches zero, before
      poisoning and freeing**: the destructor must read fields from the payload, while poisoning
      would overwrite them with `0xDD`. A layout with no `String` fields registers a null
      destructor, and the runtime entry is a no-op for null; `__yx_rt_release(NULL)` and the null
      envptr of a non-capturing closure are also no-ops. Destructors are cached by closure target,
      emitted only once per target, and linked internally; the retain semantics for string fields at
      environment creation points and for `LoadUpvalue` remain unchanged (a value read out is a new
      holder, while the field remains an environment-held reference).

      The same slice changes the emission layer's handling of `Drop(Global)` from a silent no-op to consumption: a global slot with an object header
      executes “read slot value → `__yx_rt_release` → write zero to the slot”; scalar globals are no-ops. Writing zero makes “read a released
      global slot” degrade to a deterministic empty value (an empty string for `String`), the same form as `Drop(Local)` (S3.3).

      **Zero production sites**: lowering does not currently produce `Drop(Global)` (S3.3's release facts cover only
      `Drop(Local)`). This slice adds no production site and does not fabricate reachability—this consumption surface is driven directly by synthetic IR criteria.
      **Global-slot reclamation therefore remains unsupported**: the module-init temporary-value release facts are missing
      (issue [#591](https://github.com/ChenXu233/YaoXiang/issues/591)); owned strings created during init have a retain at the write point but no corresponding `Drop(Value)`.
      Emitting consumption of `Drop(Global)` alone cannot make the global-slot path satisfy `alloc == free`. The global-slot reclamation statement
      will be registered after the init release facts land; this slice only claims that “the `Drop(Global)` form has been consumed correctly.”

      Criteria: integration `test_native_string_concat_in_closure_env_is_freed_exactly_once`
      (alloc == free == 2, live == 0, O0/O2),
      `test_native_curry_env_string_field_is_released_with_environment`,
      `test_native_closure_env_with_two_string_fields_is_released_exactly_once`,
      `test_native_closure_env_scalar_fields_are_not_released` (mixed String and Int fields;
      the destructor touches only String fields),
      `test_native_curry_env_without_string_fields_is_not_released_extra`,
      `test_native_closure_env_copy_releases_fields_with_last_reference` (synthetic IR:
      fields are released with the last environment reference); synthetic IR criteria for `Drop(Global)`
      `test_native_global_string_drop_is_released_and_zeroed` (reading the slot after zeroing yields an empty string) and
      `test_native_global_scalar_drop_is_no_op` (an `Int`/`Bool` global Drop does not modify the
      slot; a `Float` global is outside the global boundary and is covered by the same type decision). Ledger entry
      `env-field-release`; `Drop(Global)` does not add a ledger entry—without a production site, registering one would overstate the result.

- [x] **S3.5: `Phi` single-use incoming transfer** — for an SSA value of type `String`, if its only
      use is an incoming value of a `Phi`, the value is defined in that predecessor block, the
      predecessor block has only one successor, and that edge is unconditional (`Jmp` points to the
      start of the successor block, or falls through to the next block by layout), and the `Phi` is
      in that successor, the emission layer skips the R2 edge retain and transfers the reference
      held by the value directly to the `Phi`; other incoming values retain the original edge-retain
      semantics. The facts are computed by `FunctionAnalysis.phi_transfers` from the real block
      graph and value table (whole-function use counts, defining blocks, block-level successors, and
      terminator instructions); the emission layer only consumes these facts and does not duplicate
      the guards in two places. Before the fix, a form such as `pick(true, "a" + "b", "c" + "d")`
      produced alloc=2/free=1/live=1; the criteria
      `test_native_string_concat_phi_single_use_true_arm_is_released_exactly_once`,
      `test_native_string_concat_phi_single_use_false_arm_is_released_exactly_once`, and
      `test_native_string_concat_phi_single_use_computed_arms_is_released_exactly_once` assert
      alloc=2/free=2/live=0 under O0/O2; backend unit criteria cover the positive cases (`Jmp` and
      fall-through edge) and four negative cases (the same value has another use, the definition is
      outside the predecessor block, the predecessor has multiple successors, and `Closure`
      incoming), and additionally pin down that “the conditional branch target and fall-through edge
      are the same block, and only one block-level successor remains after deduplication” must not
      transfer. `Closure` is not included in this slice; the remaining phi-only boundary is
      described in “Coverage boundaries”. Ledger entry `string-ownership`.

- [x] **S4.1: First `Vec` container slice** — list-literal construction for `Vec(T)` (T =
      `Int`/`Bool`/`Float`/`String`) (constant length), indexed reads/writes, `.length`, reference
      counting and aliasing, `String` element ownership, and the E6003 out-of-bounds diagnostic.
      Type surface: the LLVM form of `ScalarType::Vec(element)` is a `ptr` handle
      (`owns_heap_object` is true, and its ownership model is Shared, like `String`), so it can be
      used as a parameter, return value, and `Phi` join value; nested `Vec`, `Dict`/`Set`/ struct
      elements, closure elements, container globals, and container closure envs are rejected with a
      location in the analysis layer. Emission surface: `AllocArray` accepts only constant lengths
      (list literals) and allocates a growable `Vec` (a state block containing
      `data`/`len`/`cap`/`elem_size` + a zero-initialized data area with capacity for at least 4
      elements); `StoreIndex` takes the write-path check—`idx == len` is an append (at least 2×
      growth, `len += 1`, matching the VM's append), while negative indices and `idx > len` report
      E6003; when overwriting an existing slot, a `String` element is retained before the new value
      is written and the old value is released afterward; `LoadIndex` takes the read-path check, and
      `String` elements are treated as held/borrowed according to “whether the value table has type
      evidence” (see “Runtime ABI convention”); `StringLength` reads the `len` in the `Vec` state
      block; `Drop(Value/Local)`, R2 copies, and R3 returns account for the container handle (a
      moved-out local slot receives one additional release at scope exit); `phi_transfers` includes
      `Vec` single-use incoming values in the transfer. Runtime: the object header gains a container
      kind, `__yx_rt_vec_alloc`/`__yx_rt_vec_data`/
      `__yx_rt_vec_len`/`__yx_rt_vec_read_check`/`__yx_rt_vec_write_check`, and the container
      destructor for `Vec(String)`. The criteria are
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
      `test_native_std_list_push_is_rejected_with_location`, and
      `test_native_container_global_is_rejected`; backend unit criteria cover the scalar-element
      acceptance set, `fn_signature`, ownership model, element boundaries
      (nested/`Dict`/`Set`/struct/ closure), container globals, container envs, non-constant
      lengths, the `String` surface of `StringLength`, writes of mismatched element types, `Drop` of
      borrowed index results, the named-slot loading type facts, and release facts. Ledger entry
      `vec-container`. Containers cover only **function-local** values; `Set`/`Range`, Struct as a
      container element, iteration/`contains`/nested containers, runtime-length construction,
      `std.list` library functions, container globals, and container closure envs are left for later
      slices.

- [x] **S4.2: First `Dict` container slice** — literal construction, keyed reads/writes
      (insert/update, with last-wins behavior for duplicate keys), `contains` (key-membership
      testing), `.length` (entry count), and E6008 for a missing key of `Dict(K, V)` (K =
      `Int`/`Bool`/`String`, V = `Int`/`Bool`/`Float`/`String`), along with reference counting and
      aliasing and `String` key/value ownership. Type surface: the LLVM form of `ScalarType::Dict`
      is a `ptr` handle (`owns_heap_object` is true, and its ownership model is Shared, like
      `String`/`Vec`), so it can be used as a parameter, return value, and `Phi` join value; nested
      `Dict`, `Set`/structs, `Float` keys, container globals, and container closure envs are
      rejected with a location in the analysis layer. `ContainerScalar` generalizes S4.1's
      `VecElement` into the “set of scalars allowed in a container slot”; `Dict` key and value
      positions share this list (the exclusion of `Float` from keys is a positional constraint, not
      a separate list). Emission surface: `NewDict` uses `__yx_rt_dict_alloc` +
      `__yx_rt_dict_insert` for each pair (an empty dictionary performs zero pair insertions);
      `LoadIndex` performs a key lookup, and a missing key causes the runtime to write E6008 + the
      location of the current instruction; `StoreIndex` inserts/updates; `Contains` enables only
      `Dict` key-membership testing; `StringLength` reads the entry count of a `Dict`;
      `Drop(Value/Local)`, R2 copying, R3 returns, and `Phi` single-use transfers account for the
      container handle. Keys and values are placed in stack slots **preallocated in the entry
      block** before calling runtime entries (one slot each for key and value; they are not shared
      even when the key and value have the same type), and indices in a loop do not use a dynamic
      alloca per iteration. `String` keys/values retain the new value first → overwrite → release
      the old value, and the entry area is released entry by entry by the container destructor when
      the count reaches zero. Runtime: the object header gains a `Dict` kind, the state block
      contains `data`/`len`/`cap`/`key_kind`/`value_kind`, linear lookup/insertion/updating is
      provided, and `__yx_rt_dict_get`/`__yx_rt_dict_insert`/`__yx_rt_dict_contains`/
      `__yx_rt_dict_len` and `__yx_rt_dict_destroy` are provided. The criteria are
      `test_native_dict_string_key_read_update_insert_matches_vm`,
      `test_native_dict_bool_float_values_match_vm`,
      `test_native_dict_contains_true_and_false_matches_vm`,
      `test_native_dict_duplicate_key_last_wins_matches_vm`,
      `test_native_dict_missing_key_matches_vm_diagnostic`,
      `test_native_dict_alias_copy_releases_with_last_reference`,
      `test_native_dict_string_values_are_released_exactly_once`,
      `test_native_dict_phi_transfer_releases_exactly_once`, the synthetic IR tests
      `test_native_dict_int_key_ir_module_matches_expected_behavior`,
      `test_native_dict_empty_literal_ir_module_length_and_membership`,
      `test_native_dict_empty_literal_missing_key_reports_e6008`,
      `test_native_dict_owned_string_key_is_released_exactly_once`,
      `test_native_dict_float_key_ir_is_rejected_with_location`,
      `test_native_dict_nested_value_is_rejected_with_location`,
      `test_native_dict_global_is_rejected_with_location`,
      `test_native_dict_closure_env_is_rejected_with_location`,
      `test_native_std_dict_function_is_rejected_with_location`, and
      `test_native_dict_length_field_is_frontend_rejected_like_vm`; backend unit criteria cover the
      key/value acceptance sets, ownership model, `fn_signature`, `Dict`
      `LoadIndex`/`StoreIndex`/`Contains`/`StringLength`, empty dictionaries and named-slot type
      facts, borrowed index results, implicit exit releases, and location-bearing rejection of
      nested/`Float` keys/mismatched keys and values/globals/envs. Ledger entry `dict-container`.

      **Boundaries**: source-level dictionary literal keys may only be string literals, and `{}` is an empty block rather than an empty dictionary
      (Plan B in SPEC syntax §1.6.4); `d.length` and `std.dict` have no AOT production side
      —Int/Bool keys, empty dictionaries, entry-count reads, and ownership of owned `String` keys are driven directly by synthetic IR
      criteria against the emission layer; field access to `d.length` is rejected by the frontend with E1053 (the VM and native
      build use the same diagnostic). `Set`/`Range`, iteration, nested containers (including Struct as a
      dictionary key/value), container globals, and container closure envs are left for later slices.

- [x] **S4.3: First `Tuple` container slice** — literal construction, compile-time constant indices,
      parameters/returns/`Phi`, reference counting and aliasing, and `String` field ownership for
      `Tuple` (1–4 `Int`/`Bool`/`Float`/`String` fields). Type surface: the LLVM form of
      `ScalarType::Tuple(TupleShape)` is a `ptr` handle (`owns_heap_object` is true, Shared
      ownership); `TupleShape` is the field shape shared by the analysis and emission layers, and
      field types do not have a separate list. Emission surface: `NewTuple` uses
      `__yx_rt_tuple_alloc` + writes each field (`String` fields are retained); `LoadIndex` accepts
      only compile-time constant indices and performs a typed GEP according to the shape;
      `Drop(Value/Local)`, R2/R3, and `Phi` single-use transfers account for the handle; the runtime
      object header gains a `Tuple` kind, and the destructor releases `String` fields according to
      the shape before freeing. The criteria are `test_native_tuple_arities_and_alias_match_vm`,
      `test_native_tuple_string_fields_are_released_exactly_once`,
      `test_native_tuple_parameter_and_return_match_vm`,
      `test_native_tuple_nested_field_is_rejected_with_location`, and
      `test_native_tuple_global_is_rejected_with_location`; backend unit criteria cover
      shape/ownership/`fn_signature`, and location-bearing rejection of nested fields and constant
      out-of-bounds indices. Ledger entry `tuple-container`. Boundaries: runtime indices, nested
      Tuples, `Struct`/`Set`/`Dict` fields, and Tuple globals/closure envs are left for later
      slices; source-level out-of-bounds indices are rejected by the frontend with E1041.

- [x] **S4.4: Content equality for `Vec`/`Tuple`** — `Eq`/`Ne` for same-type `Vec(T)` (T =
      `Int`/`Bool`/`Float`/ `String`) and same-shape `Tuple` (1–4 fields of the same kind). Type
      surface: equality is accepted only when both sides have exactly the same type (element
      types/field shapes match bit for bit), and mismatched combinations are rejected with a
      location; `Dict` equality is not in the support set (the VM reports a runtime E6007 type
      mismatch for same-type `Dict==Dict`), and container ordering comparisons (`<`/`<=`/`>`/`>=`)
      remain outside the support set. Emission surface: `Vec` uses the runtime
      `__yx_rt_vec_eq(ptr lhs, ptr rhs, i64 elem_kind)` (compare handles first, then lengths, and
      finally compare elements according to element kind; `String` by content and `Float` by the
      VM's deep_eq bit pattern); `Tuple` compares field by field according to the shape,
      short-circuiting on the same handle and requiring every field to be equal for different
      handles; `String` fields are compared by content, and `Float` fields are compared bitwise
      after `bitcast i64`. Equality is read-only: it does not retain/release or allocate. The
      criteria are `test_native_vec_equality_matches_vm`,
      `test_native_vec_equality_string_elements_are_released_exactly_once`,
      `test_native_tuple_equality_matches_vm`,
      `test_native_tuple_equality_string_fields_are_released_exactly_once`, and
      `test_native_dict_equality_is_rejected_with_location`; backend unit criteria cover acceptance
      of `Vec`/`Tuple` equality and location-bearing rejection of `Dict` equality. Ledger entry
      `container-equality`. Boundaries: nested containers, container globals/closure envs,
      iteration, `Set`/`Range`, and Struct equality remain for later slices.

- [x] **S4.5: First `Struct` container slice** — constructor calls, field reads/writes,
      parameters/returns/`Phi`, and handle reference counting and aliasing for a `Struct` in the
      same module (1–4 data fields, limited to `Int`/`Bool`/`Float`). Type surface: the LLVM form of
      `ScalarType::Struct(StructShape)` is a `ptr` handle (`owns_heap_object` is true, Shared
      ownership), and the field shape reuses `TupleShape`'s fixed-length field representation;
      `TypeRef("Point")` in a function signature is resolved to a Struct through the module's
      type-declaration table, while an explicitly unknown field read in the value table is completed
      from the instruction form. Emission surface: the constructor is synthesized in shared fashion
      by `lower::constructor`, pre-generated by the analysis layer, and emitted as an ordinary
      internal function; `CreateStruct` uses `__yx_rt_struct_alloc` + writes each field;
      `LoadField`/`StoreField` perform typed GEPs according to the shape; local slots/returns/`Phi`
      account for the Shared handle, and a constructor return is a transfer (no extra retain and no
      implicit exit release). The criteria are
      `test_native_struct_construction_and_field_write_match_vm`,
      `test_native_struct_parameter_return_and_phi_match_vm`,
      `test_native_struct_alias_releases_with_last_reference`,
      `test_native_struct_string_field_is_rejected_with_location`,
      `test_native_struct_global_is_rejected`,
      `test_native_struct_equality_is_rejected_with_location`,
      `test_native_struct_nested_field_is_rejected_with_location`,
      `test_native_struct_as_vec_element_is_rejected_with_location`, and
      `test_native_struct_closure_env_is_rejected_with_location`; backend unit criteria cover
      acceptance/rejection of field shapes. Ledger entry `struct-container`. Boundaries: `String`
      fields, method fields, generic Structs, nested Structs, Struct as a Vec/Dict/Tuple element,
      Struct globals/closure envs, runtime field indexing, and Struct equality/ordering comparisons
      remain for later slices.

### Platform acceptance

- [ ] **Linux ELF (`x86_64-unknown-linux-gnu`)** — the prototype can produce an ELF (`TARGET_TRIPLE`
      in `src/backends/llvm/mod.rs`); production support has not been released, and the release
      gates have not been reconciled item by item against RFC-018.
- [ ] **Windows x64 MSVC COFF (`x86_64-pc-windows-msvc`)** — not started; the optional feature
      currently covers only Linux x86-64.
- [ ] **macOS Mach-O (`x86_64-apple-darwin` and `aarch64-apple-darwin`)** — not started.

### Prerequisites

- [x] **IR value contract (the shared IR's SSA production side)** (`b503138b`, `ba482c8d`,
      `bdda6d53`, `aeb4cbea`) — the production side now constructs SSA: it inserts `Phi` at the
      start of join blocks according to dominance frontiers, renames according to dominance, and
      records the real defining block in `ValueInfo.defining_block`; `verify_ssa` covers uniqueness
      of `Operand::Value` definitions, uses dominated by their definitions, consistency of
      `defining_block`, and `Phi` input types; the gate `scripts/ci/check-ir-verifier.sh`
      simultaneously runs `verify_loose`, `verify_ssa` over the production corpus, and negative
      self-tests.
- [x] **SSA form synchronization** (`151eaf3f`) — the IR value forms have converged (`Operand`
      variants reduced + introduction of `Instruction::Phi`): `Operand` in `src/middle/ir/ir.rs` now
      has only the Const, Value, Local, Arg, and Global variants; `src/backends/llvm/analysis.rs`
      and `src/backends/llvm/codegen.rs` no longer reference `Operand::Temp`, and the AOT entry
      point calls `verify_ssa`. Batch 3's prerequisites were verified in practice on the Linux +
      LLVM 18.1.3 channel.
- [x] **Linux + LLVM 18.1 verification channel** (`c7dcf603`, `abeaca98`) — merged in the same batch
      as batch 1: CI pins the LLVM 18.1 toolchain, isolates the no-LLVM channel, and provides the
      batch-tree build switch `--features llvm`.

## Where this work connects

The following table records the facts that must be rechecked when work begins. Source links are
fixed to the same
[Git revision](https://github.com/ChenXu233/YaoXiang/commit/e64139dc3d10fb6e376ac6980a04a2ef2e296432);
they are not requirements for a future directory layout.

| Existing boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Constraint on construction                                                                                                                                                                                                                                                                                                                                                                                        |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [Driver stage table](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/driver/program.rs): a single file is monomorphized after IR generation; multiple files are merged into IR first, after which program-wide instantiation requests are handled.                                                                                                                                                                                                                                                                                                                            | Obtain the final `ModuleIR` after compilation succeeds and obligations are settled. Projects use the existing multi-file orchestration; do not create a separate parsing or type-checking pipeline. The frontend is not called if it fails.                                                                                                                                                                       |
| The default output of the [build command](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/main.rs) is `.42`; the [bytecode generator](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/passes/codegen/mod.rs) consumes module IR, and [`Executor`](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/mod.rs) consumes bytecode and executes it.                                                                                                                                  | Let bytecode and LLVM diverge at the same module IR. LLVM does not infer types from `.42`, and it does not implement the bytecode execution interface.                                                                                                                                                                                                                                                            |
| [Slot generation](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir_gen.rs) uses `Int(64)` to fill temporary slots; the [IR verifier](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/verify.rs) interprets current jumps by flattened instruction index. The [modulo snapshot](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/tests/snapshots/tests/yaoxiang/01-syntax/basics/modulo_math.snap) loads a string into the same slot before loading an integer. | A slot number is not a single-assignment value, and a filled slot type is not type proof. Passing `verify_loose` does not mean an arbitrary function can be translated. The existing [snapshot normalizer](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/normalize.rs) is only for printing; it is not a compilation pass that eliminates stack instructions. |
| [Module IR](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir.rs) already carries initialization sequences, entry points, source files, FFI bindings, release instructions, and spawn execution plans; the [runtime interface](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/runtime/facade.rs) uses Rust task closures.                                                                                                                                                                                        | Shared semantics continue to be determined by the original module. The native backend is responsible only for representation, calling conventions, and emission; Rust closures and the VM's `RuntimeValue` are not native-program binary interfaces (ABIs).                                                                                                                                                       |

It is recommended to select the artifact in the L1 orchestration layer and manage Inkwell, LLVM
modules, optimization, and object files within L4's `backends::llvm`. L2/L3 do not introduce LLVM
types; L4 does not inspect the AST or type checker. Do not invent a generic backend trait in
advance. The first batch does not include JIT, cross-platform cross-compilation, switching the
default output of a bare `build`, or performance promises.

## What to confirm before starting

| Decision point                | Recommended approach and cost                                                                                                                                                                                                                                                                                               | Alternative approach and boundaries                                                                                                                                                                                                                                                |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Toolchain and first platform  | Adopt Inkwell under RFC-018 and select `x86_64-unknown-linux-gnu` first. Enable the optional Cargo feature only on native hosts; pin and verify a compatible combination of Inkwell, its LLVM bindings, and the system LLVM. The existing Linux CI can be reused, but it does not justify declaring support for other ABIs. | Rolling out multiple targets at the same time exposes platform differences earlier, but the first error is difficult to distinguish as coming from language translation, the runtime, or the platform ABI. Accept each target separately afterward.                                |
| Relationship to the shared IR | Validate the toolchain on a decidable subset first; defer formal control-flow translation until shared types and SSA are available. The cost is that the prototype explicitly rejects some valid programs.                                                                                                                  | Wait for the entire shared IR refactoring before starting to avoid temporary adaptation, but postpone linking and distribution risk until expansion. Do not choose to restore an entire set of types and SSA inside the LLVM backend: that would create a second set of semantics. |

Subsequent batches continue to be registered and accepted according to their dependencies; do not
treat the AOT-0/AOT-1 native subset as the full RFC capability set.

### Build artifact contract

RFC-018 Appendix B registers the terminal form of the build artifact. `--emit exe` enters the
prototype's native path, and `--emit bytecode` explicitly generates `.42`; a bare `build` continues
to generate `.42` by default until the release gates are met. Do not use `--backend llvm` as a
long-term user interface.

| Command form                         | Behavior after the default switch                                                                             |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| `yx build demo.yx`                   | Generate a host-native executable; if `-o` is not specified, use an artifact with the same name as the input. |
| `yx build demo.yx --emit exe`        | Explicitly generate a host-native executable.                                                                 |
| `yx build demo.yx --emit bytecode`   | Generate `.42`; if `-o` is not specified, replace the input extension with `.42`.                             |
| `yx run demo.yx` or `yx run demo.42` | Preserve existing VM behavior; bytecode continues to be identified by its content magic number.               |

The native path's `--opt-level` currently accepts only `O0` and `O2`: the default `O0` preserves
existing behavior, while `O2` runs LLVM `default<O2>`. This option is effective only for
`--emit exe`; combining it with `--emit bytecode` produces an explicit error rather than silently
ignoring it. `O1`/`O3`/`Auto` belong to the complete optimization-level system in
[RFC-031](../../rfc/draft/031-optimization-levels.md) and are not yet implemented, so the CLI does
not accept them.

Migration has two steps:

1. The first batch implements `--emit exe` and `--emit bytecode`; a bare `build` temporarily retains
   the `.42` default. Repository tests, benchmarks, and documentation that need bytecode switch to
   explicit `--emit bytecode`; VM and AOT benchmarks use independent artifact declarations and data
   sequences.
2. After the native backend meets the release gates for the target platform, a bare `build` switches
   its default to `exe`. An engine without LLVM reports an explicit error when it receives a native
   build request and does not fall back to bytecode. After the default switch, old commands that do
   not explicitly specify `--emit` and use a `.42` suffix for `-o` report an error asking the user
   to add `--emit bytecode`, and do not generate a native file named `.42`.

The default artifact and the engine's default Cargo feature are accepted separately. After the
default switch, an official release engine must provide LLVM; a development build without LLVM can
still use the VM and explicit bytecode builds.

### Review before implementation and expansion

Run the following read-only commands in the repository root. The first two locate the real
compilation divergence point and IR-verification entry point; the latter two check the build
parameters and test budget supported by the batch tool. If the stage table or verification contract
has changed, update the task prerequisites first rather than copying this page's baseline revision.

```bash
git grep -n -e 'const SINGLE_FILE_STAGES' -e 'const MULTI_FILE_STAGES' -- src/driver/program.rs
git grep -n -e 'pub fn verify_loose' -e 'pub fn verify_ssa' -- src/middle/ir/verify.rs
python scripts/dev/scratch.py build --help
python scripts/dev/testsuite.py plan
```

## Productionization path: close the value contract first, then deliver the batches

Productionization means that native artifacts and the VM have equivalent observable behavior on the
declared support set (values, diagnostic codes/files/lines, ordering, and resource lifetimes);
builds are reproducible on the declared targets; unsupported forms are explicitly rejected and
produce no artifact. Acceptance is based on contracts and gates, not on the claim that “a particular
batch runs.”

Productionization depends on four invariants:

- **Sufficient representation**: the IR can express constructs accepted by the frontend.
- **Determinate semantics**: the definition point, type, and storage location of every operand are
  uniquely determined by a contract; consumers do not infer them independently.
- **Faithful execution**: native artifacts and the VM are observably equivalent on the support set.
- **Verifiable evidence**: every layer boundary has executable criteria, and production claims
  include red/green evidence and a support-set ledger.

The second invariant's value contract has closed on the production side (`b503138b`, `ba482c8d`,
`bdda6d53`, `aeb4cbea`; closure is described in “Stages and dependencies,” stage 0): the production
side inserts `Phi` at the start of join blocks according to dominance frontiers and renames
according to dominance; `ValueInfo.defining_block` records the real defining block; `verify_ssa`'s
definition-uniqueness criterion is attached to `Operand::Value`, and it also covers uses dominated
by their definitions, consistency of `defining_block`, and `Phi` input types; the gate
`scripts/ci/check-ir-verifier.sh` simultaneously runs `verify_loose`, `verify_ssa` over the
production corpus, and negative self-tests.

Three gaps remain, each pointing to a later stage:

- **Incomplete type coverage on the lowering side**: 2403 of 9586 values in the production corpus
  have explicitly unknown types (25.1%, recorded in `b503138b`), concentrated in call, field, index,
  and container-construction forms; completing type evidence belongs to stage 1.
- **Undefined values can currently only be materialized as an explicit unknown `Load Void`**: for
  whole-function zero-definition and partially undefined predecessors, the production side
  materializes one `Load Void` at the entry (with an explicitly unknown type). This is semantically
  equivalent but lacks type evidence; it belongs to stage 1.
- **The `translator` has no `Const` source**: `OperandResolver::to_reg` accepts only slot-like
  operands (`Local` / `Arg` / `Value`), and the source of `Move` cannot be `Operand::Const`; the
  production side therefore does not inline constants as SSA values—constants remain in the IR as
  `Operand::Const`, and the native backend consumes that variant separately; evidence for constant
  consumption on the native path belongs to stage 1. AOT must not reconstruct SSA or types in the L4
  backend (see “What to confirm before starting”), so these three gaps are addressed in their
  respective layers rather than by creating another set of semantics in the native backend.

### Stages and dependencies

| Stage                                                                         | Content                                                                                                     | Entry condition                               | Release evidence                                                                                                                                                  |
| ----------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | --------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0 Value contract (**closed**: `b503138b`, `ba482c8d`, `bdda6d53`, `aeb4cbea`) | SSA construction, completion of the verifier, baseline regeneration (see below)                             | Completion of the shared IR's SSA form switch | `verify_ssa` is green over the production corpus; snapshots and corpus baselines are in the same commit and manually reviewed; VM and `.42` behavior is unchanged |
| 1 AOT core                                                                    | Value/type evidence, CFG and `Phi` mapping, multiple files and entry identity, equivalence ledger (batch 3) | Stage 0                                       | VM and native O0/O2 produce the same result on the support set; rejection boundaries are verifiable                                                               |
| 2 Runtime                                                                     | Values/containers/closures/resources, checked arithmetic and assertions, FFI, spawn (batch 4)               | Stage 1                                       | Corresponding corpus and error codes are equivalent                                                                                                               |
| 3 Targets and linking                                                         | Linux ELF, Windows x64 MSVC COFF, macOS (see “Release and rollback”)                                        | Stage 2                                       | Each target is compiled, linked, and run on real hardware; artifacts do not depend on LLVM or the VM                                                              |
| 4 Evidence and release                                                        | Support-set ledger, controlled mutation, reconciliation with RFC-018 Appendix B, default artifact switch    | Stage 3                                       | Claims match the ledger; no scale or performance claims without measured values                                                                                   |

Stage 0 has landed; starting with batch 3.5, AOT consumes production `Phi` and `Local` joins
(commits `17882acb`, `5e26ea2b`) and no longer retains capability rejection for programs requiring
join values. The support set and rejection boundaries for stage 1 and batch 4 are registered in the
following section; every newly compilable form must simultaneously provide a positive example and a
location-bearing rejection criterion.

### Support set and rejection boundaries (equivalence ledger)

The compilable forms of stage 1 and batch 4 (4.1, 4.2) are registered in the same ledger through
executable criteria; forms outside the support set must be explicitly rejected with a source
location, and silent fallback is forbidden. Criteria are split across two locations: integration
criteria are in `tests/integration/native_aot.rs`, and backend unit criteria are in
`src/backends/llvm/tests/analysis.rs`. This section lists each boundary; the minimum delivery
boundary of the equivalence ledger appears in the ledger table at the end of the section.

**Support set**:

- Single-file scripts or multi-file projects; `Int`, `Bool`, `Float`, `String`, `Void` scalars, and
  direct calls.
- Module-level globals (batch 4.4): `Int`/`Bool`/`String` globals are materialized by type in the
  entry block (`String` remains a `{ptr, len}` borrowed view with no allocator), module init writes
  them in IR order, and functions can read and write them across functions and units; initialization
  order matches the VM (a later global's initialization can read the value of an earlier one).
  Module-init temporary registers are allocated by `next_temp_reg`, reused across statements, and
  have no declared type: in straight-line init, the emission layer allocates storage for **each
  write** (`temp_locals`), while named slots still use the “one type per slot” validation; init
  containing control flow retains the existing rejection when the type changes, and no type is
  guessed from one path. The criteria are `test_native_global_scalars_match_vm`,
  `test_native_global_writes_from_function_match_vm`, and
  `test_native_project_global_mutation_matches_vm`.
- `String` equality and ordering (batch 4.1): `Eq`/`Ne`/`Lt`/`Le`/`Gt`/`Ge` accept two `String`
  operands, with semantics defined as lexicographic ordering by UTF-8 bytes (equivalent to
  code-point ordering for valid UTF-8); content equality is not pointer equality; runtime entries
  and value shapes are described in “Runtime ABI convention (first version)”. The criteria are
  `test_native_string_equality_matches_vm`, `test_native_string_ordering_matches_vm`, and
  `test_native_string_compare_through_return_matches_vm`; the synthetic IR merged-value criterion is
  `test_native_string_phi_merge_compares_by_content`; the backend unit criteria are
  `test_native_string_equality_comparison_is_accepted` and
  `test_native_string_ordering_comparison_is_accepted`.
- Dynamic `String` ownership (S3.2): `String + String` produces a **new string** (the VM first
  copies the left operand and then pushes the right in the `(String, String)` branch of
  `exec_binary_op`), and AOT emits the runtime `__yx_rt_str_concat`; literals and owned strings both
  carry an object header (see “String layout”), copy points retain, and `Drop(Value)` releases.
  Reclamation boundaries: a value path releases exactly once; after #614, a local slot with an
  object header is released exactly once at scope exit by `Drop(Local)` (S3.3), while scalar slots
  are no-ops; closure environment fields are released exactly once by the environment destructor
  when the environment count reaches zero (S3.4); `Drop(Global)` releases + zeroes a global slot
  with an object header (S3.4), but lowering has no producer for this form, so global-slot
  reclamation **remains unsupported** (see “Heap object headers and reference counting” for release
  facts). The criteria are `test_native_string_concat_local_slot_is_released_exactly_once` and
  `test_native_string_concat_in_closure_env_is_freed_exactly_once`.
- Local-slot release (S3.3 / #614): the only facts for `Drop(Local)` are guaranteed by L3 (one per
  slot, at scope exit, with no later reads); for each Drop, L4 applies “read slot value →
  `__yx_rt_release` → write zero” to a slot with an object header, while scalar slots are no-ops.
  L4's local assertions: the frame prefix is not released, a duplicate Drop for the same slot is
  rejected, and a read after a Drop is rejected. Coverage: straight-line / curry / loop body / scope
  exit; boundaries: parameter slots, duplicate Drops, and reads after a Drop are rejected;
  module-level global slots (the consumption of `Drop(Global)` is described in S3.4) and env fields
  (S3.4 reclaims them through the environment destructor) are outside this release fact. The
  criteria are `test_native_string_concat_local_slot_is_released_exactly_once`,
  `test_native_curry_env_local_slot_is_released_exactly_once`,
  `test_native_local_slot_released_at_scope_exit_after_all_reads`, and
  `test_native_local_slot_in_loop_body_is_released_each_iteration`; the backend unit criteria are
  `test_native_double_local_drop_is_rejected`, `test_native_parameter_slot_drop_is_rejected`, and
  `test_native_drop_then_local_read_is_rejected`.
- `Int` bitwise operations and checked shifts (batch 4.2): `And`/`Or`/`Xor` accept two `Int`
  operands and process them bit by bit in two's complement, without value-range checks;
  `Shl`/`Shr`/`Sar` accept two `Int` operands, and the shift amount is first truncated to `u32` (the
  same rule as the VM's `b as u32`); a shift instruction is emitted only when the amount is `< 64`,
  while an out-of-range amount enters a runtime failure block with a location (E6007, with the same
  code and location as the VM); value overflow is not an error (bits are shifted out). The three
  variants map according to their semantics: `Shl` emits `shl`, `Sar` emits `ashr` (signed `>>`; the
  frontend lowers `>>` to `Sar`), and `Shr` emits `lshr` (logical right shift; the frontend does not
  currently produce it). The criteria are `test_native_int_bitwise_matches_vm`,
  `test_native_shift_left_matches_vm`, `test_native_shift_right_matches_vm`,
  `test_native_shift_out_of_range_matches_vm_diagnostic`, and
  `test_native_shift_amount_truncates_like_vm`; the synthetic IR criteria
  `test_native_sar_instruction_uses_arithmetic_shift` and
  `test_native_shr_instruction_uses_logical_shift` each run under O0 and O2; the backend unit
  criteria are `test_native_int_bitwise_operands_are_accepted`,
  `test_native_shift_operands_are_accepted`, and
  `test_native_shift_mixed_operand_is_rejected_with_location`.
- `Float` scalars (batch 4.5): `Add`/`Sub`/`Mul`/`Div` accept two `Float` operands and directly emit
  `fadd`/`fsub`/`fmul`/`fdiv`; `Neg` emits `fneg`; `%` is **floor modulo** (the result takes the
  sign of the divisor), using the runtime entry `__yx_rt_floor_mod_f64` instead of LLVM `frem`'s
  truncating semantics (`-7.5 % 2.0` yields `0.5`, while `frem` would yield `-1.5`); the six
  comparisons align with the VM using IEEE/Rust semantics: `Eq`/`Lt`/`Le`/`Gt`/`Ge` use ordered
  predicates, while `Ne` must use the **unordered** `UNE` (`NaN != NaN` is true, whereas ordered
  `ONE` would evaluate to false); `Float` locals, parameters, returns, and `Phi` joins are all in
  the support set. The criteria are `test_native_float_arithmetic_matches_vm` and
  `test_native_float_nan_and_infinity_match_vm`; mixed Int×Float is described under the rejection
  boundaries.
- Console output and string length (batch 4.6): `std.io.print` / `std.io.println` accept **one**
  `Int`/`Bool`/`String` argument, and `std.string.len` accepts `String` and returns `Int`; all three
  are allowlisted, and parameter and return types are checked against IR facts (the value table's
  `ValueInfo.ty`). Display semantics are byte-for-byte identical to the VM's
  `format_value_with_prefix` (`src/std/io.rs`): `Int` is decimal, `Bool` is `true`/`false`, and
  `String` outputs raw UTF-8 bytes (using the explicit length, not a NUL boundary); `println`
  appends exactly one `\n`; multiple-argument concatenation and `Float` arguments are described
  under the rejection boundaries; `std.string.len` uses the **code-point count** semantics
  (`native_len` in `src/std/string.rs`, settled by #385 D1/D2), not the UTF-8 byte count. The
  criteria are `test_native_println_stdout_matches_vm` (stdout compared byte for byte against the VM
  and O0/O2) and `test_native_string_len_matches_vm`.
- Non-capturing closures (batch 5.1, stage one of S6): `MakeClosure` (`env` empty) + indirect
  `CallDyn`. The value shape is `{ fnptr, envptr }` (`envptr` is null for a non-capturing closure),
  and the closure function's ABI has an additional hidden `env` pointer in the **first position**; a
  non-capturing function body does not read it. The target function is identified by being
  referenced by `MakeClosure` (not by a name prefix), the signature comes from
  `FunctionIR.params/return_type`, and call-site parameter and return types come from
  `ValueInfo.ty`'s `MonoType::Fn`. Coverage: a closure used as an argument, a nested `h(h(x))` call,
  `Int`/`Bool`/ `String`/`Void` signatures, and a closure result used in stdout. The criterion is
  `test_native_non_capturing_closure_matches_vm`; the backend unit criterion for the rejection
  boundary is `test_native_native_function_value_is_rejected`.
- Non-empty env generated by curry (S6.2a): the wrapper layer copies the `MakeClosure` `env` operand
  by value into a heap environment, the closure layer's frame prefix `0..env.len()` is populated
  from the env, and IR parameters occupy `env.len()..` (the same layout rule as `FnView::env_len` in
  `src/middle/ir/verify.rs`, and consistent with the VM's `final_args = env + args` and
  `Frame::with_args`). The layout is taken bit by bit from the existing type facts of the operands
  at the creation site—the value table's `ValueInfo.ty`, an already-typed slot, or a constant—and
  only `Int`/`Bool`/`Float`/`String` are accepted (`String` fields are `{ ptr, len }`); all creation
  sites for the same closure target must match bit for bit; if the layout cannot be obtained or
  falls outside this set, the form is rejected with a location and no type is guessed. Coverage:
  `f(10)(10) == 20`, three-level curry and partial application, a curry value used as an argument,
  all four env field types, two curry instances not interfering with one another, and byte-for-byte
  identical stdout. The criterion is `test_native_curry_env_matches_vm`; the same `LoadUpvalue` path
  in expression-position lambdas is pinned by
  `test_native_expression_lambda_load_upvalue_matches_vm`; the backend unit criteria are
  `test_native_curry_env_layout_is_recorded`, `test_native_store_upvalue_is_rejected_with_position`,
  `test_native_load_upvalue_outside_env_is_rejected`,
  `test_native_closure_env_layout_mismatch_is_rejected`, and
  `test_native_closure_env_function_value_is_rejected`.
- Closure environment reclamation (S3.1 / S3.4): a heap environment generated by curry is a
  reference-counted object with an object header—the creation point adopts one reference, copy
  points retain, `Drop(Value)` releases, and the runtime frees it when the count reaches zero; a
  local slot's `Drop(Local)` releases exactly once at scope exit according to #614's unique fact
  (S3.3); string fields held by the environment are released exactly once, field by field, by the
  environment destructor when the count reaches zero (S3.4; see “Closure environment (curry)”).
  Coverage: the direct call chain `add(10)(10)`, a curry value used as an argument (the callee
  borrows it and the caller releases it), releasing the source after a `Move` and then using the
  copy, named-slot reclamation, and String fields being reclaimed with the environment (including
  two fields and the last reference after a copy); the criteria are
  `test_native_curry_env_is_freed_when_closure_dies`,
  `test_native_curry_env_copy_keeps_environment_alive`,
  `test_native_curry_env_passed_as_argument_is_not_freed_by_callee`,
  `test_native_curry_env_local_slot_is_released_exactly_once`,
  `test_native_curry_env_string_field_is_released_with_environment`,
  `test_native_closure_env_with_two_string_fields_is_released_exactly_once`,
  `test_native_curry_env_without_string_fields_is_not_released_extra`, and
  `test_native_closure_env_copy_releases_fields_with_last_reference`; the boundary probe is
  `test_native_local_slot_in_loop_body_is_released_each_iteration`, and the silent-diagnostics
  criterion is `test_native_rc_trace_is_silent_without_env_var`.
- `Vec` containers (S4.1): list-literal construction (the length must be constant), indexed
  reads/writes (`xs[i]` / `xs[i] = v`), `.length` (element count), and **growable append** (writing
  `idx == len`) for `Vec(T)` (T = `Int`/`Bool`/`Float`/`String`). The value shape is a pointer
  handle to a container state block (LLVM `ptr`, with the state block
  `data`/`len`/`cap`/`elem_size`): copies share the state block, and in-place writes and appends are
  visible through aliases; copies retain, `Drop(Value)`/`Drop(Local)` release, and elements are
  released individually by the container destructor when the count reaches zero; a borrowed `Ret` is
  a copy, while an owned `Ret` is a transfer. `Vec` can be used as a parameter, return value, and
  `Phi` join value; `Bool`/`Float` elements follow the same path as scalars. When an index result is
  **explicitly unknown** in the value table (lowering's forward type inference does not cover index
  forms), the element type comes from the instruction form (T for `Vec(T)`), and a `String` element
  is read only as a **borrow**—the IR has no `Drop(Value)` release fact for the value; when it
  appears in a transfer position such as `Ret` or a `Phi` single-use incoming, it still acquires its
  own reference. The criteria are `test_native_vec_int_literal_index_and_length_matches_vm`,
  `test_native_vec_bool_float_literal_matches_vm`,
  `test_native_vec_alias_copy_releases_with_last_reference`,
  `test_native_vec_string_elements_are_released_exactly_once`,
  `test_native_vec_borrowed_element_read_is_not_leaked`,
  `test_native_vec_string_element_returned_is_owned_exactly_once`,
  `test_native_vec_phi_single_use_transfer_releases_exactly_once`, and
  `test_native_vec_index_out_of_bounds_matches_vm_diagnostic`.
- `Dict` containers (S4.2): dictionary-literal construction, keyed reads/writes (a missing key
  inserts, a matching key updates, and duplicate keys use last-wins), `contains` (`k in d` is
  key-membership testing), and `.length` (entry count) for `Dict(K, V)` (K = `Int`/`Bool`/`String`,
  V = `Int`/`Bool`/`Float`/`String`). The value shape is a pointer handle to a container state block
  (LLVM `ptr`, with the state block `data`/`len`/`cap`/`key_kind`/`value_kind`): copies share the
  entry area, and in-place writes are visible through aliases; copies retain,
  `Drop(Value)`/`Drop(Local)` release, and `String` keys/values are released entry by entry by the
  container destructor when the count reaches zero; a borrowed `Ret` is a copy, while an owned `Ret`
  is a transfer. `Dict` can be used as a parameter, return value, and `Phi` join value;
  `Bool`/`Float` values follow the same path as scalars. A missing key read reports E6008
  (`key not found: {key}`, with message semantics matching the VM's `format!("{}", key)`), together
  with the source location of the current instruction. When an index result is explicitly unknown in
  the value table, its value type comes from the instruction form (V for `Dict(K, V)`), and a
  `String` value is read only as a **borrow** (the IR has no `Drop(Value)` release fact for the
  value); when it appears in a transfer position such as `Ret` or a `Phi` single-use incoming, it
  still acquires its own reference. The criteria are
  `test_native_dict_string_key_read_update_insert_matches_vm`,
  `test_native_dict_bool_float_values_match_vm`,
  `test_native_dict_contains_true_and_false_matches_vm`,
  `test_native_dict_duplicate_key_last_wins_matches_vm`,
  `test_native_dict_missing_key_matches_vm_diagnostic`,
  `test_native_dict_alias_copy_releases_with_last_reference`,
  `test_native_dict_string_values_are_released_exactly_once`, and
  `test_native_dict_phi_transfer_releases_exactly_once`; source-level unreachable Int/Bool keys,
  empty dictionaries, `.length`, and owned `String` keys are covered by synthetic IR criteria (see
  the boundary description in “Container (Dict)”).
- Straight-line instructions; branches and loops without `Phi` (`Jmp`, `JmpIf`, `JmpIfNot` are
  emitted by `BasicBlock`); the criteria are `test_native_no_phi_branch_executes_both_edges` and
  `test_native_no_phi_loop_matches_vm`.
- `Phi` joins: production-side SSA `Phi` instructions are emitted at the start of LLVM blocks, with
  incoming values registered along predecessor edges according to IR block labels; the destination
  and known input types are taken from `ValueInfo.ty`. Explicitly unknown inputs skip known-type
  comparison under the same contract as the production side's `resolve_phi_type`, and whether they
  are allowed is determined by an observability criterion: if the merged value has no use (a dead
  join; the loop-head `Phi` for the production side's short-circuit accumulator is such a case),
  `undef` is unobservable, and the emission layer materializes it according to the destination type;
  if the merged value is used (live), it is rejected with a location, as described under the
  rejection boundaries. The criteria are `test_native_phi_short_circuit_merge_matches_vm`,
  `test_native_if_value_merge_matches_vm`, `test_native_while_merge_value_matches_vm`, and
  `test_native_nested_merge_value_matches_vm`; the backend unit criteria are
  `test_native_phi_accepts_known_merge_type` and `test_native_phi_dead_unknown_incoming_is_allowed`.
  Runtime failures inside a `Phi` join use the same diagnostic code and location as the VM; the
  criterion is `test_native_phi_failure_path_matches_vm_diagnostic`.
- `Local` joins: allocas are uniformly hoisted to the function entry block, branches emit only
  stores, and reads after a join are equivalent to VM frame-slot semantics; the same `Local` written
  in multiple predecessor blocks and read after a join is no longer rejected; the criterion is
  `test_native_local_multi_arm_merge_matches_vm`, and the backend unit criterion is
  `test_native_local_multi_predecessor_write_is_allowed`; the synthetic IR criterion for a
  single-predecessor `Phi` is `test_native_phi_module_builds_and_runs`.
- Positive control-flow cases (real Driver source files, with native O0/O2 and VM exit codes and
  stdout compared item by item): break/continue `test_native_break_continue_matches_vm`, nested
  if/else `test_native_nested_if_else_matches_vm`, nested while
  `test_native_nested_while_matches_vm`, a `Local` update inside a loop
  `test_native_loop_local_update_matches_vm`, and direct use of a cross-block `Value`
  `test_native_cross_block_value_matches_vm`.
- Failure paths: in supported contexts, runtime failures use the same diagnostic codes and locations
  as the VM—division by zero inside a loop `test_native_loop_division_by_zero_matches_vm_diagnostic`
  (E6001), and straight-line overflow `test_native_add_overflow_reports_source` (E6007).
- `Operand::Value` used as an instruction destination and read back:
  `test_native_value_destination_readback`.
- The type of an `Operand::Value` comes from `ValueInfo.ty`; `Local` retains storage semantics, and
  `Arg`/`Global` are unchanged.
- Multi-file projects (entry and merging): the library API `build_native_project_with_options`
  reuses the orchestration layer's discovery, merging, and initialization order; CLI
  `build <entry.yx> --emit exe` uses the project path when it finds `yaoxiang.toml` by walking
  upward from the entry point, and retains the single-file path when no project root is found (B-i).
  Multi-file fixtures (cross-file constants, subdirectory modules, and init order) produce the same
  results as the VM in both CLI and API forms; the criteria are
  `test_native_multifile_use_constant_cli_and_api`,
  `test_native_multifile_subdirectory_module_cli_and_api`, and
  `test_native_multifile_init_order_cli_and_api`.
- Entry identity: the module executes `__yx_module_init` first, then calls the Bin entry according
  to `ModuleIR.entry_function`; when `Script`'s `entry_function` is empty, `main` is not implicitly
  called.
- File identity: functions select real file paths through `function_files`, and module init through
  `init_file_ids`; location-bearing diagnostics and runtime errors point to the real files; the
  criteria are `test_native_multifile_dependency_init_diagnostic_uses_real_file` and
  `test_native_multifile_dependency_function_diagnostic_uses_real_file`.

**Rejection boundaries**:

- Structural rejection of `Phi` itself (the remaining boundary after batch 3.5): a destination that
  is not an SSA value, an explicitly unknown or unsupported destination type, inconsistent known
  input types, an incoming value that is not an SSA value or constant (`Local`/`Arg`/`Global` inputs
  require a load at the predecessor's exit and are outside the mapping surface), no incoming values
  (no predecessor blocks), or a `Phi` not grouped at the start of a block are all explicitly
  rejected with a source location; the backend unit criteria are
  `test_native_phi_unknown_destination_is_rejected`,
  `test_native_phi_known_type_mismatch_is_rejected`, `test_native_phi_local_incoming_is_rejected`,
  and `test_native_phi_entry_block_without_incoming_is_rejected`. A fallback LLVM verifier failure
  is likewise wrapped in an AOT-owned diagnostic and does not expose LLVM's original text.
- Live explicitly unknown `Phi` incoming values: when an explicitly unknown input enters a merged
  value used by any instruction in the function (a live `Phi`), materializing `undef` according to
  the destination type would turn the VM frame slot's default Void into an observable undefined
  value, the same rule as a `Local` “read point with no write on some path.” The build therefore
  rejects the form with the `Phi`'s source location and produces no artifact; the diagnostic names
  the value id and explains the Void/undef boundary. A Void merged value has no LLVM phi form, does
  not materialize `undef`, and is outside this criterion. The criterion is the integration test
  `test_native_live_unknown_incoming_phi_is_rejected_with_location` (which asserts that the
  diagnostic contains a source location and that the failed build produces no artifact), and the
  backend unit criterion is `test_native_phi_live_unknown_incoming_is_rejected`.
- A `Local` read point with no write: if a read point has never written the slot on some reachable
  path (the VM frame slot defaults to Void, and a typed alloca cannot materialize it), the form is
  explicitly rejected with a source location; the backend unit criterion is
  `test_native_local_read_without_write_on_path_is_rejected`. Sequential writes and repeated writes
  in a loop are valid; the backend unit criteria are `test_native_local_sequential_write_is_allowed`
  and `test_native_local_loop_repeated_write_is_allowed`.
- Explicitly unknown values and synthetic bad IR: an explicitly unknown value type `TypeRef("?")` or
  an unsupported type (such as `Float(64)`) reports an unsupported error with the value id and
  original type; a synthetic multiple definition is rejected first at the `verify_ssa` entry; this
  is a lowering-side type-coverage gap, to be completed in lowering rather than inferred or silently
  treated as Void in AOT. The criteria are `test_native_explicit_unknown_value_is_rejected` (one
  integration and one backend unit test), `test_native_multi_definition_value_is_rejected`, and
  `test_native_unsupported_value_type_is_rejected`; a failed build does not overwrite the previous
  artifact; the criterion is `test_native_rejected_synthetic_ir_preserves_previous_output`.
- `std` calls (batch 4.6 narrowed): only the three allowlisted entries (`std.io.print`,
  `std.io.println`, and `std.string.len`) can be compiled; other `std` calls (such as
  `std.string.chars` or `std.io.read_line`) are still explicitly rejected with a source location and
  the target name; the criterion is `test_native_std_call_outside_allowlist_is_rejected`. There are
  also boundaries inside the allowlist: `print`/`println` accept only **one** `Int`/`Bool`/`String`
  argument (the VM's multiple arguments are concatenated with a single space, which is not yet in
  the support set), while `Float` arguments and multiple arguments are rejected with a location; the
  criterion is `test_native_std_print_unsupported_arguments_are_rejected`. `std.assert.assert`
  retains the existing hard decision (`Bool` or `(Bool, String)`, returning `Void`).
- A `Script` defines `main` but never calls it: the build explicitly rejects the form (with an AOT
  capability-boundary diagnostic containing `source:line:column`, and produces no artifact); the
  message explains that “`Script` defines `main` but does not call it; AOT does not implicitly call
  it” and points to using a Bin project or removing the uncalled `main`; the integration criterion
  is `test_native_script_unused_main_is_rejected`. A `Script` without `main` can still be built
  (`test_native_script_without_main_still_builds`), and an explicit call to `main` in a `Script` and
  Bin project entries are unaffected (`test_native_project_bin_entry_function_is_called`).
- String operations outside the `String` support set: `StringGetChar` (`s[i]`) has a producer and is
  rejected with a location; `StringConcat`/`StringFromInt`/`StringFromFloat` currently have no
  producer and fall into the wildcard rejection arm—they are not reachable forms in real programs,
  so this document does not use them to describe the rejection surface. Concatenation accepts only
  `String + String`: `-`/`*`/`/`/`%` have no string semantics and remain on the numeric arm with a
  location. Mixed comparisons (`String` and `Int`, for example) are also rejected with a location.
  The criteria are `test_native_string_operation_outside_slice_is_rejected`,
  `test_native_string_mixed_comparison_is_rejected_with_location`, and
  `test_native_string_subtract_is_rejected_with_location`.
- Container rejection boundaries (S4.1/S4.2): constructions other than list literals (runtime
  length, the `len = n` path of `Vec(T)()`, and `push` in a list comprehension) are rejected with a
  location; nested `Vec`, `Dict`/`Set`/struct and closure elements are rejected with a location in
  element position (`container slot type must be Int, Bool, Float or String`); an empty list or a
  heterogeneous list literal is rejected with a location when the element type cannot be proven;
  nested dictionary keys/values, `Set`/struct/ closure keys and values, `Float` keys, heterogeneous
  keys/values, and an untyped empty dictionary are rejected with a location at the construction
  point; `Contains` enables only `Dict` key-membership testing (`in` on a `Vec` is rejected with a
  location); container globals (described in the preceding item), container closure env fields,
  `Set`/`Range` index and field access, the `String` byte-count surface of `StringLength`, writes of
  mismatched element/key/value types, and `Drop` of borrowed index results are all rejected with a
  location, without silently guessing a type or silently falling back; `std.dict` library functions
  are rejected with a location at the call site. Container equality enables only same-type `Vec(T)`
  and same-shape `Tuple`; `Dict` equality, heterogeneous/heterogeneous-shape container equality, and
  container ordering comparisons are rejected with a location (the VM reports runtime E6007 for
  same-type `Dict==Dict`, and AOT does not treat that as successful semantics). The criteria are
  `test_native_vec_nested_container_is_rejected_with_location`,
  `test_native_vec_closure_env_is_rejected_with_location`,
  `test_native_container_global_is_rejected`,
  `test_native_dict_nested_value_is_rejected_with_location`,
  `test_native_dict_float_key_ir_is_rejected_with_location`,
  `test_native_dict_global_is_rejected_with_location`,
  `test_native_dict_closure_env_is_rejected_with_location`,
  `test_native_std_dict_function_is_rejected_with_location`,
  `test_native_dict_length_field_is_frontend_rejected_like_vm`, and
  `test_native_dict_equality_is_rejected_with_location`; backend unit criteria cover the remaining
  forms.
- Struct rejection boundaries (S4.5): the first slice accepts only **1–4 Int/Bool/Float data
  fields**. `String` fields, method fields, generic Structs, zero fields, or more than 4 data fields
  are rejected with a location at the construction point; nested Structs, Struct as a Vec/Dict/Tuple
  element, Struct globals/closure envs, and runtime field indexing are likewise rejected; Struct
  `Eq`/`Ne` and ordering comparisons do not use S4.4 and remain rejected with a location in the
  analysis layer. The criteria are `test_native_struct_string_field_is_rejected_with_location`,
  `test_native_struct_global_is_rejected`, `test_native_struct_equality_is_rejected_with_location`,
  `test_native_struct_nested_field_is_rejected_with_location`, and
  `test_native_struct_as_vec_element_is_rejected_with_location`; backend unit criteria cover
  field-shape acceptance/rejection.
- Mixed Int×Float arithmetic (batch 4.5): operands must have the same type. The VM widens `Int` to
  `f64` at the typecheck layer (RFC-011b widening), but the IR does not contain an explicit widening
  instruction, so AOT cannot determine the widening point from the IR. Therefore, forms such as
  `Int + Float` are rejected with a location rather than having a semantic behavior guessed (the
  criterion is `test_native_float_mixed_int_operands_are_rejected`, with the same case confirming
  that the VM can indeed run it).
- Closure environment boundaries (the remaining forms after S6.2a was narrowed):
  - **Read-only**: `StoreUpvalue` is rejected with a location—the curry environment captures values,
    and writing would require mutable-capture semantics that this slice does not guess;
    `CloseUpvalue` is likewise rejected with a location (a heap environment has no stack slot to
    close). The criterion is `test_native_store_upvalue_is_rejected_with_position`.
  - **Unprovable layout**: when the env operand has no existing type fact (an untyped slot), or its
    type falls outside `Int`/`Bool`/`Float`/ `String` (such as a function value `Closure`), the form
    is rejected with the creation-point location; the integration criterion is
    `test_native_curry_function_env_is_rejected`, and the backend unit criterion is
    `test_native_closure_env_function_value_is_rejected`.
  - **Inconsistent sites**: when two creation sites for the same closure target provide different
    env lengths or bit-for-bit different types, the second site is rejected with a location and
    names both layouts (the hidden env ABI has only one layout); the backend unit criterion is
    `test_native_closure_env_layout_mismatch_is_rejected`.
  - **No environment to read**: `LoadUpvalue` in an ordinary function (with no hidden env) is
    rejected as out of bounds with a location, and the diagnostic accurately states that “this
    function's environment has 0 fields”; the backend unit criterion is
    `test_native_load_upvalue_outside_env_is_rejected`.
  - **Nested environments**: when an inner lambda's env operand comes from the result of an outer
    lambda's `LoadUpvalue`, that result's `ValueInfo.ty` is explicitly unknown. L4 does not backfill
    the value-table type from the env layout (that would guess a type on behalf of the production
    side), and the form is rejected with a location; the backend unit criterion is
    `test_native_load_upvalue_unknown_destination_is_rejected`.
  - **Directly calling a capturing closure**: a capturing closure's function value may only be
    invoked through `CallDyn` (the `envptr` comes from the function value itself), and a **direct**
    `Call` to a capturing closure is rejected with a location.
  - The `MakeClosure` target is not a closure function in this module (such as a native `std.*`
    function value): rejected with a location.

  `spawn` capture (the other source of a non-empty env) is not in this slice's support set: a
  `Spawn` instruction in the containing function is still rejected with a location under the
  existing “outside the straight-line AOT-1 subset” rule, and the environment layout for spawn
  closures belongs to S9.

- Borrowed operands used as `Drop`/`Ret` (narrowed in S3.1): a `Drop` applied to a borrowed operand
  (`Arg`/`Const`, with no producer), or a type with an object header (`Closure`) using a borrowed
  `Arg`/`Local` as `Ret`, are rejected with a location—the former would release a reference that
  does not exist, while the latter would hand over a reference the callee does not own (R3). A
  scalar borrowed `Ret` (such as `Ret %0` for an `Int`) is outside the ownership surface and retains
  its existing semantics. The backend unit criteria are
  `test_native_drop_of_argument_operand_is_rejected`,
  `test_native_drop_of_constant_operand_is_rejected`,
  `test_native_ret_of_borrowed_closure_argument_is_rejected`, and
  `test_native_ret_of_borrowed_closure_local_is_rejected`; the counterexample is
  `test_native_ret_of_owning_closure_value_is_accepted`.
- Unsupported global types (batch 4.4, narrowed in 4.5): container globals, closures, and resources
  are still rejected with a location and produce no artifact; they do not silently fall back to
  `Void`. `Float` **globals** are still rejected (4.5 only added `Float` to the scalar support set,
  and materialization of module-level f64 has not been accepted): the only actually reachable
  rejection is in the analysis layer at **the instruction that writes the global** (the criterion is
  `test_native_unsupported_global_type_is_rejected`, which asserts the initializer's `file:line`).
  There is another defensive rejection by global name at the global declaration site, but the
  language requires a top-level global to have an initializer, so it is currently impossible to
  create a “declared but never read or written” form; it is therefore not a reachable path.
  **Container globals** (S4.1) are rejected with a location in the analysis layer (the criterion is
  `test_native_container_global_is_rejected`): the temporary slot of a list literal is typed by the
  global declaration type, so the rejection lands on the `Store` instruction that writes the global
  slot and carries that write's real location—a container is a runtime-length heap handle and has no
  static storage form.
- Missing slot pointers (batch 4.3 closed: evidence completion + non-`Void` hard failure): `Void` is
  the only scalar with no LLVM form (the backend unit criterion is
  `test_only_void_scalar_has_no_llvm_form`), and the analysis layer allows only `Void`/`Int`/
  `Bool`/`Float`/`String`; the other four slot types receive an alloca in the entry block, and
  global slots are materialized by `declare_globals`— therefore a “missing slot pointer” can only be
  `Void`. Reads of a `Void` slot are materialized as `Void` **by type**, under the same rule as
  `Const(ConstValue::Void)`, without relying on a missing-pointer fallback (the integration
  criterion is `test_native_void_slot_reads_are_explicit`; the criterion for reading a declared
  `Int` global is `test_native_declared_int_global_read_is_materialized`). A missing pointer for a
  non-`Void` slot means the emission-layer invariant has been broken: `bail!` names the slot and
  type, the build fails and produces no artifact, and no silent Void materialization occurs. An
  undeclared global slot is rejected at the `verify_ssa` gate for an out-of-range slot and the slot
  is named (the criterion is `test_native_undeclared_global_read_is_rejected`)—the emission layer
  never receives that read.

**Nature of L4's own criteria (L3 decision)**: after batch 3.5, this property is jointly borne by
`check_local_read_definitions` in `src/backends/llvm/analysis.rs` (a self-built reachable-block CFG,
predecessor table, and must-def set fixed point), the `Phi` type-evidence check (the destination and
known inputs use `ValueInfo.ty`, and explicitly unknown inputs skip known-type comparison under the
same contract as the production side's `resolve_phi_type`), and the `Phi` observability criterion
(described below). This is a **support-set decision**—it decides whether a program falls within the
AOT support set and provides a location-bearing rejection; it does not reconstruct SSA or types: it
does not generate `Phi` or rename, and `Local` joins are implemented by the emission layer hoisting
allocas to the entry block. The criterion does not cross layers.

**Conservative upper bound of the observability criterion (commit `5e26ea2b`)**: `live` uses a
whole-function upper bound—a `Phi` destination is considered live if it appears in the
`use_operands` of any instruction in the function (including an incoming value of another `Phi`);
reachability analysis is not performed. The tradeoff is to reject rather than silently materialize
an unprovable VM frame-slot default as `undef`; the cost is false rejections—a dead `phi` chain
(referenced by another dead `Phi`'s incoming value) and use points in unreachable blocks are counted
as live and rejected, even though `undef` is not actually observable. The condition for later review
is: if this upper bound falsely rejects a real program (from the production corpus or a user
program), change `live` to a reachability-aware set of use points; the current production-side
dead-join form (the loop-head `Phi` for the `while` short-circuit accumulator, which has no use
points) is unaffected.

**L3 decision (recorded on 2026-11-27 when batch 3.5 closed)**: this set of join criteria remains
L4-owned and is not promoted to L3 in this batch—the production-side SSA in `src/middle/` and
`verify_ssa` do not consume it, and L4 does not send a decision interface back to L3. The factual
basis is: in implementation commit `17882acb`, `check_local_read_definitions` is called only by
`src/backends/llvm/analysis.rs`; the `Phi` type check reads only `ValueInfo.ty` and
`is_explicit_unknown_type`, both of which are already L3 definitions. The point for later review is:
if another backend (such as the bytecode or Wasm channel) needs the same support-set decision, first
decide the interface form for moving the criterion into L3, and then move it; L3 itself does not
gain any join criterion from this batch.

**Registry entries (reviewed on 2026-11-26)**:

- **Project configuration is obtained through two chains**: the CLI reads compiler configuration
  from `yaoxiang.toml` at the project root and then feeds it into the project's native build; the
  library API accepts compiler configuration directly from the caller, and the library side does not
  read the TOML. Both chains converge at one point (the configuration parameter of
  `build_native_project_with_options`), so the project's native path and the `run`/`check` chain
  read the same upper bound.
- **`--emit bytecode` still has single-file semantics**: the project entry point applies only to
  `--emit exe`; the bytecode path always builds a single file and does not merge the project.
- **The guarantee that `Script` does not implicitly call `main` is the combination of two rules**:
  the emission layer calls the Bin entry according to `ModuleIR.entry_function`, and does not call
  `main` when a `Script`'s `entry_function` is empty; the analysis layer then rejects a `Script`
  that “defines `main` but makes it unreachable.” Together, these ensure that a `Script` with an
  uncalled `main` does not silently exit 0.
- **The assert allowlist is a hard decision**: the analysis layer makes a hard decision about the
  argument shape of `std.assert.assert` (`Bool` or `(Bool, String)`), and the analyzer directly owns
  the return type (`Void`) without inferring other unknown values.
- **L4's instruction-form type rules**: three kinds of values are explicitly unknown in the value
  table, but their types are uniquely determined by the **instruction form**, and are owned by the
  L4 analyzer: the return type of `std.assert` (`Void`), the result type of `LoadIndex` (the
  container element/value type), and the return type of `Contains` (the `Bool` predicate);
  `LoadIndex` also has a borrowing rule (when the value table has no release fact, read-only
  consumption is a borrow; see “Container (Vec)” and “Container (Dict)”). What is added is only an
  analysis-layer **copy** (the value-type/borrowed sets of `FunctionAnalysis`), not a write-back to
  IR and not an SSA reconstruction; all other explicitly unknown values remain rejected, with the
  gap assigned to completing lower's type coverage.

**Equivalence ledger (minimum set, twenty items)**:

| #   | Item                                                              | Status            | Criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Decision guarded                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| --- | ----------------------------------------------------------------- | ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Branch without `Phi`                                              | Closed            | `test_native_no_phi_branch_executes_both_edges`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Support-set declaration: a branch without `Phi` is in the support set, and both conditional edges must be emitted                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 2   | Loop without `Phi` and `Local` storage                            | Closed            | The executable ledger pins down two criteria simultaneously: `test_native_no_phi_loop_matches_vm` and `test_native_loop_local_update_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | `Local` retains storage semantics: sequential writes and repeated writes in a loop are valid                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 3   | Multi-file init order                                             | Closed            | `test_native_multifile_init_order_cli_and_api`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Entry identity: the module first executes `__yx_module_init`, then calls the Bin entry                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 4   | Division by zero inside a loop (E6001)                            | Closed            | `test_native_loop_division_by_zero_matches_vm_diagnostic`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Failure paths use the same diagnostic code and location as the VM                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 5   | `Phi` mapping                                                     | Closed            | `test_native_phi_short_circuit_merge_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | `Phi` joins emit incoming values along predecessor edges, and type evidence comes from `ValueInfo.ty`; short-circuit joins produce the same result as the VM, without silently rejecting supported programs                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 6   | Merged `Local`                                                    | Closed            | `test_native_local_multi_arm_merge_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Multi-arm writes and reads after a join are borne by an entry-block alloca, producing the same result as VM frame-slot semantics without exposing LLVM's original text                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 7   | Explicitly unknown type                                           | Closed (rejected) | `test_native_explicit_unknown_value_is_rejected`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Unknown types are not silently guessed and do not silently become Void                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 8   | `String` equality and ordering                                    | Closed            | `test_native_string_equality_matches_vm` and `test_native_string_ordering_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Content equality is not pointer equality; the six operators use UTF-8 byte lexicographic order, with empty strings, prefixes, and multibyte characters as boundaries; merged values still compare by content through `Phi`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 9   | Console stdout                                                    | Closed            | `test_native_println_stdout_matches_vm` and `test_native_embedded_nul_stdout_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Output is byte-for-byte identical to the VM: the three display forms for `Int`/`Bool`/`String`, `print` does not append a newline, `println` appends one `\n`, and constants containing embedded NUL are output in full according to the explicit length                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 10  | Non-capturing closure                                             | Closed            | `test_native_non_capturing_closure_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | The `{fnptr, envptr=null}` value shape + the closure ABI with a hidden env parameter; use as an argument, nested calls, four signatures, and the same result as the VM                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 11  | Curry non-empty env                                               | Closed            | `test_native_curry_env_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | The env is copied by value into a heap environment + the frame prefix `0..env.len()` is populated from the env + `LoadUpvalue` reads fields using the same layout; four field types (`Int`/`Bool`/`Float`/`String`), three-level curry, and two instances not interfering with one another produce the same result as the VM and O0/O2                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 12  | Curry environment reclamation                                     | Closed            | `test_native_curry_env_is_freed_when_closure_dies`, `test_native_curry_env_copy_keeps_environment_alive`, and `test_native_curry_env_passed_as_argument_is_not_freed_by_callee`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Runtime object header + R1 creation adopts / R2 copying retains / R3 return transfers / R4 `Drop(Value)` releases and consumes; allocation equals 1 and covered forms are reclaimed exactly once; local slots are released at scope exit according to #614's unique fact (S3.3)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 13  | Dynamic `String` ownership                                        | Closed            | `test_native_string_concat_matches_vm`, `test_native_string_concat_of_parameters_matches_vm`, `test_native_string_concat_return_of_borrowed_parameter_matches_vm`, `test_native_string_concat_is_freed_exactly_once`, `test_native_string_concat_phi_single_use_true_arm_is_released_exactly_once`, `test_native_string_concat_phi_single_use_false_arm_is_released_exactly_once`, and `test_native_string_concat_phi_single_use_computed_arms_is_released_exactly_once`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Every `String + String` allocates anew; the reference of a `String` value used by a `Phi` single-use incoming is transferred under S3.5 (no duplicate retain); literals carry an immortal-sentinel header in the read-only section; copy points (including `LoadUpvalue` and environment string fields) retain, and a borrowed `Ret` is a copy; value paths release exactly once; local slots are released at scope exit according to #614's unique fact (S3.3), environment fields are released by the environment destructor under S3.4, and global-slot reclamation remains unsettled                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 14  | Local-slot release                                                | Closed            | `test_native_string_concat_local_slot_is_released_exactly_once`, `test_native_curry_env_local_slot_is_released_exactly_once`, `test_native_local_slot_released_at_scope_exit_after_all_reads`, `test_native_string_literal_local_slot_is_not_zeroed`, and `test_native_local_slot_in_loop_body_is_released_each_iteration`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | After #614, the only fact for `Drop(Local)` is one per slot, at scope exit, with no later reads; L4 no longer filters and applies read value → release → write zero to slots with object headers, while scalar slots are no-ops. L4 only asserts that the frame prefix is not released, a duplicate Drop is rejected, and a read after a Drop is rejected; writing zero turns “read a released slot” from a UAF into a deterministic empty value                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 15  | Closure env field release                                         | Closed            | `test_native_string_concat_in_closure_env_is_freed_exactly_once`, `test_native_curry_env_string_field_is_released_with_environment`, `test_native_closure_env_with_two_string_fields_is_released_exactly_once`, `test_native_closure_env_scalar_fields_are_not_released`, `test_native_curry_env_without_string_fields_is_not_released_extra`, and `test_native_closure_env_copy_releases_fields_with_last_reference`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | The environment object holds one reference to each string field: the creation point retains it, and when the count reaches zero the environment destructor releases each field exactly once (touching only `String` fields, not scalar fields), with the destructor running before poisoning and freeing; a layout with no `String` fields registers a null destructor; fields are released with the **last** environment reference. alloc == free and live == 0                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 16  | Container `Vec` literals, indexing, and growable append           | Closed            | `test_native_vec_int_literal_index_and_length_matches_vm`, `test_native_vec_bool_float_literal_matches_vm`, `test_native_vec_append_at_length_matches_vm`, `test_native_vec_repeated_append_grows_and_matches_vm`, `test_native_vec_append_through_parameter_alias_matches_vm`, `test_native_vec_alias_copy_releases_with_last_reference`, `test_native_vec_string_elements_are_released_exactly_once`, `test_native_vec_string_append_is_released_exactly_once`, `test_native_vec_borrowed_element_read_is_not_leaked`, `test_native_vec_string_element_returned_is_owned_exactly_once`, `test_native_vec_phi_single_use_transfer_releases_exactly_once`, `test_native_vec_index_out_of_bounds_matches_vm_diagnostic`, `test_native_vec_store_index_out_of_bounds_matches_vm_diagnostic`, `test_native_vec_store_index_beyond_length_is_rejected_with_location`, `test_native_vec_nested_container_is_rejected_with_location`, `test_native_vec_closure_env_is_rejected_with_location`, `test_native_std_list_push_is_rejected_with_location`, and `test_native_container_global_is_rejected` | Support-set declaration: `Vec(Int/Bool/Float/String)` list literals (constant length) + indexed reads/writes + `.length` + **growable append** (writing `idx == len`: at least 2× growth, `len += 1`, and aliases can observe it) are in the support set and produce the same result as the VM; container handles share a state block, copies retain, and `Drop`/container destruction releases exactly once (alloc == free and live == 0); growth does not change the container object's count; `String` elements are accounted for by the container holder, while index results with no release fact in the value table are read as borrows; reading `idx >= len`, writing `idx > len`, and negative indices use E6003 with the same code as the VM (the VM's element-write diagnostic lacks a source location, while the native side still carries one); nested containers, container globals, container closure envs, and runtime length are rejected with a location; `std.list` library functions are rejected with a location at the call point                                                                                                                                            |
| 17  | Container `Dict` literals, key lookup/write, and contains         | Closed            | `test_native_dict_string_key_read_update_insert_matches_vm`, `test_native_dict_bool_float_values_match_vm`, `test_native_dict_contains_true_and_false_matches_vm`, `test_native_dict_duplicate_key_last_wins_matches_vm`, `test_native_dict_missing_key_matches_vm_diagnostic`, `test_native_dict_alias_copy_releases_with_last_reference`, `test_native_dict_string_values_are_released_exactly_once`, `test_native_dict_phi_transfer_releases_exactly_once`, `test_native_dict_int_key_ir_module_matches_expected_behavior`, `test_native_dict_empty_literal_ir_module_length_and_membership`, `test_native_dict_empty_literal_missing_key_reports_e6008`, `test_native_dict_owned_string_key_is_released_exactly_once`, `test_native_dict_float_key_ir_is_rejected_with_location`, `test_native_dict_nested_value_is_rejected_with_location`, `test_native_dict_global_is_rejected_with_location`, `test_native_dict_closure_env_is_rejected_with_location`, `test_native_std_dict_function_is_rejected_with_location`, and `test_native_dict_length_field_is_frontend_rejected_like_vm`    | Support-set declaration: `Dict(Int/Bool/String, Int/Bool/Float/String)` dictionary literals + keyed reads/writes (a missing key inserts, a matching key updates, and duplicate keys use last-wins) + `contains` (key membership) + `.length` (entry count) are in the support set and produce the same result as the VM; a missing key uses E6008 with the same code/line as the VM (the message is `key not found: {key}`); container handles share a state block, copies retain, and `Drop`/container destruction releases exactly once (alloc == free and live == 0); `String` keys/values are accounted for by the container holder (insertion retains, updating retains the new value before releasing the old value, and destruction releases entry by entry), while a String value with no release fact in the value table is read as a borrow; nested `Dict`, `Float` keys, container globals, container closure envs, `std.dict` library functions, and `d.length` field access are rejected with a location or the same code; source-level unreachable Int/Bool keys, empty dictionaries, and entry-count reads are driven directly against the emission layer by synthetic IR criteria |
| 18  | Container `Tuple` literals, constant indices, and field ownership | Closed            | `test_native_tuple_arities_and_alias_match_vm`, `test_native_tuple_string_fields_are_released_exactly_once`, `test_native_tuple_parameter_and_return_match_vm`, `test_native_tuple_nested_field_is_rejected_with_location`, and `test_native_tuple_global_is_rejected_with_location`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Support-set declaration: `Tuple` literals (1–4 `Int`/`Bool`/`Float`/`String` fields), compile-time constant indices, and parameters/returns/Phi are in the support set and produce the same result as the VM; tuple handles share a fixed field area, copies retain, and `Drop`/tuple destruction releases exactly once (alloc == free and live == 0); `String` fields are accounted for by the tuple holder; nested Tuple, Struct/Set/Dict fields, runtime indices, Tuple globals, and Tuple closure envs are rejected with a location; source-level out-of-bounds indices are rejected by the frontend with E1041, and a synthetic IR constant out-of-bounds index is rejected with a location by the analysis layer                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 19  | Container `Vec`/`Tuple` equality                                  | Closed            | `test_native_vec_equality_matches_vm`, `test_native_vec_equality_string_elements_are_released_exactly_once`, `test_native_tuple_equality_matches_vm`, `test_native_tuple_equality_string_fields_are_released_exactly_once`, and `test_native_dict_equality_is_rejected_with_location`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Support-set declaration: `Eq`/`Ne` for same-type `Vec(T)` (T = `Int`/`Bool`/`Float`/`String`) and same-shape `Tuple` (1–4 fields of the same kind) are in the support set and produce the same result as the VM; handles are compared first (the same object is always equal), followed by element-by-element/field-by-field comparison; `String` compares by content and `Float` uses the VM container deep_eq bit pattern (`NaN == NaN` and `0.0 != -0.0`); equality is read-only, does not retain/release or allocate, and `String` elements/fields remain the responsibility of the container destructor; `Dict` equality (runtime E6007 in the VM), heterogeneous/heterogeneous-shape equality, and container ordering comparisons are rejected with a location; nested containers, container globals/closure envs, and iteration remain for later slices                                                                                                                                                                                                                                                                                                                                    |
| 20  | Container `Struct` construction, field access, and ownership      | Closed            | `test_native_struct_construction_and_field_write_match_vm`, `test_native_struct_parameter_return_and_phi_match_vm`, `test_native_struct_alias_releases_with_last_reference`, `test_native_struct_string_field_is_rejected_with_location`, `test_native_struct_global_is_rejected`, `test_native_struct_equality_is_rejected_with_location`, `test_native_struct_nested_field_is_rejected_with_location`, `test_native_struct_as_vec_element_is_rejected_with_location`, and `test_native_struct_closure_env_is_rejected_with_location`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Support-set declaration: 1–4 `Int`/`Bool`/`Float` data fields of a same-module `Struct`, constructor calls, field reads/writes, parameters/returns/`Phi`, and handle ownership are in the support set and produce the same result as the VM; the constructor is synthesized in shared fashion by `lower::constructor`, and AOT pre-generates an internal function; `CreateStruct` uses `__yx_rt_struct_alloc`, and `LoadField`/`StoreField` perform typed GEPs according to the shape; handles are Shared, aliases/copies retain, local slots/returns/`Phi` are reclaimed according to release facts, and a constructor return is a transfer; `String`/method/generic/0-or->4 fields, nested Struct, Struct as a Vec/Dict/Tuple element, closure envs, runtime field indices, and Struct equality/ordering comparisons are rejected with a location; Struct globals are rejected during module analysis                                                                                                                                                                                                                                                                                           |

These twenty items are the minimum delivery boundary of the equivalence ledger: **a supported item
must not be removed from the set to make it green**—the support set may only grow, and a green
result must not be obtained by moving an already-supported item out of the set.

The executable ledger is the machine-readable `tests/aot-ledger.json`, reconciled by
`scripts/ci/check-aot-ledger.py` and connected to CI's LLVM job: the ledger's target is the
integration test target `native_aot`, and the script mechanically checks the twenty item ids and
statuses against embedded expectations; the ledger stores only ids, statuses, and criterion names.
**The decision text has this table as its sole source.** Backend unit criteria (such as evidence
that sequential writes and repeated writes in a loop are valid, and that a single-arm merge has only
synthetic IR-level evidence) are not in the ledger target and remain in the “Support set” section.

**Decision (2026-11-26)**:

- **B-i (entry form)**: the library API adds a project/multi-file entry point, while the CLI retains
  a single entry file. The project's native build follows the orchestration layer's discovery,
  merging, and initialization order (see “Support set”).
- **D (equivalence-ledger criterion)**: less is more—the ledger retains only the items necessary to
  cover key decisions and rejection boundaries, and does not use fixture count as a defense; the
  ledger follows the twenty-item minimum set in the table above.

### 0. Closure of the value contract (the shared IR's SSA production side)

This stage belongs to the shared IR's SSA production side, not to the AOT backend. Code locations:

- `src/middle/ir/`: dominance relations, SSA construction, and `verify_ssa` criteria;
- `src/middle/lower/`: `finalize_code_body` calls the construction after block splitting and before
  value-slot allocation;
- `src/backends/llvm/` consumes only verified IR and does not reconstruct SSA.

Three work units (landed in commits `b503138b` / `ba482c8d` / `bdda6d53` / `aeb4cbea`):

- **SSA construction** (`construct_ssa` in `src/middle/ir/ssa.rs`): performs SSA construction for
  every `Operand::Value` that is defined multiple times or is not dominated by its definition across
  blocks—computing the dominator tree and dominance frontiers, inserting `Phi` at the start of join
  blocks, and renaming according to dominance (new value numbers; `defining_block` records the real
  block label). `Locals` retain storage semantics; `Const`/`Arg`/`Global` are unchanged; paths
  without a value table are skipped. The result guarantees: every `Operand::Value` has one
  definition; every use is dominated by its definition; `Phi` incoming values cover all predecessors
  and are ordered by predecessor label.
- **Verifier completion** (`src/middle/ir/verify.rs`): `verify_ssa`'s definition-uniqueness
  criterion is attached to `Operand::Value` —`Locals` are storage, and the linear-scan allocator
  reuses slots by live range, so multiple writes to the same slot are valid, while a uniqueness
  requirement for `Local` conflicts with slot-reuse semantics; criteria for “a use is dominated by
  its definition” and consistency of `defining_block` are also included, while the named-slot
  use-before-def dominance check is retained. The gate `scripts/ci/check-ir-verifier.sh` runs three
  criteria: `verify_loose` over the entire corpus, `verify_ssa` over the production corpus, and
  negative self-tests (synthetic bad IR must be rejected).
- **Baseline regeneration**: IR snapshots and corpus-diff baselines are regenerated in the same
  commit, and the diff is manually reviewed; the `translator`'s `Phi` expansion semantics are
  unchanged, and VM and `.42` behavior is guaranteed by the corpus diff.

**Release evidence**: `verify_ssa` is green over the production corpus; snapshot and corpus diffs
have been manually reviewed; the local gate passes; every `Operand::Value` has one definition and
its uses are dominated.

**Boundaries**: this stage does not change language semantics, add user-visible behavior, or change
the storage semantics of `Locals`, and it does not reconstruct SSA in L4. Dominance-frontier
handling in unreachable blocks and on back edges is covered by unit tests; full snapshot drift
caused by rebuilding the value table is expected and is manually reviewed through the
baseline-regeneration process.

**Decision (2026-11-25)**: the value contract takes complete SSA constructed by the production side;
the AOT branch carries this work, with the code in the middle layer. The shared IR's “form switch”
does not include production-side `Phi`; closure of production-side `Phi` is described in stage 0 of
“Stages and dependencies.”

## Construction order and deliverables

**Dependencies**: toolchain → native example; after both the native example and shared SSA are
satisfied, proceed to production code generation. Thereafter, first determine the lifecycle of
native values and resources, then add FFI and spawn. Each batch is delivered by the implementer
together with its artifacts and reproduction steps, and an independent verifier reviews the release
conditions. Corpus diffing begins with the first executable rather than being concentrated before
release.

### 1. Fix the build environment and isolate the LLVM dependency

- **Implementation**: the build owner selects compatible versions and pins dependencies. Record the
  host, target triple, LLVM version, system linking driver, target runtime-library location, and
  acquisition method. Use LLVM's `TargetMachine` to set the module's target triple and `DataLayout`;
  do not derive object layout from the sizes of host Rust types.
- **Deliverable**: two reproducible build channels. A channel without LLVM builds the default CLI,
  VM, and Wasm Playground; a channel with LLVM builds the optional backend. The
  [existing CI](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/.github/workflows/ci.yml)
  uses `--all-features`; these jobs explicitly prepare the pinned LLVM and do not remove the feature
  merely to obtain a pass.
- **Pinned combination**: Inkwell 0.11.0, LLVM 23.1, and target `x86_64-unknown-linux-gnu`; the
  system `cc` compiles and links the minimal C ABI runtime in `src/backends/llvm/runtime.c`.
  `YAOXIANG_CC` can specify another C driver. Official builds set
  `LLVM_SYS_231_STRICT_VERSIONING=YES` and reject an incompatible LLVM major version. The batch
  tools select the default engine and LLVM engine with `python scripts/dev/scratch.py build <batch>`
  and `python scripts/dev/scratch.py build <batch> --features llvm`, respectively.
- **Release**: a default build can complete in an environment without LLVM; an environment with LLVM
  can verify a module, generate an object file, link, and run. Separately verify missing-linker and
  LLVM-major-version-mismatch failures, and distinguish an environment error from a source-program
  error.

### 2. Deliver the first real source program without waiting for the shared IR's SSA refactoring

- **Input**: have the existing Driver compile a single-file script. Accept only data flow whose
  types can be determined from constants, known function signatures, and straight-line instructions.
  Support `Int`, `Bool`, direct calls, returns, top-level initialization, and the minimum assertion
  entry needed to observe results. No general standard-library support is promised.
- **Generation**: first use `verify_ssa` to exclude structural errors, then inspect the type basis
  of each instruction for that subset. Declare functions first, then translate function bodies and
  module initialization. For a script, call only the initialization sequence; do not search for
  `main` again by name. In order, run LLVM module verification, object-file emission, and linking.
  Deliver the final file only after linking succeeds; a failure does not overwrite the last
  successful artifact.
- **Commands**: use `yx build demo.yx --emit exe` to enter the native path, and `--emit bytecode` to
  retain the existing bytecode path. This batch does not flip the default output of a bare `build`.
- **Positive and negative examples**: have the script pass arguments to an arithmetic function and
  compare the return value through the existing
  [`std.assert.assert` contract](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/std/assert.rs).
  It should exit normally when the expectation is correct; after deliberately changing the
  expectation, both the VM and native program report E6005 on the same source line. Assertion
  symbols are resolved through existing exported bindings and are not special-cased by sample
  filename in the compiler. The source program's function return value is not temporarily defined as
  the process exit code.
- **Stop condition**: if the input contains an unknown type, an unproven indirect call, or an
  unsupported reachable instruction, the build fails explicitly and identifies the source; it does
  not produce a partial artifact or fall back to the VM. A code segment is not skipped when it
  cannot be proven unreachable. A prototype failure is a capability boundary and does not change
  whether the same program is valid on the VM.
- **Release**: obtain VM, native O0, and native O2 results from the same source. Run the native
  artifact in an environment containing only the target system's base libraries, without LLVM, a
  compiler, or a bytecode interpreter. Hand-assembling an LLVM module, merely checking exit code 0,
  or retaining only a `.ll` file cannot replace this validation.

### 3. Connect the production shared IR and extend support to control flow and multiple files

**Prerequisites depend on artifacts, not dates.** Check against the SSA design and architecture
document: the compiler must genuinely produce per-value types, distinguish writable storage from
single-assignment temporaries, and represent predecessors and join values; `verify_ssa` must pass on
production IR containing branches and loops. When quantifying over zero parameters or proof fields,
also check the corresponding erasure contracts; do not treat all generic originals as erased. If any
condition is missing, retain only batch 2 and do not expand the support declaration.

1. First construct basic blocks, then translate instructions and complete the `phi` predecessor
   inputs. Map SSA values directly to LLVM values, and use storage for addressable mutable locals.
   For still-reachable stack instructions, verify stack depth and element types along control flow
   before eliminating them; reject inconsistent predecessors and do not allow invalid IR to enter
   the optimizer.
2. Declare call targets according to the post-monomorphization signature. Projects use the qualified
   names, global slots, and initialization order supplied by the orchestrator. Bin executes
   initialization first and then calls the designated entry point; Script does not implicitly call
   `main` even if it defines one. Errors in dependency-module initialization use that module's file
   identity rather than always being attributed to the entry file.
3. Use the same source to validate both branches, loop back edges, direct cross-module generic
   calls, import initialization order, and a script explicitly calling `main` exactly once. Use one
   erroneous input to verify the diagnostic file and line. Once the production path covers the
   prototype, remove prototype-specific adaptations and do not maintain two instruction
   translations.

### 4. Link the native runtime, then add FFI and spawn

| Deliverable slice                | Implementation boundary                                                                                                                                                                                                                                                                                                                                          | Acceptance example                                                                                                                                                                                                                                                                        |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Values, closures, and resources  | Statically link the required runtime through a narrow C ABI. Define string byte length and ownership, container layouts, closure environments, and the releasing party. Consume the IR's `Drop`, `RcNew`, `ArcNew`, and similar operations; do not redo ownership analysis in the backend. Basis: [ownership design](../../rfc/accepted/009-ownership-model.md). | A closure can still read a captured value after leaving its defining scope; a moved value is not destructed twice; normal returns, early returns, and `?` propagation each release their resources exactly once in the contract's order.                                                  |
| Foreign-function interface (FFI) | Consume bindings and known signatures, distinguishing standard-library handlers from external C symbols. Convert parameters and return values according to the target ABI; do not use Rust enum or closure layouts as C layouts. Basis: [FFI core mechanism](../../rfc/accepted/026-ffi-core-mechanism.md).                                                      | Compile a C test library with a real signature using the same target toolchain; pass values back and forth between YaoXiang and C. Cover null pointers, string boundaries, and missing symbols; checking only that a simple call does not crash is insufficient.                          |
| Spawn                            | Consume the `ExecutionPlan` carried by `Spawn` and `SpawnFromList`, and pass task entries, environments, and dependencies to the scheduler. Sequential code does not start a scheduler. Basis: [runtime architecture](../../rfc/accepted/008-runtime-concurrency-model.md) and [spawn semantics](../../rfc/accepted/024-concurrency-model.md).                   | Tasks with dependencies consume results in order, conflicting resources are not accessed simultaneously, and task failures propagate to the caller. For tasks without dependencies, verify only the permitted results; do not define one particular thread-scheduling order as semantics. |

Each slice starts from the IR produced by the producer. If a necessary layout, type, or release fact
is missing, open work in the layer that owns that fact; do not fill the interface with a guessed
layout. The runtime ABI is treated as an internal interface at this stage, and compatibility for
third-party users who link it themselves is not promised.

## Runtime ABI convention (first version, internal interface)

This section fixes the calling convention between the compiler and the native runtime. Equivalence
criteria consider only observable behavior—exit codes, standard output, and structured diagnostic
codes and locations; internal representations may therefore evolve, but function signatures must not
be changed for the current slice: later slices use the reserved extension points in this section.
The design is based on RFC-018 §4's instruction translation table (`String` is `{ ptr, len }`) and
the C marshalling direction in [RFC-026](../../rfc/accepted/026-ffi-core-mechanism.md).

### Value kinds and passing conventions

| Language value | LLVM representation | Passing convention | Notes                                                                                                                                                                                               |
| -------------- | ------------------- | ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Void`         | None                | Occupies no slot   | No return value and no parameters                                                                                                                                                                   |
| `Bool`         | `i1`                | By value           | Zero-extended to `i64` before entering the runtime                                                                                                                                                  |
| `Int`          | `i64`               | By value           | See the checked-arithmetic entries below                                                                                                                                                            |
| `String`       | `{ i8*, i64 }`      | By value           | `ptr` is the address of the first UTF-8 byte and `len` is the byte count                                                                                                                            |
| `Vec(T)`       | `ptr`               | By value           | Address of the container state block (`data`/`len`/`cap`/`elem_size`), preceded by a 32-byte object header; element type `T` accepts only the four scalars (S4.1)                                   |
| `Dict(K,V)`    | `ptr`               | By value           | Address of the container state block (`data`/`len`/`cap`/`key_kind`/`value_kind`), preceded by a 32-byte object header; K accepts only `Int`/`Bool`/`String`, and V accepts the four scalars (S4.2) |

The two fields of `String` are split and passed by value to runtime entries (`i8*, i64`), rather
than passing an aggregate: the runtime is C and does not depend on LLVM's aggregate parameter
convention.

### String layout

- `len` is the UTF-8 byte count, not the code-point count.
- Strings are not NUL-terminated, and their content may contain zero bytes; the runtime always
  handles them using the explicit length and prohibits NUL-bounded calls such as `strlen` / `strcmp`
  / `printf("%s")`. The end-to-end criterion for this contract is a constant containing an embedded
  NUL (`test_native_embedded_nul_stdout_matches_vm`): replacing `__yx_rt_print_str`'s
  `fwrite(ptr, 1, len)` with `fputs(ptr)` makes it fail.
- Reachable forms containing NUL include both raw NUL bytes in source and the two escape spellings
  `\0` / `\u{0}`: the frontend's `decode_escape` `0` arm and `u{...}` code-point decoding both turn
  them into actual NUL bytes that enter the IR (`string.len("a\u{0}b")` is 3 in both the VM and AOT,
  and the output is `61 00 62 0a`); all three spellings carry their bytes through the same
  `{ptr, len}` materialization path, and L4 materializes them from IR facts without distinguishing
  how the literal was written in source; the criteria `test_native_embedded_nul_stdout_matches_vm`
  and `test_native_embedded_nul_comparison_matches_vm` pin this path using the raw-byte spelling
  (the VM and AOT both output `61 00 62 0a`).
- `String` has two sources: static literals (global constants in the read-only section, with process
  lifetime) and owned strings (heap allocations from `__yx_rt_str_concat`).
- **Both sources carry a 32-byte object header** (S3.2): the header immediately precedes the
  payload, the value shape remains `{ ptr, len }`, and the handle passed to `retain`/`release` is
  always `ptr`. A literal's header is in the read-only section and its count is the immortal
  sentinel `UINT64_MAX`; both entries short-circuit **before any write**—a literal is never
  released, and its read-only page is never written.
- Literals are materialized as **raw byte arrays** (without a NUL terminator and without using NUL
  as a boundary): the `len` of `{ptr, len}` is the real byte count, and a constant containing an
  embedded NUL is laid down in full. The defect fixed in batch 4.6 was precisely
  `build_global_string_ptr` (the C-string path) truncating at the first NUL while `len` still used
  `str::len()`, causing “length inconsistent with bytes laid down”; the criteria are
  `test_native_embedded_nul_stdout_matches_vm` and `test_native_embedded_nul_comparison_matches_vm`.
- Ownership is a **compile-time fact**: the IR's release plan determines who releases at which
  statement boundary, and L4 only filters according to the provability of release points; it does
  not redo ownership analysis. Values do not carry runtime ownership markers.
- There are two user-visible notions of length, which must not be mixed: the `StringLength`
  instruction is the byte count for `String` (and the element/entry count for containers);
  `std.string.len` and the built-in `len` are the code-point count for `String`. The caller chooses
  according to the intended semantics, and the ABI layer does not unify them.

### Heap object headers and reference counting (S3.1 / S3.2 / S3.3 / S3.4)

- Every heap object allocated by the runtime has a 32-byte header before its payload: `refcount`,
  `kind`, `size`, and a destructor function pointer. The value shape is unchanged—the caller
  receives the payload pointer, with the header before it; four fixed-width u64 header fields keep
  the payload 16-byte aligned. `kind` currently has seven diagnostic tags: closure environment (1),
  owned string (2), literal (3), `Vec` container (4), `Dict` container (5), `Tuple` (6), and
  `Struct` (7); **the sole criterion for immortality is the count sentinel
  `UINT64_MAX`**—`retain`/`release` return immediately upon seeing it and before any write (a
  literal's header is in the read-only section, so writing it would crash). The destructor slot is
  non-null for four kinds of object: closure environments (the emission layer generates a “release
  each string field” function from the env layout), `Vec(String)` containers (the runtime's
  `__yx_rt_vec_string_destroy` releases each element; see “Container (Vec)”), `Dict` containers (the
  runtime's `__yx_rt_dict_destroy` releases entries according to the key/value kinds in the state
  block; see “Container (Dict)”), and `Tuple` (generated by the emission layer according to shape
  and releasing only `String` fields; see “Container (Tuple)”); owned strings and literals register
  NULL, and `release` is a no-op for NULL.
- `__yx_rt_env_alloc` returns a payload pointer with refcount = 1 (the creation point adopts it);
  `__yx_rt_vec_alloc` returns a state-block pointer with the same refcount = 1 (the data area is
  allocated separately and moved during growth); `__yx_rt_retain` takes one reference;
  `__yx_rt_release` releases one reference and, when the count reaches zero, calls the destructor
  first and then poisons and frees (the destructor must read string fields/elements from the
  payload, while poisoning would overwrite them with `0xDD`). Both entries are no-ops for null (a
  non-capturing closure's `envptr` is null), so creation and release points do not need to branch
  according to whether capture occurred.
- AOT's ownership-consumption rules are an implementation-level ABI accounting mechanism; the sole
  source of release points remains the IR's `Drop` facts (S3.4's environment fields are released
  with the environment when its count reaches zero, without adding IR release points); after #614,
  L4 no longer filters `Drop(Local)` and does not add release points:
  - **R1: creation takes ownership**: `MakeClosure` allocates an env (refcount = 1), and writing it
    to the destination adopts it without another retain.
  - **R2: copying retains**: before `Move`/`Load`/`Store` writes a value with an object header into
    a new location, it is retained; parameter binding (a `Local` destination and an `Arg` source) is
    a borrow and does not add a holder; a `Phi` incoming value is retained when its edge is
    registered (except for the single-use transfer described below), and the insertion point is
    before the predecessor block's **terminator instruction** (a basic block cannot contain
    instructions after its terminator, or module `verify` fails). Closure-typed Phi has no producer
    in the real Driver (a closure value either lands in a local slot or is transferred as an
    argument/return value), and the order and count of edge retains are pinned by the synthetic IR
    criterion `test_native_closure_phi_edge_retain_is_released_exactly_once`: each of the two
    incoming values takes one edge, alloc = free = 2, and live = 0; removing the edge retain would
    turn the source definition's `Drop` into a double release, while placing the retain after the
    terminator would make the entire module invalid. Reading an operand itself does not retain.
    Starting in S3.2, `String` follows the same accounting and adds two previous holders: the string
    read by `LoadUpvalue` (a new value holder) and the string environment field of `MakeClosure` (an
    environment-object holder)—without these, the source value's `Drop(Value)` would leave the
    environment field dangling.
  - **R2 container-exit release (S4.1/S4.2)**: when a container value's binding/argument
    passing/return is recorded as a **Move** by the ownership layer, the source slot no longer
    enters the release plan (this function has no `Drop(Local)` for it). AOT's calling ABI is a
    **borrow** (the callee does not own an argument; R2/R3 use copying semantics), so the caller
    still owns and releases the reference at scope exit: for a slot that is not in the frame prefix,
    has type `Vec`/`Dict`, and has no `Drop(Local)` fact, the emission layer performs one “read slot
    value → release → write zero” on **every `Ret` path** (`implicit_local_releases`). These slots
    are zero-initialized in the entry block, and `release(null)` is a no-op on paths where they were
    never written. Frame-prefix slots (parameters/ env) are references borrowed from the caller and
    are never released here. The criteria are
    `test_native_vec_alias_copy_releases_with_last_reference` and
    `test_native_vec_string_element_returned_is_owned_exactly_once` (alloc == free and live == 0).
    This is consistent with the contract at the head of release.rs: when release points are
    insufficient, the backend tightens them again according to IR facts.
  - **R2 Phi single-use incoming transfer exception (S3.5, including `Vec` from S4.1 and `Dict` from
    S4.2)**: when the source value of a `Phi` incoming is a `String`, `Vec`, or `Dict`, and all four
    guards hold, the emission layer **skips the R2 retain for that edge** and transfers the
    reference held by the source value directly to the `Phi`. The four guards are: ① the value's
    type is `String`/`Vec`/`Dict`, and its only use in the entire function is this incoming value
    (uses by `Drop`, `Ret`, call arguments, or other Phi values all count); ② the value is defined
    in the incoming value's predecessor block; ③ the predecessor block has only one successor, and
    that edge is unconditional (the predecessor ends with `Jmp` to the start of the successor, or
    falls through to the next block by layout—the else arm of an `if` is the latter: the block has
    no `Jmp` instruction); and ④ the `Phi` is in that successor block. After the transfer, the
    source value has no remaining use point in the function, so there is no copy that needs release;
    unmatched incoming values retain the original edge-retain semantics (the source value's
    reference still has a release point). `Closure` incoming values are not included in this
    exception.
  - **R3: return transfers ownership**: a callee's `Ret` hands the reference to the caller, and a
    `Call`/`CallDyn` destination adopts it. Borrowed operands use two conventions: a closure value
    (transfer semantics) used as `Ret` is rejected with a location—it would hand over a reference
    the callee does not own; a `String` (RFC-009's duplication table: `Arc<str>`) and `Vec`/`Dict`
    container handles used as `Ret` are **copies**, so the emission layer retains before handing
    them over and the caller adopts its own reference (container handles are shared heap objects,
    the same convention as `String`; if the source slot has been moved out, see the preceding
    container-exit release rule).
  - **R4: release consumes the value**: `Drop(Value)` releases the reference held by the value and
    removes the value from the emission layer's value table (the IR guarantees it is not read again;
    another read fails loudly). `Drop(Local)` follows #614's unique fact (one per slot, at scope
    exit, with no later reads) to release a slot with an object header and write zero (S3.3);
    `Drop(Global)` has the same form as a local slot—read slot value → release → write zero to the
    slot—while scalar globals are no-ops (S3.4). Env fields are not a `Drop` form: string fields are
    released by the environment destructor when the environment count reaches zero (S3.4); container
    element/entry areas are released by the container destructor when the count reaches zero
    (S4.1/S4.2; see “Container (Vec)” and “Container (Dict)”).
- **Test diagnostics channel**: when `YX_RC_TRACE=1` is set, the runtime writes one line to stderr
  `yx-rc: alloc=<n> free=<n> live=<n>`, and reports an error and exits for duplicate releases or
  retains on an already released object; it produces zero output when unset. This channel serves
  only the criteria and does not alter stdout or the exit code, and is not an external contract.
- **Coverage boundaries**: the allocation surface covers closure environments, owned strings, `Vec`
  containers (S4.1), and `Dict` containers (S4.2). After #614, local slots with object headers are
  reclaimed at scope exit through `Drop(Local)`, frame-prefix Drops are rejected by analysis-layer
  decision D1, and scalar slots are no-ops; starting in S3.4, closure-environment string fields are
  reclaimed with the environment, and consumption of `Drop(Global)` has also landed. **Global-slot
  reclamation remains unsupported**: lowering does not produce `Drop(Global)` (zero production
  sites), and the module init's temporary-value release facts are missing (issue
  [#591](https://github.com/ChenXu233/YaoXiang/issues/591)) —an owned string created during init has
  only a retain at the write point and no `Drop(Value)`; emitting consumption of `Drop(Global)`
  alone cannot make the global-slot path satisfy `alloc == free`. Conservative gaps involving dead
  definitions, wrapped values, and `Ret` anchors still only leak and do not release early. The
  phi-only gap is narrowed only to the edges matched by S3.5's four guards: values defined outside
  the predecessor block, predecessors with multiple successors or conditional edges (where the
  conditional branch deduplicates to only one block-level successor), values with multiple Phi uses,
  and `Closure` incoming values still follow R2 retain and leak (they only leak and do not release
  early); it is not claimed that all phi-only leaks have been eliminated. The reclamation statement
  is that “value paths (including Phi single-use edges matched by S3.5), local slots (S3.3), env
  fields (S3.4), and containers (S4.1/S4.2: handle paths and element/entry areas reclaimed according
  to their respective release facts/container destructors) are reclaimed according to their
  respective release facts; global slots and container globals remain unsettled.” Known
  container-side boundaries: `Vec` growable append (writing `idx == len`) and `Dict` key-membership
  `contains` are supported; iteration/nested containers, runtime-length construction, `std.list` and
  `std.dict` library functions, and `d.length` field access are outside the support set (library
  functions are rejected with a location at the call site); a `String` index result explicitly
  unknown in the value table is read as a borrow (the IR has no release fact), and acquires its own
  reference only in a transfer position; dead definitions and wrapped values remain conservative
  gaps that “only leak and do not release early.”

### Closure values (batch 5.1 stage one / S6.2a capture)

- The memory shape of a function value is `{ i8* fnptr, i8* envptr }` (a `{ ptr, ptr }` struct); the
  `envptr` of a non-capturing closure is null.
- The closure function's ABI has an additional hidden `env` pointer (`ptr`) in the **first
  position**, while its remaining parameters and return type are the same as those of an ordinary
  function; a non-capturing function body does not read it.
- `CallDyn` takes the two fields, passes the `envptr` as the first argument and the remaining
  arguments by value, and makes an indirect call through the function pointer at `fnptr`; the return
  type comes from the target value table/slot type.
- The environment layout (S6.2a) follows the same rule as `FnView::env_len` in
  `src/middle/ir/verify.rs`: the closure layer's frame prefix `0..env.len()` is populated from the
  env, and IR parameters occupy `env.len()..env.len() + params.len()`; `LoadUpvalue(i)` reads
  `env[i]`. This matches the VM's `final_args = env + args` (`Frame::with_args` lays the arguments
  into `slots[0..]`) bit for bit, so both backends read the same slots.
- The layout has only one source: the existing type facts of the operands of `MakeClosure.env` (the
  value table's `ValueInfo.ty`, an already-typed slot, or a constant), and the available field types
  are `Int`/`Bool`/`Float`/`String` (a `String` field is `{ ptr, len }`, copied by value as a
  borrowed view). All creation sites for the same closure target must match bit for bit; otherwise
  they are rejected with a location.

### Closure environment (curry)

- **Heap environment**: when `MakeClosure` executes, it calls `__yx_rt_env_alloc` to allocate a
  structure typed by the layout (literal structures with fields such as `{ i64 }`, `{ i1 }`,
  `{ f64 }`, and `{ i8*, i64 }`), then stores the env operands **by value, field by field**, and the
  function value holds only that pointer. The byte size is obtained from the target data layout's
  `store size`, not calculated manually; modules carry the target triple and data layout before
  emission, so the two cannot calculate separate ABIs.
- **Allocation failure** is handled by `__yx_rt_env_alloc` writing directly to stderr and exiting
  with code 1—returning null would let subsequent field writes pass through a null pointer,
  resulting in silently incorrect values.
- **Reclamation (S3.1 / S3.4)**: the environment is a reference-counted object with an object
  header. The creation point adopts one reference (refcount = 1), copy points retain, `Drop(Value)`
  releases, and the runtime frees it when the count reaches zero. Accounting rules (R1–R4) are
  described in “Heap object headers and reference counting” under “Runtime ABI convention (first
  version)”.
- **Field reclamation (S3.4)**: an environment-held string field is one reference held by the
  environment object. When storing the field at the creation point, it is retained once; when the
  environment count reaches zero, the runtime first calls the **environment destructor** (the
  `void(ptr)` in the object header's destructor slot), which releases each `String` field exactly
  once, and only then poisons and frees the environment. The destructor is generated by the emission
  layer from the env layout, cached by closure target, emitted only once per target, and linked
  internally; a layout with no `String` fields registers a null destructor, and the runtime entry is
  a no-op for null. `Int`/`Bool`/`Float` fields do not participate in reference counting, and the
  destructor does not touch them. A value read by `LoadUpvalue` is still a new holder (retain is
  unchanged).
- **Local-slot reclamation boundary (S3.3 / #614)**: L3's unique release facts guarantee one
  `Drop(Local)` per slot, at scope exit, with no reads on any later path; L4 no longer filters and
  applies release + write zero to slots with object headers, while scalar slots are no-ops; local
  decision D1 does not release the frame prefix, D2 requires one Drop per slot, and D3 prohibits
  reads after a Drop. Writing zero is a fallback: if an upstream fact is broken, reading a released
  slot degrades to a deterministic empty value rather than a dangling-pointer UAF.
- **Read-only**: a curry environment has no write path, so `StoreUpvalue`/`CloseUpvalue` are
  rejected with a location (see the rejection boundaries).
- **Cross-invariant with String (S3.4 landed)**: a String field is copied by value as a borrowed
  view and at the same time is one reference held by the environment object—environment creation
  retains each String field, and environment destruction releases them, so the two must be paired:
  missing the retain leaves the environment field dangling after release, while missing the release
  prevents the count from reaching zero. Literal fields are no-ops on both sides because of the
  immortal sentinel.
- Criteria: `test_native_curry_env_matches_vm` (the VM and O0/O2 have byte-for-byte identical exit
  codes and stdout); `test_native_curry_env_is_freed_when_closure_dies`,
  `test_native_curry_env_copy_keeps_environment_alive`, and
  `test_native_curry_env_passed_as_argument_is_not_freed_by_callee` (alloc == free);
  `test_native_curry_env_local_slot_is_released_exactly_once` (a named local slot is released
  exactly once), `test_native_curry_env_string_field_is_released_with_environment` (a String field
  is reclaimed with the environment),
  `test_native_closure_env_with_two_string_fields_is_released_exactly_once` (each of the two fields
  once), `test_native_curry_env_without_string_fields_is_not_released_extra` (an environment with no
  fields does not release extra), `test_native_closure_env_copy_releases_fields_with_last_reference`
  (synthetic IR: fields are released with the last environment reference),
  `test_native_local_slot_in_loop_body_is_released_each_iteration` (the loop body releases on each
  iteration; a contrast with the still-leaking global-slot path); and
  `test_native_expression_lambda_load_upvalue_matches_vm` pins the same `LoadUpvalue` read path.

### Container (Vec, S4.1)

- **Value shape**: `Vec(T)` is a pointer-handle value to a **container state block** (LLVM `ptr`).
  Before the state block (`data`/`len`/`cap`/`elem_size`) is a 32-byte object header (`kind` =
  container), and the element data area is allocated separately. Neither length nor data pointer is
  part of the value shape: the handle is a shared heap object, and copying merely copies the pointer
  (R2 retain); append/growth changes the same state block, so **all aliases see** the new length and
  data address. Growth reallocates the data area, and the emission layer retrieves `data` from the
  state block on every index (`__yx_rt_vec_data`) instead of caching the by-value address. T accepts
  only the four scalars `Int`/`Bool`/`Float`/`String`; nested containers, `Dict`/`Set`/structs, and
  closure elements are rejected with a location in the analysis layer, and their layouts are not
  guessed.
- **Allocation**: `AllocArray` accepts only **constant lengths** (list literals), and the emission
  layer obtains the element's store size from the target data layout and calls
  `__yx_rt_vec_alloc(elem_size, len, destroy)`. The initial capacity is at least 4 elements (or
  `len` when larger), and the data area is zero-initialized in full (calloc), so an empty
  `Vec(String)` element is `{ NULL, 0 }`. The header's `size` is the **state-block byte count**, and
  the element count is provided only by the state block's `len` —the runtime does not store a
  separate length in the header. Destructor slot: scalar containers register `__yx_rt_vec_destroy`
  (freeing the data area), and `Vec(String)` registers `__yx_rt_vec_string_destroy` (releasing each
  element and then freeing the data area).
- **Indexing and append**: the read path checks `0 <= idx < len` (`__yx_rt_vec_read_check`), and the
  write path checks `0 <= idx <= len` (`__yx_rt_vec_write_check`); `idx == len` is an **append**—the
  runtime grows by at least 2× (zeroing the new capacity segment), performs `len += 1`, and then
  writes, producing the same result as the VM's `StoreElement` append for a `List`. Negative
  indices, reads with `idx >= len`, and writes with `idx > len` all use E6003, and failure
  diagnostics compare only the E code, file, and line. Writing an existing slot is an **in-place
  write** (visible through aliases): a `String` element is retained before the new value is written,
  the slot is overwritten, and the old value is then released; the old value of an appended slot is
  a zero-initialized null and release is a no-op; scalar elements are written directly. Reading a
  `String` element is a **new holder** (R2 retain), paired with the `Drop(Value)` inserted by
  lowering for the index result.
- **Borrowing rule (index results explicitly unknown in the value table)**: lowering's forward type
  inference does not cover index forms, so `LoadIndex`'s `ValueInfo.ty` is often explicitly unknown,
  and the IR therefore has no `Drop(Value)` release fact for it. The analysis layer provides the
  element type from the instruction form (`instruction_typed_values`) and marks a read-only-consumed
  `String` result as borrowed (`borrowed_index_results`)—reading does not retain, and the
  consumption point treats it as a borrow; read-only consumption (comparison / printing / length /
  writing into another holder, where that holder retains) therefore does not leak and does not
  require inventing a release point. When it appears in a transfer position (`Ret` (R3 transfer) or
  a `Phi` single-use incoming), it still acquires its own reference; a `Drop` of a borrowed result
  is rejected with a location.
- **Length**: `StringLength` for `Vec` is the element count (consistent with the design document's
  “two user-visible notions of length”; the byte-count surface of `String` has no producer in this
  slice and is rejected with a location).
- **Reclamation**: the handle path and element area are accounted for separately according to
  release facts—copies retain; `Drop(Value)` / `Drop(Local)` release and, when the count reaches
  zero, the container destructor releases each element; a borrowed `Ret` is a copy, while an owned
  `Ret` is a transfer. A moved-out local slot has no `Drop(Local)` fact (the ownership layer records
  Move as “the source slot has been transferred”), while AOT's calling ABI is a borrow—these slots
  receive one release from the emission layer at scope exit (see “R2 container-exit release” in
  “Heap object headers and reference counting”), and the slot is zero-initialized in the entry
  block. The `Phi` single-use incoming transfer rule (S3.5) applies to `Vec` as well. The criteria
  `test_native_vec_string_elements_are_released_exactly_once`,
  `test_native_vec_borrowed_element_read_is_not_leaked`,
  `test_native_vec_string_element_returned_is_owned_exactly_once`, and
  `test_native_vec_phi_single_use_transfer_releases_exactly_once` assert under O0/O2 that
  `alloc == free` and `live == 0`.
- **Coverage boundaries**: the allocation surface covers only list literals and container
  construction (constant length); **growable append is supported** (writing `idx == len`, growing by
  at least 2× and remaining visible through aliases). Iteration/`contains`/nested containers,
  runtime-length construction (the `len = n` path of `Vec(T)()`), container globals, and container
  closure envs are left for later slices; `std.list` library functions (`push`/`append`, etc.) are
  outside the support set—the call point is **rejected with a location**—while the instruction-level
  growable append can directly write `xs[xs.length] = v`.

### Container (Dict, S4.2)

- **Value shape**: `Dict(K, V)` is a pointer-handle value to a **container state block** (LLVM
  `ptr`). Before the state block (`data`/`len`/`cap`/`key_kind`/`value_kind`) is a 32-byte object
  header (`kind` = `Dict`, 5), and the entry area is allocated separately. Neither length nor entry
  pointer is part of the value shape: the handle is a shared heap object, and copying merely copies
  the pointer (R2 retain); insertion/updating changes the same state block, so **all aliases see**
  the new entry. K accepts only `Int`/`Bool`/`String`, and V accepts `Int`/`Bool`/`Float`/`String`;
  nested containers, aggregates and closure keys/values, and `Float` keys are rejected with a
  location in the analysis layer, and their layouts are not guessed.
- **Entry layout**: the entry area is a contiguous array of `[key slot][value slot]` records, and
  slot width depends only on the kind tag (`Int`/`Bool`/`Float` are 8 bytes, and `String` is a
  16-byte `{ptr, len}`); the entry stride = key-slot width + value-slot width. The layout is a
  **single source of truth** in the runtime: the emission layer does not perform a GEP into the
  entry area and instead places the key and value in **stack slots preallocated in the entry block**
  (one slot each for key and value—`Dict(String, String)` does not share them even when the key and
  value have the same type, or the later value would overwrite the earlier key) before passing
  pointers to runtime entries. Indices in a loop do not use a dynamic `alloca` per iteration.
- **Kind tags** (a constant table shared across the ABI; the emission layer's
  `ContainerScalar::runtime_slot_tag` and the runtime's `YX_DICT_SLOT_*` values agree exactly):
  `Int` = 0, `Bool` = 1, `Float` = 2, and `String` = 3. Key positions contain only 0/1/3, and value
  positions contain 0..3.
- **Allocation and capacity**: `__yx_rt_dict_alloc(key_kind, value_kind)` allocates a state block
  and a **zero-initialized** entry area with capacity for at least 4 entries (calloc). The
  destructor registers `__yx_rt_dict_destroy` (releasing each entry according to the key/value kinds
  in the state block and then freeing the entry area). Insertion at the capacity limit grows by at
  least 2×, and the new capacity segment is zeroed.
- **Lookup/insertion/updating**: linear lookup compares keys according to their kind—`Int`/`Bool`
  read back as 8-byte values for comparison, while `String` compares `{ptr, len}` **content** (the
  same criterion as the VM's HashMap key equality, not address equality). Inserting a missing key
  retains the new key/value; when an existing key is found, it **retains the new value, overwrites,
  and then releases the old value** (when old and new are the same object, the net count is zero and
  it does not self-release). Duplicate keys use last-wins. A missing-key read reports E6008
  `key not found: {key}` + location (matching the VM's `format!("{}", key)` criterion: Int is
  decimal, Bool is true/false, and String is raw bytes), with exit code 1.
- **Contains and length**: `Contains` enables only Dict key-membership testing (a hit is true / a
  miss is false, with no error; a null handle is treated as an empty dictionary); `StringLength` for
  a Dict is the entry count.
- **Reclamation**: the handle path and entry area are accounted for separately according to release
  facts—copies retain; `Drop(Value)` / `Drop(Local)` release and, when the count reaches zero, the
  container destructor releases each key/value; a borrowed `Ret` is a copy, while an owned `Ret` is
  a transfer. A moved-out local slot receives one release from the emission layer at scope exit. The
  `Phi` single-use incoming transfer rule applies to `Dict` as well. The criteria
  `test_native_dict_string_values_are_released_exactly_once`,
  `test_native_dict_owned_string_key_is_released_exactly_once`,
  `test_native_dict_alias_copy_releases_with_last_reference`, and
  `test_native_dict_phi_transfer_releases_exactly_once` assert under O0/O2 that `alloc == free` and
  `live == 0`.
- **Source-level boundaries**: dictionary literal keys may only be string literals (the parser's
  Dict grammar), and `{}` is an empty block rather than an empty dictionary (Plan B in SPEC syntax
  §1.6.4; an empty dictionary requires `std.dict.new()`, and `std.dict` is not in this slice); field
  access to `d.length` is rejected by the frontend with E1053. Therefore Int/Bool keys, empty
  dictionaries, entry-count reads, and ownership of `String` keys are driven directly against the
  emission layer by **synthetic IR** criteria:
  `test_native_dict_int_key_ir_module_matches_expected_behavior`,
  `test_native_dict_empty_literal_ir_module_length_and_membership`,
  `test_native_dict_empty_literal_missing_key_reports_e6008`,
  `test_native_dict_owned_string_key_is_released_exactly_once`, and
  `test_native_dict_float_key_ir_is_rejected_with_location`.
- **Coverage boundaries**: iteration, nested containers, runtime-length construction, container
  globals, and container closure envs are left for later slices; `std.dict` library functions
  (`get`/`set`/`len`, etc.) are outside the support set—the call point in the analysis layer is
  rejected with a location.

### Container (Tuple, S4.3)

- **Value shape**: `Tuple(...)` is a payload-pointer handle to a fixed field area (LLVM `ptr`); the
  32-byte object header has `kind` = `Tuple` (6), and the field area is arranged in field order
  according to `TupleShape`. The field count is 1–4, and fields accept only
  `Int`/`Bool`/`Float`/`String`; nested Tuple and Struct/Set/Dict fields are rejected with a
  location in the analysis layer.
- **Type table**: `TupleShape` is the same value in the analysis and emission layers (a
  `[ContainerScalar; 4]` + length); field types do not have a second list; field layout uses the
  target data layout's store size, and the ABI is not calculated manually.
- **Allocation and destruction**: `__yx_rt_tuple_alloc(bytes, destroy)` allocates a 32-byte header +
  a zero-initialized field area, and returns a payload pointer with refcount = 1; `destroy` is an
  emission-layer-generated `void(ptr)` that releases each `String` field exactly once only when the
  count reaches zero, before poisoning/freeing; a layout with no `String` fields registers null. A
  `String` field is retained before `NewTuple` stores its value (R2), paired with the destructor's
  release.
- **Indexing**: `LoadIndex` accepts only compile-time constant indices; lowering places literal
  indices in a `Load` temporary value, and the analysis layer accepts both direct constants and
  recorded constant definitions. A source-level out-of-bounds index is rejected by the frontend with
  E1041; a constant out-of-bounds index in synthetic IR is rejected with a location by the analysis
  layer (tuple fields are heterogeneous, so a runtime index cannot determine the result type).
- **Reclamation and boundaries**: handles follow R1–R4; the `Drop(Value/Local)`, R2 copy, R3 return,
  and `Phi` single-use incoming transfer rules apply to Tuple as well. Tuples as parameters/return
  values are in the support set; Tuple globals, Tuple closure envs, and runtime indices are rejected
  with a location. The criteria are `test_native_tuple_arities_and_alias_match_vm`,
  `test_native_tuple_string_fields_are_released_exactly_once`,
  `test_native_tuple_parameter_and_return_match_vm`,
  `test_native_tuple_nested_field_is_rejected_with_location`, and
  `test_native_tuple_global_is_rejected_with_location`.

### Container (Struct, S4.5)

- **Value shape**: `Struct` is a payload-pointer handle to a fixed field area (LLVM `ptr`); the
  32-byte object header has `kind` = `Struct` (7), and the field area is arranged in `StructShape`
  order. The first slice accepts 1–4 `Int`/`Bool`/`Float` data fields; `String` fields, method
  fields, generic Structs, nested Structs, and zero or more than 4 fields are rejected with a
  location at the construction point. `StructShape` reuses `TupleShape`'s fixed-length field
  representation, while the object kind distinguishes the two.
- **Constructor**: the IR shape of a constructor call `Point(...)` is a `Call` to the type name; the
  analysis layer uses the shared builder in `middle/lower/constructor.rs` to pre-generate a
  `Load -> CreateStruct -> Ret` `FunctionIR`, register its signature, and emit it as an ordinary
  internal function. A constructor return is a **transfer** of a new object: `Ret` does not retain
  as a borrow, and the exit does not perform an implicit container-slot release.
- **Type resolution**: `TypeRef("Point")` in a function signature is resolved to a Struct through
  the module's type-declaration table (`struct_shapes`); an explicitly unknown field read in the
  value table is completed by the `LoadField` instruction form in `instruction_typed_values`.
  Automatic borrowing wraps the field-write receiver in `Ref<Struct>`, and the analysis layer
  transparently maps Struct for this purpose.
- **Allocation and destruction**: `__yx_rt_struct_alloc(bytes)` allocates a 32-byte header + a
  zero-initialized field area and returns a payload pointer with refcount = 1; the first slice has
  only scalar fields, so the destructor slot is NULL and the payload and header are freed directly
  when the count reaches zero.
- **Field access**: the `field` of `LoadField`/`StoreField` is a runtime data index (lowering has
  already converted it using `runtime_field_index`); typed GEPs are performed according to the
  shape. Field reads/writes operate in place on the shared handle and do not create a new object.
- **Reclamation and boundaries**: handles follow R1–R4; the `Drop(Value/Local)`, R2 copy, R3 return,
  and `Phi` single-use incoming transfer rules apply to Struct as well. Struct as a parameter/return
  value and as a `Phi` join value is in the support set; Struct globals are rejected during module
  analysis; closure envs, use as a Vec/Dict/Tuple element, and equality/ordering comparisons are
  rejected with a location in the analysis layer. See the nine criteria in “Construction order”
  S4.5; backend unit criteria cover field-shape acceptance/rejection.

### Comparison, floating-point, and console entry points (batch 4.1 / 4.5 / 4.6 and S4.4 implemented)

| Entry point                  | Signature                                          | Semantics                                                                                                                                                                                                                                                                                                                                 |
| ---------------------------- | -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `__yx_rt_str_eq`             | `i64(i8*, i64, i8*, i64)`                          | Returns 1 if the lengths are equal and every byte is equal, otherwise 0                                                                                                                                                                                                                                                                   |
| `__yx_rt_str_cmp`            | `i64(i8*, i64, i8*, i64)`                          | Returns -1 / 0 / 1 according to UTF-8 byte lexicographic order                                                                                                                                                                                                                                                                            |
| `__yx_rt_floor_mod_f64`      | `f64(f64, f64)`                                    | Floor modulo: the sign follows the divisor (`fmod` + sign correction)                                                                                                                                                                                                                                                                     |
| `__yx_rt_print_i64`          | `void(i64, i64)`                                   | Decimal output; appends `\n` when the second argument is non-zero                                                                                                                                                                                                                                                                         |
| `__yx_rt_print_bool`         | `void(i64, i64)`                                   | Outputs `true`/`false`; appends `\n` when the second argument is non-zero                                                                                                                                                                                                                                                                 |
| `__yx_rt_print_str`          | `void(i8*, i64, i64)`                              | Outputs raw UTF-8 bytes using the explicit length; appends `\n` when the third argument is non-zero                                                                                                                                                                                                                                       |
| `__yx_rt_str_len_codepoints` | `i64(i8*, i64)`                                    | Code-point count (the semantics of `std.string.len`)                                                                                                                                                                                                                                                                                      |
| `__yx_rt_str_concat`         | `ptr(i8*, i64, i8*, i64)`                          | Owned string concatenation: allocates a new object with a header and returns the payload pointer; **always allocates anew** (even an empty operand does not reuse an operand pointer, or releasing the result would free the operand's buffer as well); allocation failure writes to stderr and exits with code 1                         |
| `__yx_rt_env_alloc`          | `ptr(i64, ptr)`                                    | Allocation with a header; returns a payload pointer with refcount = 1; the second argument is the environment destructor `void(ptr)` (releases only string fields according to the layout, or null when there are no string fields); failure writes to stderr and exits with code 1                                                       |
| `__yx_rt_retain`             | `void(ptr)`                                        | Takes one reference (object-header refcount +1); a no-op for null                                                                                                                                                                                                                                                                         |
| `__yx_rt_release`            | `void(ptr)`                                        | Releases one reference (when the count reaches zero, calls the destructor first and then poisons and frees); a no-op for null                                                                                                                                                                                                             |
| `__yx_rt_vec_alloc`          | `ptr(i64 elem_size, i64 len, ptr destroy)`         | Container allocation: a 32-byte header + a state block (data/len/cap/elem_size) + a **zero-initialized data area with capacity for at least 4 elements**, returning a state-block pointer with refcount = 1; the third argument is the container destructor; failure writes to stderr and exits with code 1                               |
| `__yx_rt_vec_data`           | `ptr(ptr handle)`                                  | Element data pointer: growth moves the data area, so each call site retrieves it again instead of caching; returns null for null                                                                                                                                                                                                          |
| `__yx_rt_vec_len`            | `i64(ptr handle)`                                  | Element count = the state block's `len`; returns 0 for a null handle                                                                                                                                                                                                                                                                      |
| `__yx_rt_vec_read_check`     | `void(ptr handle, i64 index, location)`            | Read-path check `0 <= index < len`: an out-of-range value writes `error[E6003]` + a source location and exits with code 1; otherwise it returns normally                                                                                                                                                                                  |
| `__yx_rt_vec_write_check`    | `void(ptr handle, i64 index, location)`            | Write-path check `0 <= index <= len`: when `index == len`, grows by at least 2× and performs `len += 1` (VM append semantics); negative indices and `index > len` write E6003 + location and exit with code 1                                                                                                                             |
| `__yx_rt_vec_destroy`        | `void(ptr handle)`                                 | Scalar-container destructor: frees the data area (the data area is not a managed object)                                                                                                                                                                                                                                                  |
| `__yx_rt_vec_string_destroy` | `void(ptr handle)`                                 | Container destructor for `Vec(String)`: when the count reaches zero, releases each element exactly once and then frees the data area (registered in the object header)                                                                                                                                                                    |
| `__yx_rt_vec_eq`             | `i64(ptr lhs, ptr rhs, i64 elem_kind)`             | Vec content equality: compares handles first, then lengths, and finally compares elements according to element kind; returns 1 if equal and 0 otherwise. `String` compares by content and `Float` uses the VM deep_eq bit pattern; `elem_kind` shares one table with Dict's slot tags                                                     |
| `__yx_rt_dict_alloc`         | `ptr(i64 key_kind, i64 value_kind)`                | Dictionary allocation: a 32-byte header + a state block (data/len/cap/key_kind/value_kind) + a **zero-initialized entry area with capacity for at least 4 entries**, returning a state-block pointer with refcount = 1; `__yx_rt_dict_destroy` is registered internally as the destructor; failure writes to stderr and exits with code 1 |
| `__yx_rt_dict_get`           | `ptr(ptr handle, i64 key_kind, ptr key, location)` | Performs a linear key lookup and returns the value-slot address; a missing key writes `error[E6008] key not found: {key}` + a source location and exits with code 1; a null handle is treated as a missing key (the call site supplies key_kind so the key can be formatted)                                                              |
| `__yx_rt_dict_insert`        | `void(ptr handle, ptr key, ptr value)`             | Inserts or updates (duplicate keys use last-wins): String keys/values are retained in the entry area (the update path retains the new value → overwrites → releases the old value); a null handle writes to stderr and exits with code 1                                                                                                  |
| `__yx_rt_dict_contains`      | `i64(ptr handle, ptr key)`                         | Key-membership test: 1 on a hit / 0 on a miss; a null handle returns 0 and does not release the key                                                                                                                                                                                                                                       |
| `__yx_rt_dict_len`           | `i64(ptr handle)`                                  | Entry count = the state block's `len`; a null handle returns 0                                                                                                                                                                                                                                                                            |
| `__yx_rt_dict_destroy`       | `void(ptr handle)`                                 | Dictionary destructor: when the count reaches zero, releases each entry according to the key/value kinds in the state block (only String participates in reference counting), then frees the entry area (registered in the object header)                                                                                                 |
| `__yx_rt_tuple_alloc`        | `ptr(i64 bytes, ptr destroy)`                      | Tuple allocation: a 32-byte header + a zero-initialized field area ordered by shape, returning a payload pointer with refcount = 1; the second argument is a shape-generated `void(ptr)` destructor (releasing only String fields, or null when there are no String fields); failure writes to stderr and exits with code 1               |
| `__yx_rt_struct_alloc`       | `ptr(i64 bytes)`                                   | Struct allocation (S4.5 first slice): a 32-byte header + a zero-initialized field area ordered by shape, with kind = Struct; the first slice has only scalar fields, so the destructor slot is NULL; failure writes to stderr and exits with code 1                                                                                       |

- All six `String` comparison operators lower to these two entries: `Eq`/`Ne` compare the result of
  `__yx_rt_str_eq` with 0, while `Lt`/`Le`/`Gt`/`Ge` compare the result of `__yx_rt_str_cmp` with 0.
- The semantics are **content** comparison: comparison reads only the bytes pointed to by
  `{ptr, len}` and does not inspect addresses.
- Pointer identity is **not observable** at the language level: starting in S3.2, each literal is a
  read-only global with a 32-byte object header (the header must immediately precede the payload, so
  it is no longer a mergeable `.rodata.str1.1` string constant), and owned strings each receive a
  separate allocation on every concatenation—two `String` values with identical content can have two
  addresses. Equality and ordering always use the runtime's content-comparison entries
  (`__yx_rt_str_eq`/`__yx_rt_str_cmp`); the criteria are `test_native_string_equality_matches_vm`
  and `test_native_string_phi_merge_compares_by_content`.
- Container equality (S4.4): `Vec` uses `__yx_rt_vec_eq`; `Tuple` is compared field by field by the
  emission layer (short-circuiting on the same handle and requiring every field to be equal for
  different handles). `String` elements/fields compare by content; `Float` elements/fields compare
  using the VM container deep_eq bit pattern (`NaN == NaN`, `0.0 != -0.0`), which differs from the
  scalar `Float` IEEE `fcmp` semantics. `Dict` equality remains outside the support set.
- `Int` and `Bool` comparisons are still emitted directly as LLVM `icmp` without going through the
  runtime; `Float` comparisons use `fcmp`, with `Ne` taking unordered `UNE` and the others taking
  ordered predicates, so comparisons of `NaN` with any value (including itself) are “not equal” and
  all four ordering comparisons are false—matching the VM's Rust `f64` comparisons item by item.
- `__yx_rt_floor_mod_f64` uses `fmod`; the system C toolchain compiles it at build time and
  **explicitly links `-lm`**: it does not depend on the target environment's default library
  combination. A `NaN` input or a zero divisor returns `NaN`, matching the VM's
  `crate::util::arith::floor_mod_f64`.
- The `String` branch of the VM's `exec_compare` is a Rust `str` comparison (byte order), and this
  section's entries produce the same result.

### Error ABI (current state)

- A runtime entry that may fail receives the location at the end of its parameters:
  `i8* file, i64 file_len, i64 line, i64 column`.
- The observable failure surface is fixed as: `error[E%04llu]: message`, ` --> file:line:column`,
  and exit code 1. Equivalence criteria compare only the E code, file, and line, not the translated
  text.
- Batch 4.1 adds no error channel and introduces no `trap` instruction; when later slices unify
  failure entries, the observable surface remains unchanged.
- The authoritative source of error codes is `src/util/diagnostic/codes/`; the runtime aligns codes
  and locations without duplicating diagnostic text.

### Reserved extension points for later slices

The following forms are fixed in this section and implemented by their respective slices; changing
these forms is an external contract change and requires separate review.

- **Containers**: shared heap objects receive a header (kind, length, reference count), copies share
  state, and in-place writes are visible through aliases; inline value semantics must not be used.
  Layout facts come from `TypeDeclBody.fields` and `ValueInfo.ty`. **S4.1 has landed the first slice
  of `Vec(T)`** (list literals, indexed reads/writes, growable append, `.length`, element ownership;
  see “Container (Vec)”); **S4.2 has landed the first slice of `Dict(K, V)`** (literals, key
  lookup/write, `contains`, `.length`, E6008 missing key, `String` key/value ownership and aliasing;
  see “Container (Dict)”); **S4.3 has landed the first slice of `Tuple`** (1–4 scalar/`String`
  fields, constant indices, field ownership; see “Container (Tuple)”); **S4.4 has landed container
  equality** (`Eq`/`Ne` for `Vec`/`Tuple`); **S4.5 has landed the first slice of `Struct`** (1–4
  `Int`/`Bool`/`Float` data fields, constructor calls, field reads/writes, parameters/returns/`Phi`,
  and handle ownership). `Set`/`Range`, iteration/nested containers, `std.list`/`std.dict` library
  functions, container globals, and container closure envs are left for later slices. The IR for a
  struct constructor (`Load`/`CreateStruct`/`Ret`) has been consolidated at the single synthesis
  point in `middle/lower/constructor.rs`: the bytecode translator consumes that `FunctionIR`, and
  AOT pre-generates the same blocks during analysis and emits an internal constructor; S4.5's Struct
  value type is connected. The synthesis itself is no longer written separately by each backend's
  translator.
- **Constructor in IR (Approach A, an independent refactoring batch, deferred)**: Approach B
  currently only consolidates the synthesis logic in `middle/lower/constructor.rs`, and the
  constructor is still not a formal function in `ModuleIR`. If a third consumer appears, the
  constructor needs to participate in IR-level optimization/snapshots, or other backends also need
  to consume `Struct`, open separate work to promote the constructor to a first-class IR function
  body; first decide the representation (whether `TypeDecl` carries the constructor body, or type
  metadata is moved out of `FunctionBody` and the constructor becomes an independent `Code` function
  with rewritten call targets). This refactoring is not inserted into the Struct type slice and does
  not embed half of an IR representation in B's commit.
- **Closures**: the `{ fnptr, envptr }` ABI and hidden env pointer have been fixed by batch 5.1 and
  S6.2a (see “Closure values” and “Closure environment (curry)”). Environment reclamation landed in
  S3.1; the layout of a `spawn`-captured environment remains unsettled (belongs to S9, and the
  current `Spawn` instruction itself is rejected).
- **FFI**: an independent C ABI conversion layer marshals according to the target ABI; Rust enum and
  closure layouts are not used as C layouts. The current VM's C mechanism only implements
  `() -> i32` and requires the library to be preloaded, and the VM side has no equivalent oracle for
  real signatures.
- **Spawn**: begin with sequential execution—an empty closure list's `Spawn` is a degenerate
  instruction (with the same semantics as the VM's Embedded mode)—and target a single-threaded
  executor that consumes `ExecutionPlan`; the thread scheduler requires a separate decision.
- **Ownership and release**: closure environments (S3.1), owned strings (S3.2), local slots
  reclaimed according to #614's unique release fact (S3.3), closure environment fields (S3.4), and
  containers (S4.1) have landed; emission consumption of `Drop(Global)` has also landed (S3.4), but
  lowering has no producer, so global-slot reclamation is unsupported. Global slots, container
  globals, and `spawn`-captured environments remain unsettled (see “Heap object headers and
  reference counting”). AOT does not claim that resources of other forms are released according to
  the contract.

### Relationship to other documents

This section is the sole authority for the runtime interface, and the measured entry points in
`src/backends/llvm/runtime.c` follow this section. Platform ABIs and release gates are described in
RFC-018 Appendix B and “Release and rollback.”

## How to determine equivalence between the two backends

The verification owner compares **VM / native O0 / native O2** at the same revision, for the same
target, with the same input. Reuse the three expectation categories of the
[corpus probe](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/examples/corpus_probe.rs):
normal behavior, compile errors, and runtime errors. Record compile exit status and run exit status
separately, preventing “did not compile” from being miscounted as “ran and failed as expected.”
Supported corpus entries must not be skipped.

| Errors to prevent                                         | Input and decision                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| --------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Integer semantics becoming LLVM's default behavior        | Use function arguments to create runtime computation: `-7 % 3 == 2` and `7 % -3 == -2`; division by zero reports E6001, adding one to the largest signed integer reports E6007, and dividing the minimum value by -1 follows the overflow diagnostic. Do not emit `sdiv` without protection or treat bare `srem` as mathematical modulo. Existing comparisons: [modulo](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/01-syntax/basics/modulo_math.yx), [division by zero](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/div_zero.yx), and [overflow](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/int_overflow.yx). |
| Optimization changing behavior                            | Compare the observable values, error paths, and VM independently at O0 and O2. When expanding floating-point support, include NaN, signed zero, and mixed numeric operations; do not enable fast-math assumptions that change these results. Passing the LLVM verifier only establishes structural validity.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Ordering or location errors being hidden by normalization | Compare exit codes, output, and structured diagnostic codes, files, and lines; do not compare translated text, machine code, or the full text of LLVM IR. Existing probes sort standard output by line; ordered side effects such as initialization and destruction use ordered event records or final-state assertions instead.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| Mistakenly treating “unsupported” as “passed”             | Record the supported corpus, expected success count, expected error count, unsupported features, and their corresponding construction batches whenever support is expanded. A backend rejection of an already-supported item is a regression; the item must not be moved out of the set to make the gate green. If the frontend rejects a program, neither build path produces a file.                                                                                                                                                                                                                                                                                                                                                                                                                                                   |

Continue to use the equivalence criteria and the snapshot, corpus, and resource-budget rules from
the [implementer's guide](../HOWTO.md). Use controlled mutation to prove that critical probes are
effective, for example by replacing mathematical modulo with a truncating remainder and requiring
negative-operand cases to fail. When adding the native path, do not update the VM baseline merely
because the AOT result differs. If the language specification conflicts with the VM, record a
minimal source program and route it according to D59; do not adjudicate language semantics inside
the backend.

## Release and rollback

- **Distinguish prototypes, restricted previews, and production support.** A prototype proves only a
  single-platform pipeline. A preview lists its supported range and explicit rejections in the
  release notes. Before formally supporting a target, reconcile every promised item in RFC-018,
  including standard-library dependencies, reflection metadata, and declared runtime modes;
  undelivered items do not count as complete.
- **Accept each target separately.** After Linux ELF passes, separately verify Windows x64 MSVC COFF
  and macOS Mach-O. Each target must actually be compiled, linked, and run on the corresponding
  system; check architecture, dynamic-library dependencies, and FFI calling conventions. Windows
  verifies `x86_64-pc-windows-msvc`; macOS records `x86_64-apple-darwin` and `aarch64-apple-darwin`
  separately. Separately record compilation time, artifact size, startup time, and execution time;
  make no speed claims without measured values.
- **Actions on failure.** Unreleased slices roll back by batch; platforms that have not passed their
  gates are not released, and the bytecode default is retained until the migration conditions in
  “Build artifact contract” are met. An explicitly published option continues to produce a clear
  diagnostic and must not secretly switch back to bytecode. The default artifact switches according
  to the decided migration sequence; changing the result of an existing successful program, a
  publicly exposed ABI, or a promised ABI still requires separate review.
- **Handover evidence.** Each batch delivery links a commit or PR, publicly reproducible source,
  toolchain versions, target triple, commands, and expected/actual results. The support range is
  expanded only after an independent verifier reruns the positive and negative examples. Passing
  document review does not approve a schedule or a release.
