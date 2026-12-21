---
title: 'LLVM AOT Backend Integration Execution Plan'
description:
  'For compiler contributors: from a native Linux sample to dual-backend equivalence acceptance,
  clarify shared IR prerequisites, runtime boundaries, and release conditions.'
---

# LLVM AOT Backend Integration Execution Plan

**First deliverable**: On Linux x86-64, compile a real YaoXiang source program into an ELF
executable. Run it on a comparable system without LLVM or the YaoXiang VM; it must compute the
correct result and identify the source location when an error occurs. Producing an LLVM IR text file
does not count as completion.

**Status: Batch 3 is underway (value evidence, the `Phi`-free CFG subset, and the multi-file project
entry point), and Batches 4.1 (initial runtime ABI and `String` equality/ordering), 4.2 (`Int`
bitwise operations and checked shifts), 4.4 (module-level globals), 4.5 (`Float` scalars), 4.6
(console I/O and `string.len`), 5.1 (non-capturing closures), S6.2a/S6.2b (non-empty envs generated
by currying; container/`Struct` captures), S3.1 (reference-count reclamation of closure
environments), S3.2 (the first slice of dynamic `String` ownership), S3.3 (local-slot reclamation),
S3.4 (closure env field reclamation and `Drop(Global)` consumption), S3.5 (`Phi` single-use incoming
transfer), S4.1 (the first `Vec` container slice: literals, indexed reads/writes, `length`, element
ownership, and E6003 out-of-bounds errors), S4.2 (the first `Dict` container slice: literals, key
lookup/write, contains/`length`, E6008 missing-key errors, `String` key/value ownership, and
aliasing), S4.3 (the first `Tuple` container slice: literals, constant indices, and field
ownership), and S4.4 (`Vec`/`Tuple` content equality: same-type `Vec`, same-shape `Tuple`, `String`
content, and `Float` elements equal under VM bitwise equality) have landed; S4.5 (`Struct`
containers: constructor calls, data-field reads/writes, parameter/return/`Phi` handling, and handle
ownership), and S4.6 (extensions to `String`, nesting, arbitrary field counts, generic instances,
and recursive equality) have also landed. Release acceptance remains incomplete.** RFC-018 has
accepted the direction of LLVM ahead-of-time compilation (AOT) and registered the build-artifact
contract in Appendix B; [tracking issue #134](https://github.com/ChenXu233/YaoXiang/issues/134) is
the entry point for this work. [RFC-039](../../rfc/accepted/039-compiler-architecture.md) separates
backend selection from the compiler refactor: a prototype need not wait for the entire refactor, and
production code generation must not take over responsibility for producing the shared IR's SSA form.

## Dashboard

A checked box means the deliverable has landed and can be inspected in the repository; an unchecked
box means work has not started or the release conditions have not been met. Status records only
facts that can be parsed from the repository: abbreviated implementation commit IDs, test names, and
file paths. The criteria for each batch appear below and are not repeated here.

### Construction Order

- [x] **Batch 1: Fix the build environment and isolate the LLVM dependency** (`c7dcf603`,
      `abeaca98`) — The optional Cargo feature `llvm` and its combination with Inkwell 0.11.0 have
      landed; the CI composite action `.github/actions/setup-llvm/action.yml` installs and points to
      the locked LLVM toolchain and sets `LLVM_SYS_231_PREFIX` and `LLVM_SYS_231_STRICT_VERSIONING`;
      the `check-no-llvm` job verifies that the default path does not depend on LLVM and that native
      requests do not fall back to bytecode; the batch build tool `scripts/dev/scratch.py` supports
      `build --features llvm`. A missing linker has a dedicated case
      (`test_native_missing_linker_preserves_output`); an LLVM major-version mismatch is rejected at
      build time by `LLVM_SYS_231_STRICT_VERSIONING`.
- [x] **Batch 2: Deliver the first real source program** (`c7dcf603`) — The AOT-0/AOT-1 prototypes
      have landed (`src/backends/llvm/`): `yx build --emit exe` takes the native path,
      `--emit bytecode` takes the bytecode path, and plain `build` still produces `.42` by default.
      The criteria are in `tests/integration/native_aot.rs`. The prototype is limited to a
      single-file, straight-line scalar subset; release acceptance is incomplete.
- [ ] **Batch 3: Integrate the production shared IR and extend coverage to control flow and multiple
      files** — 3.1/3.2/3.3/3.4 are closed (`151eaf3f`, `56e9da77`, `850841b2`, `3d389358`,
      `9a86e1d2`, `2f633910`, `1e27af37`, `e2501c3d`): Linux builds have been restored, and the AOT
      entry point now reaches `verify_ssa`; `Phi`-free single-file branches and loops have been
      emitted (break/continue, nested if/else, nested while, `Local` inside loops, and `Value` usage
      across blocks all produce the same results as the VM); the multi-file project entry point and
      file identity have landed (B-i: the library API supports project entry points, while the CLI
      accepts a single entry file); the rejection boundary for `Phi` and `Local` merges with
      multiple predecessors has been closed by Batch 3.5 and converted into emission (see “Supported
      Set and Rejection Boundaries”). The twenty-item minimum equivalence ledger now has an
      executable gate (a machine-readable ledger, checker, and CI job; see “Equivalence Ledger
      (Minimum Set, Twenty Items)”). The criteria are in `tests/integration/native_aot.rs` and
      `src/backends/llvm/tests/analysis.rs`.
- [x] **Batch 3.5: Map `Phi` and `Local` merges** (`17882acb`, `5e26ea2b`) — Merge values requiring
      `Phi` have changed from capability rejection to emission: `Phi` is created at the beginning of
      a block, and incoming values are registered by predecessor block label; `Local` allocas are
      uniformly hoisted to the entry block, so writes from multiple predecessors followed by a merge
      read are no longer rejected; `5e26ea2b` narrows explicitly unknown incoming values to dispatch
      by observability—dead merges are allowed (`undef` is unobservable), while live merged values
      are rejected with a location (see “Supported Set and Rejection Boundaries”); the ledger
      entries `phi-boundary` and `local-merge-boundary` are now supported (see “Supported Set and
      Rejection Boundaries” and “Equivalence Ledger (Minimum Set, Twenty Items)”). The criteria are
      in `tests/integration/native_aot.rs` and `src/backends/llvm/tests/analysis.rs`.
- [ ] **Batch 4: Link the native runtime, then integrate FFI and spawn** — 4.1 is closed: the
      initial runtime ABI and `String` equality/ordering are available (see “Runtime ABI Contract
      (First Version)”), with criteria `test_native_string_equality_matches_vm`,
      `test_native_string_ordering_matches_vm`, and
      `test_native_string_phi_merge_compares_by_content`; 4.2 is closed: `Int` bitwise operations
      and checked shifts are available (an out-of-range shift reports E6007 at the same source
      location as the VM, does not silently wrap, and uses
      `test_native_shift_out_of_range_matches_vm_diagnostic`); right-shift semantics follow the
      signed definitions: `>>` lowers to `Sar` (emitting `ashr`), while `Shr` is the logical right
      shift (emitting `lshr`; the frontend does not currently produce it, as covered by
      `test_native_shr_instruction_uses_logical_shift`); 4.4 is closed: module-level
      `Int`/`Bool`/`String` globals are supported (declaration, module-init writes, and
      function-level reads/writes follow the same type rules, with criteria
      `test_native_global_scalars_match_vm` and `test_native_project_global_mutation_matches_vm`);
      4.5 is closed: `Float` scalars are supported (four arithmetic operations/`Neg`/floor
      modulo/six comparisons/locals/parameters/returns/`Phi`, with mixed-type operations rejected
      with a location and criteria `test_native_float_arithmetic_matches_vm`,
      `test_native_float_nan_and_infinity_match_vm`, and
      `test_native_float_mixed_int_operands_are_rejected`); 4.6 is closed: `std.io.print`/`println`
      (one `Int`/`Bool`/`String` argument) and `std.string.len` (code-point count) produce
      byte-for-byte identical stdout to the VM, with criteria
      `test_native_println_stdout_matches_vm` and `test_native_string_len_matches_vm`; the same
      batch fixed C-string materialization of string constants (embedded-NUL truncation) by
      switching to raw byte arrays, with criteria `test_native_embedded_nul_stdout_matches_vm` and
      `test_native_embedded_nul_comparison_matches_vm`); 5.1 is closed (S6 phase one): non-capturing
      closures use `{fnptr, envptr}` plus a hidden env-parameter closure ABI, with `CallDyn`
      performing indirect calls, as covered by `test_native_non_capturing_closure_matches_vm`.
- [x] **S6.2a: Non-empty env generated by currying (AOT-6.1)** — `MakeClosure` copies the `env`
      operand by value into a **heap environment** (a `malloc` wrapper in the `__yx_rt_env_alloc`
      runtime), the closure frame is prefixed with `0..env.len()`, IR parameters start at
      `env.len()`, and `LoadUpvalue` reads fields using the same layout. The layout is derived from
      type facts already known for the operands at the creation site
      (`Int`/`Bool`/`Float`/`String`), and all creation sites for the same closure target must agree
      bit for bit; `StoreUpvalue`/`CloseUpvalue` are rejected with a location (curry environments
      are read-only), while spawn captures continue to use the existing rejection path (S9).
      Criteria: `test_native_curry_env_matches_vm` and
      `test_native_expression_lambda_load_upvalue_matches_vm`; backend unit criteria:
      `test_native_curry_env_layout_is_recorded`,
      `test_native_store_upvalue_is_rejected_with_position`,
      `test_native_closure_env_layout_mismatch_is_rejected`, and
      `test_native_closure_env_function_value_is_rejected`. **Environment reclamation continues in
      S3.1** (see “Closure Environment (Curry)”). Containers begin in S4.1 (`Vec`), with S4.4 adding
      `Vec`/`Tuple` equality; resources, FFI, and spawn have not begun.
- [x] **S3.1: Reference-count reclamation of closure environments** — The runtime object header
      contains the refcount/kind/size/destructor slot and provides
      `__yx_rt_retain`/`__yx_rt_release`; `__yx_rt_env_alloc` now allocates with a header and
      returns the payload pointer; on the AOT side, R1 creation adopts the reference, R2 copies
      retain it, R3 returns transfer it, and R4 `Drop(Value)` releases and takes it; `Drop(Local)`
      is not included in this slice (local-slot references only leak and are not released early);
      borrowed operands used in `Drop`/`Ret` are rejected with a location; `YX_RC_TRACE=1` is
      test-only diagnostics and produces no output when unset. Criteria:
      `test_native_curry_env_is_freed_when_closure_dies`,
      `test_native_curry_env_copy_keeps_environment_alive`,
      `test_native_curry_env_passed_as_argument_is_not_freed_by_callee`,
      `test_native_closure_phi_edge_retain_is_released_exactly_once`, and
      `test_native_rc_trace_is_silent_without_env_var`; backend unit criteria:
      `test_native_drop_of_argument_operand_is_rejected`,
      `test_native_drop_of_constant_operand_is_rejected`,
      `test_native_ret_of_borrowed_closure_argument_is_rejected`,
      `test_native_ret_of_borrowed_closure_local_is_rejected`, and
      `test_native_ret_of_owning_closure_value_is_accepted`; ledger entry: `curry-env-release`.
- [x] **S3.2: First slice of dynamic `String` ownership** — `String + String` (whose real
      concatenation path is `Instruction::Add`) emits the runtime `__yx_rt_str_concat`: every
      concatenation allocates a new object with a header. Literals in the read-only section carry
      the same 32-byte object header and use an immortal sentinel count (`retain`/`release`
      short-circuit **before any write**, so literals are never freed). Copy points retain
      individually: `Move`/`Load`/`Store`, `Phi` incoming values, `LoadUpvalue`, and `String`
      environment fields of `MakeClosure`; a borrowed operand in `Ret` is a **copy** (RFC-009's
      duplication table treats `String` as `Arc<str>`, unlike closure-value transfer/rejection);
      `Drop(Value)` releases. Other holders have separate release points: local slots (`Drop(Local)`
      in S3.3) and closure environment fields (environment destruction in S3.4). The `Drop(Global)`
      consumption path landed in S3.4, but lowering has no producer for it, so reclamation of
      `String` global slots remains unsettled (container/`Struct` global roots are reclaimed by
      S4.7's exit hook). Criteria: `test_native_string_concat_matches_vm`,
      `test_native_string_concat_of_parameters_matches_vm`,
      `test_native_string_concat_return_of_borrowed_parameter_matches_vm`,
      `test_native_string_concat_is_freed_exactly_once`, and
      `test_native_string_copy_and_borrowed_return_survive_release`;
      `test_native_string_concat_empty_operand_is_a_new_allocation` uses the expression form plus
      `YX_RC_TRACE` to pin “concatenation always allocates anew” (even an empty operand does not
      alias the operand pointer). Ledger entry: `string-ownership`.
- [x] **S3.3: Local-slot reclamation (`Drop(Local)` slot semantics)** — After #614, L3's release
      facts have converged on one source: each local slot has exactly one `Drop(Local)`, bounded by
      the variable's scope exit (a `for` iteration variable is released at the end of that
      iteration), and the same slot is never read after the drop. L4 no longer filters by “exit
      block / named / no later use in the block”: every `Drop(Local)` is a release point. The
      emitter releases slots with object headers (`String`/closure values) by “read slot value →
      `__yx_rt_release` → write zero to the slot”; scalar slots are naturally no-ops. L4 retains
      only three upstream contract assertions: do not release the frame prefix, allow only one drop
      per slot, and do not read after a drop. Criteria: integration tests
      `test_native_string_concat_local_slot_is_released_exactly_once`,
      `test_native_curry_env_local_slot_is_released_exactly_once`,
      `test_native_local_slot_released_at_scope_exit_after_all_reads`,
      `test_native_string_literal_local_slot_is_not_zeroed`, and
      `test_native_local_slot_in_loop_body_is_released_each_iteration`; seven backend unit tests
      (release every eligible slot + duplicate drop / read-then-drop / parameter-slot rejection +
      non-exit / unnamed / acceptable `Int`); ledger entry: `local-slot-release`.

  **Batch 4 prerequisites (blocking, registered 2026-11-28)**:

  - [ ] Call-site result types do not reach L3 (issue
        [#593](https://github.com/ChenXu233/YaoXiang/issues/593)) — Blocks `std`/`println` and
        string comparisons; affects downstream S3/S4/S5.
  - [ ] Closure instantiation types have not converged (issue
        [#590](https://github.com/ChenXu233/YaoXiang/issues/590)) — Blocks closure/`Fn` values;
        affects downstream S6.
  - [ ] SSA temporary-value release facts are missing (issue
        [#591](https://github.com/ChenXu233/YaoXiang/issues/591)) — Blocks ownership/`Drop`/RC,
        string ownership, and containers; affects downstream S3/S7.

- [x] **S3.4: Closure environment field reclamation and `Drop(Global)` consumption** — Owned fields
      of a closure environment are references held by the environment object: the creation point
      retains them (from S3.2 onward), and when the environment count reaches zero, the
      **environment destructor** releases each field exactly once. The emitter generates the
      destructor from the env layout, releasing `String` and, from S6.2b onward,
      `Vec`/`Dict`/`Tuple`/`Struct` handles; `Int`/`Bool`/`Float` fields do not participate in
      reference counting, and the destructor does not touch them. The destructor is registered in
      the object header through the second argument of `__yx_rt_env_alloc`. `__yx_rt_release`
      invokes it only **when the ENV count reaches zero and before poisoning and freeing**, because
      the destructor must read fields from the payload and poisoning overwrites them with `0xDD`.
      Layouts without `String` fields register a null destructor, and the runtime entry point does
      nothing for null; `__yx_rt_release(NULL)` and the null env pointer of non-capturing closures
      also do nothing. Destructors are cached by closure target, emitted only once per target, and
      given internal linkage. The creation-point retain for string fields and the retain semantics
      of `LoadUpvalue` remain unchanged (a value read out is a new holder, while the field remains
      owned by the environment).

      This slice also changes the emitter's handling of `Drop(Global)` from a silent no-op to consumption: a global slot with an object header performs “read slot value → `__yx_rt_release` → write zero to the slot,” while scalar globals are no-ops. Writing zero turns a read of a released global slot into a deterministic empty value (an empty `String`), the same form as `Drop(Local)` in S3.3.

      **Zero producer sites**: lowering does not currently produce `Drop(Global)` (S3.3's release facts cover only `Drop(Local)`), and this slice adds no producer or fabricated reachability—this consumption path is driven directly by synthetic IR criteria. **Reclamation of `String` global slots therefore remains unsupported**: the release fact for temporary values produced during module initialization is missing (issue [#591](https://github.com/ChenXu233/YaoXiang/issues/591)); owned strings created during init have retains at their write sites but no corresponding `Drop(Value)`. Merely adding `Drop(Global)` emission cannot make the global-slot path satisfy `alloc == free`. The global-slot reclamation declaration will be registered after init release facts land; this slice only declares that “the `Drop(Global)` form is consumed correctly.”

      Criteria: integration tests `test_native_string_concat_in_closure_env_is_freed_exactly_once` (alloc == free == 2, live == 0, O0/O2), `test_native_curry_env_string_field_is_released_with_environment`, `test_native_closure_env_with_two_string_fields_is_released_exactly_once`, `test_native_closure_env_scalar_fields_are_not_released` (mixed `String` and `Int`, with the destructor touching only `String` fields), `test_native_curry_env_without_string_fields_is_not_released_extra`, and `test_native_closure_env_copy_releases_fields_with_last_reference` (synthetic IR: fields are released with the final environment reference); synthetic IR criteria for `Drop(Global)`: `test_native_global_string_drop_is_released_and_zeroed` (the slot reads as an empty string after being zeroed) and `test_native_global_scalar_drop_is_no_op` (`Int`/`Bool` global drops do not modify the slot; `Float` globals are outside the global boundary but are covered by the same type decision). Ledger entry: `env-field-release`; `Drop(Global)` gets no new ledger entry because it has no producer, and registering one would overstate the implementation.

- [x] **S3.5: `Phi` single-use incoming transfer** — When the only use of a `String`-typed SSA value
      is one `Phi` incoming value, the value is defined in that predecessor block, the predecessor
      has a single successor, and the edge is unconditional (`Jmp` points to the beginning of the
      successor, or layout falls through to the next block), the emitter skips R2's edge retain and
      transfers the reference held by the value directly to the `Phi`; other incoming values retain
      the original edge-retain semantics. The facts are computed by `FunctionAnalysis.phi_transfers`
      from the real block graph and value table (whole-function use counts, defining blocks,
      block-level successors, and terminators); the emitter consumes only this fact instead of
      duplicating the guards. Before the fix, forms such as `pick(true, "a" + "b", "c" + "d")`
      produced alloc=2/free=1/live=1. Criteria
      `test_native_string_concat_phi_single_use_true_arm_is_released_exactly_once`,
      `test_native_string_concat_phi_single_use_false_arm_is_released_exactly_once`, and
      `test_native_string_concat_phi_single_use_computed_arms_is_released_exactly_once` assert
      alloc=2/free=2/live=0 under O0/O2; backend unit criteria cover positive cases (`Jmp` and
      fallthrough) and four negative cases (the value has another use, is defined outside the
      predecessor, the predecessor has multiple successors, or the incoming value is a `Closure`),
      and additionally pin that “a conditional branch target and fallthrough edge in the same block,
      leaving only one block-level successor after deduplication” must not transfer. `Closure` is
      outside this slice; the remaining phi-only boundary is described under “Coverage Boundaries.”
      Ledger entry: `string-ownership`.
- [x] **S3.6: Release the old value when reassigning an owned local** — Before writing a value with
      an object header into a local slot, the emitter first retains the new value under R2, then
      reads the old value from the slot and releases it; if the old and new values are the same
      object, the net count is zero. Slots participating in reassignment release are
      zero-initialized in the entry block, so the old value on the first write is a null pointer and
      release is a no-op. Non-frame-prefix, non-temporary owning slots
      (`String`/`Vec`/`Dict`/`Tuple`/`Struct`/`Closure`) without `Drop(Local)` facts receive one
      release at every `Ret` exit through `implicit_local_releases`. Before the fix, intermediate
      strings in `mut s = ...; s = ...` leaked one by one, and the `String` accumulator in
      `std.list.reduce` had alloc=4/free=1/live=3. Criteria:
      `test_native_reassigned_string_local_releases_previous_value`,
      `test_native_reassigned_vec_local_releases_previous_value`, and
      `test_native_std_list_string_reduce_releases_reassigned_accumulator`; ledger entry:
      `local-slot-release`.
- [x] **S4.1: First `Vec` container slice** — List-literal construction for `Vec(T)` (T =
      `Int`/`Bool`/`Float`/`String`), indexed reads/writes, `.length`, reference counting and
      aliasing, `String` element ownership, and E6003 out-of-bounds diagnostics. Type surface: the
      LLVM form of `ScalarType::Vec(element)` is a `ptr` handle (`owns_heap_object` is true, and
      ownership is Shared like `String`), usable as a parameter, return value, and `Phi` merge
      value; nested `Vec`, `Dict`/`Set`/struct elements, and closure elements are rejected with a
      location in the analysis layer. Emission surface: `AllocArray` accepts only constant lengths
      (list literals) and allocates a growable `Vec` (a state block containing
      `data`/`len`/`cap`/`elem_size` plus a zero-initialized data area with capacity for at least
      four elements); `StoreIndex` follows the write path—`idx == len` is an append (grow by at
      least 2×, increment `len`, and align with VM append semantics), while negative indices and
      `idx > len` report E6003; writes to an existing slot retain the new `String` element before
      releasing the old value; `LoadIndex` follows the read path, and `String` elements are treated
      as borrowed or owned according to whether the value table contains type evidence (see “Runtime
      ABI Contract”); `StringLength` reads the `len` field of the `Vec` state block;
      `Drop(Value/Local)`, R2 copies, and R3 returns account for the container handle (a moved local
      slot receives one release at scope exit); `phi_transfers` includes single-use `Vec` incoming
      transfers. Runtime: the object header gains a container kind, and the runtime gains
      `__yx_rt_vec_alloc`/`__yx_rt_vec_data`/`__yx_rt_vec_len`/`__yx_rt_vec_read_check`/`__yx_rt_vec_write_check`
      and a `Vec(String)` container destructor. Criteria:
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
      `test_native_std_list_push_and_append_match_vm`, `test_native_std_list_push_matches_vm`, and
      `test_native_std_list_borrowed_queries_match_vm`; backend unit criteria cover the accepted
      scalar-element set, `fn_signature`, ownership, element boundaries
      (nesting/`Dict`/`Set`/struct/closure), nonconstant lengths, the `String` form of
      `StringLength`, heterogeneous element writes, dropping borrowed index results, named-slot load
      type facts, and release facts. Ledger entry: `vec-container`. Containers cover only
      **function-local** values; `Set`/`Range`, structs as container elements, iteration/nested
      containers, and runtime-length construction remain for later slices. After monomorphic
      specialization, `std.list`'s `push`/`append`/`len`/`contains` and
      `concat`/`slice`/`reverse`/`first`/`last`/`get`/`map`/`filter` enter the supported set (with
      separate criteria for `Int` and `String` elements); `reduce` enters the supported set through
      the same specialization path (with criteria for `Int` and `String` elements); the remaining
      `std.list`/`std.dict` library functions remain rejected with a location.
- [x] **S4.2: First `Dict` container slice** — Literal construction, key-based reads/writes
      (insert/update, with last-wins duplicate keys), `contains` (key membership), `.length` (entry
      count), E6008 missing-key errors, reference counting and aliasing, and `String` key/value
      ownership for `Dict(K, V)` (K = `Int`/`Bool`/`String`, V = `Int`/`Bool`/`Float`/`String`).
      Type surface: the LLVM form of `ScalarType::Dict` is a `ptr` handle (`owns_heap_object` is
      true, and ownership is Shared like `String`/`Vec`), usable as a parameter, return value, and
      `Phi` merge value; nested `Dict`, `Set`/struct, and `Float` keys are rejected with a location
      in the analysis layer. `ContainerScalar` generalizes S4.1's `VecElement` into the “set of
      scalars allowed in container slots,” and `Dict` key/value positions share this list (the
      absence of `Float` from keys is a positional constraint, not a separate list). Emission
      surface: `NewDict` emits `__yx_rt_dict_alloc` plus one `__yx_rt_dict_insert` per pair (an
      empty dictionary performs zero inserts); `LoadIndex` looks up by key, and a missing key writes
      E6008 plus the instruction's location at runtime; `StoreIndex` inserts or updates; `Contains`
      opens only `Dict` key membership; `StringLength` reads the `Dict` entry count;
      `Drop(Value/Local)`, R2 copies, R3 returns, and single-use `Phi` transfers account for the
      container handle. Keys and values are materialized in **stack slots preallocated in the entry
      block** before calling runtime entry points (one slot each for key and value; they are not
      shared even when the types match), and indices inside loops do not use a dynamic alloca per
      iteration. `String` keys/values follow “retain new value → overwrite → release old value,” and
      the entry area releases each entry when the container destructor runs as the count reaches
      zero. Runtime: the object header gains a `Dict` kind, and the state block contains
      `data`/`len`/`cap`/`key_kind`/`value_kind`, with linear lookup/insertion/update and
      `__yx_rt_dict_get`/`__yx_rt_dict_insert`/`__yx_rt_dict_contains`/`__yx_rt_dict_len`/`__yx_rt_dict_destroy`.
      Criteria: `test_native_dict_string_key_read_update_insert_matches_vm`,
      `test_native_dict_bool_float_values_match_vm`,
      `test_native_dict_contains_true_and_false_matches_vm`,
      `test_native_dict_duplicate_key_last_wins_matches_vm`,
      `test_native_dict_missing_key_matches_vm_diagnostic`,
      `test_native_dict_alias_copy_releases_with_last_reference`,
      `test_native_dict_string_values_are_released_exactly_once`,
      `test_native_dict_phi_transfer_releases_exactly_once`; synthetic IR tests
      `test_native_dict_int_key_ir_module_matches_expected_behavior`,
      `test_native_dict_empty_literal_ir_module_length_and_membership`,
      `test_native_dict_empty_literal_missing_key_reports_e6008`,
      `test_native_dict_owned_string_key_is_released_exactly_once`,
      `test_native_dict_float_key_ir_is_rejected_with_location`,
      `test_native_dict_nested_value_is_rejected_with_location`,
      `test_native_dict_global_is_rejected_with_location`,
      `test_native_std_dict_function_is_rejected_with_location`, and
      `test_native_dict_length_field_is_frontend_rejected_like_vm`; backend unit criteria cover the
      key/value accepted sets, ownership, `fn_signature`, `Dict`
      `LoadIndex`/`StoreIndex`/`Contains`/`StringLength`, empty dictionaries and named-slot type
      facts, borrowed index results, implicit-exit releases, and location-bearing rejection of
      nested dictionaries/`Float` keys/heterogeneous key-value pairs/globals. Ledger entry:
      `dict-container`.

      **Boundaries**: At the source level, dictionary literal keys may only be string literals, and `{}` is an empty block rather than an empty dictionary (Plan B in SPEC syntax §1.6.4); neither `d.length` nor `std.dict` has an AOT producer—`Int`/`Bool` keys, empty dictionaries, entry-count reads, and ownership of owned `String` keys are driven directly by synthetic IR criteria through the emitter; `d.length` field access is rejected by the frontend with E1053 (the VM and native build produce the same diagnostic). `Set`/`Range`, iteration, and nested containers (including structs as dictionary keys/values) remain for later slices.

- [x] **S4.3: First `Tuple` container slice** — Literal construction, compile-time constant indices,
      parameters/returns/`Phi`, reference counting and aliasing, and `String` field ownership for
      `Tuple` (1–4 `Int`/`Bool`/`Float`/`String` fields). Type surface: the LLVM form of
      `ScalarType::Tuple(TupleShape)` is a `ptr` handle (`owns_heap_object` is true, with Shared
      ownership); `TupleShape` is the field shape shared by the analysis and emission layers, and
      field types are not duplicated in another list. Emission surface: `NewTuple` emits
      `__yx_rt_tuple_alloc` plus field writes (`String` fields are retained); `LoadIndex` accepts
      only compile-time constant indices and performs a typed GEP according to the shape;
      `Drop(Value/Local)`, R2/R3, and single-use `Phi` transfers account for the handle; the runtime
      object header gains a `Tuple` kind, and destruction releases `String` fields according to the
      shape before freeing. Criteria: `test_native_tuple_arities_and_alias_match_vm`,
      `test_native_tuple_string_fields_are_released_exactly_once`,
      `test_native_tuple_parameter_and_return_match_vm`,
      `test_native_tuple_nested_field_is_rejected_with_location`, and
      `test_native_tuple_global_is_rejected_with_location`; backend unit criteria cover
      shape/ownership/`fn_signature` and location-bearing rejection of nested fields and constant
      out-of-range indices. Ledger entry: `tuple-container`. Boundaries: runtime indices, nested
      tuples, and `Struct`/`Set`/`Dict` fields remain for later slices; source-level out-of-range
      indices are rejected by the frontend with E1041.
- [x] **S4.4: `Vec`/`Tuple` content equality** — `Eq`/`Ne` for same-type `Vec(T)` (T =
      `Int`/`Bool`/`Float`/`String`) and same-shape `Tuple` (1–4 fields of the same type). Type
      surface: equality is accepted only when both sides have exactly the same type (element
      types/field shapes agree bit for bit); heterogeneous combinations are rejected with a
      location; `Dict` equality is not supported (the VM reports runtime E6007 for same-type
      `Dict==Dict`), and container ordering comparisons (`<`/`<=`/`>`/`>=`) are not supported.
      Emission surface: `Vec` uses runtime `__yx_rt_vec_eq(ptr lhs, ptr rhs, i64 elem_kind)`
      (compare handles first, then lengths, then compare elements according to element kind;
      `String` is compared by content and `Float` by the VM `deep_eq` bit pattern); `Tuple` compares
      fields by shape, short-circuiting for the same handle and requiring all fields to be equal for
      different handles; `String` fields are compared by content and `Float` fields are
      `bitcast i64` and compared bitwise. Equality is read-only: no retain/release and no
      allocation. Criteria: `test_native_vec_equality_matches_vm`,
      `test_native_vec_equality_string_elements_are_released_exactly_once`,
      `test_native_tuple_equality_matches_vm`,
      `test_native_tuple_equality_string_fields_are_released_exactly_once`, and
      `test_native_dict_equality_is_rejected_with_location`; backend unit criteria cover acceptance
      of `Vec`/`Tuple` equality and location-bearing rejection of `Dict` equality. Ledger entry:
      `container-equality`. Boundaries: nested containers, iteration, `Set`/`Range`, and struct
      ordering comparisons remain for later slices.
- [x] **S4.5: `Struct` containers (S4.6 extensions: `String`, nesting, arbitrary field counts,
      generic instances, equality)** — Construction calls, data-field reads/writes,
      parameters/returns/`Phi`, handle reference counting, and aliasing for same-module `Struct`
      data fields. Fields are limited to `Int`/`Bool`/`Float`/`String` or nested `Struct`, and the
      number of data fields is no longer limited to four; zero data fields are supported by the
      empty shape (`constructor_ir` synthesizes an empty-field `CreateStruct` + `Ret`), while
      function fields remain unsupported. Type surface: the LLVM form of
      `ScalarType::Struct(StructShapeId)` is a `ptr` handle (`owns_heap_object` is true, with Shared
      ownership); `StructShapeId` points to a recursive field shape resident in the module-level
      `StructShapeTable` (`StructFieldShape::Scalar`/`Struct`). `TypeRef("Point")` in function
      signatures and generic instances `MonoType::Generic{name: "Box", args}` are resolved through
      the module type-declaration table; generic instances synthesize a shape by substituting actual
      arguments through the declared `generic_params`, and call sites register the constructor shape
      from the actual argument types. Emission surface: non-generic constructors are shared and
      synthesized by `lower::constructor`, pre-generated by the analysis layer, and emitted as
      ordinary internal functions; generic type construction is emitted directly at the call site.
      Both use `emit_struct_create`: `__yx_rt_struct_alloc(bytes, destroy)` plus field writes,
      retaining owned fields (`String`/nested `Struct`) before writing; `LoadField`/`StoreField`
      perform typed GEPs according to the shape, retaining or borrowing owned fields on reads
      according to release facts, and retaining the new value and releasing the old value on writes;
      `Eq`/`Ne` perform `deep_eq` recursively according to the shape (`String` by content, `Float`
      by the VM container bit-equality pattern, and nested `Struct` recursively). Local
      slots/returns/`Phi` account for Shared handles, and constructor returns are transfers (no
      extra retain and no implicit exit release). Criteria:
      `test_native_struct_construction_and_field_write_match_vm`,
      `test_native_struct_parameter_return_and_phi_match_vm`,
      `test_native_struct_alias_releases_with_last_reference`,
      `test_native_struct_string_field_matches_vm`,
      `test_native_struct_string_field_releases_exactly_once`,
      `test_native_struct_equality_matches_vm`, `test_native_struct_nested_field_matches_vm`,
      `test_native_struct_nested_string_releases_exactly_once`,
      `test_native_struct_many_fields_matches_vm`, `test_native_struct_generic_instance_matches_vm`,
      `test_native_empty_struct_matches_vm`, `test_native_struct_global_matches_vm`,
      `test_native_struct_global_write_replaces_root_matches_vm`, and
      `test_native_struct_as_vec_element_is_rejected_with_location`; backend unit criteria cover
      acceptance/rejection of field shapes. Ledger entry: `struct-container`. Boundaries: method
      fields (`is_method`), structs as `Vec`/`Dict`/`Tuple` elements, runtime field indexing, and
      ordering comparisons remain for later slices; closure-env captures are covered separately by
      S6.2b.
- [x] **S4.7: Module-level heap roots for containers/structs** — `Vec`/`Dict`/`Tuple`/`Struct`
      globals are heap roots for the lifetime of the program. Before init, the analysis layer
      registers global slots by declaration type and adds the declared type to temporary slots for
      `Store(Global, Local(temp))` (`global_local_hints`), allowing container/`Struct` literals to
      be typed even on untyped init temporary slots. The emitter treats a module-init global store
      as a **transfer** (no retain), while a function-level global assignment is a **copy** (release
      the old root, then retain the new value). After init, `emit_c_main` calls
      `__yx_rt_register_global` for every container/`Struct` global, and after the entry function
      returns it calls `__yx_rt_release_global_roots`; `atexit` remains an abnormal-exit fallback
      (release is idempotent). `String` globals remain borrowed views and are not registered as
      roots. Criteria: `test_native_vec_global_matches_vm`,
      `test_native_vec_global_write_replaces_root_matches_vm`, `test_native_dict_global_matches_vm`,
      `test_native_tuple_global_matches_vm`, `test_native_struct_global_matches_vm`, and
      `test_native_struct_global_write_replaces_root_matches_vm`; backend unit criteria:
      `test_native_container_global_is_accepted` and `test_native_dict_global_is_accepted`.
- [x] **S4.8: Method receivers and automatic borrowing** — Method functions
      `Point.sum`/`Point.shift` with `self: &Point`/`&mut Point` are resolved to
      `ScalarType::Struct` in the analysis layer; borrowed parameter slots in the frame prefix are
      recorded in `borrowed_frame_slots`, and SSA values read from those slots are recorded in
      `borrowed_values`: the emitter skips copy retains and `Drop` releases for them, while a return
      position adds a retain according to R3's copy semantics. Field reads and writes in method
      bodies operate directly on the shared `Struct` handle; call sites share the ABI of ordinary
      direct calls, and the caller releases the temporary handle for a temporary receiver such as
      `Point(1, 2).sum()`. Criteria:
      `test_native_struct_method_scalar_return_and_mutation_matches_vm`,
      `test_native_struct_method_temporary_receiver_matches_vm`,
      `test_native_struct_method_returns_struct_matches_vm`, and
      `test_native_struct_method_returns_owned_string_matches_vm`; ledger entry `struct-container`
      includes these four tests.
- [x] **S4.9: Generic replacement in specialized standard-library function bodies** — In addition to
      mapping `TypeVar` and declaration names, mono's `specialize_function` infers the single-letter
      placeholder left by lowering (for example, `Vec(T)` for declaration `Vec(A)`) from structural
      identity in the signature/return/locals/value table, adds the placeholder to `name_map`, and
      then recursively replaces `TypeRef`/`Generic`; `Ref` is transparent on one side during
      inference. The AOT side builds signatures and analyzes bodies only for specialized
      standard-library functions whose `generic_params` have been cleared;
      `Ref<Vec/Dict/Tuple/String>` and immutable scalar `Ref` map transparently to the same form,
      while `&mut` scalars remain rejected. Criteria:
      `test_specialize_infers_body_placeholder_from_signature`,
      `test_native_std_list_push_and_append_match_vm`, and
      `test_native_std_list_borrowed_queries_match_vm`; ledger entry `vec-container` includes the
      latter two.
- [x] **S4.10: Lowering-side local type facts** — The type fact for a `let` binding is written to
      `LocalSlot.ty` from the declaration annotation or `expr_value_type`; an explicitly unknown
      type is not written, while generic parameters such as `Vec(A)` are retained for
      monomorphization to replace by declaration name. When `AllocArray` has no write type for a
      named slot, AOT falls back to `LocalSlot.ty`, allowing the bodies of generic `std.list`
      functions (for example, `seed: Vec(A) = []`) to acquire `Vec(Int)` evidence after
      specialization. Criterion: `test_native_std_list_container_ops_match_vm`
      (concat/slice/reverse/first).

### Platform Acceptance

- [ ] **Linux ELF (`x86_64-unknown-linux-gnu`)** — The prototype can produce ELF output
      (`TARGET_TRIPLE` in `src/backends/llvm/mod.rs`); formal support has not been released, and
      release thresholds have not been reconciled item by item against RFC-018.
- [ ] **Windows x64 MSVC COFF (`x86_64-pc-windows-msvc`)** — The host prototype works: the same
      `--features llvm`/`--emit exe` path produces COFF according to `TARGET_TRIPLE`, and `clang-cl`
      compiles and links a minimal C runtime; all 200 `native_aot` criteria pass on Windows. The
      `windows-aot` CI job covers Windows builds, `native_aot`, and `backends::llvm` unit tests;
      release acceptance has not been performed.
- [ ] **macOS Mach-O (`x86_64-apple-darwin` and `aarch64-apple-darwin`)** — The arm64 host target
      configuration was ported according to dev's `19c308a79`
      (`aarch64-apple-darwin`/`apple-m1`/`Target::initialize_aarch64`/`target-aarch64`); it has not
      yet been retested on real hardware, and x86_64 and formal acceptance remain incomplete.

### Prerequisites

- [x] **IR value contract (the shared IR's SSA producer)** (`b503138b`, `ba482c8d`, `bdda6d53`,
      `aeb4cbea`) — The producer now constructs SSA: it inserts `Phi` at the beginning of merge
      blocks according to dominance frontiers, renames according to dominance, and records the real
      defining block in `ValueInfo.defining_block`; `verify_ssa` covers uniqueness of
      `Operand::Value` definitions, dominance of definitions over uses, consistency of
      `defining_block`, and `Phi` input types; the gate `scripts/ci/check-ir-verifier.sh` runs
      `verify_loose`, `verify_ssa` over production corpus, and negative self-tests.
- [x] **SSA form synchronization** (`151eaf3f`) — The IR value forms have converged (`Operand`
      variants were reduced and `Instruction::Phi` introduced): `Operand` in `src/middle/ir/ir.rs`
      has only Const, Value, Local, Arg, and Global; `src/backends/llvm/analysis.rs` and
      `src/backends/llvm/codegen.rs` no longer reference `Operand::Temp`, and the AOT entry point
      calls `verify_ssa`. Batch 3's prerequisite has been verified on the Linux + LLVM 23.1.8 path.
- [x] **Linux + LLVM 23.1 validation path** (`c7dcf603`, `abeaca98`) — Landed with Batch 1: CI pins
      the LLVM 23.1 toolchain, isolates the no-LLVM path, and provides the batch tree's
      `--features llvm` switch.

## Where It Fits

The following table records facts to recheck when work starts. Source links are fixed to the same
[Git revision](https://github.com/ChenXu233/YaoXiang/commit/e64139dc3d10fb6e376ac6980a04a2ef2e296432),
not to a requirement for future directory layout.

| Existing boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Constraint on construction                                                                                                                                                                                                                                                                                                                                                                              |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [Driver stage table](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/driver/program.rs): single-file programs are monomorphized after IR generation; multi-file programs first merge IR and then process whole-program instantiation requests.                                                                                                                                                                                                                                                                                                                          | Take the final `ModuleIR` after compilation succeeds and obligations are settled. Projects use the existing multi-file orchestration and do not introduce a separate parsing or type-checking pipeline. LLVM is not invoked when the frontend fails.                                                                                                                                                    |
| The default output of the [build command](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/main.rs) is `.42`; the [bytecode generator](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/passes/codegen/mod.rs) consumes module IR; [`Executor`](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/mod.rs) consumes and executes bytecode.                                                                                                                                   | Split bytecode and LLVM at the same module IR. LLVM does not infer types from `.42` and does not implement a bytecode-execution interface.                                                                                                                                                                                                                                                              |
| [Slot generation](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir_gen.rs) uses `Int(64)` to fill temporary slots; the [IR verifier](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/verify.rs) interprets current jumps by flattened instruction index. The [modulo snapshot](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/tests/snapshots/tests/yaoxiang/01-syntax/basics/modulo_math.snap) loads a string and then an integer into the same slot. | Slot numbers are not single-assignment values, and slot type is not type proof. Passing `verify_loose` does not mean arbitrary functions can be translated. The existing [snapshot normalizer](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/normalize.rs) is used only for printing and is not a compilation pass that removes stack instructions. |
| [Module IR](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir.rs) already carries initialization sequences, the entry point, source files, FFI bindings, release instructions, and the spawn execution plan; the [runtime interface](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/runtime/facade.rs) uses Rust task closures.                                                                                                                                                                            | Shared semantics remain determined by the original module. The native backend is responsible only for representation, calling conventions, and emission; neither Rust closures nor the VM's `RuntimeValue` is a native binary interface (ABI).                                                                                                                                                          |

It is recommended to select the artifact in the L1 orchestration layer and manage Inkwell, LLVM
modules, optimization, and object files within L4's `backends::llvm`. L2/L3 do not introduce LLVM
types, and L4 does not query the AST or type checker. Do not invent a generic backend trait
prematurely. The first batch does not include JIT, cross-platform cross-compilation, changing the
default artifact of plain `build`, or performance promises.

## What to Confirm Before Starting

| Decision point               | Recommended approach and cost                                                                                                                                                                                                                                                                                                        | Alternative approach and boundaries                                                                                                                                                                                                                                 |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Toolchain and first platform | Follow RFC-018 by adopting Inkwell and initially selecting `x86_64-unknown-linux-gnu`. Enable the optional Cargo feature only on native hosts; pin and verify a compatible combination of Inkwell, its LLVM bindings, and the system LLVM. Existing Linux CI can be reused, but it does not justify claiming support for other ABIs. | Developing multiple targets simultaneously can expose platform differences earlier, but the first error is hard to attribute to language translation, the runtime, or the platform ABI. Accept each target separately afterward.                                    |
| Relationship to shared IR    | Validate the toolchain on a decidable subset first, and defer formal control-flow translation until shared types and SSA are available. The cost is that the prototype explicitly rejects some legal programs.                                                                                                                       | Waiting for the entire shared IR refactor avoids temporary adaptation, but postpones linking and release risk until coverage expands. Do not restore a separate implementation of types and SSA inside the LLVM backend: that would create a second semantic model. |

Subsequent batches continue to be registered and accepted according to their dependencies. The
native AOT-0/AOT-1 subset must not be treated as the full RFC capability set.

### Build Artifact Contract

RFC-018 Appendix B registers the terminal state of the build artifacts. `--emit exe` enters the
prototype's native path, `--emit bytecode` explicitly produces `.42`, and plain `build` continues to
default to `.42` until release thresholds are met. `--backend llvm` is not used as a long-term user
interface.

| Command form                         | Behavior after the default switch                                                                   |
| ------------------------------------ | --------------------------------------------------------------------------------------------------- |
| `yx build demo.yx`                   | Generates a host-native executable; without `-o`, uses an artifact with the same name as the input. |
| `yx build demo.yx --emit exe`        | Explicitly generates a host-native executable.                                                      |
| `yx build demo.yx --emit bytecode`   | Generates `.42`; without `-o`, replaces the input extension with `.42`.                             |
| `yx run demo.yx` or `yx run demo.42` | Preserves existing VM behavior; bytecode continues to be recognized by content magic number.        |

The native path's `--opt-level` currently accepts only `O0` and `O2`: the default `O0` preserves
existing behavior, while `O2` runs LLVM `default<O2>`. This option applies only to `--emit exe`;
combining it with `--emit bytecode` produces an explicit error rather than silently ignoring it.
`O1`/`O3`/`Auto` belong to the complete optimization-level system in
[RFC-031](../../rfc/draft/031-optimization-levels.md), are not yet implemented, and are not accepted
by the CLI.

Migration has two steps:

1. The first batch implements `--emit exe` and `--emit bytecode`, while plain `build` temporarily
   keeps `.42` as the default. Repository tests, benchmarks, and documentation that need bytecode
   switch to explicit `--emit bytecode`; VM and AOT benchmarks use separate artifact declarations
   and data sequences.
2. After the native backend meets the release thresholds for its target platform, plain `build`
   defaults to `exe`. An engine without LLVM reports an explicit error when it receives a native
   build request and does not fall back to bytecode. After the default switch, old commands that
   omit `--emit` and use a `.42` suffix with `-o` report an error asking the user to add
   `--emit bytecode`; they do not create a native file named `.42`.

The default artifact and the engine's default Cargo feature are accepted separately. After the
default switch, official release engines must provide LLVM; development builds without LLVM may
continue using the VM and explicit bytecode builds.

### Pre-Implementation Review

Run the following read-only commands from the repository root. The first two locate the real
compilation split point and IR-verifier entry point; the latter two check the build arguments and
test budget supported by the batch tool. If the stage table or verifier contract has changed, update
the task prerequisites first rather than copying this page's baseline revision.

    git grep -n -e 'const SINGLE_FILE_STAGES' -e 'const MULTI_FILE_STAGES' -- src/driver/program.rs
    git grep -n -e 'pub fn verify_loose' -e 'pub fn verify_ssa' -- src/middle/ir/verify.rs
    python scripts/dev/scratch.py build --help
    python scripts/dev/testsuite.py plan

## Productionization Path: Close the Value Contract First, Then Deliver Batches

Productionization means that, on the declared supported set, native artifacts and the VM have
equivalent observable behavior (values, diagnostic codes/files/lines, ordering, and resource
lifetimes); builds are reproducible on declared targets; and unsupported forms are explicitly
rejected without producing artifacts. Acceptance is governed by contracts and gates, not by whether
“a batch can run.”

Productionization depends on four invariants:

- **Sufficient representation**: The IR can express the constructs accepted by the frontend.
- **Deterministic semantics**: Each operand's definition point, type, and storage location are
  uniquely determined by the contract; consumers do not infer them independently.
- **Faithful execution**: Native artifacts and the VM are observably equivalent on the supported
  set.
- **Verifiable evidence**: Every layer boundary has executable criteria, and production claims
  include red/green evidence and a supported-set ledger.

The value contract in the second invariant has closed on the producer side (`b503138b`, `ba482c8d`,
`bdda6d53`, `aeb4cbea`; see Stage 0 under “Phases and Dependencies”): the producer inserts `Phi` at
the beginning of merge blocks according to dominance frontiers and renames according to dominance,
and `ValueInfo.defining_block` records the real defining block; `verify_ssa`'s definition-uniqueness
criterion is attached to `Operand::Value` and also covers dominance of definitions over uses,
consistency of `defining_block`, and `Phi` input types; the gate `scripts/ci/check-ir-verifier.sh`
runs `verify_loose`, `verify_ssa` over production corpus, and negative self-tests.

Three gaps remain, each pointing to a later stage:

- **Incomplete type coverage on the lowering side**: 2,403 of 9,586 values in the production corpus
  have explicitly unknown types (25.1%, recorded in `b503138b`), concentrated in calls, fields,
  indices, and container-construction forms; completing type evidence belongs to Stage 1.
- **Undefined values can only be materialized as an explicitly unknown `Load Void`**: for both
  functions with zero definitions and some undefined predecessors, the producer materializes a
  `Load Void` at the entry point (with explicitly unknown type); this is semantically equivalent but
  lacks type evidence and belongs to Stage 1.
- **`translator` has no `Const` source**: `OperandResolver::to_reg` accepts only slot-like operands
  (`Local`/`Arg`/`Value`), so a `Move` source cannot be `Operand::Const`; the producer therefore
  does not inline constants into SSA values—constants remain in IR as `Operand::Const`, and the
  native backend consumes that variant separately; evidence for native constant consumption belongs
  to Stage 1. AOT must not reconstruct SSA or types in L4 (see “What to Confirm Before Starting”),
  so these gaps are addressed in their respective layers rather than by creating a separate semantic
  model in the native backend.

### Phases and Dependencies

| Phase                                                                         | Content                                                                                                       | Entry conditions                              | Release evidence                                                                                                                                                                 |
| ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- | --------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0 Value contract (**closed**: `b503138b`, `ba482c8d`, `bdda6d53`, `aeb4cbea`) | SSA construction, verifier completion, baseline regeneration (see the next section)                           | Completion of the shared IR's SSA-form switch | `verify_ssa` passes over the entire production corpus; snapshots and corpus baselines change in the same commit and receive manual review; VM and `.42` behavior changes by zero |
| 1 AOT core                                                                    | Value/type evidence, CFG and `Phi` mapping, multiple files and entry identity, equivalence ledger (Batch 3)   | Stage 0                                       | VM and native O0/O2 produce the same results on the supported set; rejection boundaries are verifiable                                                                           |
| 2 Runtime                                                                     | Values/containers/closures/resources, checked arithmetic and assertions, FFI, spawn (Batch 4)                 | Stage 1                                       | Corresponding corpus and error codes are equivalent                                                                                                                              |
| 3 Targets and linking                                                         | Linux ELF, Windows x64 MSVC COFF, macOS (see “Release and Rollback”)                                          | Stage 2                                       | Every target is compiled, linked, and run on real hardware; artifacts do not depend on LLVM or the VM                                                                            |
| 4 Evidence and release                                                        | Supported-set ledger, controlled mutation, reconciliation against RFC-018 Appendix B, default artifact switch | Stage 3                                       | Claims match the ledger; no scale or performance claims are made without measurements                                                                                            |

Stage 0 has landed. From Batch 3.5 onward, AOT consumes production `Phi` and `Local` merges (commits
`17882acb` and `5e26ea2b`) and no longer rejects programs requiring merged values. Stage 1 and Batch
4's supported set and rejection boundaries are registered in the next section; every newly
compilable form must provide both a positive case and a location-bearing rejection criterion.

### Supported Set and Rejection Boundaries (Equivalence Ledger)

Stage 1 and Batch 4 (4.1, 4.2) register compilable forms in the same executable ledger; forms
outside the supported set must be explicitly rejected with a source location, and silent fallback is
forbidden. Criteria are split between integration tests in `tests/integration/native_aot.rs` and
backend unit tests in `src/backends/llvm/tests/analysis.rs`. This section lists each boundary; the
minimum delivery boundary of the equivalence ledger appears in the ledger table at the end.

**Supported set**:

- Single-file scripts or multi-file projects; `Int`, `Bool`, `Float`, `String`, `Void` scalars, and
  direct calls.
- Module-level globals (Batch 4.4/S4.7): `Int`/`Bool`/`String` and `Vec`/`Dict`/`Tuple`/`Struct`
  handle globals are materialized by type in the entry block (`String` remains a `{ptr, len}`
  borrowed view with no allocator; container/`Struct` globals are `ptr` slots), module init writes
  them in IR order, and functions can read and write them across functions and compilation units;
  initialization order matches the VM (a later global's initialization can read an earlier global's
  value). Container/`Struct` globals are **heap roots for the lifetime of the program**: module-init
  stores are transfers, function-level global assignments are copies (the old root is released at
  the store site and the new root is held by the slot), and the roots are released once before
  `main` returns and once by the `atexit` fallback (idempotently). Module-init temporary registers
  are allocated by `next_temp_reg`, reused across statements, and have no declared type: for
  straight-line init, the emitter allocates storage **for each write** (`temp_locals`), while named
  slots still enforce “one type per slot”; init containing control flow retains the existing
  rejection when the type changes and does not guess a type based on one path. Criteria:
  `test_native_global_scalars_match_vm`, `test_native_global_writes_from_function_match_vm`,
  `test_native_project_global_mutation_matches_vm`, `test_native_vec_global_matches_vm`,
  `test_native_vec_global_write_replaces_root_matches_vm`, `test_native_dict_global_matches_vm`,
  `test_native_tuple_global_matches_vm`, `test_native_struct_global_matches_vm`, and
  `test_native_struct_global_write_replaces_root_matches_vm`.
- Method receivers and automatic borrowing (S4.8): method functions such as
  `Point.sum`/`Point.shift` declare the receiver as `self: &Point`/`&mut Point`; the analysis layer
  transparently resolves `Ref<TypeRef("Point")>` in the signature to `ScalarType::Struct`,
  consistent with the LLVM form of a `Struct` handle. Reading `self` from the frame prefix in a
  method body is a **borrow**: the read SSA value is not retained, and if it is returned, `Ret`
  copies it once under R3; `LoadField`/`StoreField` operate directly on the shared `Struct` handle.
  Call sites `p.sum()`/`p.shift(...)`/`Point(1, 2).sum()` share the call ABI with ordinary direct
  calls; `&mut` methods mutate fields in place, and callers observe the new value after the method
  returns. Non-struct borrows such as `Ref<Int>` remain rejected by the analysis layer. Criteria:
  `test_native_struct_method_scalar_return_and_mutation_matches_vm`,
  `test_native_struct_method_temporary_receiver_matches_vm`,
  `test_native_struct_method_returns_struct_matches_vm`, and
  `test_native_struct_method_returns_owned_string_matches_vm`.
- `String` equality and ordering (Batch 4.1): `Eq`/`Ne`/`Lt`/`Le`/`Gt`/`Ge` accept two sides that
  are both `String`, using lexicographic order over UTF-8 bytes (identical to code-point order for
  valid UTF-8); content equality is not pointer equality; the runtime entry points and value shapes
  are described in “Runtime ABI Contract (First Version).” Criteria:
  `test_native_string_equality_matches_vm`, `test_native_string_ordering_matches_vm`, and
  `test_native_string_compare_through_return_matches_vm`; synthetic IR merge criterion:
  `test_native_string_phi_merge_compares_by_content`; backend unit criteria:
  `test_native_string_equality_comparison_is_accepted` and
  `test_native_string_ordering_comparison_is_accepted`.
- Dynamic `String` ownership (S3.2): `String + String` creates a **new string** (the VM's
  `exec_binary_op` `(String, String)` branch first copies the left side and then pushes the right),
  and AOT emits runtime `__yx_rt_str_concat`; literals and owned strings both carry an object header
  (see “String Layout”), copy points retain, and `Drop(Value)` releases. Reclamation boundaries: the
  value path releases exactly once; after #614, local slots with object headers release once at
  scope exit through `Drop(Local)` (S3.3), while scalar slots are no-ops; closure environment fields
  release once through the environment destructor when the environment count reaches zero (S3.4);
  `Drop(Global)` releases and zeroes global slots with object headers (S3.4), but lowering has no
  producer for this form, so reclamation of `String` global slots **remains unsupported**
  (container/`Struct` global roots are covered by S4.7; see the release facts under “Heap Object
  Header and Reference Counting”). Criteria:
  `test_native_string_concat_local_slot_is_released_exactly_once` and
  `test_native_string_concat_in_closure_env_is_freed_exactly_once`.
- Local-slot release (S3.3/#614): the sole fact for `Drop(Local)` is guaranteed by L3 (exactly one
  per slot, at scope exit, with no later reads); for each drop involving a slot with an object
  header, L4 performs “read slot value → `__yx_rt_release` → write zero,” while scalar slots are
  no-ops. L4's local assertions: do not release the frame prefix, reject duplicate drops for one
  slot, and reject reads after a drop. Coverage: straight-line/curry/loop bodies/scope exits;
  boundaries: parameter slots, duplicate drops, and reads after a drop are rejected; module-level
  global slots (`Drop(Global)` consumption is covered by S3.4) and env fields (S3.4 reclaims them
  through environment destruction) are outside this release fact. Criteria:
  `test_native_string_concat_local_slot_is_released_exactly_once`,
  `test_native_curry_env_local_slot_is_released_exactly_once`,
  `test_native_local_slot_released_at_scope_exit_after_all_reads`, and
  `test_native_local_slot_in_loop_body_is_released_each_iteration`; backend unit criteria:
  `test_native_double_local_drop_is_rejected`, `test_native_parameter_slot_drop_is_rejected`, and
  `test_native_drop_then_local_read_is_rejected`.
- `Int` bitwise operations and checked shifts (Batch 4.2): `And`/`Or`/`Xor` accept two `Int`
  operands and process them bitwise in two's complement without range checks; `Shl`/`Shr`/`Sar`
  accept two `Int` operands, truncate the shift amount to `u32` first (matching the VM's
  `b as u32`), emit a shift instruction only for values below 64, and route out-of-range shifts to a
  runtime failure block with a location (E6007, with the same code and location as the VM); value
  overflow is not an error (bits are shifted out). The three variants map according to semantics:
  `Shl` emits `shl`, `Sar` emits `ashr` (signed `>>`; the frontend lowers `>>` to `Sar`), and `Shr`
  emits `lshr` (logical right shift; the frontend does not currently produce it). Criteria:
  `test_native_int_bitwise_matches_vm`, `test_native_shift_left_matches_vm`,
  `test_native_shift_right_matches_vm`, `test_native_shift_out_of_range_matches_vm_diagnostic`, and
  `test_native_shift_amount_truncates_like_vm`; synthetic IR tests
  `test_native_sar_instruction_uses_arithmetic_shift` and
  `test_native_shr_instruction_uses_logical_shift`, each under O0 and O2; backend unit criteria:
  `test_native_int_bitwise_operands_are_accepted`, `test_native_shift_operands_are_accepted`, and
  `test_native_shift_mixed_operand_is_rejected_with_location`.
- `Float` scalars (Batch 4.5): `Add`/`Sub`/`Mul`/`Div` accept two `Float` operands and emit
  `fadd`/`fsub`/`fmul`/`fdiv` directly; `Neg` emits `fneg`; `%` is **floor modulo** (the result
  follows the divisor's sign), implemented through runtime entry point `__yx_rt_floor_mod_f64`
  rather than LLVM `frem`'s truncating semantics (`-7.5 % 2.0` is `0.5`, while `frem` would produce
  `-1.5`); the six comparisons align with the VM using IEEE/Rust semantics: `Eq`/`Lt`/`Le`/`Gt`/`Ge`
  use ordered predicates, while `Ne` must use **unordered** `UNE` (`NaN != NaN` is true, whereas
  ordered `ONE` would evaluate to false); `Float` locals, parameters, returns, and `Phi` merges are
  in the supported set. Criteria: `test_native_float_arithmetic_matches_vm` and
  `test_native_float_nan_and_infinity_match_vm`; mixed `Int`×`Float` is covered by the rejection
  boundary.
- Console output and string length (Batch 4.6): `std.io.print`/`std.io.println` accept **one or
  more** arguments, each limited to `Int`/`Bool`/`String`; `std.string.len` accepts `String` and
  returns `Int`. Argument and return types are checked entirely against IR facts (the value table's
  `ValueInfo.ty`). Display behavior is byte-for-byte identical to the VM's
  `format_value_with_prefix` (`src/std/io.rs`): decimal `Int`, `true`/`false` for `Bool`, and raw
  UTF-8 bytes for `String` (using explicit length, not NUL termination); only one space appears
  between arguments, and `println` appends one `\n` after the final argument; `Float` arguments fall
  under the rejection boundary. `std.string.len` uses the **code-point count** semantics of
  `native_len` in `src/std/string.rs` (#385 D1/D2), not the UTF-8 byte count. Criteria:
  `test_native_println_stdout_matches_vm`, `test_native_multi_argument_print_matches_vm` (stdout
  compared byte for byte among VM and O0/O2), and `test_native_string_len_matches_vm`.
- `std.fs.walk` (Batch 4.6 extension): depth-first traversal in layer-sorted order, returning a
  `Vec(String)` containing the directory entry itself and all descendants; criterion:
  `test_native_fs_walk_matches_vm`.
- `std.fs.read_dir` (Batch 4.6 extension): returns a `Vec(String)` sorted by byte-order name,
  excluding `.`/`..`; each name is an independent owned string; criterion:
  `test_native_fs_read_dir_matches_vm`.
- `std.fs` directory/entry operations (Batch 4.6 extension): `mkdir`/`mkdir_all`/`rmdir`/`remove`
  and `copy`/`rename`; success returns `Bool`, while failure emits E6007 and exits 1. Criterion:
  `test_native_fs_dir_and_entry_ops_match_vm` (mkdir_all removes levels one by one; ordinary file
  write/copy/rename/read/remove).
- `std.fs` path components (Batch 4.6 extension):
  `path_join`/`path_basename`/`path_dirname`/`path_extension`; uses Linux `/` separators and matches
  Rust `Path` for common successful paths, returning newly allocated owned strings. Criterion:
  `test_native_fs_path_ops_match_vm`.
- Whole-file `std.fs` reads/writes (Batch 4.6 extension): `read_file`/`write_file`/`append_file` and
  `exists`/`is_file`/`is_dir`; paths and contents are passed as `{ptr, len}`, and the runtime copies
  them into NUL-terminated paths before using C file APIs; errors emit E6007 and exit 1. Criterion:
  `test_native_fs_file_io_matches_vm` (write/append/read, exists/is_file/is_dir, and stdout
  identical to VM/O0/O2).
- `std.fs` temporary directories/files (Batch 4.6 extension): `temp_dir`/`mkdtemp`/`tmpfile`; paths
  are formed from `$TMPDIR` or `/tmp` plus a prefix and a `mkdtemp`/`mkstemp` random suffix, and are
  not automatically reclaimed. Criterion: `test_native_fs_temp_apis_match_vm`.
- Scalar branch of `std.convert.to_string` (Batch 4.6 extension): `Int`/`Bool`/`String` use decimal,
  `true`/`false`, and copying respectively; `Float` and container formatting remain unsupported.
  Criterion: `test_native_convert_to_string_scalars_match_vm`.
- `std.io.read_line` (Batch 4.6 extension): `() -> String`, reads one line and removes the trailing
  `\n`/`\r\n`; EOF returns an empty string; returns a newly allocated owned string, including an
  independent empty object when no content is read. Criterion: `test_native_read_line_matches_vm`
  (stdin by line, CRLF, EOF, and RC balance).
- `std.math` scalars (Batch 4.6 extension): integer `abs`/`max`/`min` and floating-point
  `fabs`/`fmax`/`fmin`/`sqrt`/`floor`/`ceil`/`round`/`pow`/`sin`/`cos`/`tan` enter the builtin
  allowlist, and constants `PI`/`E`/`TAU` are emitted directly as LLVM `f64` constants; integer
  `clamp` with `min > max` uses runtime E6007 plus the call-site location. Floating-point entry
  points call libm directly (the link already includes `-lm`), and NaN/signed-zero semantics match
  Rust's `f64` counterparts. Criteria: `test_native_math_scalar_builtins_match_vm` and
  `test_native_math_clamp_matches_vm`.
- String predicates (Batch 4.6 extension): `std.string.contains`, `std.string.starts_with`, and
  `std.string.ends_with` accept two `String` values and return `Bool`; `std.string.is_empty` accepts
  one `String` and returns `Bool`; an empty needle/prefix/suffix is always true; `contains` scans
  substrings using explicit byte length, and UTF-8 multibyte content is matched bytewise. See
  “Runtime ABI Contract” for runtime entry points; criteria:
  `test_native_string_predicates_match_vm` (literals and empty arguments) and
  `test_native_string_predicates_owned_match_vm` (owned concatenation result, RC balance).
- String queries (Batch 4.6 extension): `std.string.concat` accepts two `String` values and returns
  a newly allocated owned string (sharing `__yx_rt_str_concat` with `String + String`);
  `std.string.index_of` returns the first occurrence's **code-point index** (-1 if absent, 0 for an
  empty needle); `std.string.char_code` returns the scalar value of the `i`th code point (-1 for
  out-of-range or invalid); `std.string.repeat` repeats the input the requested number of times and
  returns a newly allocated owned string; `std.string.substring` slices the **code-point** interval
  `[start, end)` (a negative start yields empty, a negative end uses the total code-point count, and
  start > end yields empty), also returning a newly allocated owned string;
  `std.string.split`/`std.string.chars` return newly allocated `Vec(String)` values (an empty
  separator splits by code point, while a nonempty separator preserves empty segments);
  `std.string.replace` replaces every non-overlapping occurrence (an empty old string returns a
  newly allocated owned copy of the original); `std.string.trim` removes leading and trailing
  Unicode White_Space (matching Rust `str::trim`). See “Runtime ABI Contract” for runtime entry
  points; criteria: `test_native_string_query_builtins_match_vm`,
  `test_native_string_repeat_and_substring_match_vm`, `test_native_string_split_and_chars_match_vm`,
  `test_native_string_replace_matches_vm`, and `test_native_string_trim_matches_vm` (UTF-8, empty
  arguments, out-of-range values, empty segments, and RC balance).
- Specialized standard-library functions (S4.9): monomorphizer-generated `std.xxx(t)` functions
  whose `generic_params` have been cleared and whose signatures and bodies fall within the supported
  set are analyzed and emitted as ordinary functions; unspecialized generic standard-library
  functions remain unsupported and are rejected with a location at the call site.
  `Ref<Vec/Dict/Tuple/String>` and immutable scalar `Ref` in actual arguments map transparently to
  the same form (borrowed frame slots are accounted for under S4.8), while `&mut` scalars remain
  rejected. `std.list`'s `push`/`append`/`len`/`contains` enter the supported set through this path.
- Non-capturing closures (Batch 5.1, S6 phase one): `MakeClosure` (with empty `env`) plus `CallDyn`
  indirect calls. The value shape is `{ fnptr, envptr }` (the `envptr` is null for a non-capturing
  closure), and the closure function's ABI has one additional hidden `env` pointer in the **first**
  position; a non-capturing function body does not read it. Target functions are identified by
  “being referenced by `MakeClosure`” (not by a name prefix); signatures come from
  `FunctionIR.params`/`return_type`, while call-site argument and return types come from
  `ValueInfo.ty`'s `MonoType::Fn`. Coverage: a closure as an argument, nested calls such as
  `h(h(x))`, all four `Int`/`Bool`/`String`/`Void` signatures, and a closure result sent to stdout.
  Criterion: `test_native_non_capturing_closure_matches_vm`; backend unit rejection criterion:
  `test_native_native_function_value_is_rejected`.
- Non-empty env generated by currying (S6.2a/S6.2b): the wrapper layer copies the `MakeClosure`
  `env` operand by value into a heap environment; the closure frame's prefix `0..env.len()` is
  populated from the env, and IR parameters occupy `env.len()..` (the same layout as
  `FnView::env_len` in `src/middle/ir/verify.rs`, and consistent with the VM's
  `final_args = env + args` and `Frame::with_args`). The layout is taken bit for bit from type facts
  already known for operands at the creation site—the value table's `ValueInfo.ty`, typed slots, or
  constants—accepting `Int`/`Bool`/`Float`/`String` (`String` fields are `{ ptr, len }`) and
  `Vec`/`Dict`/`Tuple`/`Struct` handles (S6.2b, with Shared-ownership retain/release); all creation
  sites for the same closure target must agree bit for bit, and an unavailable fact, a `Closure`
  value, or another form is rejected with a location rather than guessed. Coverage:
  `f(10)(10) == 20`, three-level currying and partial application, a curried value as an argument,
  four scalar env field types, container/struct captures, two curried instances not sharing state,
  and byte-for-byte identical stdout. Criterion: `test_native_curry_env_matches_vm`;
  container/struct capture criteria: `test_native_vec_closure_env_matches_vm`,
  `test_native_dict_closure_env_matches_vm`, `test_native_tuple_closure_env_matches_vm`, and
  `test_native_struct_closure_env_matches_vm`; the same `LoadUpvalue` path for an
  expression-position lambda is pinned by `test_native_expression_lambda_load_upvalue_matches_vm`;
  backend unit criteria: `test_native_curry_env_layout_is_recorded`,
  `test_native_closure_env_vec_field_is_accepted`, `test_native_dict_closure_env_is_accepted`,
  `test_native_store_upvalue_is_rejected_with_position`,
  `test_native_load_upvalue_outside_env_is_rejected`,
  `test_native_closure_env_layout_mismatch_is_rejected`, and
  `test_native_closure_env_function_value_is_rejected`.
- Closure environment reclamation (S3.1/S3.4): a curry-generated heap environment is a
  reference-counted object with an object header—the creation point adopts one reference, copy
  points retain, `Drop(Value)` releases, and the runtime frees the object when the count reaches
  zero; a local slot's `Drop(Local)` releases exactly once at scope exit under #614's unique fact
  (S3.3); owned fields held by the environment (`String`/`Vec`/`Dict`/`Tuple`/`Struct`) release
  exactly once through the environment destructor when the count reaches zero (S3.4/S6.2b; see
  “Closure Environment (Curry)”). Coverage: direct call chains such as `add(10)(10)`, a curried
  value as an argument (the callee borrows and the caller releases), releasing the source before
  using a copy after `Move`, named-slot reclamation, and `String` fields reclaimed with the
  environment (including two fields and a copy whose final reference is the last one); criteria:
  `test_native_curry_env_is_freed_when_closure_dies`,
  `test_native_curry_env_copy_keeps_environment_alive`,
  `test_native_curry_env_passed_as_argument_is_not_freed_by_callee`,
  `test_native_curry_env_local_slot_is_released_exactly_once`,
  `test_native_curry_env_string_field_is_released_with_environment`,
  `test_native_closure_env_with_two_string_fields_is_released_exactly_once`,
  `test_native_curry_env_without_string_fields_is_not_released_extra`, and
  `test_native_closure_env_copy_releases_fields_with_last_reference`; boundary probe
  `test_native_local_slot_in_loop_body_is_released_each_iteration`; silent-diagnostics criterion
  `test_native_rc_trace_is_silent_without_env_var`.
- `Vec` containers (S4.1): `Vec(T)` (T = `Int`/`Bool`/`Float`/`String`) supports list-literal
  construction (the length must be constant), indexed reads/writes (`xs[i]`/`xs[i] = v`), `.length`
  (element count), and **growable append** (writing `idx == len`). The value shape is a pointer
  handle to a container state block (LLVM `ptr`, with state block `data`/`len`/`cap`/`elem_size`):
  copies share the state block, and in-place writes and appends are visible through aliases; copies
  retain, `Drop(Value)`/`Drop(Local)` release, and the container destructor releases elements
  individually when the count reaches zero; a borrowed `Ret` is a copy, while an owned `Ret` is a
  transfer. `Vec` is usable as a parameter, return value, and `Phi` merge value; `Bool`/`Float`
  elements use the same path as scalars. When an index result is **explicitly unknown** in the value
  table (lowering's forward type inference does not cover index forms), the element type is
  determined by the instruction form (`Vec(T)`'s T), and `String` elements are read only as
  **borrowed**—the IR has no `Drop(Value)` release fact for the value; when it occurs in a transfer
  position such as `Ret` or a single-use `Phi` incoming value, it still acquires its own reference.
  Criteria: `test_native_vec_int_literal_index_and_length_matches_vm`,
  `test_native_vec_bool_float_literal_matches_vm`,
  `test_native_vec_alias_copy_releases_with_last_reference`,
  `test_native_vec_string_elements_are_released_exactly_once`,
  `test_native_vec_borrowed_element_read_is_not_leaked`,
  `test_native_vec_string_element_returned_is_owned_exactly_once`,
  `test_native_vec_phi_single_use_transfer_releases_exactly_once`, and
  `test_native_vec_index_out_of_bounds_matches_vm_diagnostic`.
- `Dict` containers (S4.2): `Dict(K, V)` (K = `Int`/`Bool`/`String`, V =
  `Int`/`Bool`/`Float`/`String`) supports dictionary-literal construction, key-based reads/writes
  (missing key inserts, existing key updates, duplicate key last-wins), `contains` (`k in d` is key
  membership), and `.length` (entry count). The value shape is a pointer handle to a container state
  block (LLVM `ptr`, with state block `data`/`len`/`cap`/`key_kind`/`value_kind`): copies share the
  entry area, and in-place writes are visible through aliases; copies retain,
  `Drop(Value)`/`Drop(Local)` release, and the container destructor releases `String` keys/values
  entry by entry when the count reaches zero; a borrowed `Ret` is a copy, while an owned `Ret` is a
  transfer. `Dict` is usable as a parameter, return value, and `Phi` merge value; `Bool`/`Float`
  values use the same path as scalars. A missing key reports E6008 (`key not found: {key}`, with
  wording matching the VM's `format!("{}", key)`) and the source location of the instruction. When
  an index result is explicitly unknown in the value table, its type is determined by the
  instruction form (`Dict(K, V)`'s V), and `String` values are read only as **borrowed** (the IR has
  no `Drop(Value)` release fact for the value); when it occurs in a transfer position such as `Ret`
  or a single-use `Phi` incoming value, it still acquires its own reference. Criteria:
  `test_native_dict_string_key_read_update_insert_matches_vm`,
  `test_native_dict_bool_float_values_match_vm`,
  `test_native_dict_contains_true_and_false_matches_vm`,
  `test_native_dict_duplicate_key_last_wins_matches_vm`,
  `test_native_dict_missing_key_matches_vm_diagnostic`,
  `test_native_dict_alias_copy_releases_with_last_reference`,
  `test_native_dict_string_values_are_released_exactly_once`, and
  `test_native_dict_phi_transfer_releases_exactly_once`; source-level unreachable `Int`/`Bool` keys,
  empty dictionaries, `.length`, and owned `String` keys are covered by synthetic IR criteria (see
  the boundary under “Container (Dict)”).
- Straight-line instructions; `Phi`-free branches and loops (`Jmp`, `JmpIf`, and `JmpIfNot` are
  emitted according to `BasicBlock`), with criteria `test_native_no_phi_branch_executes_both_edges`
  and `test_native_no_phi_loop_matches_vm`.
- `Phi` merges: production SSA `Phi` is emitted at the beginning of the LLVM block, with incoming
  values registered along predecessor edges according to IR block labels; the destination and known
  input types come from `ValueInfo.ty`. Explicitly unknown inputs skip known-type comparison under
  the same contract as the producer's `resolve_phi_type`, and acceptance depends on observability:
  when a merged value has no use site (a dead merge, such as the producer's loop-head `Phi` for a
  short-circuiting `while` accumulator), `undef` is unobservable and the emitter materializes it
  according to the destination type; when the merged value is used (live), it is rejected with a
  location, as described below. Criteria: `test_native_phi_short_circuit_merge_matches_vm`,
  `test_native_if_value_merge_matches_vm`, `test_native_while_merge_value_matches_vm`, and
  `test_native_nested_merge_value_matches_vm`; backend unit criteria:
  `test_native_phi_accepts_known_merge_type` and `test_native_phi_dead_unknown_incoming_is_allowed`.
  Runtime failures within `Phi` merges use the same diagnostic code and location as the VM;
  criterion: `test_native_phi_failure_path_matches_vm_diagnostic`.
- `Local` merges: allocas are uniformly hoisted to the function entry block, branches emit only
  stores, and merge reads reproduce VM frame-slot semantics; a `Local` written from multiple
  predecessor blocks and read after the merge is no longer rejected. Criterion:
  `test_native_local_multi_arm_merge_matches_vm`; backend unit criterion:
  `test_native_local_multi_predecessor_write_is_allowed`; synthetic IR single-predecessor `Phi`
  criterion: `test_native_phi_module_builds_and_runs`.
- Positive control-flow cases (real Driver source files, with native O0/O2 and VM exit codes and
  stdout compared item by item): break/continue `test_native_break_continue_matches_vm`, nested
  if/else `test_native_nested_if_else_matches_vm`, nested while
  `test_native_nested_while_matches_vm`, `Local` updates inside loops
  `test_native_loop_local_update_matches_vm`, and direct cross-block `Value` use
  `test_native_cross_block_value_matches_vm`.
- Failure paths: within supported contexts, runtime failures use the same diagnostic code and
  location as the VM—division by zero in a loop
  `test_native_loop_division_by_zero_matches_vm_diagnostic` (E6001), and straight-line overflow
  `test_native_add_overflow_reports_source` (E6007).
- `Operand::Value` used as an instruction destination and read back:
  `test_native_value_destination_readback`.
- `Operand::Value` types come from `ValueInfo.ty`; `Local` retains storage semantics, while
  `Arg`/`Global` remain unchanged.
- Multi-file projects (entry and merging): the library API `build_native_project_with_options`
  reuses the orchestration layer's discovery, merging, and initialization order; CLI
  `build <entry.yx> --emit exe` walks upward from the entry to find `yaoxiang.toml` and uses the
  project path when found, while the absence of a project root preserves the single-file path (B-i).
  Multi-folder fixtures (cross-file constants, subdirectory modules, init order) produce the same
  results as the VM in both CLI and API forms, with criteria
  `test_native_multifile_use_constant_cli_and_api`,
  `test_native_multifile_subdirectory_module_cli_and_api`, and
  `test_native_multifile_init_order_cli_and_api`.
- Entry identity: the module first executes `__yx_module_init`, then invokes the Bin entry according
  to `ModuleIR.entry_function`; when a `Script` has no `entry_function`, `main` is not invoked
  implicitly.
- File identity: functions select real file paths according to `function_files`, and module init
  according to `init_file_ids`; location-bearing diagnostics and runtime errors point to the real
  file, with criteria `test_native_multifile_dependency_init_diagnostic_uses_real_file` and
  `test_native_multifile_dependency_function_diagnostic_uses_real_file`.

**Rejection boundaries**:

- Structural rejection of `Phi` itself (remaining boundary after Batch 3.5 narrowed it): a
  destination that is not an SSA value, an explicitly unknown or unsupported destination type,
  inconsistent known input types, an incoming value that is not an SSA value or constant
  (`Local`/`Arg`/`Global` inputs require predecessor-exit loads and are outside the mapping
  surface), no incoming values (no predecessor blocks), or a `Phi` not grouped at the beginning of a
  block are all explicitly rejected with a source location; backend unit criteria:
  `test_native_phi_unknown_destination_is_rejected`,
  `test_native_phi_known_type_mismatch_is_rejected`, `test_native_phi_local_incoming_is_rejected`,
  and `test_native_phi_entry_block_without_incoming_is_rejected`. LLVM verifier fallback failures
  are likewise wrapped as AOT-owned diagnostics and do not expose LLVM's original text.
- Live explicitly unknown `Phi` incoming values: when an explicitly unknown input enters a merged
  value used by any instruction in the function (live), materializing `undef` according to the
  destination type would turn the VM frame slot's default `Void` into an observable undefined value.
  The build is rejected with the `Phi` source location and produces no artifact; the diagnostic
  names the value ID and explains the `Void`/`undef` boundary. A `Void` merged value has no LLVM phi
  form and does not materialize `undef`, so it is outside this criterion. Criterion: integration
  test `test_native_live_unknown_incoming_phi_is_rejected_with_location` (asserts that the
  diagnostic includes a source location and that a failed build produces no artifact); backend unit
  criterion: `test_native_phi_live_unknown_incoming_is_rejected`.
- Reading a `Local` that has not been written: if a read site never writes the slot on some
  reachable path (the VM frame slot defaults to `Void`, which cannot be materialized with a typed
  alloca), it is explicitly rejected with a source location; backend unit criterion:
  `test_native_local_read_without_write_on_path_is_rejected`. Sequential writes and repeated writes
  in loops are legal, with backend unit criteria `test_native_local_sequential_write_is_allowed` and
  `test_native_local_loop_repeated_write_is_allowed`.
- Explicitly unknown values and synthetic malformed IR: an explicitly unknown value type
  `TypeRef("?")` or an unsupported type such as `Float(64)` reports an unsupported error with the
  value ID and original type; synthetic multiple definitions are rejected first at the `verify_ssa`
  entry point. These are lower-side type-coverage gaps, to be filled by lowering rather than
  inferred or silently made `Void` by AOT. Criteria:
  `test_native_explicit_unknown_value_is_rejected` (one integration and one backend unit test),
  `test_native_multi_definition_value_is_rejected`, and
  `test_native_unsupported_value_type_is_rejected`; a failed build does not overwrite the previous
  artifact, as covered by `test_native_rejected_synthetic_ir_preserves_previous_output`.
- `std` calls (Batch 4.6 narrowed + S4.9): the builtin allowlist contains `std.io.print`,
  `std.io.println`, `std.string.len`, `std.string.contains`, `std.string.starts_with`,
  `std.string.ends_with`, `std.io.read_line`, `std.convert.to_string` (Int/Bool/String),
  `std.fs.temp_dir`/`mkdtemp`/`tmpfile`,
  `std.fs.read_file`/`write_file`/`append_file`/`exists`/`is_file`/`is_dir`,
  `std.fs.path_join`/`path_basename`/`path_dirname`/`path_extension`,
  `std.fs.mkdir`/`mkdir_all`/`rmdir`/`remove`/`copy`/`rename`/`read_dir`/`walk`,
  `std.string.is_empty`, `std.string.concat`, `std.string.index_of`, `std.string.char_code`,
  `std.string.repeat`, `std.string.substring`, `std.string.split`, `std.string.chars`,
  `std.string.replace`, `std.string.trim`, `std.math.abs`/`max`/`min`,
  `std.math.fabs`/`fmax`/`fmin`/`sqrt`/`floor`/`ceil`/`round`/`pow`/`sin`/`cos`/`tan`,
  `std.math.clamp`, and constants `PI`/`E`/`TAU`; in addition, `std.*(t)` functions already
  specialized by the monomorphizer whose bodies are within the supported set are analyzed as
  ordinary functions. Standard-library calls without a specialized signature (such as
  `std.string.upper` or `std.io.read_line`) remain explicitly rejected with a source location and
  the target's name; criterion: `test_native_std_call_outside_allowlist_is_rejected`. Boundaries
  also exist inside the allowlist: `print`/`println` arguments are individually limited to
  `Int`/`Bool`/`String`, and a `Float` argument is rejected with a location; criterion:
  `test_native_std_print_unsupported_arguments_are_rejected`; multiple arguments are supported, as
  covered by `test_native_multi_argument_print_matches_vm`. `std.assert.assert` retains the existing
  hard rule (`Bool` or `(Bool, String)`, returning `Void`).
- A `Script` defines `main` but never calls it: the build explicitly rejects it (with an AOT
  capability-boundary diagnostic containing `source:line:column`, producing no artifact). The
  message explains that “a `Script` defines `main` but does not call it, and AOT does not invoke it
  implicitly” and suggests using a Bin project or removing the unused `main`; integration criterion:
  `test_native_script_unused_main_is_rejected`. A `Script` without `main` remains buildable
  (`test_native_script_without_main_still_builds`), and explicit calls to `main` from a `Script` and
  Bin project entries are unaffected (`test_native_project_bin_entry_function_is_called`).
- String operations outside the supported set: `StringGetChar` (`s[i]`) has a producer but is
  rejected with a location; `StringConcat`/`StringFromInt`/`StringFromFloat` currently have no
  producers in the production IR and therefore fall into the wildcard rejection arm—they are not
  reachable forms of real programs, so this document does not use them to describe the rejection
  surface. Concatenation accepts only `String + String`: `-`/`*`/`/`/`%` have no string semantics
  and are rejected with a location through the numeric arm. Mixed-type comparisons (`String` versus
  `Int`, for example) are likewise rejected with a location. Criteria:
  `test_native_string_operation_outside_slice_is_rejected`,
  `test_native_string_mixed_comparison_is_rejected_with_location`, and
  `test_native_string_subtract_is_rejected_with_location`.
- Container rejection boundaries (S4.1/S4.2): constructions other than list literals (runtime
  length, the `Vec(T)()` `len = n` path, and list-comprehension `push`) are rejected with a
  location; nested `Vec`, `Dict`/`Set`/struct, and closure elements are rejected at the element
  position with a location (`container slot type must be Int, Bool, Float or String`); empty or
  heterogeneous list literals are rejected when the element type cannot be proven; nested dictionary
  keys/values, `Set`/struct/closure keys and values, `Float` keys, heterogeneous key/value pairs,
  and an untyped empty dictionary are rejected at the construction point with a location; `Contains`
  opens only `Dict` key membership (`in` on a `Vec` is rejected with a location); indexing and field
  access on `Set`/`Range`, the `String` byte-count form of `StringLength`, heterogeneous
  element/key-value writes, and dropping borrowed index results are all rejected with a location
  rather than silently guessing a type or falling back; `std.dict` library functions are rejected
  with a location at the call site. Container equality opens only same-type `Vec(T)` and same-shape
  `Tuple`; `Dict` equality, heterogeneous/differently shaped container equality, and container
  ordering comparisons are rejected with a location (the VM reports runtime E6007 for same-type
  `Dict==Dict`, and AOT does not treat it as successful semantics). Criteria:
  `test_native_vec_nested_container_is_rejected_with_location`,
  `test_native_dict_nested_value_is_rejected_with_location`,
  `test_native_dict_float_key_ir_is_rejected_with_location`,
  `test_native_std_dict_function_is_rejected_with_location`,
  `test_native_dict_length_field_is_frontend_rejected_like_vm`, and
  `test_native_dict_equality_is_rejected_with_location`; backend unit criteria cover the remaining
  forms.
- Struct rejection boundaries (S4.5/S4.6): data fields accept only `Int`/`Bool`/`Float`/`String` or
  nested `Struct`; method fields (`is_method`) are rejected at the construction point with a
  location. Structs as `Vec`/`Dict`/`Tuple` elements, runtime field indexing, and ordering
  comparisons are likewise rejected; `Eq`/`Ne` are open for recursive shapes. Criterion:
  `test_native_struct_as_vec_element_is_rejected_with_location`; backend unit criteria cover
  field-shape acceptance/rejection.
- Mixed `Int`×`Float` arithmetic (Batch 4.5): operands must have the same type. The VM widens `Int`
  to `f64` in the typechecker (RFC-011b widening), but the IR contains no explicit widening
  instruction, so AOT cannot identify the widening point from IR. Therefore operations such as
  `Int + Float` are rejected with a location rather than assigned a guessed semantic (criterion
  `test_native_float_mixed_int_operands_are_rejected`; the same case verifies that the VM side
  really can execute it).
- Closure environment boundaries (remaining forms after S6.2a/S6.2b narrowing):
  - **Read-only**: `StoreUpvalue` is rejected with a location—curry environments capture values,
    writes require mutable-capture semantics, and this slice does not guess; `CloseUpvalue` is
    likewise rejected with a location (a heap environment has no stack slot to close). Criterion:
    `test_native_store_upvalue_is_rejected_with_position`.
  - **Unprovable layout**: an env operand with no existing type fact (an untyped slot), or a type
    such as `Closure` outside the supported set, is rejected at the creation point with a location;
    integration criterion `test_native_curry_function_env_is_rejected`; backend unit criterion
    `test_native_closure_env_function_value_is_rejected`.
  - **Inconsistent sites**: when two creation sites for the same closure target provide different
    env lengths or bitwise-different types, the second site is rejected with a location and names
    both layouts (the hidden env ABI has only one layout); backend unit criterion
    `test_native_closure_env_layout_mismatch_is_rejected`.
  - **No environment to read**: a `LoadUpvalue` in an ordinary function (without a hidden env) is
    rejected as out of range with a location, and the diagnostic accurately states that “this
    function's environment has 0 fields”; backend unit criterion
    `test_native_load_upvalue_outside_env_is_rejected`.
  - **Environment within environment**: the inner lambda's env operand comes from an outer lambda's
    `LoadUpvalue` result, whose `ValueInfo.ty` is explicitly unknown. L4 does not backfill the
    value-table type from the env layout (that would have the producer guess a type), and rejects it
    with a location; backend unit criterion
    `test_native_load_upvalue_unknown_destination_is_rejected`.
  - **Direct invocation of a captured closure**: a captured closure's function value may only be
    invoked through `CallDyn` (the `envptr` comes from the function value itself); a **direct**
    `Call` to a captured closure is rejected with a location.
  - The target of `MakeClosure` is not a closure function in the current module (such as a `std.*`
    native function value): rejected with a location.

  `spawn` captures (another source of non-empty envs) are not in this slice's supported set: `Spawn`
  instructions in the containing function remain rejected with a location under the existing
  “outside the straight-line AOT-1 subset” rule, and the environment layout for spawned closures
  belongs to S9.

- Borrowed operands used in `Drop`/`Ret` (S3.1 narrowing): a `Drop` on a borrowed operand
  (`Arg`/`Const`, with no producer), or a type with an object header (`Closure`) that returns a
  borrowed `Arg`/`Local` through `Ret`, is rejected with a location—the former would release a
  reference that does not exist, and the latter would hand over a reference the callee does not own
  (R3). A scalar borrowed `Ret` (for example, `Ret %0` with `Int`) is outside the ownership surface
  and retains existing semantics. Backend unit criteria:
  `test_native_drop_of_argument_operand_is_rejected`,
  `test_native_drop_of_constant_operand_is_rejected`,
  `test_native_ret_of_borrowed_closure_argument_is_rejected`, and
  `test_native_ret_of_borrowed_closure_local_is_rejected`; counterexample:
  `test_native_ret_of_owning_closure_value_is_accepted`.
- Unsupported global types (Batch 4.4, S4.7 narrowing): closure, resource, and `Float` globals
  remain rejected with a location and produce no artifact; they are not silently made `Void`. A
  `Float` global's type is registered first, and the initialization write site is rejected with a
  location by the analysis layer's `Operand::Global` branch (criterion
  `test_native_unsupported_global_type_is_rejected`, which asserts the initializer's `file:line`); a
  declared but never-written `Float` global is rejected by global name at module completion.
  Container/`Struct` globals have been program-lifetime heap roots since S4.7 (see the supported
  set) and are no longer part of the rejection surface.
- Missing slot pointer (Batch 4.3 closure: complete evidence + hard failure for non-`Void`): `Void`
  is the only scalar without an LLVM form (backend unit criterion
  `test_only_void_scalar_has_no_llvm_form`); the analysis layer permits only
  `Void`/`Int`/`Bool`/`Float`/`String`, and the other four slot kinds receive allocas in the entry
  block, with global slots materialized by `declare_globals`. Therefore a “missing slot pointer” can
  only concern `Void`. Reads from a `Void` slot are materialized as `Void` **by type**, under the
  same rule as `Const(ConstValue::Void)`, and do not depend on a missing-pointer fallback
  (integration criterion `test_native_void_slot_reads_are_explicit`; criterion for reading a
  declared `Int` global: `test_native_declared_int_global_read_is_materialized`). A missing pointer
  for a non-`Void` slot is a broken emitter invariant: `bail!` names the slot and type, the build
  fails, and no artifact is produced; it is no longer silently materialized as `Void`. An undeclared
  global slot is rejected at the `verify_ssa` gate as an out-of-range slot with the slot named
  (criterion `test_native_undeclared_global_read_is_rejected`) and never reaches the emitter.

**Nature of L4's own criteria (L3 decision)**: After Batch 3.5, this property is jointly provided by
`check_local_read_definitions` in `src/backends/llvm/analysis.rs` (a self-built reachable-block CFG,
predecessor table, and fixed point over must-def sets), the `Phi` type-evidence check (the
destination and known inputs use `ValueInfo.ty`; explicitly unknown inputs skip known-type
comparison under the same contract as the producer's `resolve_phi_type`), and the `Phi`
observability criterion described below. This is a **supported-set decision**—it decides whether a
program is within the AOT supported set and provides a location-bearing rejection; it does not
reconstruct SSA or types: it neither generates `Phi` nor renames, and `Local` merges are implemented
by hoisting allocas to the entry block in the emitter. The criterion does not cross layers.

**Conservative upper bound for observability (commit `5e26ea2b`)**: `live` uses a whole-function
upper bound—a `Phi` destination is considered live if it appears in `use_operands` of any
instruction in the function, including another `Phi`'s incoming values—with no reachability
analysis. The trade-off is to reject rather than silently materialize an unprovable VM frame-slot
default as `undef`; the cost is false rejections—a dead phi chain (referenced as an incoming value
of another dead `Phi`) and uses in unreachable blocks are counted as live and rejected even though
the `undef` is actually unobservable. Re-review condition: if a real program (production corpus or
user program) is falsely rejected by this upper bound, change `live` to a reachability-aware set of
use sites. The producer's current dead-merge form (the loop-head `Phi` for a short-circuiting
`while` accumulator, with no use sites) is unaffected.

**L3 decision (recorded 2026-11-27 when Batch 3.5 closed)**: This set of merge criteria remains
owned by L4 and is not promoted to L3 in this batch—the production-side SSA in `src/middle/` and
`verify_ssa` do not consume it, and L4 does not send a decision interface back to L3. Evidence: in
implementation commit `17882acb`, `check_local_read_definitions` is called only from
`src/backends/llvm/analysis.rs`; the `Phi` type check reads only `ValueInfo.ty` and
`is_explicit_unknown_type`, both existing L3 definitions. Re-review point: if another backend (such
as bytecode or Wasm) needs the same supported-set decision, first decide the criterion's L3
interface form and then move it; L3 itself gains no merge criteria from this batch.

**Registration items (reviewed 2026-11-26)**:

- **Project configuration is obtained through two chains**: the CLI reads compiler configuration
  from `yaoxiang.toml` at the project root and passes it to the project's native build; the library
  API receives compiler configuration directly from the caller and does not read TOML itself. Both
  chains converge at the same place (the configuration parameter of
  `build_native_project_with_options`), so the project native path and the `run`/`check` chains read
  the same limits.
- **`--emit bytecode` remains single-file semantics**: project entry applies only to `--emit exe`;
  the bytecode path always builds one file and does not merge a project.
- **The guarantee that a `Script` does not implicitly invoke `main` consists of two parts**: the
  emitter invokes the Bin entry according to `ModuleIR.entry_function`, and when a `Script` has no
  `entry_function`, it does not invoke `main`; the analysis layer then rejects a `Script` that
  “defines `main` but is unreachable.” Together, these ensure that a `Script` with an unused `main`
  does not silently exit 0.
- **The assert allowlist is a hard rule**: the analysis layer hard-rules the argument shape of
  `std.assert.assert` (`Bool` or `(Bool, String)`), and the analyzer owns the return type (`Void`)
  directly without inferring other unknown values.
- **L4's instruction-form type rules**: three kinds of values are explicitly unknown in the value
  table but have a type uniquely determined by the **instruction form**, owned by the L4 analyzer:
  the return type of `std.assert` (`Void`), the result type of `LoadIndex` (container element/value
  type), and the return type of `Contains` (`Bool` predicate); `LoadIndex` also carries a borrowing
  rule (when the value table has no release fact, read-only consumption is borrowed; see “Container
  (Vec)” and “Container (Dict)”). Only a copy is added to the analysis layer (`FunctionAnalysis`'s
  value-type/borrowed sets); it is not written back to IR and does not reconstruct SSA. All other
  explicitly unknown values remain rejected, with the gap assigned to lower-side type-coverage
  completion.

**Equivalence Ledger (Minimum Set, Twenty Items)**:

| #   | Item                                                                         | Status             | Criteria                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Decision guarded                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| --- | ---------------------------------------------------------------------------- | ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Branch without `Phi`                                                         | Closed             | `test_native_no_phi_branch_executes_both_edges`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Supported-set declaration: branches without `Phi` are in the supported set, and both conditional edges are emitted                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 2   | Loop without `Phi` and `Local` storage                                       | Closed             | The executable ledger pins both criteria: `test_native_no_phi_loop_matches_vm` and `test_native_loop_local_update_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | `Local` retains storage semantics: sequential writes and repeated writes in loops are legal                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 3   | Multi-file init order                                                        | Closed             | `test_native_multifile_init_order_cli_and_api`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Entry identity: the module first executes `__yx_module_init`, then invokes the Bin entry                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 4   | Division by zero in a loop (E6001)                                           | Closed             | `test_native_loop_division_by_zero_matches_vm_diagnostic`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Failure paths use the same diagnostic code and location as the VM                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 5   | `Phi` mapping                                                                | Closed             | `test_native_phi_short_circuit_merge_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | `Phi` merges emit incoming values along predecessor edges, with type evidence from `ValueInfo.ty`; short-circuit merges produce the same result as the VM, without silently rejecting programs in the supported set                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 6   | Merged `Local`                                                               | Closed             | `test_native_local_multi_arm_merge_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Multi-arm writes and merge reads use an entry-block alloca, producing the same result as VM frame-slot semantics without exposing LLVM's original text                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 7   | Explicitly unknown type                                                      | Closed (rejection) | `test_native_explicit_unknown_value_is_rejected`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Unknown types are not silently guessed or silently made `Void`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 8   | `String` equality and ordering                                               | Closed             | `test_native_string_equality_matches_vm` and `test_native_string_ordering_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Content equality is not pointer equality; all six operators use UTF-8 byte lexicographic order, with empty strings, prefixes, and multibyte text as boundaries; merged values still compare by content through `Phi`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 9   | Console stdout                                                               | Closed             | `test_native_println_stdout_matches_vm` and `test_native_embedded_nul_stdout_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Output is byte-for-byte identical to the VM: `Int`/`Bool`/`String` display, `print` does not append a newline, `println` appends one `\n`, and constants containing embedded NUL are output in full according to explicit length                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 10  | Non-capturing closure                                                        | Closed             | `test_native_non_capturing_closure_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | `{fnptr, envptr=null}` value shape and closure ABI with a hidden env parameter; use as an argument, nested calls, four signatures, and stdout all match the VM                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 11  | Curry-generated non-empty env                                                | Closed             | `test_native_curry_env_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | The env is copied by value into a heap environment, the frame prefix `0..env.len()` is populated from it, and `LoadUpvalue` reads fields using the same layout; four field types (`Int`/`Bool`/`Float`/`String`), three-level currying, two instances without shared state, and VM/O0/O2 all produce the same result                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 12  | Curry environment reclamation                                                | Closed             | `test_native_curry_env_is_freed_when_closure_dies`, `test_native_curry_env_copy_keeps_environment_alive`, and `test_native_curry_env_passed_as_argument_is_not_freed_by_callee`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Runtime object header plus R1 creation adoption / R2 copy retain / R3 return transfer / R4 `Drop(Value)` release-and-take; allocation is one, covered forms are reclaimed exactly once; local slots are released at scope exit under #614's unique fact (S3.3)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 13  | Dynamic `String` ownership                                                   | Closed             | `test_native_string_concat_matches_vm`, `test_native_string_concat_of_parameters_matches_vm`, `test_native_string_concat_return_of_borrowed_parameter_matches_vm`, `test_native_string_concat_is_freed_exactly_once`, `test_native_string_concat_phi_single_use_true_arm_is_released_exactly_once`, `test_native_string_concat_phi_single_use_false_arm_is_released_exactly_once`, and `test_native_string_concat_phi_single_use_computed_arms_is_released_exactly_once`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Every `String + String` allocates anew; a single-use incoming `String` in `Phi` transfers its reference under S3.5 rather than retaining it again; literals carry an immortal sentinel header in the read-only section; copy points (including `LoadUpvalue` and environment string fields) retain, a borrowed `Ret` is a copy; the value path releases exactly once; local slots release under #614's unique fact (S3.3), environment fields release through the environment destructor (S3.4), while global-slot reclamation remains unsettled                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 14  | Local-slot release                                                           | Closed             | `test_native_string_concat_local_slot_is_released_exactly_once`, `test_native_curry_env_local_slot_is_released_exactly_once`, `test_native_local_slot_released_at_scope_exit_after_all_reads`, `test_native_string_literal_local_slot_is_not_zeroed`, and `test_native_local_slot_in_loop_body_is_released_each_iteration`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | After #614, the sole `Drop(Local)` fact is exactly one per slot at scope exit with no later reads; L4 no longer filters and instead reads the value of a slot with an object header → releases it → writes zero, while scalar slots are no-ops; L4 only asserts that the frame prefix is not released, duplicate drops are rejected, and reads after a drop are rejected; writing zero turns a read of a released slot from a UAF into a deterministic empty value                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 15  | Closure env field release                                                    | Closed             | `test_native_string_concat_in_closure_env_is_freed_exactly_once`, `test_native_curry_env_string_field_is_released_with_environment`, `test_native_closure_env_with_two_string_fields_is_released_exactly_once`, `test_native_closure_env_scalar_fields_are_not_released`, `test_native_curry_env_without_string_fields_is_not_released_extra`, `test_native_closure_env_copy_releases_fields_with_last_reference`, `test_native_vec_closure_env_matches_vm`, `test_native_dict_closure_env_matches_vm`, `test_native_tuple_closure_env_matches_vm`, and `test_native_struct_closure_env_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                   | The environment object holds one reference to each owned field: the creation point retains it, and when the count reaches zero the environment destructor releases each field exactly once (`String` uses its `{ptr, len}` handle; `Vec`/`Dict`/`Tuple`/`Struct` use `ptr` handles; scalar fields are untouched); destruction runs before poisoning and freeing; layouts with no owned fields register a null destructor; fields release with the **final** environment reference. Container/`Struct` handles may enter the environment from S6.2b, while `Closure` remains rejected. alloc == free and live == 0                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 16  | Container `Vec` literals, indexing, and growable append                      | Closed             | `test_native_vec_int_literal_index_and_length_matches_vm`, `test_native_vec_bool_float_literal_matches_vm`, `test_native_vec_append_at_length_matches_vm`, `test_native_vec_repeated_append_grows_and_matches_vm`, `test_native_vec_append_through_parameter_alias_matches_vm`, `test_native_vec_alias_copy_releases_with_last_reference`, `test_native_vec_string_elements_are_released_exactly_once`, `test_native_vec_string_append_is_released_exactly_once`, `test_native_vec_borrowed_element_read_is_not_leaked`, `test_native_vec_string_element_returned_is_owned_exactly_once`, `test_native_vec_phi_single_use_transfer_releases_exactly_once`, `test_native_vec_index_out_of_bounds_matches_vm_diagnostic`, `test_native_vec_store_index_out_of_bounds_matches_vm_diagnostic`, `test_native_vec_store_index_beyond_length_is_rejected_with_location`, `test_native_vec_nested_container_is_rejected_with_location`, `test_native_std_list_push_and_append_match_vm`, and `test_native_std_list_borrowed_queries_match_vm` | Supported-set declaration: `Vec(Int/Bool/Float/String)` list literals (constant length), indexed reads/writes, `.length`, and **growable append** (writing `idx == len`: at least 2× growth, incrementing `len`, and visibility through aliases) are in the supported set and produce the same values as the VM; container handles share a state block, copies retain, and `Drop`/container destruction release exactly once (alloc == free, live == 0); growth does not change the container object count; `String` elements are accounted for by the container holder, while index results without release facts in the value table are read as borrows; reads with `idx >= len`, writes with `idx > len`, and negative indices produce E6007 with the same code as the VM (the VM's element-write diagnostic lacks a source location, while the native side retains one); nested containers and runtime lengths are rejected with a location; `std.list` push/append/len/contains are analyzed as ordinary functions after mono specialization, while other library functions are rejected with a location                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 17  | Container `Dict` literals, key lookup/write, and contains                    | Closed             | `test_native_dict_string_key_read_update_insert_matches_vm`, `test_native_dict_bool_float_values_match_vm`, `test_native_dict_contains_true_and_false_matches_vm`, `test_native_dict_duplicate_key_last_wins_matches_vm`, `test_native_dict_missing_key_matches_vm_diagnostic`, `test_native_dict_alias_copy_releases_with_last_reference`, `test_native_dict_string_values_are_released_exactly_once`, `test_native_dict_phi_transfer_releases_exactly_once`, `test_native_dict_int_key_ir_module_matches_expected_behavior`, `test_native_dict_empty_literal_ir_module_length_and_membership`, `test_native_dict_empty_literal_missing_key_reports_e6008`, `test_native_dict_owned_string_key_is_released_exactly_once`, `test_native_dict_float_key_ir_is_rejected_with_location`, `test_native_dict_nested_value_is_rejected_with_location`, `test_native_std_dict_function_is_rejected_with_location`, and `test_native_dict_length_field_is_frontend_rejected_like_vm`                                                          | Supported-set declaration: `Dict(Int/Bool/String, Int/Bool/Float/String)` literals, key-based reads/writes (missing key inserts, existing key updates, duplicate key last-wins), `contains` (key membership), and `.length` (entry count) are in the supported set and produce the same values as the VM; a missing key produces E6008 with the same code and line as the VM (the message is `key not found: {key}`); container handles share a state block, copies retain, and `Drop`/container destruction release exactly once (alloc == free, live == 0); `String` keys/values are accounted for by the container holder (insert retains, update retains the new value before releasing the old one, and destruction releases entry by entry), while `String` values without release facts in the value table are read as borrows; nested `Dict`, `Float` keys, `std.dict` library functions, and `d.length` field access are rejected with a location or the same code; source-level unreachable `Int`/`Bool` keys, empty dictionaries, and entry-count reads are driven directly through the emitter by synthetic IR criteria                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 18  | Container `Tuple` literals, constant indexing, and field ownership           | Closed             | `test_native_tuple_arities_and_alias_match_vm`, `test_native_tuple_string_fields_are_released_exactly_once`, `test_native_tuple_parameter_and_return_match_vm`, and `test_native_tuple_nested_field_is_rejected_with_location`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Supported-set declaration: `Tuple` literals with 1–4 `Int`/`Bool`/`Float`/`String` fields, compile-time constant indices, and parameters/returns/`Phi` are in the supported set, with field values matching the VM; tuple handles share a fixed field area, copies retain, and `Drop`/tuple destruction release exactly once (alloc == free, live == 0); `String` fields are accounted for by the tuple holder; nested tuples and `Struct`/`Set`/`Dict` fields and runtime indexing are rejected with a location; source-level out-of-range indices are rejected by the frontend with E1041, while synthetic IR constant out-of-range indices are rejected by the analysis layer with a location                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 19  | Container `Vec`/`Tuple` equality                                             | Closed             | `test_native_vec_equality_matches_vm`, `test_native_vec_equality_string_elements_are_released_exactly_once`, `test_native_tuple_equality_matches_vm`, `test_native_tuple_equality_string_fields_are_released_exactly_once`, and `test_native_dict_equality_is_rejected_with_location`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Supported-set declaration: `Eq`/`Ne` for same-type `Vec(T)` (T = `Int`/`Bool`/`Float`/`String`) and same-shape `Tuple` (1–4 fields of the same type) are in the supported set and produce the same values as the VM; handles are compared first (the same object is always equal), followed by element/field comparisons; `String` compares by content and `Float` by the VM container `deep_eq` bit pattern (`NaN == NaN`, `0.0 != -0.0`); equality is read-only and does not retain/release or allocate; `String` element/field release remains the container destructor's responsibility; `Dict` equality (runtime E6007 in the VM), heterogeneous/differently shaped equality, and container ordering comparisons are rejected with a location; nested containers, closure envs, and iteration remain for later slices                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 20  | Container `Struct` construction, field reads/writes, equality, and ownership | Closed             | `test_native_struct_construction_and_field_write_match_vm`, `test_native_struct_parameter_return_and_phi_match_vm`, `test_native_struct_alias_releases_with_last_reference`, `test_native_struct_string_field_matches_vm`, `test_native_struct_string_field_releases_exactly_once`, `test_native_struct_equality_matches_vm`, `test_native_struct_nested_field_matches_vm`, `test_native_struct_nested_string_releases_exactly_once`, `test_native_struct_many_fields_matches_vm`, `test_native_struct_generic_instance_matches_vm`, `test_native_empty_struct_matches_vm`, `test_native_struct_method_scalar_return_and_mutation_matches_vm`, `test_native_struct_method_temporary_receiver_matches_vm`, `test_native_struct_method_returns_struct_matches_vm`, `test_native_struct_method_returns_owned_string_matches_vm`, `test_native_struct_as_vec_element_is_rejected_with_location`, and `test_native_struct_closure_env_matches_vm`                                                                                          | Supported-set declaration: same-module `Struct` types with any number of data fields (`Int`/`Bool`/`Float`/`String`/nested `Struct`), construction calls, field reads/writes, parameters/returns/`Phi`, recursive `Eq`/`Ne`, and handle ownership are in the supported set and produce the same values as the VM; non-generic constructors are shared and synthesized by `lower::constructor`, with AOT pre-generating internal functions, while generic type construction synthesizes instance shapes at the call site from actual argument types; `CreateStruct` and generic construction share `emit_struct_create` and use `__yx_rt_struct_alloc(bytes, destroy)`; `LoadField`/`StoreField` use typed GEPs according to the resident shape, retaining or borrowing owned fields on reads according to release facts, and retaining the new value and releasing the old value on writes; destruction releases `String`/nested `Struct` fields according to the shape; handles are Shared, aliases/copies retain, and local slots/returns/`Phi` are reclaimed according to release facts; constructor returns are transfers; equality compares handles first, then `String` by content, `Float` by the VM container `deep_eq` bit pattern, and nested `Struct` recursively; method receivers `self: &Struct`/`&mut Struct` and automatic borrowing (S4.8) are in the supported set, method-body reads of self are borrows, and returns copy under R3; method fields, structs as `Vec`/`Dict`/`Tuple` elements, runtime field indexing, and ordering comparisons are rejected with a location |

These twenty items are the minimum delivery boundary of the equivalence ledger: **supported items
must not be removed from the set to make the build green**—the supported set only grows, and green
status must not be obtained by moving an already supported item out of the set.

The executable ledger is the machine-readable `tests/aot-ledger.json`, reconciled by
`scripts/ci/check-aot-ledger.py` and connected to the CI LLVM job. The ledger target is the
integration-test target `native_aot`; the script mechanically checks the twenty IDs and statuses
against embedded expectations, while the ledger stores only IDs, statuses, and criterion names.
**The decision text in the table above is the sole source of truth.** Backend unit criteria (such as
legal sequential writes and repeated writes in loops, and single-arm merges having only
synthetic-IR-level evidence) are outside the ledger target and remain under “Supported Set.”

**Decision (2026-11-26)**:

- **B-i (entry form)**: The library API gains project/multi-file entry points, while the CLI retains
  a single entry file. Project native builds follow the orchestration layer's discovery, merging,
  and initialization order (see “Supported Set”).
- **D (equivalence-ledger policy)**: less is more—the ledger retains only the items necessary to
  cover key decisions and rejection boundaries, without using fixture count as a defense; the ledger
  uses the minimum twenty-item set in the table above.

### 0. Value Contract Closure (Shared IR's SSA Producer)

This stage belongs to the shared IR's SSA producer, not to the AOT backend. Code locations:

- `src/middle/ir/`: dominance relations, SSA construction, and `verify_ssa` criteria;
- `src/middle/lower/`: `finalize_code_body` invokes construction after block splitting and before
  value-slot allocation;
- `src/backends/llvm/` consumes only verified IR and does not reconstruct SSA.

Three work units (landed in commits `b503138b`/`ba482c8d`/`bdda6d53`/`aeb4cbea`):

- **SSA construction** (`construct_ssa` in `src/middle/ir/ssa.rs`): performs SSA construction for
  every multiply defined or cross-block, non-dominating `Operand::Value`—it computes the dominator
  tree and dominance frontiers, inserts `Phi` at the beginning of merge blocks, and renames
  according to dominance (new value IDs; `defining_block` records the real block label). `Locals`
  retain storage semantics; `Const`/`Arg`/`Global` remain unchanged; initialization paths without a
  value table are skipped. The result satisfies: every `Operand::Value` has one definition; every
  use is dominated by its definition; `Phi` incoming values cover all predecessors and are sorted by
  predecessor label.
- **Verifier completion** (`src/middle/ir/verify.rs`): `verify_ssa`'s definition-uniqueness
  criterion is attached to `Operand::Value`—`Locals` are storage, a linear-scan allocator reuses
  slots across live intervals, and multiple writes to one slot are a legal form, so requiring
  uniqueness for `Local` conflicts with slot-reuse semantics. The verifier also checks that value
  uses are dominated by their definitions and that `defining_block` is consistent, while retaining
  the named-slot use-before-definition dominance check. The gate `scripts/ci/check-ir-verifier.sh`
  runs three criteria: `verify_loose` over the full corpus, `verify_ssa` over production corpus, and
  negative self-tests (synthetic malformed IR must be rejected).
- **Baseline regeneration**: IR snapshots and corpus differential baselines are regenerated in the
  same commit and their diffs are manually reviewed; `translator`'s `Phi` expansion semantics remain
  unchanged, and VM and `.42` behavior is guaranteed by corpus differentials.

**Release evidence**: `verify_ssa` passes over the entire production corpus; snapshot and corpus
diffs are manually reviewed; local gates pass; every `Operand::Value` has one definition and uses
are dominated by their definitions.

**Boundaries**: This stage does not change language semantics, add user-visible behavior, change the
storage semantics of `Locals`, or reconstruct SSA in L4. Dominance-boundary handling for unreachable
blocks and back edges is covered by unit tests; a full snapshot drift caused by value-table
reconstruction is expected and manually reviewed through the baseline-regeneration process.

**Decision (2026-11-25)**: The value contract uses complete SSA constructed by the producer; the AOT
branch carries this work, with code in the middle layer. The shared IR's “form switch” does not
include producer-side `Phi`; closure of producer-side `Phi` is covered by Stage 0 under “Phases and
Dependencies.”

## Construction Order and Deliverables

**Dependency relationship**: toolchain → native sample; after both the native sample and shared SSA
requirements are met, production code generation begins. Thereafter, first establish the lifetime of
native values and resources, then integrate FFI and spawn. Each batch is delivered by an implementer
with its artifacts and reproduction steps, and release conditions are independently reviewed by a
verifier. Corpus differentials begin with the first executable and are not deferred until before
release.

### 1. Fix the Build Environment and Isolate the LLVM Dependency

- **Implementation**: The build lead selects compatible versions and pins dependencies. Record the
  host, target triple, LLVM version, system linker driver, target runtime-library location, and
  acquisition method. Use LLVM's `TargetMachine` to set the module's target triple and `DataLayout`;
  object layout must not use host Rust type sizes.
- **Deliverable**: Two reproducible build paths. The no-LLVM path builds the default CLI, VM, and
  Wasm Playground; the LLVM path builds the optional backend. The existing
  [CI](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/.github/workflows/ci.yml)
  uses `--all-features`; these jobs explicitly prepare the pinned LLVM and do not remove the feature
  merely to make the build pass.
- **Fixed combination**: Inkwell 0.11.0, LLVM 23.1, and host targets
  `x86_64-unknown-linux-gnu`/`aarch64-apple-darwin`/`x86_64-pc-windows-msvc`. Linux/macOS use
  `prefer-dynamic` and the system `cc` to compile and link the minimal C ABI runtime in
  `src/backends/llvm/runtime.c`. The official Windows x86-64 LLVM package contains only
  `LLVM-C.dll`/`LLVM-C.lib`, with no static component libraries or `llvm-config`, so this target
  uses `llvm23-1-no-llvm-linking`, and `build.rs` links `LLVM-C.lib` according to
  `LLVM_SYS_231_PREFIX` (default `C:\Program Files\LLVM`); builds and execution need
  `clang-cl`/`LLVM-C.dll` in `PATH`, and `YAOXIANG_CC` can override the C driver. Windows
  `{ptr,len}` C ABI return values are wrapped for the MSVC x64 sret calling convention in
  `declare_string_returning`, and standard streams switch to binary mode on first use to preserve LF
  byte semantics. Official Linux/macOS builds set `LLVM_SYS_231_STRICT_VERSIONING=YES` and reject
  mismatched LLVM major versions. Batch tools select the default and LLVM engines with
  `python scripts/dev/scratch.py build <batch>` and
  `python scripts/dev/scratch.py build <batch> --features llvm`, respectively.
- **Release**: An environment without LLVM can complete the default build; an environment with LLVM
  can verify modules, generate object files, link, and run. Also verify the two failure
  cases—missing linker and mismatched LLVM major version—to distinguish environment errors from
  source-program errors.

### 2. Deliver the First Real Source Program Without Waiting for the Shared IR's SSA Refactor

- **Input**: Have the existing Driver compile a single-file script. Accept only data flow whose
  types can be determined from constants, known function signatures, and straight-line instructions.
  Support `Int`, `Bool`, direct calls, returns, top-level initialization, and the minimal assertion
  entry needed to observe results. Do not promise general standard-library support.
- **Generation**: First use `verify_ssa` to eliminate structural errors, then check the type basis
  for each instruction in the subset. Declare functions first, then translate function bodies and
  module initialization. For scripts, invoke only the initialization sequence; do not search for
  `main` again by name. Run LLVM module verification, object-file emission, and linking in order.
  Deliver the final file only after linking succeeds; failure must not overwrite the last successful
  artifact.
- **Commands**: Enter the native path through `yx build demo.yx --emit exe`, and preserve the
  existing bytecode path through `--emit bytecode`. This batch does not flip the default output of
  plain `build`.
- **Positive and negative cases**: Have the script pass arguments to an arithmetic function and
  compare the result through the existing
  [`std.assert.assert` contract](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/std/assert.rs).
  A correct expectation exits normally; an intentionally incorrect expectation makes both the VM and
  native program report E6005 at the same source line. Assertion symbols are resolved through
  existing export bindings and are not special-cased by sample filename in the compiler. A source
  program's function return value is not temporarily defined as the process exit code.
- **Stop condition**: If the input contains unknown types, unproven indirect calls, or unsupported
  reachable instructions, the build fails explicitly and identifies the source; it does not produce
  a partial artifact or fall back to the VM. It also does not skip code whose unreachability cannot
  be proven. A prototype failure is a capability boundary and does not change whether the same
  program is legal in the VM.
- **Release**: Produce VM, native O0, and native O2 results from the same source. Run the native
  artifact in an environment containing only the target system's base libraries, without LLVM, a
  compiler, or a bytecode interpreter. Hand-assembling an LLVM module, checking only for exit code
  0, or saving only a `.ll` file cannot replace this validation.

### 3. Integrate the Production Shared IR and Extend Coverage to Control Flow and Multiple Files

**Prerequisites depend on artifacts, not dates.** Check against the SSA design and architecture
document: the compiler must genuinely produce a type for every value, distinguish writable storage
from single-assignment temporaries, and express predecessors and merge values; `verify_ssa` must
pass on production IR containing branches and loops. When parameters or proof fields quantify over
zero, also check the corresponding erasure contract; do not assume all generic originals are erased.
If any condition is missing, retain only Batch 2 and do not expand support claims.

1. First create basic blocks, then translate instructions and complete `phi` predecessor inputs. SSA
   values map directly to LLVM values, while addressable mutable locals use storage. For
   still-reachable stack instructions, verify stack depth and element types along control flow
   before eliminating them; reject inconsistent predecessors rather than allowing invalid IR to
   enter the optimizer.
2. Declare call targets according to the monomorphized signature. Projects use the qualified names,
   global slots, and initialization order supplied by the orchestrator. Bin executes initialization
   first and then invokes the specified entry; Script does not implicitly invoke `main` even if it
   defines one. Errors in dependency-module initialization use that module's file identity rather
   than always naming the entry file.
3. Use the same source to verify both branches, loop back edges, direct calls to generic functions
   across modules, import initialization order, and exactly one explicit call to a Script's `main`.
   Use one erroneous input to verify the diagnostic file and line. Once the production path covers
   the prototype, remove prototype-specific adaptations and do not retain two
   instruction-translation implementations.

### 4. Link the Native Runtime, Then Integrate FFI and Spawn

| Delivery slice                   | Implementation boundary                                                                                                                                                                                                                                                                                                                                                          | Acceptance example                                                                                                                                                                                                                                                |
| -------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Values, closures, and resources  | Statically link the required runtime through a narrow C ABI. Define string byte length and ownership, container layouts, closure environments, and the party responsible for release. Consume the IR's `Drop`, `RcNew`, `ArcNew`, and similar operations; do not redo ownership analysis in the backend. Based on [ownership design](../../rfc/accepted/009-ownership-model.md). | A closure still reads its captured value after leaving its defining scope; a moved value is not destroyed twice; normal returns, early returns, and `?` propagation each release their resources exactly once in the agreed order.                                |
| Foreign function interface (FFI) | Consume bindings and known signatures, distinguishing standard-library handlers from external C symbols. Convert arguments and return values according to the target ABI; do not treat Rust enums or closure layouts as C layouts. Based on [FFI core mechanism](../../rfc/accepted/026-ffi-core-mechanism.md).                                                                  | Compile a C test library with a real signature using the same target toolchain and pass values round-trip between YaoXiang and C. Cover null pointers, string boundaries, and missing symbols; merely checking that a simple call does not crash is insufficient. |
| Spawn                            | Consume the `ExecutionPlan` carried by `Spawn` and `SpawnFromList`, and pass task entries, environments, and dependencies to the scheduler. Sequential code does not start the scheduler. Based on [runtime architecture](../../rfc/accepted/008-runtime-concurrency-model.md) and [spawn semantics](../../rfc/accepted/024-concurrency-model.md).                               | Dependent tasks consume results in order, conflicting resources are not accessed concurrently, and task failures propagate to the caller. For independent tasks, verify only permitted results and do not define one thread-scheduling order as semantic.         |

Each slice starts from the IR produced by the producer. If a required layout, type, or release fact
is missing, open work in the layer that owns that fact first; do not fill the interface with a
guessed layout. The runtime ABI is treated as an internal interface at this stage, with no promise
of compatibility for third parties linking against it directly.

## Runtime ABI Contract (First Version, Internal Interface)

This section fixes the calling convention between the compiler and native runtime. Equivalence
criteria observe only behavior—exit codes, standard output, and structured diagnostic codes and
locations. Internal representations may therefore evolve, but function signatures must not change
for the current slice: later slices use the reserved positions in this section. The design is based
on RFC-018 §4's instruction translation table (`String` is `{ ptr, len }`) and the C-marshalling
direction in [RFC-026](../../rfc/accepted/026-ffi-core-mechanism.md).

### Value Kinds and Passing Conventions

| Language value | LLVM representation | Passing convention | Notes                                                                                                                                                                                         |
| -------------- | ------------------- | ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Void`         | None                | No slot            | No return value and no arguments                                                                                                                                                              |
| `Bool`         | `i1`                | By value           | Zero-extended to `i64` before entering the runtime                                                                                                                                            |
| `Int`          | `i64`               | By value           | See checked-arithmetic entry points below                                                                                                                                                     |
| `String`       | `{ i8*, i64 }`      | By value           | `ptr` is the address of the first UTF-8 byte, and `len` is the byte count                                                                                                                     |
| `Vec(T)`       | `ptr`               | By value           | Address of the container state block (`data`/`len`/`cap`/`elem_size`), with a 32-byte object header before it; element type `T` accepts only four scalars (S4.1)                              |
| `Dict(K,V)`    | `ptr`               | By value           | Address of the container state block (`data`/`len`/`cap`/`key_kind`/`value_kind`), with a 32-byte object header before it; K accepts `Int`/`Bool`/`String`, and V accepts four scalars (S4.2) |

The two fields of `String` are split and passed by value to runtime entry points (`i8*, i64`), not
as an aggregate: the runtime is C and does not depend on LLVM's struct argument-passing convention.

### String Layout

- `len` is the UTF-8 byte count, not the code-point count.
- Strings are not NUL-terminated, and their content may contain zero bytes; the runtime always
  handles explicit lengths and prohibits NUL-delimited calls such as
  `strlen`/`strcmp`/`printf("%s")`. The end-to-end criterion for this contract is a constant with an
  embedded NUL (`test_native_embedded_nul_stdout_matches_vm`): replacing `__yx_rt_print_str`'s
  `fwrite(ptr, 1, len)` with `fputs(ptr)` makes it fail.
- Reachable forms containing NUL include **raw NUL bytes** in source as well as the two escape
  spellings `\0` and `\u{0}`: the frontend's `decode_escape` `0` arm and `u{...}` code-point decoder
  both decode it into a real NUL byte and place it in IR (`string.len("a\u{0}b")` is 3 in both the
  VM and AOT, and the output is `61 00 62 0a`). All three spellings carry their bytes through the
  same `{ptr, len}` materialization path, and L4 materializes according to IR facts without
  distinguishing how the literal was written. Criteria `test_native_embedded_nul_stdout_matches_vm`
  and `test_native_embedded_nul_comparison_matches_vm` pin this path using raw-byte spelling (VM and
  AOT both output `61 00 62 0a`).
- `String` has two sources: static literals (global constants in the read-only section whose
  lifetime equals the process) and owned strings (heap allocations from `__yx_rt_str_concat`).
- **Both sources carry a 32-byte object header** (S3.2): the header immediately precedes the
  payload, the value shape remains `{ ptr, len }`, and the `retain`/`release` handle is always
  `ptr`. A literal's header is in the read-only section and its count is the immortal sentinel
  `UINT64_MAX`; both entry points short-circuit **before any write**, so literals are never freed
  and their read-only pages are never written.
- Literals are materialized as **raw byte arrays** (no NUL terminator is appended, and NUL is not
  used as a delimiter): the `len` in `{ptr, len}` is the real byte count, and a constant containing
  an embedded NUL is written in full. What Batch 4.6 fixed was precisely `build_global_string_ptr`
  (the C-string path), which truncated at the first NUL while `len` still used `str::len()`,
  producing inconsistent length and persisted bytes; criteria:
  `test_native_embedded_nul_stdout_matches_vm` and `test_native_embedded_nul_comparison_matches_vm`.
- Ownership is a **compile-time fact**: the IR's release plan determines who releases at each
  statement boundary, and L4 only filters according to whether a release point can be proven; values
  do not carry runtime ownership markers.
- There are two user-visible notions of length, which must not be mixed: the `StringLength`
  instruction returns the byte count for `String` (and element/entry counts for containers);
  `std.string.len` and builtin `len` return the code-point count for `String`. The caller chooses
  according to semantics, and the ABI does not unify them.

### Heap Object Header and Reference Counting (S3.1/S3.2/S3.3/S3.4)

- Every heap object allocated by the runtime has a 32-byte header before its payload: `refcount`,
  `kind`, `size`, and a destructor-function pointer. The value shape does not change—callers receive
  the payload pointer, with the header before it; four fixed-width u64 header fields keep the
  payload 16-byte aligned. `kind` currently has seven diagnostic labels: closure environment (1),
  owned string (2), literal (3), `Vec` container (4), `Dict` container (5), `Tuple` (6), and
  `Struct` (7); the **only criterion for immortality is the count sentinel
  `UINT64_MAX`**—`retain`/`release` return before any write when they see it (writing a literal's
  header would crash). The destructor slot is non-null for four object classes: closure environments
  (the emitter generates a function that releases string fields individually according to the env
  layout), `Vec(String)` containers (runtime `__yx_rt_vec_string_destroy` releases elements
  individually, see “Container (Vec)”), `Dict` containers (runtime `__yx_rt_dict_destroy` releases
  entries according to the state block's key/value kinds, see “Container (Dict)”), and `Tuple` (the
  emitter generates a shape-specific destructor that releases only `String` fields, see “Container
  (Tuple)”); owned strings and literals register NULL, and `release` does nothing for NULL.
- `__yx_rt_env_alloc` returns a payload pointer with refcount = 1 (the creation point adopts it);
  `__yx_rt_vec_alloc` returns a state-block pointer with the same refcount = 1 (the data area is
  allocated separately and moved during growth); `__yx_rt_retain` takes one reference;
  `__yx_rt_release` releases one reference and, when the count reaches zero, first calls the
  destructor and then poisons and frees the object (the destructor must read string fields/elements
  from the payload, whereas poisoning overwrites them with `0xDD`). Both entry points do nothing for
  null (a non-capturing closure's `envptr` is null), so creation and release points need not branch
  according to whether capture occurred.
- All AOT ownership-consumption rules are implementation-level ABI accounting; release points still
  come only from the IR's `Drop` facts (S3.4's environment fields are released with the environment
  count when the destructor runs and do not add IR release points); after #614, L4 no longer filters
  `Drop(Local)` and does not add release points:
  - **R1 creation owns the value**: `MakeClosure` allocates the env (refcount = 1), and writing the
    destination adopts it without another retain.
  - **R2 copying retains**: `Move`/`Load`/`Store` retain a value with an object header before
    writing it to a new location; parameter binding (`Local` destination, `Arg` source) is a borrow
    and adds no holder; `Phi` incoming values retain when their edge is registered (the single-use
    transfer exception is described next), with insertion before the predecessor's **terminator** (a
    basic block cannot contain instructions after its terminator, or module `verify` fails). The
    real Driver has no producer for a Closure-typed Phi (closure values either occupy local slots or
    transfer as arguments/return values), and the retain ordering and counts are pinned by the
    synthetic IR criterion `test_native_closure_phi_edge_retain_is_released_exactly_once`: two
    incoming values each take one edge, alloc = free = 2, live = 0; removing an edge retain makes
    the source definition's `Drop` a double release, while placing a retain after the terminator
    makes the entire module invalid. Reading an operand itself does not retain. From S3.2, `String`
    uses the same accounting and gains two previous holders: `LoadUpvalue`'s read string (a new
    holder) and the `String` environment field of `MakeClosure` (an environment-owned
    holder)—without these, the source value's `Drop(Value)` would leave the environment field
    dangling.
  - **R2 implicit local-slot exit release (S4.1/S4.2/S3.6)**: when the ownership layer records a
    value binding/argument/return as a **Move**, the source slot no longer enters the release plan
    (the function has no `Drop(Local)` for it). The AOT call ABI is a **borrow** (the callee does
    not own actual arguments; both R2 and R3 use copy semantics), so the caller still owns this
    reference and releases it at scope exit: for a “non-frame-prefix, non-temporary slot with an
    object header and no `Drop(Local)` fact,” the emitter performs one “read slot value → release →
    write zero” on **every `Ret` path** (`implicit_local_releases`).
    `String`/`Vec`/`Dict`/`Tuple`/`Struct`/`Closure` are all reclaimed according to this fact; these
    slots are zero-initialized in the entry block, and `release(null)` does nothing on paths where
    they were never written. Frame-prefix slots (parameters/env) are references borrowed from the
    caller and are never released here. Criteria:
    `test_native_vec_alias_copy_releases_with_last_reference`,
    `test_native_vec_string_element_returned_is_owned_exactly_once`, and
    `test_native_std_list_string_reduce_releases_reassigned_accumulator` (alloc == free, live == 0).
    This is consistent with the contract at the head of release.rs: when release points are
    insufficient, the backend tightens them according to IR facts.
  - **Local-slot reassignment release (S3.6)**: before writing a value with an object header into a
    local slot, the emitter first retains the new value under R2 (or directly adopts the new object
    under R1/R3), then reads the old slot value and releases it, and finally writes the new value;
    when old and new are the same object, the net count is zero. The entry block zero-initializes
    slots with object headers in `local_releases` or `implicit_local_releases`, so the first write
    sees a null old value. Scalar slots and borrowed frame-prefix slots do not participate. The
    `String` accumulator reassignment in `std.list.reduce` and `mut s = ...; s = ...` each reclaim
    their intermediate value through this path.
  - **R2 single-use `Phi` incoming transfer exception (S3.5, including `Vec` from S4.1 and `Dict`
    from S4.2)**: when the source value of a `Phi` incoming value is a `String`, `Vec`, or `Dict`
    and all four guards hold, the emitter **skips the edge's R2 retain** and transfers the source
    value's reference directly to the `Phi`. The four guards are: ① the value type is
    `String`/`Vec`/`Dict`, and its only use in the whole function is this incoming value (a `Drop`,
    `Ret`, call argument, or use by another Phi all count as uses); ② the value is defined in the
    incoming value's predecessor block; ③ the predecessor has only one successor, and the edge is
    unconditional (the predecessor ends in a `Jmp` to the beginning of the successor, or layout
    falls through to the next block—the `if` else arm is the latter: the block ends without a `Jmp`
    instruction); ④ the `Phi` is located in that successor block. After the transfer, the source
    value has no remaining use in the function and therefore has no copy to release; unmatched
    incoming values retain the original edge-retain semantics (the source value's reference still
    has a release point). Closure-typed incoming values are outside this exception.
  - **R3 return transfers**: a callee's `Ret` hands the reference to the caller, and the
    `Call`/`CallDyn` destination adopts it. Borrowed operands have two conventions: a closure value
    (transfer semantics) in `Ret` is rejected with a location because it would hand over a reference
    the callee does not own; a `String` (RFC-009's duplication table: `Arc<str>`) and `Vec`/`Dict`
    container handle in `Ret` is a **copy**, so the emitter retains before handing it over and the
    caller adopts its own reference (container handles are shared heap objects, like `String`; if
    the source slot was moved, the implicit local-slot exit release described previously applies).
  - **R4 release takes the value**: `Drop(Value)` releases the reference held by the value and
    removes the value from the emitter's value table (the IR guarantees no later reads; another read
    fails loudly). `Drop(Local)` follows #614's unique fact (exactly one per slot, at scope exit,
    with no later reads) and releases a slot with an object header and writes zero (S3.3);
    `Drop(Global)` has the same form—read slot value → release → write zero to the slot—while scalar
    globals are no-ops (S3.4). Environment fields are not a `Drop` form: string fields are released
    by the environment destructor when the environment count reaches zero (S3.4); container
    element/entry areas are released by the container destructor when the count reaches zero
    (S4.1/S4.2; see “Container (Vec)” and “Container (Dict)”).
- **Test diagnostics channel**: with `YX_RC_TRACE=1`, the runtime writes one
  `yx-rc: alloc=<n> free=<n> live=<n>` line to stderr, poisons payloads after release, and reports
  errors and exits for double release or retaining an already released object; without the variable,
  it produces no output. This channel serves only the criteria and does not change stdout, exit
  codes, or the public contract.
- **Coverage boundaries**: Allocation coverage includes closure environments, owned strings, `Vec`
  containers (S4.1), and `Dict` containers (S4.2). After #614, local slots with object headers are
  reclaimed through scope-exit `Drop(Local)` or S3.6's implicit exit release; frame-prefix drops are
  rejected by analysis rule D1, and scalar slots are no-ops; from S3.4, closure-environment owned
  fields are reclaimed with the environment; from S4.7, container/`Struct` globals are
  program-lifetime heap roots—module-init stores transfer, function-level assignments copy and
  release the old root, and the roots are released once before `main` returns and once by the
  `atexit` fallback (idempotently), as asserted by `test_native_*_global_matches_vm` for alloc ==
  free. `Drop(Global)` consumption has landed, but lowering still does not produce that form; this
  is no longer a prerequisite for container/`Struct` global reclamation. Conservative gaps for dead
  defs, wrapped values, and `Ret`-anchored values still leak rather than release early. The phi-only
  gap has narrowed only to the four S3.5 guards: values defined outside the predecessor block,
  predecessors with multiple successors or conditional edges (even if deduplication leaves one
  block-level successor), values used by multiple Phis, and Closure-typed incoming values retain
  under R2 and then leak (leak only, no early release); the implementation does not claim that all
  phi-only leaks are fixed. The reclamation claim is that “the value path (including Phi single-use
  edges matched by S3.5), local slots (S3.3, S3.6 reassignment old-value release, and implicit exit
  release without `Drop(Local)`), env fields (S3.4), containers (S4.1/S4.2: handle paths and
  element/entry areas according to their respective release facts/container destructors), and
  container/`Struct` global roots (S4.7: release before `main` returns/atexit) are reclaimed
  according to their respective release facts.” Known container-side boundaries: `Vec` growable
  append (writing `idx == len`) and `Dict` key membership `contains` are supported; `std.list`
  `push`/`append`/`len`/`contains` are supported after mono specialization; iteration/nested
  containers, runtime-length construction, remaining `std.list`/`std.dict` library functions, and
  `d.length` field access are outside the supported set (library functions are rejected with a
  location at the call site); explicitly unknown `String` index results are read as borrows (the IR
  has no release fact), and acquire their own reference only in transfer positions; conservative
  dead-def and wrapped-value gaps remain “leak only, no early release.”

### Closure Value (Batch 5.1 Phase One/S6.2a/S6.2b Captures)

- A function value has the memory shape `{ i8* fnptr, i8* envptr }` (`{ ptr, ptr }` struct); a
  non-capturing closure's `envptr` is null.
- The closure function's ABI has one additional hidden `env` pointer (`ptr`) in the **first**
  position; its remaining parameters and return type are the same as an ordinary function's. A
  non-capturing function body does not read it.
- `CallDyn` reads the two fields, passes the `envptr` as the first argument and the remaining
  arguments by value, and performs an indirect call through the `fnptr` function pointer; the return
  type comes from the target value table/slot type.
- The environment layout (S6.2a) uses the same convention as `FnView::env_len` in
  `src/middle/ir/verify.rs`: the closure frame's prefix `0..env.len()` is populated from the
  environment, and IR parameters occupy `env.len()..env.len() + params.len()`; `LoadUpvalue(i)`
  reads `env[i]`. This is bit-for-bit consistent with the VM's `final_args = env + args`
  (`Frame::with_args` places actual arguments in `slots[0..]`), so both backends read the same
  slots.
- The layout has only one source, the creation site: the existing type facts of `MakeClosure.env`
  operands (the value table's `ValueInfo.ty`, typed slots, and constants). Available field types are
  `Int`/`Bool`/`Float`/`String` (`String` fields are `{ ptr, len }`) and
  `Vec`/`Dict`/`Tuple`/`Struct` handles (S6.2b; fields are `ptr`). Every creation site for the same
  closure target must agree bit for bit or it is rejected with a location.

### Closure Environment (Curry)

- **Heap environment**: when `MakeClosure` executes, it calls `__yx_rt_env_alloc` to allocate a
  structure shaped by the layout (`{ i64 }`, `{ i1 }`, `{ f64 }`, `{ i8*, i64 }`, and similar
  literal structs), then stores the env operands **individually by value**, and the function value
  holds only that pointer. Byte size uses the target data layout's `store size` rather than manually
  calculated offsets; the module receives the target triple and data layout before emission, so the
  two do not calculate different ABIs.
- **Allocation failure** is handled by `__yx_rt_env_alloc`, which writes to stderr and exits with
  code 1—returning null would let subsequent field writes pass through a null pointer and silently
  produce incorrect values.
- **Reclamation (S3.1/S3.4)**: the environment is a reference-counted object with an object header.
  The creation point adopts one reference (refcount = 1), copy points retain, `Drop(Value)`
  releases, and the runtime frees the object when the count reaches zero. Accounting rules R1–R4
  appear under “Heap Object Header and Reference Counting” in “Runtime ABI Contract (First
  Version).”
- **Field reclamation (S3.4/S6.2b)**: an owned environment field is one reference held by the
  environment object. Storing a field at the creation point retains it once; when the environment
  count reaches zero, the runtime first calls the **environment destructor** (`void(ptr)` in the
  object header's destructor slot), which releases every owned field exactly once (`String` uses its
  `{ptr, len}` handle; `Vec`/`Dict`/`Tuple`/`Struct` use `ptr` handles), and only then poisons and
  frees the object. The emitter generates the destructor from the env layout, caches it by closure
  target, emits it once per target with internal linkage, and registers a null destructor for
  layouts without `String` fields; the runtime entry point does nothing for null.
  `Int`/`Bool`/`Float` fields do not participate in reference counting, and the destructor does not
  touch them. The value read by `LoadUpvalue` remains a new holder (retain remains unchanged).
- **Local-slot reclamation boundary (S3.3/#614)**: L3's unique release fact guarantees exactly one
  `Drop(Local)` per slot, at scope exit, with no later read on any path; L4 no longer filters and
  instead releases slots with object headers and writes zero, while scalar slots are no-ops; local
  assertions D1, D2, and D3 reject frame-prefix releases, duplicate drops for one slot, and reads
  after a drop. Writing zero is a fallback: if an upstream fact is broken, reading a released slot
  becomes a deterministic empty value rather than a dangling-pointer UAF.
- **Read-only**: curry environments have no write path, and `StoreUpvalue`/`CloseUpvalue` are
  rejected with a location (see the rejection boundaries).
- **Cross-invariant with String (S3.4 landed)**: a `String` field is copied by value as a borrowed
  view while also being one reference held by the environment object—environment creation retains
  every `String` field and environment destruction releases them, and the two must be paired: a
  missing retain leaves the environment field dangling after release, while a missing release
  prevents the count from reaching zero. Literal fields do nothing on either side because of the
  immortal sentinel.
- Criteria: `test_native_curry_env_matches_vm` (VM and O0/O2 exit codes and stdout are byte-for-byte
  identical); `test_native_curry_env_is_freed_when_closure_dies`,
  `test_native_curry_env_copy_keeps_environment_alive`, and
  `test_native_curry_env_passed_as_argument_is_not_freed_by_callee` (alloc == free);
  `test_native_curry_env_local_slot_is_released_exactly_once` (a named local slot releases exactly
  once), `test_native_curry_env_string_field_is_released_with_environment` (a `String` field is
  reclaimed with the environment),
  `test_native_closure_env_with_two_string_fields_is_released_exactly_once` (each of two fields
  releases once), `test_native_curry_env_without_string_fields_is_not_released_extra` (an
  environment with no fields does not release extra), and
  `test_native_closure_env_copy_releases_fields_with_last_reference` (synthetic IR: fields release
  with the final environment reference);
  `test_native_local_slot_in_loop_body_is_released_each_iteration` (the loop body releases on every
  iteration); `test_native_expression_lambda_load_upvalue_matches_vm` pins value reads through the
  same `LoadUpvalue` path.

### Container (Vec, S4.1)

- **Value shape**: `Vec(T)` is a **container-state-block** pointer handle (LLVM `ptr`). A 32-byte
  object header precedes the state block (`data`/`len`/`cap`/`elem_size`), and the element data area
  is allocated separately. Neither length nor data pointer is part of the value shape: the handle is
  a shared heap object, and copying only copies the pointer (R2 retain); append/growth mutates the
  same state block, so **all aliases see** the new length and data address. Growth reallocates the
  data area, and the emitter retrieves `data` from the state block on every index
  (`__yx_rt_vec_data`) instead of caching the address by value. T accepts only the four scalars
  `Int`/`Bool`/`Float`/`String`; nested containers, `Dict`/`Set`/structs, and closure elements are
  rejected with a location in the analysis layer, without guessing layouts.
- **Allocation**: `AllocArray` accepts only **constant lengths** (list literals), and the emitter
  uses the target data layout to obtain the element's store size and calls
  `__yx_rt_vec_alloc(elem_size, len, destroy)`. Initial capacity is at least four elements (or `len`
  when larger), and the data area is zero-initialized in full (calloc), so an empty element in
  `Vec(String)` is `{ NULL, 0 }`. The header's `size` is the **state-block byte size**; the element
  count is provided only by the state block's `len`—the runtime does not store another copy of the
  length in the header. Destructor slot: scalar containers register `__yx_rt_vec_destroy` (freeing
  the data area), and `Vec(String)` registers `__yx_rt_vec_string_destroy` (releasing elements
  individually and freeing the data area).
- **Indexing and appending**: the read path checks `0 <= idx < len` (`__yx_rt_vec_read_check`),
  while the write path checks `0 <= idx <= len` (`__yx_rt_vec_write_check`); `idx == len` is an
  **append**—the runtime grows by at least 2× (zeroing the new capacity range), increments `len`,
  and then writes, producing the same result as the VM's `StoreElement` on `List`. Negative indices,
  reads with `idx >= len`, and writes with `idx > len` all produce E6003, and failure diagnostics
  compare only the E code, file, and line. Writing to an existing slot is an **in-place write**
  (visible through aliases): a `String` element retains the new value, overwrites, and then releases
  the old value; the old value in an append slot is the zero-initialized null and release is a
  no-op; scalar elements are written directly. Reading a `String` element produces a **new holder**
  (R2 retain), paired with the `Drop(Value)` inserted by lowering for the index result.
- **Borrowing rule (index result explicitly unknown in the value table)**: lowering's forward type
  inference does not cover index forms, so `LoadIndex`'s `ValueInfo.ty` is often explicitly unknown
  and the IR has no `Drop(Value)` release fact for it. The analysis layer determines the element
  type from the instruction form (`instruction_typed_values`) and marks a read-only `String` result
  as borrowed (`borrowed_index_results`): the read does not retain, and consumption points treat it
  as borrowed; read-only consumption (comparison/printing/length/writing into another holder, where
  that holder retains) therefore does not leak and does not require a fabricated release point. In
  transfer positions (`Ret` under R3 or a single-use `Phi` incoming value), it still acquires its
  own reference; dropping a borrowed result is rejected with a location.
- **Length**: `StringLength` on a `Vec` is the element count (consistent with the design document's
  “two user-visible notions of length”; the byte-count form for `String` has no producer in this
  slice and is rejected with a location).
- **Reclamation**: the handle path and element area are accounted for separately according to
  release facts—copies retain; `Drop(Value)`/`Drop(Local)` release and, when the count reaches zero,
  the container destructor releases elements individually; a borrowed `Ret` is a copy, while an
  owned `Ret` is a transfer. A moved local slot has no `Drop(Local)` fact (the ownership layer
  records the move as “source slot transferred”), while the AOT call ABI is a borrow—these slots
  receive one release at scope exit from the emitter (see “R2 implicit local-slot exit release”
  under “Heap Object Header and Reference Counting”), and the slot is zero-initialized in the entry
  block. The `Phi` single-use incoming transfer rule (S3.5) also applies to `Vec`. Criteria
  `test_native_vec_string_elements_are_released_exactly_once`,
  `test_native_vec_borrowed_element_read_is_not_leaked`,
  `test_native_vec_string_element_returned_is_owned_exactly_once`, and
  `test_native_vec_phi_single_use_transfer_releases_exactly_once` assert alloc == free and live == 0
  under O0/O2.
- **Coverage boundaries**: allocation covers only list literals and container construction (constant
  lengths); **growable append is supported** (writing `idx == len`, growing by at least 2× and
  remaining visible through aliases). Iteration/`contains`/nested containers/runtime-length
  construction (`Vec(T)()`'s `len = n`) remain for later slices. Since lowering (b4635bfe0),
  `std.list`'s `push`/`append` expand directly at the call site into a trailing write
  (`StringLength` + `StoreIndex`), and the IR no longer produces protocol calls; AOT executes them
  through the existing “write `idx == len`” path with the same result as the VM (the 2026-12-16
  decision changes the supported set from location-bearing rejection to equivalent execution);
  `len`/`contains` and other specialized functions are analyzed and emitted as ordinary functions by
  AOT after mono specialization; the remaining `std.list` library APIs remain subject to the
  call-site supported-set boundary, and instruction-level growable append can directly write
  `xs[xs.length] = v`.

### Container (Dict, S4.2)

- **Value shape**: `Dict(K, V)` is a **container-state-block** pointer handle (LLVM `ptr`). A
  32-byte object header precedes the state block (`data`/`len`/`cap`/`key_kind`/`value_kind`), with
  `kind` = `Dict` (5), and the entry area is allocated separately. Neither length nor entry pointer
  is part of the value shape: the handle is a shared heap object, and copying only copies the
  pointer (R2 retain); insertion/update mutates the same state block, so **all aliases see** the new
  entry. K accepts only `Int`/`Bool`/`String`, and V accepts `Int`/`Bool`/`Float`/`String`; nested
  containers, aggregate/closure keys and values, and `Float` keys are rejected with a location in
  the analysis layer, without guessing layouts.
- **Entry layout**: the entry area contains contiguous `[key slot][value slot]` records, with slot
  width determined only by the kind tag (`Int`/`Bool`/`Float` are 8 bytes, `String` is 16 bytes as
  `{ptr, len}`), and the entry stride is key-slot width plus value-slot width. The layout is a
  **single source of truth** in the runtime: the emitter does not perform GEPs into the entry area
  and instead materializes keys/values in **stack slots preallocated in the entry block** (one slot
  each for key and value—`Dict(String, String)` does not share them even when the types match, or a
  later value would overwrite an earlier key) before passing pointers to runtime entry points.
  Indices inside loops do not use a dynamic `alloca` per iteration.
- **Kind tags** (a constant table shared across the ABI) are identical between the emitter's
  `ContainerScalar::runtime_slot_tag` and runtime `YX_DICT_SLOT_*`: `Int` = 0, `Bool` = 1, `Float` =
  2, and `String` = 3. Key positions contain only 0/1/3, while value positions contain 0..3.
- **Allocation and capacity**: `__yx_rt_dict_alloc(key_kind, value_kind)` allocates the state block
  and a zero-initialized entry area with capacity for at least four entries (calloc). Destruction
  registers `__yx_rt_dict_destroy`, which releases entries according to the state block's key/value
  kinds and then frees the entry area. Inserting at capacity grows by at least 2×, and the new
  capacity range is zeroed.
- **Lookup/insertion/update**: linear lookup compares keys according to kind—`Int`/`Bool` read back
  8-byte values for comparison, while `String` compares `{ptr, len}` **content** (equivalent to VM
  HashMap key equality and not address-based). Inserting a missing key retains the new key/value;
  when an existing key is matched, the implementation **retains the new value, overwrites, and then
  releases the old value** (the count remains net zero when old and new are the same object,
  avoiding a self-release). Duplicate keys use last-wins. A missing-key read reports E6008
  `key not found: {key}` plus the location (matching the VM's `format!("{}", key)` convention:
  decimal `Int`, `true`/`false` for `Bool`, and raw bytes for `String`) and exits with code 1.
- **contains and length**: `Contains` opens only Dict key membership (true on a hit and false on a
  miss, with no error; a null handle acts as an empty dictionary); `StringLength` on a Dict is the
  entry count.
- **Reclamation**: the handle path and entry area are accounted for separately according to release
  facts—copies retain; `Drop(Value)`/`Drop(Local)` release and, when the count reaches zero, the
  container destructor releases keys/values entry by entry; a borrowed `Ret` is a copy, while an
  owned `Ret` is a transfer. A moved local slot receives one release at scope exit from the emitter.
  The `Phi` single-use incoming transfer rule applies equally to `Dict`. Criteria
  `test_native_dict_string_values_are_released_exactly_once`,
  `test_native_dict_owned_string_key_is_released_exactly_once`,
  `test_native_dict_alias_copy_releases_with_last_reference`, and
  `test_native_dict_phi_transfer_releases_exactly_once` assert alloc == free and live == 0 under
  O0/O2.
- **Source-level boundaries**: dictionary literal keys may only be string literals (the parser's
  Dict grammar), and `{}` is an empty block rather than an empty dictionary (Plan B in SPEC syntax
  §1.6.4; an empty dictionary requires `std.dict.new()`, and `std.dict` is outside this slice);
  `d.length` field access is rejected by the frontend with E1053. Therefore `Int`/`Bool` keys, empty
  dictionaries, entry-count reads, and owned `String` keys are driven directly through the emitter
  by **synthetic IR** criteria: `test_native_dict_int_key_ir_module_matches_expected_behavior`,
  `test_native_dict_empty_literal_ir_module_length_and_membership`,
  `test_native_dict_empty_literal_missing_key_reports_e6008`,
  `test_native_dict_owned_string_key_is_released_exactly_once`, and
  `test_native_dict_float_key_ir_is_rejected_with_location`.
- **Coverage boundaries**: iteration, nested containers, and runtime-length construction remain for
  later slices; `std.dict` library functions (`get`/`set`/`len`, etc.) are outside the supported set
  and are rejected with a location in the analysis layer at the call site.

### Container (Tuple, S4.3)

- **Value shape**: `Tuple(...)` is a payload-pointer handle to a fixed field area (LLVM `ptr`); the
  32-byte object header has `kind` = `Tuple` (6), and the field area is arranged according to the
  field order of `TupleShape`. There are 1–4 fields, accepting only `Int`/`Bool`/`Float`/`String`;
  nested tuples and `Struct`/`Set`/`Dict` fields are rejected with a location in the analysis layer.
- **Type table**: `TupleShape` is the same value in the analysis and emission layers
  (`[ContainerScalar; 4]` plus length), and field types do not have a second duplicated list; field
  layout uses the target data layout's store size rather than a manually calculated ABI.
- **Allocation and destruction**: `__yx_rt_tuple_alloc(bytes, destroy)` allocates a 32-byte header
  plus a zero-initialized field area and returns a payload pointer with refcount = 1; `destroy` is
  the shape-specific `void(ptr)` generated by the emitter, and before poisoning/freeing at a zero
  count it releases `String` fields individually; layouts without `String` fields register null.
  `String` fields are retained before `NewTuple` stores their values (R2), paired with destructor
  releases.
- **Indexing**: `LoadIndex` accepts only compile-time constant indices; lowering places literal
  indices in `Load` temporary values, and the analysis layer accepts both direct constants and
  recorded constant definitions. Source-level out-of-range indices are rejected by the frontend with
  E1041; synthetic IR constant out-of-range indices are rejected with a location by the analysis
  layer (tuple fields are heterogeneous, so a runtime index cannot determine the result type).
- **Reclamation and boundaries**: handles follow R1–R4; `Drop(Value/Local)`, R2 copies, R3 returns,
  and single-use `Phi` incoming transfers apply equally to tuples. Tuples are supported as
  parameters/return values; tuple globals are reclaimed by S4.7's exit hook; runtime indexing is
  rejected with a location. Criteria: `test_native_tuple_arities_and_alias_match_vm`,
  `test_native_tuple_string_fields_are_released_exactly_once`,
  `test_native_tuple_parameter_and_return_match_vm`,
  `test_native_tuple_nested_field_is_rejected_with_location`, and
  `test_native_tuple_global_matches_vm`.

### Container (Struct, S4.5/S4.6)

- **Value shape**: a `Struct` is a payload-pointer handle to a fixed field area (LLVM `ptr`); the
  32-byte object header has `kind` = `Struct` (7), and the field area is arranged according to the
  field sequence referenced by `StructShapeId` in the module-level `StructShapeTable`. Fields may
  recursively contain `Struct` (whose LLVM form is still `ptr`); the number of data fields is
  unlimited; fields accept `Int`/`Bool`/`Float`/`String`/nested `Struct`; zero data fields are a
  legal empty shape, while method fields remain rejected with a location at the construction point.
- **Constructors**: the IR form of a non-generic construction call `Point(...)` is a `Call` to the
  type name; the analysis layer uses the shared builder in `middle/lower/constructor.rs` to
  pre-generate a `FunctionIR` containing `Load -> CreateStruct -> Ret`, registers its signature, and
  emits it as an ordinary internal function. Generic type construction (`Box(7)`) has no
  mono-specialized function, so the analysis layer synthesizes the instance shape from call-site
  actual types and registers it; the emitter shares `emit_struct_create` with `CreateStruct` and
  allocates directly. A constructor return is a **transfer** of the new object: `Ret` does not
  retain as a borrow, and the exit does not perform an implicit container-slot release.
- **Type resolution**: `TypeRef("Point")` and `MonoType::Generic{name: "Box", args}` in function
  signatures/value tables are resolved through the module type-declaration table; generic instances
  derive the field shape through the declaration's `generic_params` → actual-argument substitution
  table. Automatic borrowing wraps field-write receivers in `Ref<Struct>`, and the analysis layer
  maps only Struct transparently.
- **Allocation and destruction**: `__yx_rt_struct_alloc(bytes, destroy)` allocates a 32-byte header
  plus a zero-initialized field area and returns a payload pointer with refcount = 1; the destructor
  slot is filled by the shape-specific `void(ptr)` generated by the emitter. At a zero count, it
  first calls the destructor (releasing `String` fields and nested Struct field handles) and then
  frees the payload and header.
- **Field reads/writes**: `LoadField`/`StoreField` use a runtime data index for `field` (already
  converted by lowering using `runtime_field_index`) and perform typed GEPs according to the shape.
  Owned fields (`String`/nested Struct) are retained or borrowed on reads according to release
  facts, and writes retain the new value and release the old value; field reads/writes operate in
  place on the shared handle and do not create a new object.
- **Equality**: `Eq`/`Ne` perform a field-by-field AND according to the recursive shape; identical
  handles short-circuit to equal; `String` compares by content, `Float` by the VM container
  `deep_eq` bit pattern, and nested Struct recursively. Ordering comparisons remain unsupported.
- **Method receiver (S4.8)**: `self: &Type`/`&mut Type` in a `Type.method` signature transparently
  maps `Ref<TypeRef("Point")>` to `ScalarType::Struct` during signature resolution. Borrowed
  parameter slots in the frame prefix are recorded in `borrowed_frame_slots`; SSA values read from
  those slots are recorded in `borrowed_values`, and the emitter skips copy retains and `Drop`
  releases for them; if such a value is returned, one retain is added under R3's copy semantics. An
  `&mut` method writes fields directly to the shared handle, and callers observe the new value after
  it returns; a temporary receiver is released by the caller.
- **Reclamation and boundaries**: handles follow R1–R4; `Drop(Value/Local)`, R2 copies, R3 returns,
  and single-use `Phi` incoming transfers apply equally to structs. Structs are supported as
  parameters/return values and `Phi` merge values; Struct globals are reclaimed by S4.7's exit hook;
  `Ref<Struct>` method receivers are within S4.8's supported set, while other `Ref<T>` signatures
  are rejected in the analysis layer; structs as `Vec`/`Dict`/`Tuple` elements, runtime field
  indexing, and ordering comparisons are rejected with a location in the analysis layer. See the
  S4.5 item under “Construction Order” for criteria; backend unit criteria cover field-shape
  acceptance/rejection.

### Comparison, Floating-Point, and Console Entry Points (Batches 4.1/4.5/4.6 and S4.4 Implemented)

| Entry point                    | Signature                                          | Semantics                                                                                                                                                                                                                                                                                                            |
| ------------------------------ | -------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `__yx_rt_str_eq`               | `i64(i8*, i64, i8*, i64)`                          | Returns 1 when lengths match and bytes are equal, otherwise 0                                                                                                                                                                                                                                                        |
| `__yx_rt_str_cmp`              | `i64(i8*, i64, i8*, i64)`                          | Returns -1/0/1 by UTF-8 byte lexicographic order                                                                                                                                                                                                                                                                     |
| `__yx_rt_str_contains`         | `i64(i8*, i64, i8*, i64)`                          | Substring test: an empty needle is always true; scans bytewise using explicit lengths; returns 1 on a match, otherwise 0                                                                                                                                                                                             |
| `__yx_rt_str_starts_with`      | `i64(i8*, i64, i8*, i64)`                          | Prefix test: an empty prefix is always true; a haystack shorter than the prefix returns 0; returns 1 on a match                                                                                                                                                                                                      |
| `__yx_rt_str_ends_with`        | `i64(i8*, i64, i8*, i64)`                          | Suffix test: an empty suffix is always true; a haystack shorter than the suffix returns 0; returns 1 on a match                                                                                                                                                                                                      |
| `__yx_rt_floor_mod_f64`        | `f64(f64, f64)`                                    | Floor modulo: the sign follows the divisor (`fmod` plus sign correction)                                                                                                                                                                                                                                             |
| `__yx_rt_print_i64`            | `void(i64, i64)`                                   | Decimal output; appends `\n` when the second argument is nonzero                                                                                                                                                                                                                                                     |
| `__yx_rt_print_bool`           | `void(i64, i64)`                                   | Outputs `true`/`false`; appends `\n` when the second argument is nonzero                                                                                                                                                                                                                                             |
| `__yx_rt_print_str`            | `void(i8*, i64, i64)`                              | Outputs raw UTF-8 bytes using explicit length; appends `\n` when the third argument is nonzero                                                                                                                                                                                                                       |
| `__yx_rt_print_space`          | `void()`                                           | A single space separator for multi-argument `print`/`println`                                                                                                                                                                                                                                                        |
| `__yx_rt_read_line`            | `{i8*, i64}()`                                     | Reads one line (removing `\n`/`\r\n`); returns an empty string at EOF and a newly allocated owned string otherwise                                                                                                                                                                                                   |
| `__yx_rt_int_to_string`        | `{i8*, i64}(i64)`                                  | Formats an Int in decimal and returns a newly allocated owned string                                                                                                                                                                                                                                                 |
| `__yx_rt_bool_to_string`       | `{i8*, i64}(i64)`                                  | Returns `true`/`false` as a newly allocated owned string                                                                                                                                                                                                                                                             |
| `__yx_rt_string_copy`          | `{i8*, i64}(i8*, i64)`                             | Copies a String and returns a newly allocated owned string                                                                                                                                                                                                                                                           |
| `__yx_rt_fs_temp_dir`          | `{i8*, i64}()`                                     | System temporary directory (`$TMPDIR` or `/tmp`)                                                                                                                                                                                                                                                                     |
| `__yx_rt_fs_mkdtemp`           | `{i8*, i64}(i8*, i64)`                             | Creates a temporary directory and returns its path (not automatically reclaimed)                                                                                                                                                                                                                                     |
| `__yx_rt_fs_tmpfile`           | `{i8*, i64}(i8*, i64)`                             | Creates an empty temporary file and returns its path (not automatically reclaimed)                                                                                                                                                                                                                                   |
| `__yx_rt_fs_read_file`         | `{i8*, i64}(i8*, i64)`                             | Reads a whole file and returns a newly allocated owned string; on error, emits E6007 and exits 1                                                                                                                                                                                                                     |
| `__yx_rt_fs_write_file`        | `i64(i8*, i64, i8*, i64, i64)`                     | Writes/appends a file (final parameter 1 = append); returns 1 on success; on error, emits E6007 and exits 1                                                                                                                                                                                                          |
| `__yx_rt_fs_stat`              | `i64(i8*, i64, i64)`                               | exists/is_file/is_dir (kind 0/1/2), returning 1/0                                                                                                                                                                                                                                                                    |
| `__yx_rt_fs_path_join`         | `{i8*, i64}(i8*, i64, i8*, i64)`                   | Joins paths: an absolute rel replaces base, and an empty base uses rel; returns a newly allocated owned string                                                                                                                                                                                                       |
| `__yx_rt_fs_path_basename`     | `{i8*, i64}(i8*, i64)`                             | Final component; root/dot/dotdot return empty                                                                                                                                                                                                                                                                        |
| `__yx_rt_fs_path_dirname`      | `{i8*, i64}(i8*, i64)`                             | Parent directory; a path without a separator returns empty                                                                                                                                                                                                                                                           |
| `__yx_rt_fs_path_extension`    | `{i8*, i64}(i8*, i64)`                             | Extension; a dotfile or a name without a dot returns empty                                                                                                                                                                                                                                                           |
| `__yx_rt_fs_mkdir`             | `i64(i8*, i64, i64)`                               | mkdir/mkdir_all (final parameter 1 = recursive); returns 1 on success; on error, emits E6007 and exits 1                                                                                                                                                                                                             |
| `__yx_rt_fs_rmdir`             | `i64(i8*, i64)`                                    | Removes an empty directory; on error, emits E6007 and exits 1                                                                                                                                                                                                                                                        |
| `__yx_rt_fs_remove`            | `i64(i8*, i64)`                                    | Removes a file (unlink); on error, emits E6007 and exits 1                                                                                                                                                                                                                                                           |
| `__yx_rt_fs_copy`              | `i64(i8*, i64, i8*, i64)`                          | Copies file content; on error, emits E6007 and exits 1                                                                                                                                                                                                                                                               |
| `__yx_rt_fs_rename`            | `i64(i8*, i64, i8*, i64)`                          | Renames/moves a file; on error, emits E6007 and exits 1                                                                                                                                                                                                                                                              |
| `__yx_rt_fs_read_dir`          | `ptr(i8*, i64)`                                    | Returns a sorted `Vec(String)` excluding `.`/`..`; elements are independent owned strings                                                                                                                                                                                                                            |
| `__yx_rt_fs_walk`              | `ptr(i8*, i64)`                                    | Performs depth-first traversal and returns a `Vec(String)` containing the directory entry itself and all descendant paths                                                                                                                                                                                            |
| `__yx_rt_math_abs_i64`         | `i64(i64)`                                         | Integer absolute value (INT64_MIN uses unsigned negation to avoid signed-overflow UB)                                                                                                                                                                                                                                |
| `__yx_rt_math_max_i64`         | `i64(i64, i64)`                                    | Larger integer value                                                                                                                                                                                                                                                                                                 |
| `__yx_rt_math_min_i64`         | `i64(i64, i64)`                                    | Smaller integer value                                                                                                                                                                                                                                                                                                |
| `__yx_rt_math_clamp_i64`       | `i64(i64, i64, i64, i8*, i64, i64, i64)`           | Integer clamp; `min > max` emits E6007 plus the location and exits 1                                                                                                                                                                                                                                                 |
| `__yx_rt_math_fabs`            | `f64(f64)`                                         | `fabs`                                                                                                                                                                                                                                                                                                               |
| `__yx_rt_math_fmax`            | `f64(f64, f64)`                                    | `fmax` (IEEE maxNum)                                                                                                                                                                                                                                                                                                 |
| `__yx_rt_math_fmin`            | `f64(f64, f64)`                                    | `fmin` (IEEE minNum)                                                                                                                                                                                                                                                                                                 |
| `__yx_rt_math_sqrt`            | `f64(f64)`                                         | `sqrt`                                                                                                                                                                                                                                                                                                               |
| `__yx_rt_math_floor`           | `f64(f64)`                                         | `floor`                                                                                                                                                                                                                                                                                                              |
| `__yx_rt_math_ceil`            | `f64(f64)`                                         | `ceil`                                                                                                                                                                                                                                                                                                               |
| `__yx_rt_math_round`           | `f64(f64)`                                         | `round` (rounds away from zero)                                                                                                                                                                                                                                                                                      |
| `__yx_rt_math_pow`             | `f64(f64, f64)`                                    | `pow`                                                                                                                                                                                                                                                                                                                |
| `__yx_rt_math_sin`             | `f64(f64)`                                         | `sin`                                                                                                                                                                                                                                                                                                                |
| `__yx_rt_math_cos`             | `f64(f64)`                                         | `cos`                                                                                                                                                                                                                                                                                                                |
| `__yx_rt_math_tan`             | `f64(f64)`                                         | `tan`                                                                                                                                                                                                                                                                                                                |
| `__yx_rt_str_len_codepoints`   | `i64(i8*, i64)`                                    | Code-point count (`std.string.len` semantics)                                                                                                                                                                                                                                                                        |
| `__yx_rt_str_concat`           | `ptr(i8*, i64, i8*, i64)`                          | Owned-string concatenation: allocates a new object with a header and returns its payload pointer; **always allocates anew** (even empty operands do not reuse operand pointers, or releasing the result would free the operand buffer too); allocation failure writes to stderr and exits 1                          |
| `__yx_rt_str_index_of`         | `i64(i8*, i64, i8*, i64)`                          | First occurrence's **code-point index** (not byte offset); -1 if absent and 0 for an empty needle                                                                                                                                                                                                                    |
| `__yx_rt_str_char_code`        | `i64(i8*, i64, i64)`                               | Scalar value of the i-th code point; returns -1 for out-of-range or invalid UTF-8                                                                                                                                                                                                                                    |
| `__yx_rt_str_repeat`           | `ptr(i8*, i64, i64)`                               | Repeats the string the requested number of times and returns a newly allocated owned-string payload pointer; a negative count or length overflow writes to stderr and exits 1                                                                                                                                        |
| `__yx_rt_str_substring`        | `{i8*, i64}(i8*, i64, i64, i64)`                   | Slices the code-point interval `[start, end)`, clamping endpoints as the VM does; returns a newly allocated owned `{ptr, len}`                                                                                                                                                                                       |
| `__yx_rt_str_split`            | `ptr(i8*, i64, i8*, i64)`                          | Splits into a new `Vec(String)` handle; an empty separator splits by code point, while a nonempty separator preserves empty segments; elements are independent owned strings                                                                                                                                         |
| `__yx_rt_str_replace`          | `{i8*, i64}(i8*, i64, i8*, i64, i8*, i64)`         | Replaces every non-overlapping occurrence; an empty old string returns a newly allocated owned copy of the original; result-length overflow writes to stderr and exits 1                                                                                                                                             |
| `__yx_rt_str_trim`             | `{i8*, i64}(i8*, i64)`                             | Removes leading and trailing Unicode White_Space and returns a newly allocated owned string                                                                                                                                                                                                                          |
| `__yx_rt_env_alloc`            | `ptr(i64, ptr)`                                    | Allocates with a header and returns a payload pointer with refcount = 1; the second parameter is the environment destructor `void(ptr)` (releases only string fields according to the layout, or is null when there are none); failure writes to stderr and exits 1                                                  |
| `__yx_rt_retain`               | `void(ptr)`                                        | Takes one reference (object-header refcount +1); does nothing for null                                                                                                                                                                                                                                               |
| `__yx_rt_release`              | `void(ptr)`                                        | Releases one reference (calls the destructor, then poisons and frees when the count reaches zero); does nothing for null                                                                                                                                                                                             |
| `__yx_rt_register_global`      | `void(ptr)`                                        | Registers a module-level heap-root slot (the argument is the global variable's address); the first registration installs an `atexit` release hook, and the root table grows as needed                                                                                                                                |
| `__yx_rt_release_global_roots` | `void()`                                           | Releases every registered root slot: reads the slot value, writes NULL, and calls `__yx_rt_release`; called before main returns and by the `atexit` fallback, with repeated calls idempotent (a NULL slot is skipped)                                                                                                |
| `__yx_rt_vec_alloc`            | `ptr(i64 elem_size, i64 len, ptr destroy)`         | Container allocation: 32-byte header + state block (data/len/cap/elem_size) + a zero-initialized data area with capacity for **at least four elements**, returning a state-block pointer with refcount = 1; the third parameter is the container destructor; failure writes to stderr and exits 1                    |
| `__yx_rt_vec_data`             | `ptr(ptr handle)`                                  | Element data pointer: growth moves the data area, and each index retrieves it again instead of caching; returns null for null                                                                                                                                                                                        |
| `__yx_rt_vec_len`              | `i64(ptr handle)`                                  | Element count = the state block's `len`; a null handle returns 0                                                                                                                                                                                                                                                     |
| `__yx_rt_vec_read_check`       | `void(ptr handle, i64 index, location)`            | Read-path check `0 <= index < len`: an out-of-range index writes `error[E6003]` plus the source location and exits 1; returns normally in range                                                                                                                                                                      |
| `__yx_rt_vec_write_check`      | `void(ptr handle, i64 index, location)`            | Write-path check `0 <= index <= len`: when `index == len`, grows by at least 2× and increments `len` (VM append semantics); negative indices and `index > len` write E6003 plus the location and exit 1                                                                                                              |
| `__yx_rt_vec_destroy`          | `void(ptr handle)`                                 | Scalar-container destructor: frees the data area (the data area is not a managed object)                                                                                                                                                                                                                             |
| `__yx_rt_vec_string_destroy`   | `void(ptr handle)`                                 | `Vec(String)` container destructor: releases each element exactly once at a zero count, then frees the data area (registered in the object header)                                                                                                                                                                   |
| `__yx_rt_vec_eq`               | `i64(ptr lhs, ptr rhs, i64 elem_kind)`             | Vec content equality: compares handles, then lengths, then elements according to kind; returns 1 if equal and otherwise 0. `String` compares by content and `Float` by the VM deep_eq bit pattern; `elem_kind` shares one table with Dict slot tags                                                                  |
| `__yx_rt_dict_alloc`           | `ptr(i64 key_kind, i64 value_kind)`                | Dictionary allocation: 32-byte header + state block (data/len/cap/key_kind/value_kind) + a zero-initialized entry area with capacity for **at least four entries**, returning a state-block pointer with refcount = 1; destruction internally registers `__yx_rt_dict_destroy`; failure writes to stderr and exits 1 |
| `__yx_rt_dict_get`             | `ptr(ptr handle, i64 key_kind, ptr key, location)` | Performs a linear key lookup and returns the value-slot address; a missing key writes `error[E6008] key not found: {key}` plus the source location and exits 1; a null handle is treated as a missing key (`key_kind` is supplied by the call site for key formatting)                                               |
| `__yx_rt_dict_insert`          | `void(ptr handle, ptr key, ptr value)`             | Inserts or updates (duplicate key last-wins): String keys/values are retained in the entry area (the update path retains the new value → overwrites → releases the old value); a null handle writes to stderr and exits 1                                                                                            |
| `__yx_rt_dict_contains`        | `i64(ptr handle, ptr key)`                         | Key membership: returns 1 on a hit and 0 on a miss; a null handle returns 0 and does not release the key                                                                                                                                                                                                             |
| `__yx_rt_dict_len`             | `i64(ptr handle)`                                  | Entry count = the state block's `len`; a null handle returns 0                                                                                                                                                                                                                                                       |
| `__yx_rt_dict_destroy`         | `void(ptr handle)`                                 | Dictionary destructor: at a zero count, releases entries according to the state block's key/value kinds (only String participates in reference counting), then frees the entry area (registered in the object header)                                                                                                |
| `__yx_rt_tuple_alloc`          | `ptr(i64 bytes, ptr destroy)`                      | Tuple allocation: 32-byte header + a zero-initialized field area ordered by shape, returning a payload pointer with refcount = 1; the second parameter is the shape-generated `void(ptr)` destructor (releases only String fields, or is null when there are none); failure writes to stderr and exits 1             |
| `__yx_rt_struct_alloc`         | `ptr(i64 bytes, ptr destroy)`                      | Struct allocation (S4.5/S4.6): 32-byte header + a zero-initialized field area ordered by shape, with kind = Struct; `destroy` is the emitter-generated `void(ptr)` (releases String/nested Struct fields), or null when there are no owned fields; failure writes to stderr and exits 1                              |

- Module-level container/`Struct` globals (S4.7): a module-init `Store(Global)` is a transfer (no
  retain), while a function-level global assignment is a copy (release the old root, then retain the
  new value); after init, `emit_c_main` calls `__yx_rt_register_global` for every container/`Struct`
  global, and after the entry function returns it calls `__yx_rt_release_global_roots`. `String`
  globals remain borrowed views and are not registered as roots.
- All six `String` comparison operators use these two entry points: `Eq`/`Ne` compare
  `__yx_rt_str_eq`'s result with 0, while `Lt`/`Le`/`Gt`/`Ge` compare `__yx_rt_str_cmp`'s result
  with 0.
- Semantics are **content** comparisons: they read only the bytes referenced by `{ptr, len}` and do
  not inspect addresses.
- Pointer identity is **unobservable** at the language level: from S3.2 onward, each literal is a
  read-only global with a 32-byte object header (the header must immediately precede the payload, so
  literals are no longer mergeable `.rodata.str1.1` string constants), and owned strings allocate
  separately for every concatenation—two `String` values with the same content may have different
  addresses. Equality and ordering always use the runtime content-comparison entry points
  (`__yx_rt_str_eq`/`__yx_rt_str_cmp`), with criteria `test_native_string_equality_matches_vm` and
  `test_native_string_phi_merge_compares_by_content`.
- Container equality (S4.4): `Vec` uses `__yx_rt_vec_eq`; `Tuple` is compared field by field in the
  emitter (identical handles short-circuit, while different handles require all fields to be equal).
  `String` elements/fields compare by content; `Float` elements/fields compare by the VM container
  deep_eq bit pattern (`NaN == NaN`, `0.0 != -0.0`), which differs from scalar `Float` IEEE `fcmp`
  semantics. `Dict` equality remains unsupported.
- `Int` and `Bool` comparisons are still emitted directly as LLVM `icmp` without entering the
  runtime; `Float` comparisons use `fcmp`, with `Ne` using unordered `UNE` and the others using
  ordered predicates, so `NaN` compares unequal to every value (including itself) and all four
  ordering comparisons are false—consistent item by item with the VM's Rust `f64` comparisons.
- `__yx_rt_floor_mod_f64` uses `fmod`, and the build compiles it with the system C toolchain and
  **explicitly links `-lm`**, without relying on the target environment's default library
  combination. A `NaN` input or a zero divisor returns `NaN`, matching the VM's
  `crate::util::arith::floor_mod_f64`.
- The VM's `exec_compare` `String` branch uses Rust `str` comparison (byte order), and this
  section's entry points produce the same result.

### Error ABI (Current State)

- Runtime entry points that may fail receive a location at the end of their arguments:
  `i8* file, i64 file_len, i64 line, i64 column`.
- The observable failure surface is fixed as `error[E%04llu]: message`, ` --> file:line:column`, and
  exit code 1. Equivalence criteria compare only the E code, file, and line, not translated text.
- Batch 4.1 adds no error channel and no `trap` instruction; when later slices unify failure entry
  points, the observable surface remains unchanged.
- The authoritative source of error codes is `src/util/diagnostic/codes/`; the runtime aligns codes
  and locations without duplicating diagnostic wording.

### Reserved Space for Later Slices

The following shapes are fixed in this section and implemented by each respective slice; changing
these shapes is an external contract change and requires separate review.

- **Containers**: shared heap objects gain headers (kind, length, reference count), copies share
  state, and in-place writes are visible through aliases; inline value semantics must not be used.
  Layout facts come from `TypeDeclBody.fields` and `ValueInfo.ty`. **S4.1 has landed the first
  `Vec(T)` slice** (list literals, indexed reads/writes, growable append, `.length`, and element
  ownership; see “Container (Vec)”); **S4.2 has landed the first `Dict(K, V)` slice** (literals, key
  lookup/write, `contains`, `.length`, E6008 missing-key errors, `String` key/value ownership, and
  aliasing; see “Container (Dict)”); **S4.3 has landed the first `Tuple` slice** (1–4
  scalar/`String` fields, constant indices, and field ownership; see “Container (Tuple)”); **S4.4
  has landed container equality** (`Vec`/`Tuple` `Eq`/`Ne`); **S4.5 has landed `Struct`, and S4.6
  extends it to `String`, nesting, arbitrary field counts, generic instances, and recursive
  equality** (construction calls, field reads/writes, parameters/returns/`Phi`, and handle
  ownership). `Set`/`Range`, iteration/nested containers, and the remaining `std.list`/`std.dict`
  library functions remain for later slices; `std.list` `push`/`append`/`len`/`contains` entered the
  supported set with S4.9. The IR form of struct constructors (`Load`/`CreateStruct`/`Ret`) has been
  consolidated at the single synthesis point in `middle/lower/constructor.rs`: the bytecode
  translator consumes that `FunctionIR`, while AOT pre-generates the same blocks into an internal
  constructor during analysis; the S4.5 Struct value type is connected. Synthesis itself is no
  longer duplicated in each backend's translator.
- **Constructors in IR (Approach A, an independent refactor batch, deferred)**: under the current
  Approach B, synthesis logic is consolidated only in `middle/lower/constructor.rs`, and
  constructors are still not formal functions in `ModuleIR`. If a third consumer appears,
  constructors need to participate in IR-level optimization/snapshots, or other backends also need
  to consume `Struct`, separately promote constructors to first-class IR function bodies; first
  decide the representation (whether `TypeDecl` carries the constructor body, type metadata moves
  out of `FunctionBody`, or the constructor becomes an independent `Code` function with rewritten
  call targets). This refactoring does not belong in the Struct type slice and does not pre-stage
  half of an IR representation in Approach B's commits.
- **Closures**: the `{ fnptr, envptr }` representation and hidden-env-pointer ABI were fixed by
  Batch 5.1 and S6.2a (see “Closure Value” and “Closure Environment (Curry)”). Environment release
  landed in S3.1; the environment layout for `spawn` captures remains unsettled (S9; the `Spawn`
  instruction itself is currently rejected).
- **FFI**: an independent C ABI conversion layer marshals according to the target ABI; Rust enums
  and closure layouts must not be treated as C layouts. The VM's current C mechanism implements only
  `() -> i32` and requires a preloaded library, and the real signature has no equivalent oracle in
  the VM.
- **Spawn**: begin with sequential execution—the `Spawn` of an empty closure list is a degenerate
  instruction (matching VM Embedded mode), targeting a single-threaded executor that consumes the
  `ExecutionPlan`; the thread scheduler is a separate decision.
- **Ownership and release**: closure environments (S3.1), owned strings (S3.2), local slots
  reclaimed under #614's unique release fact (S3.3), closure-environment fields (S3.4), containers
  (S4.1/S4.2/S4.3), and container/`Struct` global roots (S4.7) have landed; emission consumption of
  `Drop(Global)` has also landed (S3.4), but lowering has no producer, so reclamation of `String`
  global slots remains unsupported. Release of `String` global slots and `spawn`-captured
  environments remains unsettled (see “Heap Object Header and Reference Counting”). AOT does not
  claim that other forms release resources according to the contract.

### Relationship to Other Documents

This section is the sole authority for the runtime interface, and the measured entry points in
`src/backends/llvm/runtime.c` follow it. Platform ABI and release thresholds are covered by RFC-018
Appendix B and “Release and Rollback.”

## How to Determine Equivalence Between the Two Backends

The verifier compares **VM/native O0/native O2** at the same revision, for the same target and
input. Reuse the three expected-outcome categories of the
[corpus probe](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/examples/corpus_probe.rs):
normal behavior, compilation errors, and runtime errors. Record compilation and runtime exit
statuses separately to avoid misclassifying “it did not compile” as “it failed at runtime as
expected.” Supported corpus entries must not be skipped.

| Error to prevent                                        | Input and decision                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Integer semantics become LLVM's default behavior        | Use function arguments to force runtime computation: `-7 % 3 == 2` and `7 % -3 == -2`; division by zero reports E6001, adding one to the maximum signed integer reports E6007, and dividing the minimum value by -1 follows the overflow diagnostic. Do not emit unprotected `sdiv` or treat bare `srem` as mathematical modulo. Existing comparisons: [modulo](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/01-syntax/basics/modulo_math.yx), [division by zero](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/div_zero.yx), and [overflow](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/int_overflow.yx). |
| Optimization changes behavior                           | Compare O0 and O2 observable values, error paths, and the VM separately. When expanding floating-point support, add NaN, signed zero, and mixed numeric operations; do not enable fast-math assumptions that alter these results. Passing the LLVM verifier only proves structural validity.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Ordering or location errors are hidden by normalization | Compare exit codes, output, and structured diagnostic codes, files, and lines; do not compare translated text, machine code, or the full text of LLVM IR. Existing probes sort standard output by line; initialization, destruction, and other ordered side effects use ordered event records or final-state assertions.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| Mistakenly treating “unsupported” as “passing”          | For each expansion, record supported corpus entries, expected-success counts, expected-error counts, unsupported features, and their corresponding construction batches. A backend rejection of an already supported entry is a regression; it must not be removed from the set to make the gate green. If the frontend rejects a program, neither build path produces a file.                                                                                                                                                                                                                                                                                                                                                                                                                                                   |

Continue to apply the equivalence criteria and the snapshot, corpus, and resource-budget rules from
the [implementer's handbook](../HOWTO.md). Use controlled mutation to prove that key probes are
effective; for example, replacing mathematical modulo with truncating remainder must make the
negative-operand cases fail. When adding the native path, do not update the VM baseline merely
because AOT produces a different result. If the language specification conflicts with the VM, record
a minimal source program and route it according to D59; do not have the backend adjudicate language
semantics on its own.

## Release and Rollback

- **Distinguish prototypes, restricted previews, and formal support.** A prototype proves only a
  single-platform path. A preview lists its supported range and explicit rejections in the release
  notes. Before formally supporting a target, reconcile every RFC-018 commitment, including
  standard-library dependencies, reflection metadata, and declared runtime modes; an undelivered
  item does not count as complete.
- **Accept each target separately.** After Linux ELF passes, separately verify Windows x64 MSVC COFF
  and macOS Mach-O. Compile, link, and run on each corresponding system; inspect architecture,
  dynamic-library dependencies, and FFI calling conventions. Record `x86_64-pc-windows-msvc`
  separately, as well as `x86_64-apple-darwin` and `aarch64-apple-darwin`. Record compilation time,
  artifact size, startup time, and runtime time separately; make no speed claims without
  measurements.
- **Action on failure.** Roll back unpublished slices by batch; do not release a platform that has
  not passed its gates, and retain bytecode as the default until the “Build Artifact Contract”
  migration conditions are met. Published explicit options continue to produce clear diagnostics and
  must not silently revert to bytecode. The default artifact switches according to the decided
  migration sequence; changing the result of an existing successful program, the public ABI, or a
  promised ABI still requires separate review.
- **Handover evidence.** Each delivery links its commits or PR, publicly reproducible source,
  toolchain versions, target triple, commands, and expected/actual results. An independent verifier
  reruns positive and negative cases before the supported range is expanded. Approval of the
  document does not constitute approval of a schedule or release.
