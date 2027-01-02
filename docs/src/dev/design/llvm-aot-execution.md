---
title: 'LLVM AOT 后端接入执行计划'
description:
  '面向编译器贡献者：从 Linux 原生样例到双后端等价验收，明确共享 IR 前置条件、运行时边界和发布条件。'
---

# LLVM AOT 后端接入执行计划

**第一项可交付成果**：在 Linux
x86-64 上，把一份真实的 YaoXiang 源程序编译成 ELF 可执行文件。在没有 LLVM 和 YaoXiang
VM 的同类系统上运行它，既能算对结果，也能在出错时指出源码位置。生成一份 LLVM IR 文本不算完成。

**状态：批次 3 已开工（值证据、无 `Phi` CFG 子集与多文件项目入口），批次 4.1（运行时 ABI 首版与
`String` 判等/顺序）、4.2（`Int` 位运算与受检移位）与 4.4（模块级全局）、4.5（`Float`
标量）、4.6（控制台与
`string.len`）、5.1（非捕获闭包）、S6.2a/S6.2b（curry 生成的非空 env；容器/Struct 捕获）、S3.1（闭包环境引用计数回收）、S3.2（`String`
动态所有权第一片）、S3.3（局部槽回收）、S3.4（闭包 env 字段回收与 `Drop(Global)` 消费）、S3.5（`Phi`
单用 incoming 转移）、S4.1（`Vec`
容器第一片：字面量、索引读写、`length`、元素所有权与 E6003 越界）、S4.2（`Dict`
容器第一片：字面量、键查/写入、contains/`length`、E6008 缺键、`String`
键值所有权与别名）、S4.3（`Tuple` 容器第一片：字面量、常量索引、字段所有权）
与 S4.4（`Vec`/`Tuple` 内容判等：同型 `Vec`、同形状 `Tuple`、`String` 内容与
VM 位相等的 `Float` 元素）、S4.5（`Struct` 容器：构造调用、数据字段读写、
参数/返回/`Phi` 与句柄所有权；S4.6 扩展到 `String`/嵌套/任意字段数/泛型实例与
递归判等）已入库，发布验收未完成。** RFC-018
已接受 LLVM 提前编译（AOT）的方向，并在附录 B 登记构建产物契约；[跟踪议题 #134](https://github.com/ChenXu233/YaoXiang/issues/134)
是这项工作的入口。[RFC-039](../../rfc/accepted/039-compiler-architecture.md)
将后端选型与编译器重构分开：原型不需要等整个重构结束，正式代码生成也不能接管共享 IR 的 SSA 生产端。

## 看板

勾选表示该条的交付物已入库可查；未勾选表示未开工或未达到放行条件。状态只记仓库内可解析的事实：实现提交短号、测试名与文件路径。各批次的判据正文见下文，本节不重复正文。

### 施工顺序

- [x] **批次 1 固定构建环境并隔离 LLVM 依赖**（`c7dcf603`、`abeaca98`）——可选 Cargo feature `llvm`
      与 Inkwell 0.11.0 的组合入库；CI 组合动作 `.github/actions/setup-llvm/action.yml` 安装并指向
      锁定的 LLVM 工具链，设置 `LLVM_SYS_231_PREFIX` 与
      `LLVM_SYS_231_STRICT_VERSIONING`；`check-no-llvm`
      作业验证默认通道不依赖 LLVM、原生请求不回退字节码；批次构建工具 `scripts/dev/scratch.py` 的
      `build` 支持
      `--features llvm`。缺链接器有独立用例（`test_native_missing_linker_preserves_output`）；LLVM 主版本不匹配由
      `LLVM_SYS_231_STRICT_VERSIONING` 在构建期拒绝。
- [x] **批次 2 交付第一个真实源程序**（`c7dcf603`）——AOT-0/AOT-1 原型入库（`src/backends/llvm/`）：`yx build --emit exe`
      走原生路径，`--emit bytecode` 走字节码路径，裸 `build` 仍默认生成 `.42`。判据在
      `tests/integration/native_aot.rs`。原型限单文件直线标量子集，发布验收未完成。
- [ ] **批次 3 接正式共享 IR，扩到控制流与多文件**——3.1/3.2/3.3/3.4 已收口（`151eaf3f`、`56e9da77`、`850841b2`、`3d389358`、`9a86e1d2`、`2f633910`、`1e27af37`、`e2501c3d`）：Linux 构建恢复、AOT 入口接到
      `verify_ssa`；单文件的无 `Phi`
      分支与循环已发射（break/continue、嵌套 if/else、嵌套 while、循环内 `Local`、跨块 `Value`
      均与 VM 同结果）；多文件项目入口与文件身份已落地（B-i：库 API 项目入口，CLI 单入口文件）；`Phi`
      与多前驱 `Local`
      汇合的拒绝边界已由批次 3.5 收口为发射（见“支持集与拒绝边界”）。等价账本的二十条最小集已有可执行门禁（机器可读账本 + 检查器 +
      CI 作业，见“等价账本（最小集，二十条）”）。判据在 `tests/integration/native_aot.rs` 与
      `src/backends/llvm/tests/analysis.rs`。
- [x] **批次 3.5 `Phi` 与 `Local` 汇合映射**（`17882acb`、`5e26ea2b`）——需要 `Phi`
      的汇合值从能力拒绝改为发射：`Phi` 在块首预建、incoming 按前驱 block label 登记；`Local`
      的 alloca 统一提到入口块，多前驱写—汇合读不再拒绝；`5e26ea2b`
      把显式未知 incoming 收紧为按可观察性分派——死合流放行（`undef`
      不可观察），live 合并值带位置拒绝（见“支持集与拒绝
      边界”）；账本 phi-boundary /
      local-merge-boundary 改 supported（见“支持集与拒绝边界”与“等价账本（最小集，二十条）”）；判据在
      `tests/integration/native_aot.rs` 与 `src/backends/llvm/tests/analysis.rs`。
- [ ] **批次 4 链接原生运行时，再接 FFI 与并作**——4.1 已收口：运行时 ABI 首版与
      `String` 判等/顺序（见“运行时 ABI 约定（首版）”）；判据
      `test_native_string_equality_matches_vm`、`test_native_string_ordering_matches_vm`、
      `test_native_string_phi_merge_compares_by_content`；4.2 已收口：`Int` 位运算与受检
      移位（越界移位报 E6007 且与 VM 同源码位置，不静默 wrap，判据
      `test_native_shift_out_of_range_matches_vm_diagnostic`）；右移语义按有符号定义：
      `>>` 降 `Sar`（发 `ashr`）、`Shr` 归位逻辑右移（发 `lshr`，前端不产出，判据
      `test_native_shr_instruction_uses_logical_shift`）；4.4 已收口：模块级 `Int`/`Bool`/`String`
      全局（声明、module init 写入、函数内读写的同一套类型规则，判据
      `test_native_global_scalars_match_vm` 与 `test_native_project_global_mutation_matches_vm`）；
      4.5 已收口：`Float` 标量（四则/`Neg`/floor 取模/六比较/局部/形参/返回/`Phi`，混型带位置
      拒绝，判据 `test_native_float_arithmetic_matches_vm`、
      `test_native_float_nan_and_infinity_match_vm`、
      `test_native_float_mixed_int_operands_are_rejected`）；4.6 已收口：
      `std.io.print`/`println`（单参数 `Int`/`Bool`/`String`）与 `std.string.len`（码点数），
      stdout 与 VM 逐字节一致，判据 `test_native_println_stdout_matches_vm`、
      `test_native_string_len_matches_vm`；同批修掉字符串常量的 C 字符串物化（内嵌 NUL 截断），
      改为裸字节数组，判据 `test_native_embedded_nul_stdout_matches_vm`、
      `test_native_embedded_nul_comparison_matches_vm`）；5.1 已收口（S6 阶段一）：
      非捕获闭包 `{fnptr, envptr}` + 隐藏 env 参数的闭包 ABI + `CallDyn` 间接调用，判据
      `test_native_non_capturing_closure_matches_vm`。
- [x] **S6.2a curry 生成的非空 env（AOT-6.1）**——`MakeClosure` 把 `env` 操作数按值拷贝进
      **堆环境**（运行时 `__yx_rt_env_alloc` 的 `malloc` 包装），闭包层经隐藏 env 指针铺帧前段
      `0..env.len()`、IR 形参从 `env.len()` 起，`LoadUpvalue` 按同一布局取字段。布局从创建点
      操作数的既有类型事实取（`Int`/`Bool`/`Float`/`String`），同一闭包目标的多站点必须逐位
      一致；`StoreUpvalue`/`CloseUpvalue` 带位置拒绝（curry 环境只读），spawn 捕获仍走既有
      拒绝路径（S9）。判据 `test_native_curry_env_matches_vm`、
      `test_native_expression_lambda_load_upvalue_matches_vm`，后端单元判据
      `test_native_curry_env_layout_is_recorded`、
      `test_native_store_upvalue_is_rejected_with_position`、
      `test_native_closure_env_layout_mismatch_is_rejected`、
      `test_native_closure_env_function_value_is_rejected`。**环境释放由 S3.1 接续**（见
      「闭包环境（curry）」）。容器由 S4.1 开工（`Vec` 第一片），S4.4 补上
      `Vec`/`Tuple` 判等；资源、FFI 与并作未开始。
- [x] **S3.1 闭包环境的引用计数回收**——运行时对象头（refcount/kind/size/析构槽）与
      `__yx_rt_retain`/`__yx_rt_release`；`__yx_rt_env_alloc` 改为带头分配并返回载荷指针；
      AOT 侧 R1 创建收养、R2 拷贝 retain、R3 返回转移、R4 `Drop(Value)` 释放即取走；
      `Drop(Local)` 不纳入本片（局部槽引用只泄漏、不提前释放）；借用操作数作 `Drop`/`Ret`
      带位置拒绝；`YX_RC_TRACE=1` 仅测试诊断（未置位零输出）。判据
      `test_native_curry_env_is_freed_when_closure_dies`、
      `test_native_curry_env_copy_keeps_environment_alive`、
      `test_native_curry_env_passed_as_argument_is_not_freed_by_callee`、
      `test_native_closure_phi_edge_retain_is_released_exactly_once`、
      `test_native_rc_trace_is_silent_without_env_var`；后端单元判据
      `test_native_drop_of_argument_operand_is_rejected`、
      `test_native_drop_of_constant_operand_is_rejected`、
      `test_native_ret_of_borrowed_closure_argument_is_rejected`、
      `test_native_ret_of_borrowed_closure_local_is_rejected`、
      `test_native_ret_of_owning_closure_value_is_accepted`；账本条目 `curry-env-release`。

- [x] **S3.2 `String` 动态所有权第一片**——`String + String`（真实拼接线是
      `Instruction::Add`）发射运行时 `__yx_rt_str_concat`：每次拼接新分配带头对象。
      字面量在只读段里带同一套 32 字节对象头、计数是 immortal 哨兵（`retain`/ `release`
      在**任何写之前**短路，字面量永不释放）。拷贝点逐处 retain：
      `Move`/`Load`/`Store`、`Phi` incoming、`LoadUpvalue`、`MakeClosure` 的字符串
      环境字段；借用操作数作 `Ret` 是**复制**（RFC-009 的 Dup 表：`String` 是
      `Arc<str>`，与闭包值的转移/拒绝口径不同）；`Drop(Value)` release。
      其余持有者各有独立释放点：局部槽（S3.3 的 `Drop(Local)`）与闭包环境字段
      （S3.4 的环境析构）；`Drop(Global)` 的消费面在 S3.4 落地，但 lower 没有它的
      生产者，String 全局槽回收仍未落定（容器/Struct 全局根由 S4.7 的退出钩子回收）。判据
      `test_native_string_concat_matches_vm`、
      `test_native_string_concat_of_parameters_matches_vm`、
      `test_native_string_concat_return_of_borrowed_parameter_matches_vm`、
      `test_native_string_concat_is_freed_exactly_once`、
      `test_native_string_copy_and_borrowed_return_survive_release`；
      `test_native_string_concat_empty_operand_is_a_new_allocation` 用表达式形态 + `YX_RC_TRACE`
      钉住「concat 永远新分配」（空操作数也不别名操作数指针）。
      账本条目 `string-ownership`。

- [x] **S3.3 局部槽回收（`Drop(Local)`
      的槽位语义）**——L3 的释放事实在 #614 后收敛为唯一来源：每个局部槽恰好一条
      `Drop(Local)`，边界是变量作用域出口（for 迭代变量归当次迭代末尾），Drop 之后任何路径不再读同槽。L4 不再做「出口块 / 具名 / 块内后无使用」过滤：每条
      `Drop(Local)` 都是释放点，发射层对带对象头的槽（String / 闭包值）执行「读槽值 →
      `__yx_rt_release`
      → 槽写零」，标量槽天然 no-op。L4 只保留三条上游契约断言：帧前段不释放、同槽只一条 Drop、Drop 后不读。判据：集成
      `test_native_string_concat_local_slot_is_released_exactly_once`、`test_native_curry_env_local_slot_is_released_exactly_once`、`test_native_local_slot_released_at_scope_exit_after_all_reads`、`test_native_string_literal_local_slot_is_not_zeroed`、`test_native_local_slot_in_loop_body_is_released_each_iteration`；后端单元 7 条（全释放 + 重复 Drop
      / 读后 Drop / 参数槽拒绝 + 非出口 / 无名 / Int 可接受）；账本条目 `local-slot-release`。

  **批次 4 前置（阻塞，2026-11-28 登记）**：

  - [ ] 调用点结果类型未进入 L3（issue
        [#593](https://github.com/ChenXu233/YaoXiang/issues/593)）——阻塞 std/`println`、字符串比较参与比较；下游 S3/S4/S5。
  - [ ] 闭包实例化类型未收敛（issue
        [#590](https://github.com/ChenXu233/YaoXiang/issues/590)）——阻塞闭包/Fn 值；下游 S6。
  - [ ] SSA 临时值释放事实缺失（issue
        [#591](https://github.com/ChenXu233/YaoXiang/issues/591)）——阻塞所有权/`Drop`/RC、字符串所有权与容器；下游 S3/S7。

- [x] **S3.4 闭包环境字段回收与 `Drop(Global)` 消费**——闭包环境的拥有字段是环境
      对象持有的引用：创建点 retain（S3.2 起），环境计数归零时由**环境析构**逐字段
      release 一次。析构由发射层按 env 布局生成——release `String` 与 S6.2b 起的
      `Vec`/`Dict`/`Tuple`/`Struct` 句柄，`Int`/`Bool`/`Float` 字段不参与引用计数、
      析构不碰它们——并经
      `__yx_rt_env_alloc` 的第二参数登记进对象头的析构槽。`__yx_rt_release` 只在
      **ENV 计数归零时、毒化与 free 之前**调用它：析构要读载荷里的字段，毒化会把字段
      刷成 `0xDD`。没有 `String` 字段的布局登记 null 析构，运行时入口对 null 空转；
      `__yx_rt_release(NULL)` 与非捕获闭包的 null envptr 仍空转。析构按闭包目标缓存、
      每个目标只发射一次、内部链接；环境创建点对字符串字段的 retain 与 `LoadUpvalue`
      的 retain 语义不变（读出的值是新持有者，字段仍是环境持有者）。

      同一片把发射层对 `Drop(Global)` 的处理从静默 no-op 改为消费：带对象头的全局槽
      执行「读槽值 → `__yx_rt_release` → 槽写零」，标量全局 no-op。写零让「读已释放
      的全局槽」退化成确定性空值（`String` 是空串），与 `Drop(Local)`（S3.3）同一
      形态。

      **生产端零站点**：lower 今天不产出 `Drop(Global)`（S3.3 的释放事实只覆盖
      `Drop(Local)`），本片不新增生产端、不伪造可达性——这条消费面由合成 IR 判据
      直接驱动发射层。**String 全局槽回收因此仍不成立**：模块 init 的临时值释放事实缺失
      （issue [#591](https://github.com/ChenXu233/YaoXiang/issues/591)），init 期产生的
      owned 字符串只有写入点的 retain、没有对应的 `Drop(Value)`；仅补
      `Drop(Global)` 的发射消费不能使全局槽路径的 `alloc == free`。全局槽的回收声明
      等 init 释放事实落地后再登记，本片只声明「`Drop(Global)` 这一形态已被正确消费」。

      判据：集成 `test_native_string_concat_in_closure_env_is_freed_exactly_once`
      （alloc == free == 2、live == 0，O0/O2）、
      `test_native_curry_env_string_field_is_released_with_environment`、
      `test_native_closure_env_with_two_string_fields_is_released_exactly_once`、
      `test_native_closure_env_scalar_fields_are_not_released`（String 与 Int 混排，
      析构只碰 String 字段）、
      `test_native_curry_env_without_string_fields_is_not_released_extra`、
      `test_native_closure_env_copy_releases_fields_with_last_reference`（合成 IR：
      字段随最后一个环境引用释放）；`Drop(Global)` 的合成 IR 判据
      `test_native_global_string_drop_is_released_and_zeroed`（槽写零后读为空串）与
      `test_native_global_scalar_drop_is_no_op`（`Int`/`Bool` 全局 Drop 不改写
      槽位；`Float` 全局不在全局边界内，由同一份类型判定覆盖）。账本条目
      `env-field-release`；`Drop(Global)` 不新增账本条目——没有生产端，登记会变成
      过度声明。

- [x] **S3.5 `Phi` 单用 incoming 转移**——`String` 型 SSA 值的唯一使用是某条 `Phi`
      incoming、值定义在该前驱块内、前驱块只有唯一后继且这条边是无条件边（`Jmp`
      指向后继块首，或按布局落入下一块）、`Phi` 位于该后继时，发射层跳过 R2 的边
      retain，把值持有的那一份引用直接转移给 `Phi`；其余 incoming 保持边 retain
      原语义。事实由 `FunctionAnalysis.phi_transfers` 从真实块图与值表计算（全函数
      use 计数、定义块、块级后继与终结指令），发射层只消费这一事实，不在两处各写
      一份守卫。修复前 `pick(true, "a" + "b", "c" + "d")` 一类形态是
      alloc=2/free=1/live=1；判据
      `test_native_string_concat_phi_single_use_true_arm_is_released_exactly_once`、
      `test_native_string_concat_phi_single_use_false_arm_is_released_exactly_once`、
      `test_native_string_concat_phi_single_use_computed_arms_is_released_exactly_once`
      在 O0/O2 下断言 alloc=2/free=2/live=0；后端单元判据覆盖正例（`Jmp` 与落空边）
      与四类负例（同一值另有使用、定义在前驱块之外、前驱多后继、`Closure` incoming），
      并额外钉住「条件分支目标与落空边同块、块级后继去重后只剩一个」不得转移。
      `Closure` 不纳入本片；phi-only 的残留边界见「覆盖边界」。账本条目
      `string-ownership`。

- [x] **S3.6 owned 局部重赋值的旧值释放**——局部槽每次被写入带对象头的值时，先按 R2
      保留新值，再读槽里的旧值并 release；新旧同对象时计数净零。入口块为参与重
      赋值释放的槽零初始化，首次写入的旧值为空指针（release 空转）。没有
      `Drop(Local)` 事实的非帧前段、非临时拥有槽（String / Vec / Dict / Tuple / Struct / Closure）由
      `implicit_local_releases` 在每条 `Ret` 出口补一次
      release。修复前 `mut s = ...; s = ...` 的中间串逐次泄漏、`std.list.reduce`
      的 String 累加器 alloc=4/free=1/live=3；判据
      `test_native_reassigned_string_local_releases_previous_value`、
      `test_native_reassigned_vec_local_releases_previous_value`、
      `test_native_std_list_string_reduce_releases_reassigned_accumulator`；账本条目
      `local-slot-release`。

- [x] **S4.1 `Vec` 容器第一片**——`Vec(T)`（T = `Int`/`Bool`/`Float`/`String`）
      的列表字面量构造（常量长度）、索引读写、`.length`、引用计数与别名、
      `String` 元素所有权与 E6003 越界诊断。类型面：`ScalarType::Vec(element)`
      的 LLVM 形态是 `ptr` 句柄（`owns_heap_object` 为真、所有权口径与 `String`
      同为 Shared），可作形参、返回值与 `Phi` 汇合值；嵌套 `Vec`、`Dict`/`Set`/
      结构体元素与闭包元素在分析层带位置拒绝。
      发射面：`AllocArray` 只接受常量长度（列表字面量）并分配可增长 `Vec`（状态块
      `data`/`len`/`cap`/`elem_size` + 至少 4 个元素容量的零初始化数据区）；
      `StoreIndex` 走写路径检查——`idx == len` 是追加（至少 2 倍扩容、`len += 1`，
      对齐 VM 的 append），负索引与 `idx > len` 报 E6003；已有槽写时 `String` 元素先
      retain 新值再 release 旧值；`LoadIndex` 走读路径检查、`String` 元素按「值表有无
      类型证据」分持有/借用（见「运行时 ABI 约定」）；`StringLength` 对 `Vec` 读
      状态块的 `len`；`Drop(Value/Local)`、R2 拷贝与 R3 返回按容器句柄记账（被移出
      的局部槽在作用域出口补一次 release）；`phi_transfers` 把 `Vec` 单用 incoming
      纳入转移。
      运行时：对象头新增容器 kind、`__yx_rt_vec_alloc`/`__yx_rt_vec_data`/
      `__yx_rt_vec_len`/`__yx_rt_vec_read_check`/`__yx_rt_vec_write_check` 与
      `Vec(String)` 的容器析构。判据
      `test_native_vec_int_literal_index_and_length_matches_vm`、
      `test_native_vec_bool_float_literal_matches_vm`、
      `test_native_vec_append_at_length_matches_vm`、
      `test_native_vec_repeated_append_grows_and_matches_vm`、
      `test_native_vec_append_through_parameter_alias_matches_vm`、
      `test_native_vec_alias_copy_releases_with_last_reference`、
      `test_native_vec_string_elements_are_released_exactly_once`、
      `test_native_vec_string_append_is_released_exactly_once`、
      `test_native_vec_borrowed_element_read_is_not_leaked`、
      `test_native_vec_string_element_returned_is_owned_exactly_once`、
      `test_native_vec_phi_single_use_transfer_releases_exactly_once`、
      `test_native_vec_index_out_of_bounds_matches_vm_diagnostic`、
      `test_native_vec_store_index_out_of_bounds_matches_vm_diagnostic`、
      `test_native_vec_store_index_beyond_length_is_rejected_with_location`、
      `test_native_vec_nested_container_is_rejected_with_location`、
      `test_native_std_list_push_and_append_match_vm`、
      `test_native_std_list_push_matches_vm`、
      `test_native_std_list_borrowed_queries_match_vm`；后端单元判据覆盖标量元素接受集、
      `fn_signature`、所有权口径、元素边界（嵌套/`Dict`/`Set`/结构体/
      闭包）、非常量长度、`StringLength` 的 `String` 口、
      异型元素写入、借用索引结果的 `Drop`、具名槽的加载类型事实与释放事实。
      账本条目 `vec-container`。容器只覆盖**函数局部**的值；`Set`/`Range`、
      Struct 作为容器元素、
      迭代/嵌套容器与运行期长度构造留后续切片。`std.list` 的
      `push`/`append`/`len`/`contains` 与
      `concat`/`slice`/`reverse`/`first`/`last`/`get`/`map`/`filter`
      经 mono 特化后进入支持集（元素为 Int 与 String 的判据分别覆盖）；`reduce`
      由同一特化路径进入支持集（判据覆盖 Int 与 String 元素）；其余
      `std.list`/`std.dict` 库函数仍带位置拒绝。

- [x] **S4.2 `Dict` 容器第一片**——`Dict(K, V)`（K = `Int`/`Bool`/`String`、
      V = `Int`/`Bool`/`Float`/`String`）的字面量构造、按键读/写（插入/更新，
      重复键 last-wins）、`contains`（键成员判定）、`.length`（条目数）、E6008
      缺键、引用计数与别名、`String` 键/值所有权。类型面：`ScalarType::Dict`
      的 LLVM 形态是 `ptr` 句柄（`owns_heap_object` 为真、所有权口径与
      `String`/`Vec` 同为 Shared），可作形参、返回值与 `Phi` 汇合值；嵌套
      `Dict`、`Set`/结构体与 `Float` 键在
      分析层带位置拒绝。`ContainerScalar` 把 S4.1 的 `VecElement` 泛化为
      「容器槽位的标量集合」，`Dict` 的键/值位置共用这一份名单（键不含
      `Float` 是位置约束，不另立名单）。
      发射面：`NewDict` 走 `__yx_rt_dict_alloc` + 逐对 `__yx_rt_dict_insert`
      （空字典是零对插入）；`LoadIndex` 按键查找，缺键在运行时写 E6008 +
      本条指令位置；`StoreIndex` 插入/更新；`Contains` 只打开 `Dict` 的键成员
      判定；`StringLength` 对 `Dict` 读条目数；`Drop(Value/Local)`、R2 拷贝、
      R3 返回与 `Phi` 单用转移按容器句柄记账。键/值在调用运行时入口前落到
      **入口块预分配**的栈槽（键、值各一份，键值同型时也不共用），循环里的
      索引不逐迭代动态 alloca。`String` 键/值先 retain 新值→覆盖→release 旧值，
      条目区由容器析构在计数归零时逐条目 release。
      运行时：对象头新增 `Dict` kind、状态块
      `data`/`len`/`cap`/`key_kind`/`value_kind`、线性查找/插入/更新、
      `__yx_rt_dict_get`/`__yx_rt_dict_insert`/`__yx_rt_dict_contains`/ `__yx_rt_dict_len` 与
      `__yx_rt_dict_destroy`。
      判据 `test_native_dict_string_key_read_update_insert_matches_vm`、
      `test_native_dict_bool_float_values_match_vm`、
      `test_native_dict_contains_true_and_false_matches_vm`、
      `test_native_dict_duplicate_key_last_wins_matches_vm`、
      `test_native_dict_missing_key_matches_vm_diagnostic`、
      `test_native_dict_alias_copy_releases_with_last_reference`、
      `test_native_dict_string_values_are_released_exactly_once`、
      `test_native_dict_phi_transfer_releases_exactly_once`、合成 IR 的
      `test_native_dict_int_key_ir_module_matches_expected_behavior`、
      `test_native_dict_empty_literal_ir_module_length_and_membership`、
      `test_native_dict_empty_literal_missing_key_reports_e6008`、
      `test_native_dict_owned_string_key_is_released_exactly_once`、
      `test_native_dict_float_key_ir_is_rejected_with_location`、
      `test_native_dict_nested_value_is_rejected_with_location`、
      `test_native_dict_global_is_rejected_with_location`、
      `test_native_std_dict_function_is_rejected_with_location`、
      `test_native_dict_length_field_is_frontend_rejected_like_vm`；
      后端单元判据覆盖键/值接受集、所有权口径、`fn_signature`、`Dict` 的
      `LoadIndex`/`StoreIndex`/`Contains`/`StringLength`、空字典与具名槽的
      类型事实、借用索引结果、隐式出口释放、嵌套/`Float` 键/异型键值/全局
      的带位置拒绝。账本条目 `dict-container`。

      **边界**：源码面的字典字面量键只能是字符串字面量、`{}` 是空块而非空字典
      （SPEC syntax §1.6.4 的 Plan B），`d.length` 与 `std.dict` 均无 AOT 生产端
      ——Int/Bool 键、空字典、条目数读取与 owned `String` 键的所有权由合成 IR
      判据直接驱动发射层；`d.length` 的字段访问在前端按 E1053 拒绝（VM 与原生
      构建同一条诊断）。`Set`/`Range`、迭代、嵌套容器（含 Struct 作为
      字典键/值）仍留后续切片。

- [x] **S4.3 `Tuple` 容器第一片**——`Tuple`（1–4 个 `Int`/`Bool`/`Float`/`String`
      字段）的字面量构造、编译期常量索引、参数/返回/`Phi`、引用计数与别名、
      `String` 字段所有权。类型面：`ScalarType::Tuple(TupleShape)` 的 LLVM 形态
      是 `ptr` 句柄（`owns_heap_object` 为真、Shared 所有权）；`TupleShape`
      是分析层与发射层共享的字段形状，字段类型不另写名单。发射面：
      `NewTuple` 走 `__yx_rt_tuple_alloc` + 逐字段写（`String` 字段 retain）；
      `LoadIndex` 只接受编译期常量索引并按形状做类型化 GEP；`Drop(Value/Local)`、
      R2/R3 与 `Phi` 单用转移按句柄记账；运行时对象头新增 `Tuple` kind，
      析构按形状逐字段 release `String` 后 free。判据
      `test_native_tuple_arities_and_alias_match_vm`、
      `test_native_tuple_string_fields_are_released_exactly_once`、
      `test_native_tuple_parameter_and_return_match_vm`、
      `test_native_tuple_nested_field_is_rejected_with_location`、
      `test_native_tuple_global_is_rejected_with_location`；后端单元判据覆盖
      形状/所有权/`fn_signature`、嵌套字段与常量越界的带位置拒绝。账本条目
      `tuple-container`。边界：运行期索引、嵌套 Tuple、`Struct`/`Set`/`Dict`
      字段留后续切片；源码面越界索引由前端 E1041 拒绝。

- [x] **S4.4 `Vec`/`Tuple` 内容判等**——同型 `Vec(T)`（T = `Int`/`Bool`/`Float`/ `String`）与同形状
      `Tuple`（1–4 个同类字段）的 `Eq`/`Ne`。类型面：判等只在
      两侧类型完全相同（元素类型/字段形状逐位一致）时接受，异型组合带位置拒绝；
      `Dict` 判等不在支持集（VM 对同型 `Dict==Dict` 在运行期报 E6007 类型不匹配），
      容器顺序比较（`<`/`<=`/`>`/`>=`）仍不在支持集。发射面：`Vec` 走运行时
      `__yx_rt_vec_eq(ptr lhs, ptr rhs, i64 elem_kind)`（先比句柄、再比 len、最后按
      元素种类逐元素比较；`String` 按内容、`Float` 按 VM deep_eq 的位模式）；`Tuple`
      按形状逐字段比较，同一句柄先短路，不同句柄要求所有字段都相等，`String` 字段
      按内容、`Float` 字段 `bitcast i64` 后按位比较。判等只读，不 retain/release、
      不分配。判据 `test_native_vec_equality_matches_vm`、
      `test_native_vec_equality_string_elements_are_released_exactly_once`、
      `test_native_tuple_equality_matches_vm`、
      `test_native_tuple_equality_string_fields_are_released_exactly_once`、
      `test_native_dict_equality_is_rejected_with_location`；后端单元判据覆盖
      `Vec`/`Tuple` 判等接受与 `Dict` 判等的带位置拒绝。账本条目
      `container-equality`。边界：嵌套容器、迭代、
      `Set`/`Range` 与 Struct 顺序比较仍留后续切片。

- [x] **S4.5 `Struct` 容器（S4.6 扩展：String、嵌套、任意字段数、泛型实例、
      判等）**——同模块的 `Struct` 数据字段的构造调用、字段读写、参数/返回/`Phi`、
      句柄引用计数与别名。字段限 `Int`/`Bool`/`Float`/`String` 或嵌套 `Struct`，
      数据字段数不再限制为 4；0 数据字段由空形状支持（`constructor_ir` 合成空字段
      `CreateStruct` + `Ret`），函数字段仍不在支持集。类型面：
      `ScalarType::Struct(StructShapeId)` 的 LLVM 形态是 `ptr` 句柄
      （`owns_heap_object` 为真、Shared 所有权）；`StructShapeId` 指向模块级
      `StructShapeTable` 驻留的递归字段形状（`StructFieldShape::Scalar` / `Struct`）。函数签名里的
      `TypeRef("Point")` 与泛型实例
      `MonoType::Generic{name: "Box", args}` 由模块类型声明表解析；泛型实例按
      声明字段的 `generic_params` → 实参替换表合成形状，调用点按实参类型登记
      构造形状。发射面：非泛型构造器由 `lower::constructor` 共享合成、分析层
      预生成并按普通内部函数发射；泛型类型构造在调用点直接发射分配。两者共用
      `emit_struct_create`：`__yx_rt_struct_alloc(bytes, destroy)` + 逐字段写，
      拥有字段（String/嵌套 Struct）写前 retain；`LoadField`/`StoreField` 按形状
      做类型化 GEP，读拥有字段时按释放事实决定 retain/借用，写时 retain 新值、
      release 旧值；`Eq`/`Ne` 按递归形状做 deep_eq（String 按内容、Float 按 VM 容器
      位相等、嵌套 Struct 递归）。局部槽/返回/`Phi` 按 Shared 句柄记账，构造器
      返回是转移（不额外 retain、不做隐式出口 release）。判据
      `test_native_struct_construction_and_field_write_match_vm`、
      `test_native_struct_parameter_return_and_phi_match_vm`、
      `test_native_struct_alias_releases_with_last_reference`、
      `test_native_struct_string_field_matches_vm`、
      `test_native_struct_string_field_releases_exactly_once`、
      `test_native_struct_equality_matches_vm`、
      `test_native_struct_nested_field_matches_vm`、
      `test_native_struct_nested_string_releases_exactly_once`、
      `test_native_struct_many_fields_matches_vm`、
      `test_native_struct_generic_instance_matches_vm`、
      `test_native_empty_struct_matches_vm`、
      `test_native_struct_global_matches_vm`、
      `test_native_struct_global_write_replaces_root_matches_vm`、
      `test_native_struct_as_vec_element_is_rejected_with_location`；后端单元判据
      覆盖字段形状的接受/拒绝。账本条目
      `struct-container`。边界：方法字段（`is_method`）、Struct 作为
      Vec/Dict/Tuple 元素、运行期字段索引与顺序比较仍留
      后续切片；闭包 env 捕获由 S6.2b 单独覆盖。

- [x] **S4.7 容器/Struct 模块级全局堆根**——`Vec`/`Dict`/`Tuple`/`Struct` 全局是
      程序生命周期的堆根。分析层在 init 前按声明类型登记全局槽，并把
      `Store(Global, Local(temp))` 的声明类型补进临时槽（`global_local_hints`），
      使容器/Struct 字面量在无类型 init 临时槽上仍能定型；发射层把 module init
      的全局 store 当**转移**（不 retain），函数内全局赋值当**拷贝**（先 release 旧根、
      再 retain 新值）。`emit_c_main` 在 init 后为每个容器/Struct 全局调用
      `__yx_rt_register_global`，entry 返回后调用 `__yx_rt_release_global_roots`，
      `atexit` 保留为异常退出兜底（释放幂等）。String 全局仍是借用视图，不登记根。
      判据 `test_native_vec_global_matches_vm`、
      `test_native_vec_global_write_replaces_root_matches_vm`、
      `test_native_dict_global_matches_vm`、`test_native_tuple_global_matches_vm`、
      `test_native_struct_global_matches_vm`、
      `test_native_struct_global_write_replaces_root_matches_vm`；后端单元判据
      `test_native_container_global_is_accepted`、`test_native_dict_global_is_accepted`。

- [x] **S4.8 方法接收者与自动借用**——方法函数 `Point.sum` / `Point.shift` 的
      `self: &Point` / `&mut Point` 在分析层解析成 `ScalarType::Struct`；帧前段的
      借用参数槽记进 `borrowed_frame_slots`，从该槽读出的 SSA 值记进
      `borrowed_values`：发射层跳过拷贝 retain 与 `Drop` 释放，返回位置按 R3 的
      复制口径补 retain。方法体的字段读写直接落在共享 Struct 句柄上；调用点与
      普通直接调用共用 ABI，临时接收者 `Point(1, 2).sum()` 由调用方释放临时句柄。
      判据 `test_native_struct_method_scalar_return_and_mutation_matches_vm`、
      `test_native_struct_method_temporary_receiver_matches_vm`、
      `test_native_struct_method_returns_struct_matches_vm`、
      `test_native_struct_method_returns_owned_string_matches_vm`；账本条目
      `struct-container` 收录这四条。

- [x] **S4.9 std 特化函数体泛型替换**——mono 的 `specialize_function` 除
      `TypeVar` 与声明名映射外，从签名/返回/局部/值表的结构同一性推断 lower
      留下的单字母占位（`Vec(T)` 对声明 `Vec(A)`），把占位并入 `name_map` 后再
      递归替换 `TypeRef`/`Generic`；`Ref` 在推断中单边透明。AOT 侧只为
      `generic_params` 已清空的 std 特化函数建签名并分析函数体；
      `Ref<Vec/Dict/Tuple/String>` 与不可变标量 `Ref` 透明映射到同形态，
      `&mut` 标量仍拒绝。判据
      `test_specialize_infers_body_placeholder_from_signature`、
      `test_native_std_list_push_and_append_match_vm`、
      `test_native_std_list_borrowed_queries_match_vm`；账本条目 `vec-container`
      收录后两条。

- [x] **S4.10 lower 局部类型事实**——`let` 绑定的类型事实由声明注解或
      `expr_value_type` 写入 `LocalSlot.ty`；显式未知不写，泛型参数（如
      `Vec(A)`）保留给单态化按声明名替换。AOT 的 `AllocArray` 在具名槽没有
      写入类型时回落到 `LocalSlot.ty`，从而让 `std.list` 的泛型函数体（
      `seed: Vec(A) = []`）在特化后获得 `Vec(Int)` 证据。判据
      `test_native_std_list_container_ops_match_vm`（concat/slice/reverse/first）。

### 平台验收

- [ ] **Linux ELF（`x86_64-unknown-linux-gnu`）**——原型能产出 ELF（`src/backends/llvm/mod.rs` 的
      `TARGET_TRIPLE`）；正式支持未发布，发布门槛按 RFC-018 逐项对账未完成。
- [ ] **Windows x64 MSVC COFF（`x86_64-pc-windows-msvc`）**——宿主原型已打通：同一条
      `--features llvm` / `--emit exe` 路径按 `TARGET_TRIPLE` 产出 COFF，`clang-cl` 编译
      最小 C 运行时后链接；`native_aot` 的 200 条判据在 Windows 全过。CI 作业
      `windows-aot` 覆盖 Windows 构建、`native_aot` 与 `backends::llvm` 单测；未做发布验收。
- [ ] **macOS Mach-O（`x86_64-apple-darwin` 与 `aarch64-apple-darwin`）**——arm64
      宿主目标配置按 dev 的 `19c308a79` 移植（`aarch64-apple-darwin` / `apple-m1` /
      `Target::initialize_aarch64` / `target-aarch64`）；尚未实机复验，x86_64 与正式
      验收未完成。

### 前置

- [x] **IR 值契约（共享 IR 的 SSA 生产端）**（`b503138b`、`ba482c8d`、`bdda6d53`、`aeb4cbea`）——生产端已做 SSA 构造：按支配边界在汇合块首插入
      `Phi`、按支配关系重命名、`ValueInfo.defining_block` 记真实定义块；`verify_ssa` 覆盖
      `Operand::Value` 定义唯一性、值使用受定义支配、`defining_block` 一致与 `Phi` 输入类型；门禁
      `scripts/ci/check-ir-verifier.sh` 同时跑 `verify_loose`、生产语料 `verify_ssa` 与负例自证。
- [x] **SSA 形态同步**（`151eaf3f`）——IR 的值形态已收敛（`Operand` 变体收敛 + `Instruction::Phi`
      引入）：`src/middle/ir/ir.rs` 的 `Operand`
      只余 Const、Value、Local、Arg、Global 五个变体；`src/backends/llvm/analysis.rs` 与
      `src/backends/llvm/codegen.rs` 不再引用 `Operand::Temp`，AOT 入口调用
      `verify_ssa`。批次 3 的前置在 Linux+LLVM 23.1.8 通道实测满足。
- [x] **Linux + LLVM 23.1 验证通道**（`c7dcf603`、`abeaca98`）——与批次 1 同批入库：CI 固定 LLVM
      23.1 工具链、无 LLVM 通道隔离、批次树构建的 `--features llvm` 开关。

## 接在哪里

下表是开工时要复核的事实。源码链接固定在同一
[Git 修订](https://github.com/ChenXu233/YaoXiang/commit/e64139dc3d10fb6e376ac6980a04a2ef2e296432)，不是对未来目录布局的要求。

| 现有边界                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | 对施工的约束                                                                                                                                                                                                                                                    |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [Driver 阶段表](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/driver/program.rs)：单文件在 IR 生成后做单态化；多文件先合并 IR，再处理全程序的实例化请求。                                                                                                                                                                                                                                                                                                                 | 在编译成功、义务结算后取最终 `ModuleIR`。项目走既有多文件编排，不另起解析或类型检查流水线。前端失败时不调用 LLVM。                                                                                                                                              |
| [构建命令](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/main.rs) 的默认输出是 `.42`；[字节码生成器](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/passes/codegen/mod.rs) 消费模块 IR；[`Executor`](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/mod.rs) 消费字节码并执行。                                                                                          | 让字节码与 LLVM 在同一份模块 IR 处分流。LLVM 不从 `.42` 反推类型，不实现字节码执行接口。                                                                                                                                                                        |
| [槽位生成](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir_gen.rs) 用 `Int(64)` 补齐临时槽；[IR 校验器](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/verify.rs) 按展平指令下标解释当前跳转。[取模快照](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/tests/snapshots/tests/yaoxiang/01-syntax/basics/modulo_math.snap) 中同一槽先装字符串，后装整数。 | 槽号不是单赋值的值，补位类型不是类型证明。`verify_loose` 通过不等于可以翻译任意函数。现有[快照规范化器](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/normalize.rs) 只用于打印，不是消除栈指令的编译 pass。 |
| [模块 IR](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/middle/ir/ir.rs) 已携带初始化序列、入口、来源文件、FFI 绑定、释放指令及并作执行计划；[运行时接口](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/backends/runtime/facade.rs) 使用 Rust 任务闭包。                                                                                                                                                                        | 共享语义继续由原模块决定。原生后端只负责表示、调用约定和发射；Rust 闭包和 VM 的 `RuntimeValue` 都不是原生程序的二进制接口（ABI）。                                                                                                                              |

建议在 L1 编排层选择产物，在 L4 的 `backends::llvm`
内管理 Inkwell、LLVM 模块、优化和目标文件。L2/L3 不引入 LLVM 类型；L4 不反查 AST 或类型检查器。不预先发明通用后端 trait。首批不做 JIT、跨平台交叉编译、裸
`build` 默认产物切换或性能承诺。

## 开工前确认什么

| 决策点           | 推荐方案及代价                                                                                                                                                                                          | 另一方案及边界                                                                                                                                    |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| 工具链与首个平台 | 按 RFC-018 采用 Inkwell，先选 `x86_64-unknown-linux-gnu`。只在原生宿主启用可选 Cargo feature；固定并验证 Inkwell、其 LLVM 绑定和系统 LLVM 的兼容组合。能复用现有 Linux CI，但不能据此宣布支持其他 ABI。 | 同时铺开多目标可更早暴露平台差异，但首个错误难以区分来自语言翻译、运行时还是平台 ABI。后续逐目标验收。                                            |
| 与共享 IR 的关系 | 先在可判定子集上验证工具链，正式控制流翻译等待共享类型与 SSA。代价是原型明确拒绝一部分合法程序。                                                                                                        | 全部等共享 IR 重构再开始，避免临时适配，却把链接和发行风险推迟到扩面时才发现。不选在 LLVM 后端自行恢复整套类型和 SSA 的方案：那会产生第二套语义。 |

后续批次继续按依赖关系登记和验收，不把 AOT-0/AOT-1 的原生子集当作 RFC 全量能力。

### 构建产物契约

RFC-018 附录 B 登记了构建产物的终态。`--emit exe` 进入原型原生路径， `--emit bytecode` 显式生成
`.42`；裸 `build` 在发布门槛达成前继续默认生成 `.42`。不使用 `--backend llvm` 作为长期用户接口。

| 命令形态                             | 默认切换后的行为                                             |
| ------------------------------------ | ------------------------------------------------------------ |
| `yx build demo.yx`                   | 生成宿主原生可执行文件；未指定 `-o` 时使用与输入同名的产物。 |
| `yx build demo.yx --emit exe`        | 显式生成宿主原生可执行文件。                                 |
| `yx build demo.yx --emit bytecode`   | 生成 `.42`；未指定 `-o` 时把输入扩展名替换为 `.42`。         |
| `yx run demo.yx` 或 `yx run demo.42` | 保持现有 VM 行为；字节码继续按内容魔数识别。                 |

原生路径的 `--opt-level` 目前只接受 `O0` 与 `O2`：默认 `O0` 保持既有行为，
`O2` 运行 LLVM `default<O2>`。该选项只对 `--emit exe` 有效；与
`--emit bytecode` 组合时显式报错，不静默忽略。`O1`/`O3`/`Auto` 属于
[RFC-031](../../rfc/draft/031-optimization-levels.md) 的完整优化级别系统，尚未实现，
CLI 不接受。

迁移分两步：

1. 首批实现 `--emit exe` 和 `--emit bytecode`，裸 `build` 暂时保持 `.42`
   默认。仓内需要字节码的测试、基准和文档改用显式
   `--emit bytecode`；VM 与 AOT 基准使用独立的产物声明和数据序列。
2. 原生后端达到目标平台的发布门槛后，裸 `build` 默认切换为
   `exe`。无 LLVM 的引擎收到原生构建请求时明确报错，不退回字节码。默认切换后，未显式给出 `--emit` 且
   `-o` 使用 `.42` 后缀的旧命令报错并提示补写 `--emit bytecode`，不生成名为 `.42` 的原生文件。

默认产物与引擎的默认 Cargo
feature 分别验收。默认切换后，官方发行引擎必须提供 LLVM；无 LLVM 的开发构建仍可使用 VM 和显式字节码构建。

### 实现与扩面前的复核

在仓库根目录运行以下只读命令。前两条定位真正的编译分流点与 IR 校验入口；后两条核对批次工具支持的构建参数和测试预算。阶段表或校验契约已改变时，先更新任务前置，不照抄本页的基准修订。

    git grep -n -e 'const SINGLE_FILE_STAGES' -e 'const MULTI_FILE_STAGES' -- src/driver/program.rs
    git grep -n -e 'pub fn verify_loose' -e 'pub fn verify_ssa' -- src/middle/ir/verify.rs
    python scripts/dev/scratch.py build --help
    python scripts/dev/testsuite.py plan

## 生产化路线：先闭合值契约，再交付批次

生产化指：在声明的支持集上，原生产物与 VM 的可观察行为一致（值、诊断码/文件/行、顺序、资源生命周期）；在声明的目标上可复现构建；未支持的形态明确拒绝且不产出。验收以合约与门为准，不以“某批次能跑”为准。

生产化依赖四条不变量：

- **表示充分**：IR 能表达前端接受的构造。
- **语义确定**：每个操作数的定义点、类型与存储位置由合约唯一确定，消费者不自行推断。
- **执行忠实**：原生产物与 VM 在支持集上可观察等价。
- **证据可核**：每层边界有可执行判据，生产声明附红绿证据与支持集账本。

第二条的值契约已在生产端闭合（`b503138b`、`ba482c8d`、`bdda6d53`、`aeb4cbea`；收口见「阶段与依赖」的阶段 0）：生产端按支配边界在汇合块首插入
`Phi`
并按支配关系重命名，`ValueInfo.defining_block` 记真实定义块；`verify_ssa` 的定义唯一性判据挂在
`Operand::Value` 上，另覆盖值使用受定义支配、`defining_block` 一致与 `Phi` 输入类型；门禁
`scripts/ci/check-ir-verifier.sh` 同时跑 `verify_loose`、生产语料 `verify_ssa` 与负例自证。

仍在的缺口有三处，各自指向后续阶段：

- **lower 侧的类型覆盖不全**：生产语料 9586 个值中 2403 个类型显式未知（25.1%，`b503138b`
  记录），未知集中在调用、字段、索引与容器构造形态；类型证据补齐归阶段 1。
- **未定义值只能物化为显式未知的
  `Load Void`**：全函数 0 定义与部分前驱未定义两类，生产端在入口物化一条
  `Load Void`（类型显式未知），语义等价但类型证据缺失；归阶段 1。
- **`translator` 没有 `Const` 源**：`OperandResolver::to_reg` 只接受槽位类操作数（`Local` / `Arg` /
  `Value`），`Move` 的源不能是 `Operand::Const`，生产端因此不把常量内联成 SSA 值——常量以
  `Operand::Const` 留在 IR 里，原生后端单独消费该变体；原生路径消费常量的证据归阶段 1。
  AOT 不得在 L4 后端重建 SSA 或类型（见“开工前确认什么”），因此这三处缺口按所在层立项补足，不在原生后端另造一套语义。

### 阶段与依赖

| 阶段                                                                   | 内容                                                                 | 入口条件                    | 放行证据                                                                               |
| ---------------------------------------------------------------------- | -------------------------------------------------------------------- | --------------------------- | -------------------------------------------------------------------------------------- |
| 0 值契约（**已闭合**：`b503138b`、`ba482c8d`、`bdda6d53`、`aeb4cbea`） | SSA 构造、校验器补全、基线再生（见下节）                             | 共享 IR 的 SSA 形态切换完成 | `verify_ssa` 在生产语料全绿；快照与语料基线同提交并人工 review；VM 与 `.42` 行为零变化 |
| 1 AOT 核心                                                             | 值/类型证据、CFG 与 `Phi` 映射、多文件与入口身份、等价账本（批次 3） | 阶段 0                      | 支持集上 VM 与原生 O0/O2 同结果；拒绝边界可核                                          |
| 2 运行时                                                               | 值/容器/闭包/资源、受检算术与断言、FFI、并作（批次 4）               | 阶段 1                      | 对应语料与错误码等价                                                                   |
| 3 目标与链接                                                           | Linux ELF、Windows x64 MSVC COFF、macOS（见“发布与回退”）            | 阶段 2                      | 每个目标实机编译、链接、运行；产物不依赖 LLVM 与 VM                                    |
| 4 证据与发布                                                           | 支持集账本、受控变异、RFC-018 附录 B 对账、默认产物切换              | 阶段 3                      | 声明与账本一致；没有实测值不作规模或性能承诺                                           |

阶段 0 已落地；批次 3.5 起 AOT 消费生产端 `Phi` 与 `Local` 合并（提交
`17882acb`、`5e26ea2b`），不再为需要汇合值的程序保留能力拒绝。阶段 1 与批次 4 的支持集与拒绝边界由下节登记；新增可编译形态必须同时给出正例和带位置的拒绝判据。

### 支持集与拒绝边界（等价账本）

阶段 1 与批次 4（4.1、4.2）的可编译形态按可执行判据登记在同一张账本里；支持集之外必须显式拒绝并带源码位置，禁止静默回退。判据分两处：集成判据在
`tests/integration/native_aot.rs`，后端单元判据在
`src/backends/llvm/tests/analysis.rs`。本节逐条列边界；等价账本的最小交付边界见节末的等价账本表。

**支持集**：

- 单文件脚本或多文件项目；`Int`、`Bool`、`Float`、`String`、`Void` 标量与直接调用。
- 模块级全局（批次 4.4 / S4.7）：`Int`/`Bool`/`String` 与 `Vec`/`Dict`/`Tuple`/`Struct`
  句柄全局在入口块按类型物化（`String` 仍是 `{ptr, len}` 借用视图，无分配器；容器/Struct
  全局是 `ptr` 槽），module init 按 IR 顺序写入，函数内可读可写、跨函数与跨单元可见；
  初始化顺序与 VM 一致（后一个全局的初始化读得到前一个的值）。容器/Struct 全局是程序
  生命周期的**堆根**：module init 的 store 是转移，函数内的全局赋值是拷贝（旧根在 store
  处 release，新根由槽持有），main 返回前与 `atexit` 兜底各释放一次（幂等）。模块 init 的
  临时寄存器由 `next_temp_reg` 分配、跨语句复用且没有声明类型：直线 init 里发射层按**每次
  写入**分配存储（`temp_locals`），具名槽仍按「一个槽一种类型」校验；含控制流的 init 保持
  原有的类型一变即拒绝，不按某条路径猜类型。判据 `test_native_global_scalars_match_vm`、
  `test_native_global_writes_from_function_match_vm`、
  `test_native_project_global_mutation_matches_vm`、`test_native_vec_global_matches_vm`、
  `test_native_vec_global_write_replaces_root_matches_vm`、`test_native_dict_global_matches_vm`、
  `test_native_tuple_global_matches_vm`、`test_native_struct_global_matches_vm`、
  `test_native_struct_global_write_replaces_root_matches_vm`。
- 方法接收者与自动借用（S4.8）：`Point.sum` / `Point.shift` 这类方法函数把接收者写成
  `self: &Point` / `&mut Point`；分析层把签名里的 `Ref<TypeRef("Point")>` 透明解析成
  `ScalarType::Struct`，与 Struct 句柄的 LLVM 形态一致。方法体从帧前段读 `self` 是
  **借用**：读出的 SSA 值不 retain，若在返回位置交出则由 `Ret` 按 R3 复制一次；
  `LoadField`/`StoreField` 直接操作共享 Struct 句柄。调用点 `p.sum()` / `p.shift(...)` /
  `Point(1, 2).sum()` 与普通直接调用共用调用 ABI；`&mut` 方法原地写字段，调用方
  在方法返回后看到新值。`Ref<Int>` 等非 Struct 借用仍在分析层拒绝。判据
  `test_native_struct_method_scalar_return_and_mutation_matches_vm`、
  `test_native_struct_method_temporary_receiver_matches_vm`、
  `test_native_struct_method_returns_struct_matches_vm`、
  `test_native_struct_method_returns_owned_string_matches_vm`。
- `String` 判等与顺序（批次 4.1）：`Eq`/`Ne`/`Lt`/`Le`/`Gt`/`Ge` 接受两侧同为 `String`，
  语义是按 UTF-8 字节的字典序（对合法 UTF-8 与码点序一致），内容相等不是指针相等；
  运行期入口与值形状见“运行时 ABI 约定（首版）”。判据
  `test_native_string_equality_matches_vm`、`test_native_string_ordering_matches_vm`、
  `test_native_string_compare_through_return_matches_vm`，合成 IR 的合并值判据
  `test_native_string_phi_merge_compares_by_content`；后端单元判据
  `test_native_string_equality_comparison_is_accepted`、`test_native_string_ordering_comparison_is_accepted`。
- `String` 动态所有权（S3.2）：`String + String` 是**新建字符串**（VM 在
  `exec_binary_op` 的 `(String, String)` 分支先拷左再 push 右），AOT 发射运行时
  `__yx_rt_str_concat`；字面量与 owned 字符串都带对象头（见「String 布局」），
  拷贝点 retain、`Drop(Value)` release。回收边界：值路径恰好释放一次；#614 后
  带对象头的局部槽在作用域出口由 `Drop(Local)` 释放一次（S3.3），标量槽 no-op；
  闭包环境字段在环境计数归零时由环境析构释放一次（S3.4）；
  `Drop(Global)` 对带对象头的全局槽 release + 写零（S3.4），但 lower 没有该
  形态的生产者，String 全局槽回收**仍不成立**（容器/Struct 全局根见 S4.7；
  见「堆对象头与引用计数」的释放事实）。判据
  `test_native_string_concat_local_slot_is_released_exactly_once`、
  `test_native_string_concat_in_closure_env_is_freed_exactly_once`。
- 局部槽释放（S3.3 / #614）：`Drop(Local)`
  的唯一事实由 L3 保证（每槽恰好一条、作用域出口、之后不再读）；L4 对每条 Drop 的带对象头槽执行「读槽值 →
  `__yx_rt_release`
  → 写零」，标量槽 no-op。L4 本地断言：帧前段不释放、同槽重复 Drop 拒绝、Drop 后读拒绝。覆盖：直线 /
  curry / 循环体 / 作用域退出；边界：参数槽、重复 Drop、读后 Drop 拒绝；模块级全局槽（`Drop(Global)`
  的消费见 S3.4）与 env 字段（S3.4 由环境析构回收）不在本条的释放事实内。判据
  `test_native_string_concat_local_slot_is_released_exactly_once`、`test_native_curry_env_local_slot_is_released_exactly_once`、`test_native_local_slot_released_at_scope_exit_after_all_reads`、`test_native_local_slot_in_loop_body_is_released_each_iteration`；后端单元
  `test_native_double_local_drop_is_rejected`、`test_native_parameter_slot_drop_is_rejected`、`test_native_drop_then_local_read_is_rejected`。
- `Int` 位运算与受检移位（批次 4.2）：`And`/`Or`/`Xor` 接受两侧同为 `Int`，按二进制补码
  逐位处理，不做值范围检查；`Shl`/`Shr`/`Sar` 接受两侧同为 `Int`，位移量先截断成 `u32`
  （与 VM 的 `b as u32` 同口径），只有 `< 64` 才发射移位指令，越界进入带位置的运行时失败块
  （E6007，与 VM 同码同位置），值溢出不是错误（位被移出）。三条变体按语义分别映射：
  `Shl` 发 `shl`、`Sar` 发 `ashr`（有符号 `>>`，前端把 `>>` 降到 `Sar`）、`Shr` 发 `lshr`
  （逻辑右移，前端今天不产出）。判据
  `test_native_int_bitwise_matches_vm`、`test_native_shift_left_matches_vm`、
  `test_native_shift_right_matches_vm`、`test_native_shift_out_of_range_matches_vm_diagnostic`、
  `test_native_shift_amount_truncates_like_vm`、合成 IR 的
  `test_native_sar_instruction_uses_arithmetic_shift` 与
  `test_native_shr_instruction_uses_logical_shift`，均在 O0 与 O2 各跑一遍；
  后端单元判据 `test_native_int_bitwise_operands_are_accepted`、
  `test_native_shift_operands_are_accepted`、`test_native_shift_mixed_operand_is_rejected_with_location`。
- `Float` 标量（批次 4.5）：`Add`/`Sub`/`Mul`/`Div` 接受两侧同为 `Float`，直接发射
  `fadd`/`fsub`/`fmul`/`fdiv`；`Neg` 发射 `fneg`；`%` 是**floor 取模**（结果符号随除数），
  经运行时入口 `__yx_rt_floor_mod_f64` 而不是 LLVM `frem` 的截断语义（`-7.5 % 2.0` 得 `0.5`，
  `frem` 会得 `-1.5`）；六种比较按 IEEE/Rust 语义对齐 VM：`Eq`/`Lt`/`Le`/`Gt`/`Ge` 用 ordered
  谓词，`Ne` 必须用**无序** `UNE`（`NaN != NaN` 为真，ordered `ONE` 会判成假）；`Float` 的
  局部、形参、返回与 `Phi` 汇合都在支持集内。判据 `test_native_float_arithmetic_matches_vm`、
  `test_native_float_nan_and_infinity_match_vm`；混型 Int×Float 见拒绝边界。
- 控制台与字符串长度（批次 4.6）：`std.io.print` / `std.io.println` 接受**一个或
  多个**参数，每个参数限 `Int`/`Bool`/`String`；`std.string.len` 接受 `String` 并返回
  `Int`。参数与返回类型全部按 IR 事实（值表 `ValueInfo.ty`）核对。显示口径与 VM 的
  `format_value_with_prefix`（`src/std/io.rs`）逐字节一致：`Int` 十进制、`Bool` 为
  `true`/`false`、`String` 输出原始 UTF-8 字节（按显式长度，不以 NUL 为界），多参数
  之间只输出一个空格，`println` 在最后一个参数后追加一个 `\n`；`Float` 实参见拒绝
  边界。`std.string.len` 是**码点数**口径（`src/std/string.rs` 的 `native_len`，#385
  D1/D2 定案），不是 UTF-8 字节数。判据 `test_native_println_stdout_matches_vm`、
  `test_native_multi_argument_print_matches_vm`（stdout 逐字节比对 VM 与 O0/O2）、
  `test_native_string_len_matches_vm`。
- `std.fs.walk`（批次 4.6 扩展）：按层排序的深度优先遍历，返回包含目录项自身
  与全部后代的 `Vec(String)`；判据 `test_native_fs_walk_matches_vm`。
- `std.fs.read_dir`（批次 4.6 扩展）：返回按名称字节序排序的 `Vec(String)`
  （不含 `.` / `..`），每个名称是独立 owned 字符串；判据
  `test_native_fs_read_dir_matches_vm`。
- `std.fs` 目录/条目操作（批次 4.6 扩展）：`mkdir`/`mkdir_all`/`rmdir`/`remove`、
  `copy`/`rename`；成功返回 `Bool`，失败 E6007 退出 1。判据
  `test_native_fs_dir_and_entry_ops_match_vm`（mkdir_all 逐层 rmdir、普通文件
  write/copy/rename/read/remove）。
- `std.fs` 路径分量（批次 4.6 扩展）：`path_join` / `path_basename` / `path_dirname` /
  `path_extension`；按 Linux `/` 分隔符与 Rust `Path` 的常用成功
  路径同口径，返回新建 owned 字符串。判据 `test_native_fs_path_ops_match_vm`。
- `std.fs` 文件整体读写（批次 4.6 扩展）：`read_file`/`write_file`/`append_file`
  与 `exists`/`is_file`/`is_dir`；路径与内容都以 `{ptr, len}` 传入，运行时复制成
  NUL 终止路径后走 C 文件 API，错误写 E6007 并退出 1。判据
  `test_native_fs_file_io_matches_vm`（write/append/read、exists/is_file/is_dir 与
  VM/O0/O2 stdout 一致）。
- `std.fs` 临时目录/文件（批次 4.6 扩展）：`temp_dir` / `mkdtemp` / `tmpfile`；
  路径由 `$TMPDIR` 或 `/tmp` + 前缀 + `mkdtemp`/`mkstemp` 随机后缀组成，
  不自动回收。判据 `test_native_fs_temp_apis_match_vm`。
- `std.convert.to_string` 标量分支（批次 4.6 扩展）：`Int`/`Bool`/`String`
  分别走十进制、`true`/`false` 与复制；`Float` 与容器格式化仍不在支持集。判据
  `test_native_convert_to_string_scalars_match_vm`。
- `std.io.read_line`（批次 4.6 扩展）：`() -> String`，读一行并去掉行尾
  `\n`/`\r\n`，EOF 返回空串；返回新建 owned 字符串，未读入内容时也分配独立
  empty 对象。判据 `test_native_read_line_matches_vm`（stdin 逐行、CRLF、EOF 与
  RC 平衡）。
- `std.math` 标量（批次 4.6 扩展）：整数 `abs`/`max`/`min` 与浮点
  `fabs`/`fmax`/`fmin`/`sqrt`/`floor`/`ceil`/`round`/`pow`/`sin`/`cos`/`tan`
  进入内置白名单，常量 `PI`/`E`/`TAU` 以 LLVM `f64` 常量直接发射；整数 `clamp`
  的 `min > max` 走运行时 E6007 + 调用点位置。浮点入口直接转 libm（链接已带
  `-lm`），NaN/符号零语义与 Rust `f64` 对应函数一致。判据
  `test_native_math_scalar_builtins_match_vm`、`test_native_math_clamp_matches_vm`。
- 字符串谓词（批次 4.6 扩展）：`std.string.contains`、`std.string.starts_with`、
  `std.string.ends_with` 接受两个 `String` 并返回 `Bool`，`std.string.is_empty` 接受一个
  `String` 并返回 `Bool`；空 needle/prefix/suffix 恒真，`contains` 按显式字节长度做子串
  扫描，UTF-8 多字节内容按字节匹配。运行时入口见「运行时 ABI 约定」；判据
  `test_native_string_predicates_match_vm`（字面量与空参数）、
  `test_native_string_predicates_owned_match_vm`（owned 拼接结果，RC 平衡）。
- 字符串查询（批次 4.6 扩展）：`std.string.concat` 接受两个 `String` 并返回新建
  owned 字符串（与 `String + String` 共用 `__yx_rt_str_concat`）；
  `std.string.index_of` 返回首次出现的**码点下标**（未命中 -1，空 needle 0）；
  `std.string.char_code` 返回第 `i` 个码点的标量值（越界/非法 -1）；
  `std.string.repeat` 按次数重复并返回新建 owned 字符串；
  `std.string.substring` 按**码点**区间 `[start, end)` 切片（负 start 为空、负 end 取
  总码点数、start > end 为空），同样返回新建 owned 字符串；`std.string.split` / `std.string.chars`
  返回新建 `Vec(String)`（空分隔符按码点切分，非空分隔符保留空段）；
  `std.string.replace` 替换全部不重叠出现（空 old 返回原串的新 owned 副本）；
  `std.string.trim` 去掉首尾 Unicode White_Space（Rust `str::trim` 口径）。
  运行时入口见「运行时 ABI 约定」；判据 `test_native_string_query_builtins_match_vm`、
  `test_native_string_repeat_and_substring_match_vm`、
  `test_native_string_split_and_chars_match_vm`、`test_native_string_replace_matches_vm`、
  `test_native_string_trim_matches_vm`（UTF-8、空参数、越界、空段与 RC 平衡）。
- std 特化函数（S4.9）：monomorphizer 生成的 `std.xxx(t)` 函数在
  `generic_params` 已清空、签名与体都落在支持集时，按普通函数建签名并分析；
  未特化的 std 泛型函数仍不在支持集，在调用点带位置拒绝。实参里的
  `Ref<Vec/Dict/Tuple/String>` 与不可变标量 `Ref` 透明映射到同形态（借用帧槽
  按 S4.8 记账），`&mut` 标量仍拒绝。`std.list` 的
  `push`/`append`/`len`/`contains` 已由该通道进入支持集。
- 非捕获闭包（批次 5.1，S6 阶段一）：`MakeClosure`（`env` 为空）+ `CallDyn` 间接调用。
  值形状是 `{ fnptr, envptr }`（非捕获时 `envptr` 为 null），闭包函数的 ABI 在**第一位**
  多一个隐藏的 `env` 指针，非捕获函数体不读它；目标函数按「被 `MakeClosure` 指向」识别
  （不看名字前缀），签名取 `FunctionIR.params/return_type`、调用点的参数与返回类型取自
  `ValueInfo.ty` 的 `MonoType::Fn`。覆盖：闭包作实参、`h(h(x))` 嵌套调用、`Int`/`Bool`/
  `String`/`Void` 四种签名、闭包结果参与 stdout。判据
  `test_native_non_capturing_closure_matches_vm`；拒绝边界的后端单元判据
  `test_native_native_function_value_is_rejected`。
- curry 生成的非空 env（S6.2a/S6.2b）：包装层 `MakeClosure` 的 `env` 操作数按值拷贝进堆环境，
  闭包层的帧前段 `0..env.len()` 由 env 铺入、IR 形参位于 `env.len()..`（与 `src/middle/ir/verify.rs`
  的 `FnView::env_len` 同一布局口径，也与 VM 的 `final_args = env + args`、
  `Frame::with_args` 一致）。布局逐位取创建点操作数的既有类型事实——值表 `ValueInfo.ty`、
  已定型槽位或常量——收 `Int`/`Bool`/`Float`/`String`（`String` 字段是 `{ ptr, len }`）
  以及 `Vec`/`Dict`/`Tuple`/`Struct` 句柄（S6.2b，按 Shared 所有权 retain/release）；
  同一闭包目标的所有创建点必须逐位一致，取不到、`Closure` 值或其它形态一律带位置拒绝，
  不猜类型。覆盖：`f(10)(10) == 20`、三层 curry 与部分应用、curry 值作实参、四种标量
  env 字段类型、容器/Struct 捕获、两个 curry 实例互不串味、stdout 逐字节一致。判据
  `test_native_curry_env_matches_vm`；容器/Struct 捕获判据
  `test_native_vec_closure_env_matches_vm`、`test_native_dict_closure_env_matches_vm`、
  `test_native_tuple_closure_env_matches_vm`、`test_native_struct_closure_env_matches_vm`；
  表达式位置 lambda 的同一个 `LoadUpvalue` 通道由
  `test_native_expression_lambda_load_upvalue_matches_vm` 钉住；后端单元判据
  `test_native_curry_env_layout_is_recorded`、
  `test_native_closure_env_vec_field_is_accepted`、
  `test_native_dict_closure_env_is_accepted`、
  `test_native_store_upvalue_is_rejected_with_position`、
  `test_native_load_upvalue_outside_env_is_rejected`、
  `test_native_closure_env_layout_mismatch_is_rejected`、
  `test_native_closure_env_function_value_is_rejected`。
- 闭包环境回收（S3.1 / S3.4）：curry 生成的堆环境是带对象头的引用计数对象——创建点
  收养一个引用，拷贝点 retain，`Drop(Value)` release，计数归零由运行时 free；局部槽的
  `Drop(Local)` 按 #614 唯一事实在作用域出口释放一次（S3.3）；环境持有的拥有字段（String/
  Vec/Dict/Tuple/Struct）在计数归零时由环境析构逐字段 release 一次（S3.4/S6.2b，见
  「闭包环境（curry）」）。覆盖：直接
  调用链 `add(10)(10)`、curry 值作实参（callee 借用、caller 释放）、`Move` 后先释放源
  再用拷贝、具名槽回收、String 字段随环境回收（含两个字段与拷贝后最后一个引用）；判据
  `test_native_curry_env_is_freed_when_closure_dies`、
  `test_native_curry_env_copy_keeps_environment_alive`、
  `test_native_curry_env_passed_as_argument_is_not_freed_by_callee`、
  `test_native_curry_env_local_slot_is_released_exactly_once`、
  `test_native_curry_env_string_field_is_released_with_environment`、
  `test_native_closure_env_with_two_string_fields_is_released_exactly_once`、
  `test_native_curry_env_without_string_fields_is_not_released_extra`、
  `test_native_closure_env_copy_releases_fields_with_last_reference`，边界探针
  `test_native_local_slot_in_loop_body_is_released_each_iteration`，诊断静默判据
  `test_native_rc_trace_is_silent_without_env_var`。
- `Vec` 容器（S4.1）：`Vec(T)`（T = `Int`/`Bool`/`Float`/`String`）的
  列表字面量构造（长度必须是常量）、索引读写（`xs[i]` / `xs[i] = v`）与
  `.length`（元素数）与**可增长追加**（写 `idx == len`）。值形状是容器状态块指针
  句柄（LLVM `ptr`，状态块 `data`/`len`/`cap`/`elem_size`）：拷贝共享状态块、
  原地写与追加对别名可见；拷贝 retain、`Drop(Value)`/`Drop(Local)` release，元素由
  容器析构在计数归零时逐个 release；借用 `Ret` 是复制、拥有 `Ret` 是转移。`Vec`
  可作形参、返回值与 `Phi` 汇合值；`Bool`/`Float` 元素与标量同路径。索引结果在
  值表里**显式未知**（lower 的前向类型推导不覆盖索引形态）时，元素类型由指令形态
  给出（`Vec(T)` 的 T），`String` 元素只按**借用**读取——IR 没有该值的
  `Drop(Value)` 释放事实；出现在 `Ret` 或 `Phi` 单用 incoming 这类转移位置时
  仍取一份自己的引用。判据
  `test_native_vec_int_literal_index_and_length_matches_vm`、
  `test_native_vec_bool_float_literal_matches_vm`、
  `test_native_vec_alias_copy_releases_with_last_reference`、
  `test_native_vec_string_elements_are_released_exactly_once`、
  `test_native_vec_borrowed_element_read_is_not_leaked`、
  `test_native_vec_string_element_returned_is_owned_exactly_once`、
  `test_native_vec_phi_single_use_transfer_releases_exactly_once`、
  `test_native_vec_index_out_of_bounds_matches_vm_diagnostic`。
- `Dict` 容器（S4.2）：`Dict(K, V)`（K = `Int`/`Bool`/`String`，V =
  `Int`/`Bool`/`Float`/`String`）的字典字面量构造、按键读/写（缺键新增、
  命中更新、重复键 last-wins）、`contains`（`k in d` 是键成员判定）与
  `.length`（条目数）。值形状是容器状态块指针句柄（LLVM `ptr`，状态块
  `data`/`len`/`cap`/`key_kind`/`value_kind`）：拷贝共享条目区、原地写对
  别名可见；拷贝 retain、`Drop(Value)`/`Drop(Local)` release，`String` 键/值
  由容器析构在计数归零时逐条目 release；借用 `Ret` 是复制、拥有 `Ret` 是转移。
  `Dict` 可作形参、返回值与 `Phi` 汇合值；`Bool`/`Float` 值与标量同路径。
  读键缺键报 E6008（`key not found: {key}`，消息口径与 VM 的
  `format!("{}", key)` 一致），带本条指令的源码位置。索引结果在值表里显式
  未知时，值类型由指令形态给出（`Dict(K, V)` 的 V），`String` 值只按**借用**
  读取（IR 没有该值的 `Drop(Value)` 释放事实）；出现在 `Ret` 或 `Phi` 单用
  incoming 这类转移位置时仍取一份自己的引用。判据
  `test_native_dict_string_key_read_update_insert_matches_vm`、
  `test_native_dict_bool_float_values_match_vm`、
  `test_native_dict_contains_true_and_false_matches_vm`、
  `test_native_dict_duplicate_key_last_wins_matches_vm`、
  `test_native_dict_missing_key_matches_vm_diagnostic`、
  `test_native_dict_alias_copy_releases_with_last_reference`、
  `test_native_dict_string_values_are_released_exactly_once`、
  `test_native_dict_phi_transfer_releases_exactly_once`；源码面不可达的
  Int/Bool 键、空字典、`.length` 与 owned `String` 键由合成 IR 判据覆盖（见
  「容器（Dict）」的边界说明）。
- 直线指令；无 `Phi` 的分支和循环（`Jmp`、`JmpIf`、`JmpIfNot` 按 `BasicBlock` 发射），判据为
  `test_native_no_phi_branch_executes_both_edges`、`test_native_no_phi_loop_matches_vm`。
- `Phi` 汇合：生产端 SSA 的 `Phi`
  在 LLVM 块首发射，incoming 沿前驱边、按 IR 块 label 登记；dst 与已知输入的类型证据取
  `ValueInfo.ty`。显式未知输入按生产端 `resolve_phi_type`
  同一契约跳过已知类型比较，是否放行由可观察性判据决定：合并值没有使用点（死合流；生产端
  `while` 短路累加器的循环头 `Phi`
  即此类）时 `undef`
  不可观察，发射层按 dst 类型物化；合并值被使用（live）则带位置拒绝，见下文拒绝边界。判据为
  `test_native_phi_short_circuit_merge_matches_vm`、`test_native_if_value_merge_matches_vm`、`test_native_while_merge_value_matches_vm`、`test_native_nested_merge_value_matches_vm`，后端单元判据
  `test_native_phi_accepts_known_merge_type`、`test_native_phi_dead_unknown_incoming_is_allowed`。`Phi`
  汇合内的运行期失败与 VM 同诊断码与位置，判据为
  `test_native_phi_failure_path_matches_vm_diagnostic`。
- `Local` 合并：alloca 统一提升到函数入口块，分支只发射 store，汇合读等价 VM 帧槽语义；同一 `Local`
  在多个前驱块写、汇合后读不再拒绝，判据为
  `test_native_local_multi_arm_merge_matches_vm`，后端单元判据
  `test_native_local_multi_predecessor_write_is_allowed`；合成 IR 的单前驱 `Phi` 判据为
  `test_native_phi_module_builds_and_runs`。
- 控制流正例（真实 Driver 源文件，native O0/O2 与 VM 的退出码与 stdout 逐项对照）：break/continue
  `test_native_break_continue_matches_vm`、嵌套 if/else
  `test_native_nested_if_else_matches_vm`、嵌套 while `test_native_nested_while_matches_vm`、循环内
  `Local` 更新 `test_native_loop_local_update_matches_vm`、跨块 `Value` 直用
  `test_native_cross_block_value_matches_vm`。
- 失败路径：受支持的上下文里运行期失败与 VM 同诊断码与位置——循环内除零
  `test_native_loop_division_by_zero_matches_vm_diagnostic`（E6001）、直线溢出
  `test_native_add_overflow_reports_source`（E6007）。
- `Operand::Value` 作指令 dst 并读回：`test_native_value_destination_readback`。
- `Operand::Value` 的类型来自 `ValueInfo.ty`；`Local` 保持存储语义，`Arg`/`Global` 不变。
- 多文件项目（入口与合并）：库 API `build_native_project_with_options`
  复用编排层的发现、合并与初始化次序，CLI 的 `build <entry.yx> --emit exe` 在入口向上找到
  `yaoxiang.toml`
  时走项目路径，找不到项目根保持单文件路径（B-i）。多文件夹具（跨文件常量、子目录模块、init 次序）在 CLI 与 API 形态下均与 VM 同结果，判据为
  `test_native_multifile_use_constant_cli_and_api`、`test_native_multifile_subdirectory_module_cli_and_api`、`test_native_multifile_init_order_cli_and_api`。
- 入口身份：模块先执行 `__yx_module_init`，再按 `ModuleIR.entry_function` 调 Bin 入口；`Script` 的
  `entry_function` 为空时不隐式调用 `main`。
- 文件身份：函数按 `function_files`、模块 init 按 `init_file_ids`
  选择真实文件路径，带位置诊断与运行期错误指向真实文件，判据为
  `test_native_multifile_dependency_init_diagnostic_uses_real_file`、`test_native_multifile_dependency_function_diagnostic_uses_real_file`。

**拒绝边界**：

- `Phi`
  自身的结构拒绝（批次 3.5 收窄后的残余边界）：dst 不是 SSA 值、dst 类型显式未知或不受支持、已知输入类型不一致、incoming 不是 SSA 值或常量（`Local`/`Arg`/`Global`
  输入需要前驱出口 load，不在映射面内）、没有 incoming（无前驱块）、`Phi`
  不在块首分组，均显式拒绝且带源码位置；后端单元判据
  `test_native_phi_unknown_destination_is_rejected`、`test_native_phi_known_type_mismatch_is_rejected`、`test_native_phi_local_incoming_is_rejected`、`test_native_phi_entry_block_without_incoming_is_rejected`。LLVM
  verifier 兜底失败同样包装为 AOT 自有诊断，不外泄 LLVM 原文。
- `Phi` 的 live 显式未知 incoming：显式未知输入进入合并值被本函数任一指令使用（live）的
  `Phi` 时，按 dst 类型物化 `undef` 会让 VM 帧槽默认 Void 变成可观察的未定义值，与
  `Local`「读点在某条路径上没有写」同一口径，构建期带 `Phi` 源码位置拒绝、不产生产物；诊断点名值
  id 并说明 Void/undef 边界。Void 合并值没有 LLVM phi 形态、不物化 `undef`，不在此判据内。判据为集成
  `test_native_live_unknown_incoming_phi_is_rejected_with_location`（断言诊断含源码位置且失败构建不产出产物），后端单元判据
  `test_native_phi_live_unknown_incoming_is_rejected`。
- `Local`
  读点未写：读点在某条可达路径上从未写过该槽（VM 帧槽默认 Void，带类型的 alloca 无法物化），显式拒绝并带源码位置；后端单元判据
  `test_native_local_read_without_write_on_path_is_rejected`。顺序写与循环重复写合法，后端单元判据
  `test_native_local_sequential_write_is_allowed`、`test_native_local_loop_repeated_write_is_allowed`。
- 显式未知值与合成坏 IR：值类型显式未知 `TypeRef("?")` 或不支持（如
  `Float(64)`）时报带值 id 与原始类型的 unsupported，合成多定义在 `verify_ssa`
  入口先红；这是 lower 侧类型覆盖缺口，补齐归 lower，不在 AOT 推断或静默 Void。判据为
  `test_native_explicit_unknown_value_is_rejected`（集成与后端单元各一条）、`test_native_multi_definition_value_is_rejected`、`test_native_unsupported_value_type_is_rejected`；失败构建不覆盖上次产物，判据为
  `test_native_rejected_synthetic_ir_preserves_previous_output`。
- `std` 调用（批次 4.6 收窄 + S4.9）：内建白名单为 `std.io.print`、`std.io.println`、
  `std.string.len`、`std.string.contains`、`std.string.starts_with`、`std.string.ends_with`、
  `std.io.read_line`、`std.convert.to_string`（Int/Bool/String）、
  `std.fs.temp_dir`/`mkdtemp`/`tmpfile`、
  `std.fs.read_file`/`write_file`/`append_file`/`exists`/`is_file`/`is_dir`、
  `std.fs.path_join`/`path_basename`/`path_dirname`/`path_extension`、
  `std.fs.mkdir`/`mkdir_all`/`rmdir`/`remove`/`copy`/`rename`/`read_dir`/`walk`、
  `std.string.is_empty`、`std.string.concat`、`std.string.index_of`、
  `std.string.char_code`、
  `std.string.repeat`、`std.string.substring`、`std.string.split`、`std.string.chars`、
  `std.string.replace`、`std.string.trim`、`std.math.abs`/`max`/`min`、
  `std.math.fabs`/`fmax`/`fmin`/`sqrt`/`floor`/`ceil`/`round`/`pow`/`sin`/`cos`/`tan`、
  `std.math.clamp` 与常量 `PI`/`E`/`TAU`；
  此外，monomorphizer 已特化且体在支持集内的 `std.*(t)` 函数
  按普通函数分析。没有特化签名的 std 调用（如 `std.string.upper`、`std.io.read_line`）
  仍带源码位置显式拒绝并点名目标，判据 `test_native_std_call_outside_allowlist_is_rejected`。
  白名单内部也有边界：`print`/`println` 的参数逐个限 `Int`/`Bool`/`String`，`Float`
  实参带位置拒绝，判据 `test_native_std_print_unsupported_arguments_are_rejected`；
  多参数已支持，判据 `test_native_multi_argument_print_matches_vm`。`std.assert.assert` 保持既有
  硬判（`Bool` 或 `(Bool, String)`，返回 `Void`）。
- `Script` 定义了 `main` 却没有任何调用：构建期显式拒绝（带 `source:line:column`
  的 AOT 能力边界诊断，不产生产物），文案说明「`Script` 定义 `main`
  但未调用、AOT 不隐式调用」并给出改用 Bin 项目或移除未调用 `main` 的路径；集成判据
  `test_native_script_unused_main_is_rejected`。`Script` 无 `main`
  仍可构建（`test_native_script_without_main_still_builds`），`Script` 显式调用 `main`
  与 Bin 项目入口不受影响（`test_native_project_bin_entry_function_is_called`）。
- `String` 支持集之外的字符串操作：`StringGetChar`（`s[i]`）有生产者，带位置拒绝；
  `StringConcat`/`StringFromInt`/`StringFromFloat` 在当前生产端没有生产者，落到通配
  拒绝臂——它们不是真实程序的可达形态，本文不以它们描述拒绝面。拼接只接受
  `String + String`：`-`/`*`/`/`/`%` 没有字符串语义，仍按数值臂带位置拒绝。混型比较
  （`String` 与 `Int` 等）同样带位置拒绝。判据
  `test_native_string_operation_outside_slice_is_rejected`、
  `test_native_string_mixed_comparison_is_rejected_with_location`、
  `test_native_string_subtract_is_rejected_with_location`。
- 容器（S4.1/S4.2）的拒绝边界：列表字面量以外的构造（运行期长度、
  `Vec(T)()` 的 `len = n` 路径、列表推导的 `push`）带位置拒绝；嵌套 `Vec`、
  `Dict`/`Set`/结构体与闭包元素在元素位置带位置拒绝（
  `container slot type must be Int, Bool, Float or String`）；空列表或异型列表
  字面量在元素类型不可证时带位置拒绝；字典的嵌套键/值、`Set`/结构体/
  闭包键值、`Float` 键、异型键/值与无类型事实的空字典在构造点带位置拒绝；
  `Contains` 只打开 `Dict` 的键成员判定（`Vec` 上的 `in` 带位置拒绝）；
  `Set`/`Range` 的索引与字段访问、
  `StringLength` 的 `String` 字节数口、异型元素/键值写入、借用索引结果的
  `Drop` 都带位置拒绝，不静默猜类型或静默回退；`std.dict` 库函数在调用点带位置
  拒绝。容器判等只打开同型 `Vec(T)` 与同形状 `Tuple`；`Dict` 判等、异型/异形状
  容器判等与容器顺序比较带位置拒绝（VM 对同型 `Dict==Dict` 报运行期 E6007，
  AOT 不把它当作成功语义）。判据 `test_native_vec_nested_container_is_rejected_with_location`、
  `test_native_dict_nested_value_is_rejected_with_location`、
  `test_native_dict_float_key_ir_is_rejected_with_location`、
  `test_native_std_dict_function_is_rejected_with_location`、
  `test_native_dict_length_field_is_frontend_rejected_like_vm`、
  `test_native_dict_equality_is_rejected_with_location`；后端单元判据覆盖
  其余形态。
- Struct（S4.5/S4.6）的拒绝边界：数据字段只收 `Int`/`Bool`/`Float`/`String`
  或嵌套 `Struct`；方法字段（`is_method`）在构造点带位置拒绝。Struct 作为
  Vec/Dict/Tuple 元素、运行期字段索引与顺序比较同样拒绝；
  `Eq`/`Ne` 已按递归形状打开。判据
  `test_native_struct_as_vec_element_is_rejected_with_location`；后端单元判据覆盖
  字段形状的接受/拒绝。
- 混型 Int×Float 算术（批次 4.5）：操作数必须同型。VM 在 typecheck 层把 `Int` 提升成
  `f64`（RFC-011b 的 widening），但 IR 不落显式 widening 指令，AOT 侧无法从 IR 判出提升点，
  因此 `Int + Float` 一类带位置拒绝，不猜一种语义（判据
  `test_native_float_mixed_int_operands_are_rejected`，同一用例核对 VM 侧确实能跑）。
- 闭包环境边界（S6.2a/S6.2b 收窄后的残余形态）：
  - **只读**：`StoreUpvalue` 带位置拒绝——curry 的环境是值捕获，写入需要可变捕获语义，本片不猜；
    `CloseUpvalue` 同样带位置拒绝（堆环境没有要关闭的栈槽）。判据
    `test_native_store_upvalue_is_rejected_with_position`。
  - **布局不可证明**：env 操作数没有既有类型事实（槽位未定型）、或类型是 `Closure` 等
    不在支持集的形态时带创建点位置拒绝；集成判据
    `test_native_curry_function_env_is_rejected`，后端单元判据
    `test_native_closure_env_function_value_is_rejected`。
  - **多站点不一致**：同一闭包目标的两个创建点给出不同 env 长度或逐位类型不同时，第二个站点
    带位置拒绝并点名两份布局（隐藏 env ABI 只有一套布局）；后端单元判据
    `test_native_closure_env_layout_mismatch_is_rejected`。
  - **没有环境可读**：普通函数（无隐藏 env）里的 `LoadUpvalue` 按越界带位置拒绝，诊断如实说明
    「本函数环境有 0 个字段」；后端单元判据 `test_native_load_upvalue_outside_env_is_rejected`。
  - **环境套环境**：内层 lambda 的 env 操作数来自外层 lambda 的 `LoadUpvalue` 结果，该结果的
    `ValueInfo.ty` 是显式未知。L4 不用 env 布局回填值表类型（那是替生产端猜类型），带位置拒绝；
    后端单元判据 `test_native_load_upvalue_unknown_destination_is_rejected`。
  - **直调捕获闭包**：捕获闭包的函数值只能经 `CallDyn` 调用（`envptr` 来自函数值本身），
    对捕获闭包的**直接** `Call` 带位置拒绝。
  - `MakeClosure` 的目标不是本模块闭包函数（如 `std.*` 原生函数值）带位置拒绝。

  `spawn` 捕获（非空 env 的另一来源）不在本片支持集：所在函数的 `Spawn` 指令仍按既有
  「直线 AOT-1 子集之外」带位置拒绝，`spawn` 闭包的环境布局归 S9。

- 借用操作数作 `Drop`/`Ret`（S3.1 收窄）：`Drop` 打在借用操作数（`Arg`/`Const`，
  没有生产者）上、或带对象头的类型（`Closure`）把借用的 `Arg`/`Local` 作 `Ret` 时，均带
  位置拒绝——前者会释放一个不存在的引用，后者会交出一个 callee 不拥有的引用（R3）。标量
  借用的 `Ret`（如 `Ret %0` 的 `Int`）不在所有权面内，保持既有语义。后端单元判据
  `test_native_drop_of_argument_operand_is_rejected`、
  `test_native_drop_of_constant_operand_is_rejected`、
  `test_native_ret_of_borrowed_closure_argument_is_rejected`、
  `test_native_ret_of_borrowed_closure_local_is_rejected`，反例
  `test_native_ret_of_owning_closure_value_is_accepted`。
- 不支持的全局类型（批次 4.4，S4.7 收窄）：闭包、资源与 `Float` 全局仍带位置拒绝、不产生产物，
  不静默按 `Void` 回落。`Float` 全局的类型会先登记，初始化写入点由分析层的
  `Operand::Global` 分支带位置拒绝（判据 `test_native_unsupported_global_type_is_rejected`，
  该用例断言初始化式的 `file:line`）；声明但从未写入的 `Float` 全局在模块收尾时按全局名
  拒绝。容器/Struct 全局自 S4.7 起是程序生命周期的堆根（见支持集），不再属于拒绝面。
- 槽位缺指针（批次 4.3 收口：补齐证据 + 非 `Void` 硬失败）：`Void` 是唯一没有 LLVM 形态的
  标量（后端单元判据 `test_only_void_scalar_has_no_llvm_form`），分析层只放行 `Void`/`Int`/
  `Bool`/`Float`/`String`，另外四种槽位都在入口块拿到 alloca、全局槽位由 `declare_globals` 物化——
  因此「槽位缺指针」只可能是 `Void`。`Void` 槽位的读取按**类型**物化为 `Void`，与
  `Const(ConstValue::Void)` 同一规则，不依赖缺指针兜底（集成判据
  `test_native_void_slot_reads_are_explicit`；已声明 `Int` 全局的读取判据
  `test_native_declared_int_global_read_is_materialized`）。非 `Void` 槽位缺指针是发射层不变量
  被破坏：`bail!` 点名槽位与类型、构建失败且不产生产物，不再静默物化 `Void`。未声明的全局
  槽位在 `verify_ssa` 闸门按槽位越界拒绝并点名槽位（判据
  `test_native_undeclared_global_read_is_rejected`）——发射层收不到这条读取。

**L4 自有判据的性质（L3 裁决）**：批次 3.5 后该性质由 `src/backends/llvm/analysis.rs` 的
`check_local_read_definitions`（自建可达块 CFG、前驱表与 must-def 集合不动点）、`Phi`
的类型证据检查（dst 与已知输入取 `ValueInfo.ty`，显式未知输入按生产端 `resolve_phi_type`
同一契约跳过已知类型比较）与 `Phi`
的可观察性判据（见下）共同承担。这是**支持集判定**——判定程序是否落在 AOT
支持集内并给出带位置的拒绝，不是重建 SSA 或类型：不生成
`Phi`、不重命名，`Local` 合并由发射层把 alloca 提升到入口块实现，判据不跨层。

**可观察性判据的保守上界（提交 `5e26ea2b`）**：`live`
取全函数上界——`Phi` 的 dst 出现在本函数任一指令的 `use_operands`
里（含其他 `Phi`
的 incoming）即视为 live，不做可达性分析。取舍：宁可拒绝也不把不可证明的 VM 帧槽默认值静默物化成
`undef`；代价是误拒面——死 `phi` 链（被另一条死 `Phi`
的 incoming 引用）与不可达块里的使用点会被计成 live 而遭拒绝，尽管 `undef`
实际不可观察。后续复核条件：真实程序（生产语料或用户程序）被该上界误拒时，再把 `live`
改为可达性感知的使用点集合；当前生产端的死合流形态（`while` 短路累加器的循环头
`Phi`，无任何使用点）不受影响。

**L3 裁决（2026-11-27，批次 3.5 收口时记录）**：这套汇合判据保持 L4 自有，不在本批提升到 L3——`src/middle/`
的生产端 SSA 与 `verify_ssa` 不消费它，L4 不向 L3 反向输出判定接口。事实依据：实现提交 `17882acb` 中
`check_local_read_definitions` 仅被 `src/backends/llvm/analysis.rs` 调用；`Phi` 类型检查只读取
`ValueInfo.ty` 与 `is_explicit_unknown_type`
这两个 L3 已有定义。后续复核点：其他后端（如字节码或 Wasm 通道）需要同一支持集判定时，先裁决判据入 L3 的接口形态，再搬移；L3 自身不因本批新增任何汇合判据。

**登记项（2026-11-26 复审）**：

- **项目配置的取用有两条链**：CLI 从项目根的 `yaoxiang.toml`
  读出编译配置再灌入项目 native 构建；库 API 由调用方直接传入编译配置，库侧不读 toml。两条链汇到同一处（`build_native_project_with_options`
  的配置形参），因此项目 native 路径与 `run`/`check` 链读到同一份上限。
- **`--emit bytecode` 仍是单文件语义**：项目入口只作用于
  `--emit exe`；字节码路径恒按单个文件构建，不合并项目。
- **`Script` 不隐式调用 `main` 的保证是两条合起来**：发射层按 `ModuleIR.entry_function`
  调 Bin 入口，`Script` 的 `entry_function` 为空时不调 `main`；分析层再拒绝「定义了 `main`
  却不可达」的 `Script`。二者合起来，`Script` 加未调用 `main` 不会静默 exit 0。
- **assert 白名单是硬判**：分析层对 `std.assert.assert` 硬判参数形态（`Bool` 或
  `(Bool, String)`），返回类型由分析器直接拥有（`Void`），不推断其他未知值。
- **L4 的指令形态类型规则**：有三类值在值表里是显式未知、但类型由**指令形态**唯一
  确定，由 L4 分析器拥有：`std.assert` 的返回类型（`Void`）、`LoadIndex` 的结果类型
  （容器元素/值类型）与 `Contains` 的返回类型（`Bool` 谓词）；`LoadIndex` 还带一条
  借用规则（值表无释放事实时只读消费按借用，见「容器（Vec）」与「容器（Dict）」）。补进的只是分析层**副本**（`FunctionAnalysis`
  的值类型/借用集合），
  不回写 IR、不重建 SSA；其余显式未知仍按拒绝处理，缺口归 lower 的类型覆盖补齐。

**等价账本（最小集，二十条）**：

| #   | 条目                                       | 状态           | 判据                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | 守的决策                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| --- | ------------------------------------------ | -------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | 无 `Phi` 分支                              | 已收口         | `test_native_no_phi_branch_executes_both_edges`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | 支持集声明：无 `Phi` 的分支在支持集内，条件两条边都要发射                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 2   | 无 `Phi` 循环与 `Local` 存储               | 已收口         | 可执行账本同时钉住两条判据：`test_native_no_phi_loop_matches_vm`、`test_native_loop_local_update_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | `Local` 保持存储语义：顺序写与循环重复写合法                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 3   | 多文件 init 次序                           | 已收口         | `test_native_multifile_init_order_cli_and_api`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | 入口身份：模块先执行 `__yx_module_init`，再调 Bin 入口                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 4   | 循环内除零（E6001）                        | 已收口         | `test_native_loop_division_by_zero_matches_vm_diagnostic`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | 失败路径与 VM 同诊断码与位置                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 5   | `Phi` 映射                                 | 已收口         | `test_native_phi_short_circuit_merge_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | `Phi` 汇合按前驱边发射 incoming、类型证据取 `ValueInfo.ty`，短路合流与 VM 同结果，不静默拒绝支持集内程序                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 6   | 合并 `Local`                               | 已收口         | `test_native_local_multi_arm_merge_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | 多前臂写—汇合读由入口块 alloca 承载，与 VM 帧槽语义同结果，不外泄 LLVM 原文                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 7   | 显式未知类型                               | 已收口（拒绝） | `test_native_explicit_unknown_value_is_rejected`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | 未知类型不静默猜测、不静默 Void                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 8   | `String` 判等与顺序                        | 已收口         | `test_native_string_equality_matches_vm`、`test_native_string_ordering_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | 内容相等不是指针相等；六个算子按 UTF-8 字节字典序，空串、前缀、多字节为边界；合并值经 `Phi` 仍按内容比较                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 9   | 控制台 stdout                              | 已收口         | `test_native_println_stdout_matches_vm`、`test_native_embedded_nul_stdout_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | 输出与 VM 逐字节一致：`Int`/`Bool`/`String` 三种显示、`print` 不换行、`println` 一个 `\n`、含内嵌 NUL 的常量按显式长度整段输出                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 10  | 非捕获闭包                                 | 已收口         | `test_native_non_capturing_closure_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | `{fnptr, envptr=null}` 值形状 + 隐藏 env 参数的闭包 ABI；作实参、嵌套调用、四种签名与 VM 同结果                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 11  | curry 非空 env                             | 已收口         | `test_native_curry_env_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | env 按值拷贝进堆环境 + 帧前段 `0..env.len()` 由 env 铺入 + `LoadUpvalue` 按同一布局取字段；`Int`/`Bool`/`Float`/`String` 四种字段、三层 curry 与两个实例互不串味、VM 与 O0/O2 同结果                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 12  | curry 环境回收                             | 已收口         | `test_native_curry_env_is_freed_when_closure_dies`、`test_native_curry_env_copy_keeps_environment_alive`、`test_native_curry_env_passed_as_argument_is_not_freed_by_callee`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | 运行时对象头 + R1 创建收养 / R2 拷贝 retain / R3 返回转移 / R4 `Drop(Value)` 释放即取走；分配即 1、已覆盖形态恰好回收一次；局部槽按 #614 唯一事实在作用域出口释放（S3.3）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 13  | `String` 动态所有权                        | 已收口         | `test_native_string_concat_matches_vm`、`test_native_string_concat_of_parameters_matches_vm`、`test_native_string_concat_return_of_borrowed_parameter_matches_vm`、`test_native_string_concat_is_freed_exactly_once`、`test_native_string_concat_phi_single_use_true_arm_is_released_exactly_once`、`test_native_string_concat_phi_single_use_false_arm_is_released_exactly_once`、`test_native_string_concat_phi_single_use_computed_arms_is_released_exactly_once`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | `String + String` 每次新分配；`Phi` 单用 incoming 的 `String` 值按 S3.5 转移引用（不再重复 retain）；字面量在只读段带 immortal 哨兵头；拷贝点（含 `LoadUpvalue` 与环境字符串字段）retain、借用 `Ret` 是复制；值路径恰好释放一次；局部槽按 #614 唯一事实在作用域出口释放（S3.3），环境字段按 S3.4 由环境析构释放，全局槽的回收仍未落定                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 14  | 局部槽释放                                 | 已收口         | `test_native_string_concat_local_slot_is_released_exactly_once`、`test_native_curry_env_local_slot_is_released_exactly_once`、`test_native_local_slot_released_at_scope_exit_after_all_reads`、`test_native_string_literal_local_slot_is_not_zeroed`、`test_native_local_slot_in_loop_body_is_released_each_iteration`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | #614 后 `Drop(Local)` 的唯一事实是每槽恰好一条、作用域出口、之后不再读；L4 不再过滤，对带对象头槽读值 → release → 写零，标量槽 no-op。L4 只断言帧前段不释放、重复 Drop 拒绝、Drop 后读拒绝；写零把「读已释放槽位」从 UAF 退化成确定性空值                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 15  | 闭包 env 字段释放                          | 已收口         | `test_native_string_concat_in_closure_env_is_freed_exactly_once`、`test_native_curry_env_string_field_is_released_with_environment`、`test_native_closure_env_with_two_string_fields_is_released_exactly_once`、`test_native_closure_env_scalar_fields_are_not_released`、`test_native_curry_env_without_string_fields_is_not_released_extra`、`test_native_closure_env_copy_releases_fields_with_last_reference`、`test_native_vec_closure_env_matches_vm`、`test_native_dict_closure_env_matches_vm`、`test_native_tuple_closure_env_matches_vm`、`test_native_struct_closure_env_matches_vm`                                                                                                                                                                                                                                                                                                                                                                                                                                   | 环境对象持有拥有字段的一份引用：创建点 retain，计数归零时环境析构逐字段 release 恰好一次（String 取 `{ptr, len}` 的句柄，Vec/Dict/Tuple/Struct 取 `ptr` 句柄；标量字段不动），析构在毒化与 free 之前执行；无拥有字段的布局登记 null 析构；字段随**最后一个**环境引用释放。S6.2b 起容器/Struct 句柄可进环境，`Closure` 仍拒绝。alloc == free、live == 0                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 16  | 容器 `Vec` 字面量、索引与可增长追加        | 已收口         | `test_native_vec_int_literal_index_and_length_matches_vm`、`test_native_vec_bool_float_literal_matches_vm`、`test_native_vec_append_at_length_matches_vm`、`test_native_vec_repeated_append_grows_and_matches_vm`、`test_native_vec_append_through_parameter_alias_matches_vm`、`test_native_vec_alias_copy_releases_with_last_reference`、`test_native_vec_string_elements_are_released_exactly_once`、`test_native_vec_string_append_is_released_exactly_once`、`test_native_vec_borrowed_element_read_is_not_leaked`、`test_native_vec_string_element_returned_is_owned_exactly_once`、`test_native_vec_phi_single_use_transfer_releases_exactly_once`、`test_native_vec_index_out_of_bounds_matches_vm_diagnostic`、`test_native_vec_store_index_out_of_bounds_matches_vm_diagnostic`、`test_native_vec_store_index_beyond_length_is_rejected_with_location`、`test_native_vec_nested_container_is_rejected_with_location`、`test_native_std_list_push_and_append_match_vm`、`test_native_std_list_borrowed_queries_match_vm` | 支持集声明：`Vec(Int/Bool/Float/String)` 列表字面量（常量长度）+ 索引读写 + `.length` + **可增长追加**（写 `idx == len`：至少 2 倍扩容、`len += 1`、别名可见）在支持集内，值与 VM 同结果；容器句柄共享状态块、拷贝 retain、`Drop`/容器析构 release 恰好一次（alloc == free、live == 0），扩容不改变容器对象计数；`String` 元素按容器持有者记账、值表无释放事实的索引结果按借用读取；读 `idx >= len`、写 `idx > len` 与负索引 E6003 与 VM 同码（VM 的元素写诊断缺源码位置，原生侧仍带位置）；嵌套容器与运行期长度带位置拒绝；`std.list` 的 push/append/len/contains 经 mono 特化后按普通函数分析，其余库函数带位置拒绝                                                                                                                                                                                                                                                                                                                         |
| 17  | 容器 `Dict` 字面量、键查/写与 contains     | 已收口         | `test_native_dict_string_key_read_update_insert_matches_vm`、`test_native_dict_bool_float_values_match_vm`、`test_native_dict_contains_true_and_false_matches_vm`、`test_native_dict_duplicate_key_last_wins_matches_vm`、`test_native_dict_missing_key_matches_vm_diagnostic`、`test_native_dict_alias_copy_releases_with_last_reference`、`test_native_dict_string_values_are_released_exactly_once`、`test_native_dict_phi_transfer_releases_exactly_once`、`test_native_dict_int_key_ir_module_matches_expected_behavior`、`test_native_dict_empty_literal_ir_module_length_and_membership`、`test_native_dict_empty_literal_missing_key_reports_e6008`、`test_native_dict_owned_string_key_is_released_exactly_once`、`test_native_dict_float_key_ir_is_rejected_with_location`、`test_native_dict_nested_value_is_rejected_with_location`、`test_native_std_dict_function_is_rejected_with_location`、`test_native_dict_length_field_is_frontend_rejected_like_vm`                                                          | 支持集声明：`Dict(Int/Bool/String, Int/Bool/Float/String)` 的字典字面量 + 按键读/写（缺键新增、命中更新、重复键 last-wins）+ `contains`（键成员）+ `.length`（条目数）在支持集内，值与 VM 同结果；缺键 E6008 与 VM 同码/同行（消息为 `key not found: {key}`）；容器句柄共享状态块、拷贝 retain、`Drop`/容器析构 release 恰好一次（alloc == free、live == 0）；`String` 键/值按容器持有者记账（插入 retain、更新先 retain 新值再 release 旧值、析构逐条目 release），值表无释放事实的 String 值按借用读取；嵌套 `Dict`、`Float` 键、`std.dict` 库函数与 `d.length` 字段访问带位置/同码拒绝；源码面不可达的 Int/Bool 键、空字典与条目数读取由合成 IR 判据直接驱动发射层                                                                                                                                                                                                                                                                         |
| 18  | 容器 `Tuple` 字面量、常量索引与字段所有权  | 已收口         | `test_native_tuple_arities_and_alias_match_vm`、`test_native_tuple_string_fields_are_released_exactly_once`、`test_native_tuple_parameter_and_return_match_vm`、`test_native_tuple_nested_field_is_rejected_with_location`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | 支持集声明：`Tuple`（1–4 个 `Int`/`Bool`/`Float`/`String` 字段）的字面量、编译期常量索引、参数/返回/Phi 在支持集内，字段值与 VM 同结果；元组句柄共享固定字段区、拷贝 retain、`Drop`/元组析构 release 恰好一次（alloc == free、live == 0）；`String` 字段按元组持有者记账；嵌套 Tuple、Struct/Set/Dict 字段、运行期索引带位置拒绝；源码面越界索引在前端 E1041 拒绝，合成 IR 的常量越界在分析层带位置拒绝                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 19  | 容器 `Vec`/`Tuple` 判等                    | 已收口         | `test_native_vec_equality_matches_vm`、`test_native_vec_equality_string_elements_are_released_exactly_once`、`test_native_tuple_equality_matches_vm`、`test_native_tuple_equality_string_fields_are_released_exactly_once`、`test_native_dict_equality_is_rejected_with_location`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | 支持集声明：同型 `Vec(T)`（T = `Int`/`Bool`/`Float`/`String`）与同形状 `Tuple`（1–4 个同类字段）的 `Eq`/`Ne` 在支持集内，值与 VM 同结果；先比句柄（同一对象恒相等），再逐元素/逐字段比较，`String` 按内容、`Float` 按 VM 容器 deep_eq 的位模式（`NaN == NaN`、`0.0 != -0.0`）；判等只读，不 retain/release、不分配，`String` 元素/字段的释放仍由容器析构负责；`Dict` 判等（VM 运行期 E6007）、异型/异形状判等与容器顺序比较带位置拒绝；嵌套容器、闭包 env 与迭代仍留后续切片                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 20  | 容器 `Struct` 构造、字段读写、判等与所有权 | 已收口         | `test_native_struct_construction_and_field_write_match_vm`、`test_native_struct_parameter_return_and_phi_match_vm`、`test_native_struct_alias_releases_with_last_reference`、`test_native_struct_string_field_matches_vm`、`test_native_struct_string_field_releases_exactly_once`、`test_native_struct_equality_matches_vm`、`test_native_struct_nested_field_matches_vm`、`test_native_struct_nested_string_releases_exactly_once`、`test_native_struct_many_fields_matches_vm`、`test_native_struct_generic_instance_matches_vm`、`test_native_empty_struct_matches_vm`、`test_native_struct_method_scalar_return_and_mutation_matches_vm`、`test_native_struct_method_temporary_receiver_matches_vm`、`test_native_struct_method_returns_struct_matches_vm`、`test_native_struct_method_returns_owned_string_matches_vm`、`test_native_struct_as_vec_element_is_rejected_with_location`、`test_native_struct_closure_env_matches_vm`                                                                                          | 支持集声明：同模块 `Struct` 的任意数量数据字段（`Int`/`Bool`/`Float`/`String`/嵌套 `Struct`）、构造调用、字段读写、参数/返回/`Phi`、递归 `Eq`/`Ne` 与句柄所有权在支持集内，值与 VM 同结果；非泛型构造器由 `lower::constructor` 共享合成、AOT 预生成内部函数，泛型类型构造在调用点按实参类型合成实例形状；`CreateStruct` 与泛型构造共用 `emit_struct_create`，走 `__yx_rt_struct_alloc(bytes, destroy)`；`LoadField`/`StoreField` 按驻留形状做类型化 GEP，拥有字段读时按释放事实 retain/借用、写时 retain 新值并 release 旧值，析构按形状 release String/嵌套 Struct 字段；句柄 Shared，别名/拷贝 retain、局部槽/返回/`Phi` 按释放事实回收，构造器返回是转移；判等先比句柄，String 按内容、Float 按 VM 容器 deep_eq 位模式、嵌套 Struct 递归；方法接收者 `self: &Struct` / `&mut Struct` 与自动借用（S4.8）在支持集内，方法体读 self 是借用、返回位置按 R3 复制；方法字段、Struct 作为 Vec/Dict/Tuple 元素、运行期字段索引与顺序比较带位置拒绝 |

这二十条是等价账本的最小交付边界：**已支持项不得移出集合换绿**——支持集只增不减，绿灯不得靠把已支持项移出集合获得。

可执行账本是机器可读的 `tests/aot-ledger.json`，由 `scripts/ci/check-aot-ledger.py`
对账并接入 CI 的 LLVM 作业：账本的 target 是集成测试目标
`native_aot`，二十条的 id 与状态以脚本内嵌期望机械核对，账本只存 id、状态与判据名。**决策文本以本表为唯一来源。**
后端单元判据（顺序写与循环重复写合法、单支臂合并只有合成 IR 级证据等）不在账本 target 内，仍见「支持集」小节。

**裁决（2026-11-26）**：

- **B-i（入口形态）**：库 API 增加项目/多文件入口，CLI 保持单入口文件。项目 native 构建按编排层的发现、合并与初始化次序执行（见「支持集」）。
- **D（等价账本口径）**：less is
  more——账本只保留覆盖关键决策与拒绝边界的必要条目，不以夹具数量防御；账本按上表的二十条最小集给出。

### 0. 值契约闭合（共享 IR 的 SSA 生产端）

本阶段属于共享 IR 的 SSA 生产端，不属于 AOT 后端。代码位置：

- `src/middle/ir/`：支配关系、SSA 构造与 `verify_ssa` 判据；
- `src/middle/lower/`：`finalize_code_body` 在块切分之后、值槽分配之前调用构造；
- `src/backends/llvm/` 只消费经校验的 IR，不重建 SSA。

三个工作单元（已落地，提交 `b503138b` / `ba482c8d` / `bdda6d53` / `aeb4cbea`）：

- **SSA 构造**（`src/middle/ir/ssa.rs` 的 `construct_ssa`）：对每个多次定义或跨块未受定义支配的
  `Operand::Value` 做 SSA 构造——计算支配树与支配边界，在汇合块首插入
  `Phi`，按支配关系重命名（新值编号；`defining_block` 记真实块 label）。`Locals`
  保持存储语义；`Const`/`Arg`/`Global` 不变；无值表的初始化路径跳过。产物满足：每个 `Operand::Value`
  单定义；每个使用被其定义支配；`Phi` 的 incoming 覆盖全部前驱，并按前驱 label 升序。
- **校验器补全**（`src/middle/ir/verify.rs`）：`verify_ssa` 的定义唯一性判据挂在 `Operand::Value`
  上——`Locals` 是存储，线性扫描分配器按活跃区间复用槽位，同一槽多次写是合法形态，对 `Local`
  的唯一性要求与槽复用语义冲突；同时有“值使用受其定义支配”与 `defining_block`
  一致性的判据，保留具名槽的 use-before-def 支配性检查。门禁 `scripts/ci/check-ir-verifier.sh`
  跑三条判据：全语料 `verify_loose`、生产语料 `verify_ssa`、负例自证（合成坏 IR 必须被拒绝）。
- **基线再生**：IR 快照与语料差分基线同提交再生，diff 人工 review；`translator` 的 `Phi`
  展开语义不变，VM 与 `.42` 行为由语料差分保证。

**放行证据**：`verify_ssa` 在生产语料全绿；快照与语料 diff 已人工审；本地门禁通过；每个
`Operand::Value` 单定义且使用受支配。

**边界**：本阶段不改变语言语义，不新增用户可见行为，不改 `Locals`
的存储语义，不在 L4 重建 SSA。支配边界在不可达块与回边上的处理由单测覆盖；值表重建导致快照全量漂移属预期，按基线再生流程人工 review。

**决策（2026-11-25）**：值契约取完整 SSA，由生产端构造；AOT 分支承载该工作，代码落在 middle 层。共享 IR 的“形态切换”不含生产端
`Phi`，生产端 `Phi` 的闭合见「阶段与依赖」的阶段 0。

## 施工顺序与交付物

**依赖关系**：工具链 → 原生样例；原生样例与共享 SSA 两项都满足后，进入正式代码生成。此后先确定原生值和资源的生命周期，再接 FFI 和并作。每批由实现者交付产物与复现步骤，独立验证者复核放行条件。语料差分从第一个可执行文件开始，不集中到发布前补做。

### 1. 固定构建环境并隔离 LLVM 依赖

- **实现**：构建负责人选定兼容版本并锁定依赖。记录宿主、目标三元组、LLVM 版本、系统链接驱动、目标运行时库的位置与获取方法。用 LLVM 的
  `TargetMachine` 给模块设置目标三元组和 `DataLayout`；对象布局不取宿主 Rust 类型的大小。
- **交付**：两个可复现的构建通道。无 LLVM 的通道构建默认 CLI、VM 与 Wasm
  Playground；有 LLVM 的通道构建可选后端。[现有 CI](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/.github/workflows/ci.yml)
  使用 `--all-features`，这些作业显式准备锁定的 LLVM，不删 feature 来换取通过。
- **固定组合**：Inkwell 0.11.0、LLVM 23.1，宿主目标 `x86_64-unknown-linux-gnu` /
  `aarch64-apple-darwin` / `x86_64-pc-windows-msvc`。Linux/macOS 用 `prefer-dynamic` 与系统
  `cc` 编译并链接 `src/backends/llvm/runtime.c` 中的最小 C ABI 运行时。Windows x86-64 的
  官方 LLVM 包只有 `LLVM-C.dll`/`LLVM-C.lib`，没有静态组件库或 `llvm-config`，因此该目标
  用 `llvm23-1-no-llvm-linking`，由 `build.rs` 按 `LLVM_SYS_231_PREFIX`（缺省
  `C:\Program Files\LLVM`）链接 `LLVM-C.lib`；构建与运行需要 `clang-cl` / `LLVM-C.dll`
  在 PATH，`YAOXIANG_CC` 可覆盖 C 驱动。Windows 的 `{ptr,len}` C ABI 返回值在
  `declare_string_returning` 里按 MSVC x64 的 sret 调用包装，标准流首次使用时切二进制
  模式以保持 LF 字节语义。Linux/macOS 官方构建设置 `LLVM_SYS_231_STRICT_VERSIONING=YES`，
  拒绝不匹配的 LLVM 主版本。批次工具分别用
  `python scripts/dev/scratch.py build <batch>` 和
  `python scripts/dev/scratch.py build <batch> --features llvm` 选择默认引擎与 LLVM 引擎。
- **放行**：无 LLVM 的环境能完成默认构建；有 LLVM 的环境能验证模块、生成目标文件、链接并运行。另验缺链接器、LLVM 主版本不匹配两种失败，能分清是环境错误还是源程序错误。

### 2. 交付第一个真实源程序，不等待共享 IR 的 SSA 改造

- **输入**：让现有 Driver 编译一份单文件脚本。只接受能从常量、已确定的函数签名和直线指令确定类型的数据流。支持
  `Int`、`Bool`、直接调用、返回、顶层初始化，以及观察结果所需的最小断言入口。不承诺通用标准库支持。
- **生成**：先用 `verify_ssa`
  排除结构错误，再逐指令检查该子集的类型依据。先声明函数，再翻译函数体与模块初始化。对脚本只调用初始化序列；不按名字再找一次
  `main`。依次执行 LLVM 模块验证、目标文件发射、链接。链接成功后再交付最终文件；失败不覆盖上次成功的产物。
- **命令**：通过 `yx build demo.yx --emit exe` 进入原生路径，通过 `--emit bytecode`
  保持现有字节码路径。本批不翻转裸 `build` 的默认值。
- **正反例**：让脚本把参数传给算术函数，再通过既有
  [`std.assert.assert` 契约](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/src/std/assert.rs)
  比较返回值。预期正确时正常退出；故意改错预期时，VM 和原生程序都在同一源码行报告 E6005。断言符号按既有导出绑定解析，不在编译器里按样例文件名特判。不将源程序的函数返回值临时定义成进程退出码。
- **停止条件**：输入含不明类型、未证实的间接调用或不支持的可达指令，构建明确失败并指出来源，不生成半成品、不退回 VM。不能证明某段代码不可达时也不跳过。原型的失败是能力边界，不改变同一程序在 VM 上是否合法。
- **放行**：从同一源码得到 VM、原生 O0 与原生 O2 三份结果。在仅含目标系统基础库的环境运行原生产物；不携带 LLVM、编译器或字节码解释器。手工拼 LLVM 模块、只看退出码 0 或只保存
  `.ll` 均不能代替上述验证。

### 3. 接正式共享 IR，扩到控制流与多文件

**前置不看日期，看产物。**
按 SSA 设计与架构文档核对：编译器真实产出逐值类型、区分可写存储与单赋值临时值、表达前驱及汇合值；`verify_ssa`
在含分支和循环的生产 IR 上通过。涉及量词为零的参数或证明字段时，还要核对相应擦除契约；不把所有泛型原件当作已擦除。条件缺一项，只保留第 2 批，不扩大支持声明。

1. 先建基本块，再翻译指令并补全 `phi`
   的前驱输入。SSA 值直接映射为 LLVM 值，可寻址的可变局部使用存储。对仍可达的栈指令，沿控制流核对栈深与元素类型再消除；不同前驱不一致时拒绝，不让无效 IR 进入优化器。
2. 按单态化后的签名声明调用目标。项目使用编排器给出的限定名、全局槽和初始化次序。Bin 先执行初始化，再调用指定入口；Script 即使定义了
   `main` 也不隐式调用。依赖模块初始化中的错误使用该模块的文件身份，不一律标到入口文件。
3. 以同一份源码验证两路分支、循环回边、跨模块泛型直接调用、导入初始化顺序和脚本显式调用 `main`
   恰好一次。用一次错误输入验证诊断文件和行。正式路径覆盖原型后移除原型专用适配，不保留两套指令翻译。

### 4. 链接原生运行时，再接 FFI 与并作

| 交付切片            | 实现边界                                                                                                                                                                                                                                           | 验收样例                                                                                                                                   |
| ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| 值、闭包与资源      | 通过窄 C ABI 静态链接所需运行时。明确字符串的字节长度和所有权、容器布局、闭包环境以及释放方。消费 IR 的 `Drop`、`RcNew`、`ArcNew` 等操作；不在后端重做所有权分析。依据：[所有权设计](../../rfc/accepted/009-ownership-model.md)。                  | 闭包离开定义域后仍读到捕获值；被移动的值不重复析构；正常返回、提前返回及 `?` 传播各自的资源按约定顺序恰好释放一次。                        |
| 外部函数接口（FFI） | 消费绑定与已确定的签名，区分标准库处理器和外部 C 符号。按目标 ABI 做参数和返回值转换；不把 Rust 枚举或闭包布局当 C 布局。依据：[FFI 核心机制](../../rfc/accepted/026-ffi-core-mechanism.md)。                                                      | 用同一目标工具链编译一个有真实签名的 C 测试库；在 YaoXiang 与 C 之间往返传值。覆盖空指针、字符串边界和缺失符号；不能只验证简单调用未崩溃。 |
| 并作                | 消费 `Spawn` 和 `SpawnFromList` 携带的 `ExecutionPlan`，将任务入口、环境与依赖交给调度器。顺序代码不启动调度器。依据：[运行时架构](../../rfc/accepted/008-runtime-concurrency-model.md)、[并作语义](../../rfc/accepted/024-concurrency-model.md)。 | 有依赖的任务按序消费结果，冲突资源不同时访问，任务失败向调用者传播。对无依赖任务只验允许的结果，不把某一次线程调度顺序定为语义。           |

每个切片从生产者生成的 IR 起跑。若缺少必要的布局、类型或释放事实，先在该事实所属层立项补足；不得以猜测的布局补齐接口。运行时 ABI 在此阶段视为内部接口，不承诺用户自行链接的第三方兼容性。

## 运行时 ABI 约定（首版，内部接口）

本节固定编译器与原生运行时之间的调用约定。等价判据只看可观察行为——退出码、标准输出、结构化诊断的码与位置；内部表示因此可以演进，但不得为了当前切片改变函数签名：后续切片使用本节预留的位置扩展。设计依据是 RFC-018
§4 的指令翻译表（`String` 是 `{ ptr, len }`）与
[RFC-026](../../rfc/accepted/026-ffi-core-mechanism.md) 的 C 编组方向。

YaoXiang 函数之间的借用调用约定见
[RFC-018「类型映射」](../../rfc/accepted/018-llvm-aot-compiler.md#_3-类型映射)。S4.8 的结构体方法接收者切片不覆盖一般借用引用的返回或存储；这些形态和跨模块调用按
[共享所有权改造计划「普通借用引用验收」](shared-ownership.md#普通借用引用验收)交付。借用引用的布局不改变对外 C
ABI 的受信编组规则。

### 值种类与传递方式

| 语言值      | LLVM 表示      | 传递方式 | 备注                                                                                                                                      |
| ----------- | -------------- | -------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `Void`      | 无             | 不占位   | 无返回值、无参数                                                                                                                          |
| `Bool`      | `i1`           | 按值     | 进入运行时前零扩展为 `i64`                                                                                                                |
| `Int`       | `i64`          | 按值     | 受检算术入口见下                                                                                                                          |
| `String`    | `{ i8*, i64 }` | 按值     | `ptr` 是 UTF-8 字节首地址，`len` 是字节数                                                                                                 |
| `Vec(T)`    | `ptr`          | 按值     | 容器状态块首地址（`data`/`len`/`cap`/`elem_size`），32 字节对象头在它之前；元素类型 `T` 只收四个标量（S4.1）                              |
| `Dict(K,V)` | `ptr`          | 按值     | 容器状态块首地址（`data`/`len`/`cap`/`key_kind`/`value_kind`），32 字节对象头在它之前；K 只收 `Int`/`Bool`/`String`，V 收四个标量（S4.2） |

`String`
的两个字段按值拆开传给运行时入口（`i8*, i64`），不传聚合体：运行时是 C，不依赖 LLVM 的结构体传参约定。

### String 布局

- `len` 是 UTF-8 字节数，不是码点数。
- 字符串不以 NUL 结尾，内容可以包含 0 字节；运行时一律按显式长度处理，禁止 `strlen` / `strcmp` /
  `printf("%s")`
  一类以 NUL 为界的调用。该契约的端到端判据是含内嵌 NUL 的常量输出（`test_native_embedded_nul_stdout_matches_vm`）：把
  `__yx_rt_print_str` 的 `fwrite(ptr, 1, len)` 换成 `fputs(ptr)` 会让它变红。
- 含 NUL 的可达形态既有源码里的**裸 NUL 字节**，也有 `\0` / `\u{0}` 两种**转义拼写**：前端
  `decode_escape` 的 `0` 臂与 `u{...}`
  码点解码都会把它解成真实的 NUL 字节并进入 IR（`string.len("a\u{0}b")` 在 VM 与 AOT 都是 3，输出
  `61 00 62 0a`），三种写法的字节由同一条 `{ptr, len}`
  物化路径承载，L4 按 IR 事实物化、不区分字面量在源码里怎么拼；判据
  `test_native_embedded_nul_stdout_matches_vm` 与 `test_native_embedded_nul_comparison_matches_vm`
  用裸字节写法钉该路径（VM 与 AOT 输出同为 `61 00 62 0a`）。
- `String` 有两种来源：静态字面量（只读段里的全局常量，生命期等于进程）与 owned
  字符串（`__yx_rt_str_concat` 的堆分配）。
- **两种来源都带 32 字节对象头**（S3.2）：头紧贴在载荷之前，值形状仍是
  `{ ptr, len }`，`retain`/`release` 的句柄恒为 `ptr`。字面量的头在只读段里、
  计数是 immortal 哨兵 `UINT64_MAX`，两个入口在**任何写之前**短路返回——字面量
  永不释放，也绝不写只读页。
- 字面量按**裸字节数组**物化（不追加 NUL 终止符、不以 NUL 为界）：`{ptr, len}`
  的 `len` 是真实字节数，含内嵌 NUL 的常量整段落盘。批次 4.6 修掉的正是
  `build_global_string_ptr`（C 字符串通道）在第一个 NUL 处截断、而 `len` 仍按
  `str::len()` 计数导致「长度与落盘字节不一致」的既有缺陷；判据
  `test_native_embedded_nul_stdout_matches_vm`、
  `test_native_embedded_nul_comparison_matches_vm`。
- 所有权是**编译期事实**：由 IR 的释放计划决定谁在哪个语句边界释放，L4 只按释放点
  可证性过滤、不重做所有权分析；值里不携带运行时所有权标记。
- 用户可见的长度有两套口径，不得混用：`StringLength` 指令对 `String`
  是字节数（对容器是元素数/条目数）；`std.string.len` 与内建 `len` 对 `String`
  是码点数。选择由调用方按语义决定，ABI 层不统一。

### 堆对象头与引用计数（S3.1 / S3.2 / S3.3 / S3.4）

- 运行时分配的每个堆对象在载荷之前放一个 32 字节头：`refcount`、`kind`、`size` 与
  析构函数指针。值形状不变——调用方拿到的是载荷指针，头在它前面；四个 u64 的定长头
  让载荷保持 16 字节对齐。`kind` 目前有闭包环境（1）、owned 字符串（2）、字面量（3）、
  `Vec` 容器（4）、`Dict` 容器（5）、`Tuple`（6）与 `Struct`（7）七种标签，只作
  诊断标签；**immortal 的唯一判据是计数哨兵
  `UINT64_MAX`**—— `retain`/`release`
  见到它就在任何写之前返回（字面量的头在只读段里，写它就是崩溃）。
  析构槽在四类对象上非空：闭包环境（发射层按 env 布局生成「逐字段 release 字符串」的
  函数）、`Vec(String)` 容器（运行时 `__yx_rt_vec_string_destroy` 逐元素 release，
  见「容器（Vec）」）、`Dict` 容器（运行时 `__yx_rt_dict_destroy` 按状态块里的
  键/值种类逐条目 release，见「容器（Dict）」）与 `Tuple`（发射层按形状生成，
  只 release `String` 字段，见「容器（Tuple）」）；owned 字符串与字面量登记 NULL，
  `release` 对 NULL 空转。
- `__yx_rt_env_alloc` 返回 refcount = 1 的载荷指针（创建点收养）；`__yx_rt_vec_alloc`
  返回同样 refcount = 1 的状态块指针（数据区单独分配、扩容时搬动）；`__yx_rt_retain` 取走一个引用；
  `__yx_rt_release` 释放一个引用，并在计数归零时先调用析构、再毒化与 free
  （析构要读载荷里的字符串字段/元素，毒化会把它们刷成 `0xDD`）。两个入口对 null
  空转（非捕获闭包的 `envptr` 是 null），创建点与释放点因此不必按「是否捕获」分叉。
- AOT 侧的所有权消费规则是实现级 ABI 记账；释放点唯一来源仍是 IR 的 `Drop` 事实
  （S3.4 的环境字段随环境计数归零由析构释放，不新增 IR 释放点）；#614 后 L4 不再过滤
  `Drop(Local)`，也不新增释放点：
  - **R1 创建即持有**：`MakeClosure` 分配 env（refcount = 1），写入 dst 是收养，不再 retain。
  - **R2 拷贝即 retain**：`Move`/`Load`/`Store` 把带对象头的值写进新位置前 retain；参数
    绑定（`Local` 目标、`Arg` 来源）是借用，不增加持有者；`Phi` incoming 在边登记时
    retain（单用转移例外见下一条），插入点在前驱块的**终结指令之前**（基本块不允许终结指令之后再出现指令，
    否则模块 `verify` 失败）。Closure 型 Phi 在真实 Driver 没有生产者（闭包值要么落
    局部槽、要么作为实参/返回值转移），边 retain 的顺序与计数由合成 IR 判据
    `test_native_closure_phi_edge_retain_is_released_exactly_once` 钉住：两条 incoming
    各走一次边，alloc = free = 2、live = 0；删掉边 retain 会让源定义的 `Drop` 变成
    重复释放，retain 落到终结指令之后则整个模块非法。读操作数本身不 retain。S3.2 起
    `String` 走同一套记账，并补上两个此前没有
    的持有者：`LoadUpvalue` 读出的字符串（新值持有者）与 `MakeClosure` 的字符串环境
    字段（环境对象持有者）——不补这两处，源值的 `Drop(Value)` 会让环境字段悬空。
  - **R2 的局部槽隐式出口释放（S4.1/S4.2/S3.6）**：值的绑定/传参/返回被所有权层记成
    **Move** 时，源槽不再进入释放计划（本函数里没有它的 `Drop(Local)`）。AOT 的调用
    ABI 是**借用**（callee 不拥有实参，R2/R3 都是拷贝/复制口径），所以这份引用仍由
    调用方在作用域出口释放：发射层对「非帧前段、非临时槽、带对象头、没有
    `Drop(Local)` 事实」的槽位在**每条 `Ret` 路径**上做一次「读槽值 → release →
    写零」（`implicit_local_releases`）。`String`/`Vec`/`Dict`/`Tuple`/`Struct`/`Closure`
    都按这份事实回收；这些槽在入口块零初始化，未写过的路径上 `release(null)` 空转。
    帧前段槽（形参 / env）是调用方借入的引用，永不在这里释放。判据
    `test_native_vec_alias_copy_releases_with_last_reference`、
    `test_native_vec_string_element_returned_is_owned_exactly_once` 与
    `test_native_std_list_string_reduce_releases_reassigned_accumulator`（alloc == free、
    live == 0）。与 release.rs 头部的契约一致：释放点不够时由后端按 IR 事实再收紧。
  - **局部槽重赋值释放（S3.6）**：局部槽每次被写入带对象头的值前，发射层先按 R2
    保留新值（或按 R1/R3 直接收养新对象），再读槽里的旧值并 `release`，最后写入
    新值；新旧同对象时计数净零。入口块为 `local_releases` 或
    `implicit_local_releases` 中带对象头的槽零初始化，首次写入的旧值为空指针。
    标量槽与帧前段借槽不参与。`std.list.reduce` 的 String 累加器重赋值与
    `mut s = ...; s = ...` 由这条回收每个中间值。
  - **R2 的 Phi 单用 incoming 转移例外（S3.5，S4.1 起含 `Vec`、S4.2 起含 `Dict`）**：一条 `Phi`
    incoming
    的源值是 `String`、`Vec` 或 `Dict`、且同时满足四个守卫时，发射层**跳过这条边的 R2 retain**，
    把源值持有的那一份引用直接交给 `Phi`。四个守卫：① 值类型是 `String`/`Vec`/`Dict`，
    全函数对它的唯一使用就是这条 incoming（`Drop`、`Ret`、调用实参与其它 Phi 的使用都算使用）；
    ② 值定义在 incoming 的前驱块内；③ 前驱块只有唯一后继，且这条边是无条件边
    （前驱块以 `Jmp` 指向后继块首，或按布局落入布局上的下一块——`if` 的 else 臂
    就是后者：块尾没有 `Jmp` 指令）；④ `Phi` 位于该后继块内。转移后源值在函数内
    不再有使用点，因此没有需要释放的拷贝；未命中的 incoming 保持上面的边 retain
    原语义（源值的引用仍有释放点）。`Closure` 型 incoming 不纳入本例外。
  - **R3 返回即转移**：callee 的 `Ret` 把引用交给 caller，`Call`/`CallDyn` 的 dst 收养。
    借用操作数分两种口径：闭包值（转移语义）作 `Ret` 时带位置拒绝——交出去的是一个
    callee 不拥有的引用；`String`（RFC-009 的 Dup 表：`Arc<str>`）与 `Vec`/`Dict`
    容器句柄作 `Ret` 是**复制**，发射层先 retain 再交出，调用方收养的是它自己的一份引用
    （容器句柄是共享堆对象，与 `String` 同一口径；源槽若已移出，见上一条的局部槽隐式出口释放）。
  - **R4 释放即取走**：`Drop(Value)` release 该值持有的引用，并把值从发射层值表取走（IR
    保证此后不再读；再次读会响亮失败）。`Drop(Local)` 按 #614 的唯一事实（每槽恰好一条、
    作用域出口、之后不再读）对带对象头的槽 release 并写零（S3.3）；`Drop(Global)` 与局部槽
    同一形态——读槽值 → release → 槽写零，标量全局 no-op（S3.4）。env 字段不是 `Drop` 的
    形态：字符串字段由环境析构在环境计数归零时释放（S3.4）；容器的元素区/条目区由
    容器析构在计数归零时释放（S4.1/S4.2，见「容器（Vec）」与「容器（Dict）」）。
- **测试诊断通道**：`YX_RC_TRACE=1` 时运行时在 stderr 打一行
  `yx-rc: alloc=<n> free=<n> live=<n>`，并对释放后的载荷毒化、对重复释放与已释放对象上的
  retain 报错退出；未置位时零输出。该通道只服务判据，不改变 stdout 与退出码，不是对外契约。
- **覆盖边界**：分配面覆盖闭包环境、owned 字符串、`Vec` 容器（S4.1）与 `Dict`
  容器（S4.2）。#614 后
  带对象头的局部槽按作用域出口 `Drop(Local)`
  或 S3.6 的隐式出口释放回收，帧前段 Drop 由分析层 D1 拒绝、
  标量槽 no-op；S3.4 起闭包环境的拥有字段随环境回收；S4.7 起容器/Struct 全局是程序
  生命周期堆根——module init 的 store 转移、函数内赋值拷贝并 release 旧根，main 返回前
  与 `atexit` 兜底各释放一次（幂等），`test_native_*_global_matches_vm` 断言
  `alloc == free`。`Drop(Global)` 的消费面已落地，但 lower 仍不产出该形态；这不再是
  容器/Struct 全局回收的前置。dead def、wrapped 与 `Ret` 锚定的
  保守缺口仍只泄漏、不提前释放。phi-only 的缺口只收敛 S3.5 四个守卫命中的边：值
  定义在前驱块之外、前驱有多个后继或条件边（条件分支去重后只剩一个块级后继）、
  同一值有多个 Phi 使用、`Closure` 型 incoming 这些形态仍按 R2 retain 后泄漏（只
  泄漏、不提前释放），不声称所有 phi-only 泄漏已清。回收声明是「值路径（含 S3.5
  命中的 Phi 单用边）、局部槽（S3.3、S3.6 的重赋值旧值释放与无 `Drop(Local)`
  的隐式出口释放）、env 字段（S3.4）、容器（S4.1/S4.2：句柄路径
  与元素区/条目区按各自的释放事实/容器析构回收）与容器/Struct 全局根（S4.7：main
  返回前/atexit 释放）按各自的释放事实回收」。容器侧的已知边界：`Vec` 的可增长追加（写
  `idx == len`）与 `Dict`
  的键成员 `contains` 已支持；`std.list` 的 `push`/`append`/`len`/`contains`
  经 mono 特化后已支持；迭代/嵌套容器、运行期长度构造、其余 `std.list` 与
  `std.dict` 库函数与 `d.length` 字段访问不在支持集（库函数在调用点带位置拒绝）；值表
  显式未知的 `String` 索引结果按借用读取（IR 无释放事实），
  作转移位置时才有自己的引用；dead def 与 wrapped 的保守缺口仍是「只泄漏、不提前
  释放」。

### 闭包值（批次 5.1 阶段一 / S6.2a/S6.2b 捕获）

- 函数值的内存形状是 `{ i8* fnptr, i8* envptr }`（`{ ptr, ptr }` 结构体）；非捕获闭包的
  `envptr` 是 null。
- 闭包函数的 ABI 在**第一位**多一个隐藏的 `env` 指针（`ptr`），其余形参与返回类型与普通函数
  相同；非捕获函数体不读它。
- `CallDyn` 的做法是：取两个字段，`envptr` 作为第一个实参、其余实参按值传，用
  `fnptr` 上的函数指针做间接调用；返回类型取目标值表/槽位类型。
- 环境布局（S6.2a）与 `src/middle/ir/verify.rs` 的 `FnView::env_len` 同一口径：闭包层的帧前段
  `0..env.len()` 由 env 铺入，IR 形参位于 `env.len()..env.len() + params.len()`；`LoadUpvalue(i)`
  读 `env[i]`。这与 VM 的 `final_args = env + args`（`Frame::with_args` 把实参铺进
  `slots[0..]`）逐位一致，因此两条后端读同一批槽。
- 布局来源只有创建点：`MakeClosure.env` 逐位操作数的既有类型事实（值表 `ValueInfo.ty`、
  已定型槽位、常量），可用的字段类型是 `Int`/`Bool`/`Float`/`String`（`String` 字段是
  `{ ptr, len }`）以及 `Vec`/`Dict`/`Tuple`/`Struct` 句柄（S6.2b，字段是 `ptr`）。
  同一闭包目标的所有创建点必须逐位一致，否则带位置拒绝。

### 闭包环境（curry）

- **堆环境**：`MakeClosure` 执行时调用 `__yx_rt_env_alloc` 分配一块按布局定型的结构体
  （`{ i64 }`、`{ i1 }`、`{ f64 }`、`{ i8*, i64 }` 等字段的字面结构体），再把 env 操作数
  **按值逐个 store** 进去，函数值只持有该指针。字节大小用目标数据布局的 `store size` 求，
  不手算偏移；模块在发射前就带上目标 triple 与数据布局，两者不会各算一套 ABI。
- **分配失败**由 `__yx_rt_env_alloc` 直接写 stderr 并以退出码 1 结束——返回 null 会让后续
  字段写穿透空指针，属于静默错值。
- **回收（S3.1 / S3.4）**：环境是带对象头的引用计数对象。创建点收养一个引用
  （refcount = 1），拷贝点 retain，`Drop(Value)` release，计数归零由运行时 free。记账规则
  （R1–R4）见「运行时 ABI 约定（首版）」的「堆对象头与引用计数」。
- **字段回收（S3.4/S6.2b）**：环境持有的拥有字段是环境对象的一份引用。创建点 store 字段时
  retain 一次；环境计数归零时运行时先调用**环境析构**（对象头析构槽里的
  `void(ptr)`），析构对每个拥有字段（`String` 取 `{ptr, len}` 的句柄，`Vec`/`Dict`/ `Tuple`/`Struct`
  取 `ptr` 句柄）恰好 release 一次，然后才毒化与 free。
  析构由发射层按 env 布局生成，按闭包目标缓存、每个目标只发射一次、内部链接；没有
  `String` 字段的布局登记 null 析构，运行时入口对 null 空转。`Int`/`Bool`/`Float`
  字段不参与引用计数，析构不碰它们。`LoadUpvalue` 读出的值仍是新持有者（retain 不变）。
- **局部槽回收边界（S3.3 / #614）**：L3 的唯一释放事实保证每槽恰好一条 `Drop(Local)`、
  作用域出口、之后任何路径不再读；L4 不再过滤，对带对象头的槽 release + 写零，标量槽
  no-op；本地断言 D1 帧前段不释放、D2 同槽单 Drop、D3 Drop 后不读。写零是兜底：若上游
  事实被破坏，读已释放槽位退化成确定性空值而不是悬垂指针的 UAF。
- **只读**：curry 环境没有写入路径，`StoreUpvalue`/`CloseUpvalue` 带位置拒绝（见拒绝边界）。
- **与 String 的交叉不变量（S3.4 已落地）**：String 字段按值拷贝成借用视图，同时是
  环境对象持有的一份引用——创建环境 retain 每个 String 字段，环境析构 release 它们，
  两处必须成对：漏 retain 会让释放后的环境字段悬空，漏 release 会让计数不归零。
  字面量字段因 immortal 哨兵在两侧空转。
- 判据：`test_native_curry_env_matches_vm`（VM 与 O0/O2 的退出码与 stdout 逐字节一致）；
  `test_native_curry_env_is_freed_when_closure_dies`、
  `test_native_curry_env_copy_keeps_environment_alive`、
  `test_native_curry_env_passed_as_argument_is_not_freed_by_callee`（alloc == free）；
  `test_native_curry_env_local_slot_is_released_exactly_once`（具名局部槽恰好释放一次）、
  `test_native_curry_env_string_field_is_released_with_environment`（String 字段随环境回收）、
  `test_native_closure_env_with_two_string_fields_is_released_exactly_once`（两个字段各一次）、
  `test_native_curry_env_without_string_fields_is_not_released_extra`（无字段环境不多释放）、
  `test_native_closure_env_copy_releases_fields_with_last_reference`（合成 IR：字段随最后一个
  环境引用释放）、
  `test_native_local_slot_in_loop_body_is_released_each_iteration`（循环体逐迭代释放）；
  `test_native_expression_lambda_load_upvalue_matches_vm` 钉住同一通道的 `LoadUpvalue` 读值。

### 容器（Vec，S4.1）

- **值形状**：`Vec(T)` 是**容器状态块**指针句柄（LLVM `ptr`）。状态块
  （`data`/`len`/`cap`/`elem_size`）之前是 32 字节对象头（`kind` = 容器），元素数据区
  单独分配。长度与数据指针都不进值形状：句柄是共享的堆对象，拷贝只是复制指针
  （R2 retain）；追加/扩容改同一份状态块，因此**所有别名都看得见**新长度与新数据
  地址。扩容会 realloc 数据区，发射层每次索引都从状态块重新取 `data`
  （`__yx_rt_vec_data`），不缓存按值地址。T 只收 `Int`/`Bool`/`Float`/`String` 四个
  标量；嵌套容器、`Dict`/`Set`/结构体与闭包元素在分析层带位置拒绝，不猜布局。
- **分配**：`AllocArray` 只收**常量长度**（列表字面量），发射层按目标数据布局取元素
  的 store size、调用 `__yx_rt_vec_alloc(elem_size, len, destroy)`。初始容量至少 4 个
  元素（`len` 更大时按 `len`），数据区整段零初始化（calloc），`Vec(String)` 的空元素
  因此是 `{ NULL, 0 }`。头里的 `size` 是**状态块字节数**，元素数只由状态块的 `len`
  给出——运行时不在头里另存一份长度。析构槽：标量容器登记 `__yx_rt_vec_destroy`
  （free 数据区），`Vec(String)` 登记 `__yx_rt_vec_string_destroy`（逐元素 release + free 数据区）。
- **索引与追加**：读路径检查 `0 <= idx < len`（`__yx_rt_vec_read_check`），写路径检查
  `0 <= idx <= len`（`__yx_rt_vec_write_check`）；`idx == len` 是**追加**——运行时按
  至少 2 倍扩容（新容量段清零）、`len += 1`，随后写入，与 VM 的 `StoreElement` 对
  `List` 的 append 同结果。负索引与读 `idx >= len`、写 `idx > len` 同归 E6003，失败
  诊断只比较 E 码、文件与行。已有槽的写是**原地写**（对别名可见）：`String` 元素先
  retain 新值、覆盖、再 release 旧值；追加槽的旧值是零初始化的 null，release 空转；
  标量元素直接写。`String` 元素的读取是**新持有者**（R2 retain），与 lower 为索引
  结果插入的 `Drop(Value)` 成对。
- **借用规则（值表显式未知的索引结果）**：lower 的前向类型推导不覆盖索引形态，
  `LoadIndex` 的 `ValueInfo.ty` 常是显式未知，因此 IR 没有它的 `Drop(Value)` 释放事实。
  分析层用指令形态给出元素类型（`instruction_typed_values`），并把「只读消费」的
  `String` 结果标为借用（`borrowed_index_results`）——读取不 retain，消费点按借用处理；
  只读消费（比较 / 打印 / 长度 / 写入别的持有者时由那个持有者 retain）因此不泄漏，
  也不需要凭空造释放点。出现在 `Ret`（R3 转移）或 `Phi` 单用 incoming 的转移位置时
  仍取一份自己的引用；对借用结果的 `Drop` 带位置拒绝。
- **长度**：`StringLength` 对 `Vec` 是元素数（与设计文档「用户可见长度两套口径」一致；
  `String` 的字节数口没有本片生产端，带位置拒绝）。
- **回收**：句柄路径与元素区各按释放事实记账——拷贝 retain；`Drop(Value)` / `Drop(Local)`
  release 并在计数归零时由容器析构逐元素 release；借用 `Ret` 是复制、拥有 `Ret` 是转移。
  被移出的局部槽没有 `Drop(Local)` 事实（所有权层把 Move 记成「源槽已移交」），而
  AOT 的调用 ABI 是借用——这些槽在作用域出口由发射层补一次 release（见「堆对象头与
  引用计数」的 R2 局部槽隐式出口释放），槽位在入口块零初始化。
  `Phi` 单用 incoming 的转移规则（S3.5）同样适用于 `Vec`。判据
  `test_native_vec_string_elements_are_released_exactly_once`、
  `test_native_vec_borrowed_element_read_is_not_leaked`、
  `test_native_vec_string_element_returned_is_owned_exactly_once`、
  `test_native_vec_phi_single_use_transfer_releases_exactly_once` 在 O0/O2 下断言
  `alloc == free`、`live == 0`。
- **覆盖边界**：分配面只覆盖列表字面量与容器构造（常量长度）；**可增长追加已支持**
  （写 `idx == len`，至少 2 倍扩容、别名可见）。迭代/`contains`/嵌套容器、运行期
  长度构造（`Vec(T)()` 的 `len = n`）留后续切片。`std.list` 的
  `push`/`append` 自 lowering 起（b4635bfe0）在调用点直接展开为末尾写入
  （`StringLength` + `StoreIndex`，IR 不再产生协议 Call），AOT 经「写 `idx == len`」
  既有通道与 VM 同结果执行（2026-12-16 裁决：支持集由带位置拒绝改为等价执行）；
  `len`/`contains` 等特化函数在 mono 特化后由 AOT 按普通函数分析并发射；其余
  `std.list` 库 API 仍按调用点支持集边界处理，指令级的可增长追加可直接写
  `xs[xs.length] = v`。

### 容器（Dict，S4.2）

- **值形状**：`Dict(K, V)` 是**容器状态块**指针句柄（LLVM `ptr`）。状态块
  （`data`/`len`/`cap`/`key_kind`/`value_kind`）之前是 32 字节对象头（`kind` =
  `Dict`，5），条目区单独分配。长度与条目指针都不进值形状：句柄是共享的堆对象，
  拷贝只是复制指针（R2 retain）；插入/更新改同一份状态块，因此**所有别名都看得见**
  新条目。K 只收 `Int`/`Bool`/`String`、V 收 `Int`/`Bool`/`Float`/`String`；
  嵌套容器、聚合与闭包键值、`Float` 键在分析层带位置拒绝，不猜布局。
- **条目布局**：条目区是连续的 `[键槽][值槽]` 记录，槽宽只由种类标签决定
  （`Int`/`Bool`/`Float` 8 字节、`String` 16 字节的 `{ptr, len}`），条目
  步长 = 键槽宽 + 值槽宽。布局是运行时的**单点事实**：发射层不 GEP 条目区，只把
  键/值落到**入口块预分配的栈槽**（键、值各一份——`Dict(String, String)` 的键值
  同型也不共用，否则后写的值会覆盖先写的键）再传指针给运行时入口。循环里的索引
  不逐迭代动态 `alloca`。
- **种类标签**（跨 ABI 的常量表，发射层 `ContainerScalar::runtime_slot_tag` 与
  运行时 `YX_DICT_SLOT_*` 逐值一致）：`Int` = 0、`Bool` = 1、`Float` = 2、
  `String` = 3。键位置只出现 0/1/3，值位置 0..3。
- **分配与容量**：`__yx_rt_dict_alloc(key_kind, value_kind)` 分配状态块与至少 4 个
  条目容量的**零初始化**条目区（calloc）。析构登记 `__yx_rt_dict_destroy`（按状态块
  的键/值种类逐条目 release 后 free 条目区）。插入到容量上限时按至少 2 倍增长，
  新容量段清零。
- **查找/插入/更新**：线性查找按键种类判等——`Int`/`Bool` 读回 8 字节比较、
  `String` 按 `{ptr, len}` 的**内容**比较（与 VM 的 HashMap 键
  相等同口径，不看地址）。插入缺键时 retain 新键/新值；命中已有键时**先 retain
  新值、覆盖、再 release 旧值**（新旧同对象时计数净零，不自释放）。重复键
  last-wins。缺键读报 E6008 `key not found: {key}` + 位置（与 VM 的
  `format!("{}", key)` 同口径：Int 十进制、Bool true/false、String 原始字节），
  退出码 1。
- **contains 与长度**：`Contains` 只打开 Dict 的键成员判定（命中 true / 未命中
  false，不报错；null 句柄按空字典）；`StringLength` 对 Dict 是条目数。
- **回收**：句柄路径与条目区各按释放事实记账——拷贝 retain；`Drop(Value)` / `Drop(Local)`
  release 并在计数归零时由容器析构逐条目 release 键/值；借用 `Ret`
  是复制、拥有 `Ret` 是转移。被移出的局部槽在作用域出口由发射层补一次 release。
  `Phi` 单用 incoming 的转移规则同样适用于 `Dict`。判据
  `test_native_dict_string_values_are_released_exactly_once`、
  `test_native_dict_owned_string_key_is_released_exactly_once`、
  `test_native_dict_alias_copy_releases_with_last_reference`、
  `test_native_dict_phi_transfer_releases_exactly_once` 在 O0/O2 下断言
  `alloc == free`、`live == 0`。
- **源码面边界**：字典字面量的键只能是字符串字面量（parser 的 Dict 文法）、`{}`
  是空块而非空字典（SPEC syntax §1.6.4 的 Plan B，空字典要用 `std.dict.new()`，
  而 `std.dict` 不在本片）；`d.length` 的字段访问在前端按 E1053 拒绝。因此
  Int/Bool 键、空字典、条目数读取与 owned `String` 键由**合成 IR** 判据直接驱动
  发射层：`test_native_dict_int_key_ir_module_matches_expected_behavior`、
  `test_native_dict_empty_literal_ir_module_length_and_membership`、
  `test_native_dict_empty_literal_missing_key_reports_e6008`、
  `test_native_dict_owned_string_key_is_released_exactly_once`、
  `test_native_dict_float_key_ir_is_rejected_with_location`。
- **覆盖边界**：迭代、嵌套容器与运行期长度构造
  留后续切片；`std.dict` 库函数（`get`/`set`/`len` 等）不在支持集——调用点在
  分析层带位置拒绝。

### 容器（Tuple，S4.3）

- **值形状**：`Tuple(...)` 是固定字段区的载荷指针句柄（LLVM `ptr`）；32 字节对象头 `kind` =
  `Tuple`（6），字段区按 `TupleShape` 的字段顺序排列。字段数 1–4，字段只收
  `Int`/`Bool`/`Float`/`String`；嵌套 Tuple、Struct/Set/Dict 字段在分析层带位置拒绝。
- **类型表**：`TupleShape`
  是分析层与发射层的同一份值（`[ContainerScalar; 4]` + 长度），字段类型不另写第二份名单；字段布局按目标数据布局取 store
  size，不手算 ABI。
- **分配与析构**：`__yx_rt_tuple_alloc(bytes, destroy)`
  分配 32 字节头 + 零初始化字段区，返回 refcount = 1 的载荷指针；`destroy` 是发射层按形状生成的
  `void(ptr)`，只在计数归零、毒化/free 之前逐字段 release `String`；没有 `String`
  字段时登记 null。`String` 字段在 `NewTuple` 存值前 retain（R2），与析构 release 成对。
- **索引**：`LoadIndex` 只接受编译期常量索引；lower 把字面量索引落进 `Load`
  临时值，分析层同时接受直接常量与已记录的常量定义。源码面的越界索引由前端 E1041 拒绝；合成 IR 的常量越界在分析层带位置拒绝（元组字段异构，运行期索引无法确定结果类型）。
- **回收与边界**：句柄按 R1–R4 记账；`Drop(Value/Local)`、R2 拷贝、R3 返回与 `Phi`
  单用 incoming 的转移规则同样适用于 Tuple。Tuple 作参数/返回值在支持集内；Tuple 全局由 S4.7 的退出钩子回收；运行期索引带位置拒绝。判据
  `test_native_tuple_arities_and_alias_match_vm`、`test_native_tuple_string_fields_are_released_exactly_once`、`test_native_tuple_parameter_and_return_match_vm`、`test_native_tuple_nested_field_is_rejected_with_location`、`test_native_tuple_global_matches_vm`。

### 容器（Struct，S4.5/S4.6）

- **值形状**：`Struct` 是固定字段区的载荷指针句柄（LLVM `ptr`）；32 字节对象头 `kind` =
  `Struct`（7），字段区按模块级 `StructShapeTable` 里 `StructShapeId`
  指向的字段序列排列。字段可递归嵌套 `Struct`（LLVM 形态仍是 `ptr`），数据字段数不设上限；字段限
  `Int`/`Bool`/`Float`/`String`/嵌套
  `Struct`；0 数据字段是合法空形状，方法字段仍在构造点带位置拒绝。
- **构造器**：非泛型构造调用 `Point(...)` 的 IR 形状是 `Call` 到类型名；分析层用
  `middle/lower/constructor.rs` 的共享 builder 预生成 `Load -> CreateStruct -> Ret` 的
  `FunctionIR`，登记签名并把它当普通内部函数发射。泛型类型构造（`Box(7)`）没有 mono 特化函数，分析层按调用点实参类型合成实例形状并登记；发射层与
  `CreateStruct` 共用 `emit_struct_create` 直接分配。构造器返回是新对象的**转移**：`Ret`
  不按借用 retain，出口也不做隐式容器槽 release。
- **类型解析**：函数签名/值表里的 `TypeRef("Point")` 与 `MonoType::Generic{name: "Box", args}`
  由模块类型声明表解析；泛型实例按声明的 `generic_params`
  → 实参替换表求字段形状。自动借用会把字段写接收者包成 `Ref<Struct>`，分析层只对 Struct 做透明映射。
- **分配与析构**：`__yx_rt_struct_alloc(bytes, destroy)`
  分配 32 字节头 + 零初始化字段区，返回 refcount = 1 的载荷指针；析构槽由发射层按形状生成的
  `void(ptr)`
  填写，计数归零时先回调析构（String 字段 release、嵌套 Struct 字段 release 子句柄），再 free 载荷与头。
- **字段读写**：`LoadField`/`StoreField` 的 `field` 是运行期数据索引（lower 已按
  `runtime_field_index`
  换算）；按形状做类型化 GEP。拥有字段（String/嵌套 Struct）读时按释放事实决定 retain 或借用，写时 retain 新值并 release 旧值；字段读写只原地操作共享句柄，不产生新的对象。
- **判等**：`Eq`/`Ne` 按递归形状逐字段 AND；同一句柄先短路为相等；String 按内容、Float 按 VM 容器
  `deep_eq` 的位模式、嵌套 Struct 递归。顺序比较仍不在支持集。
- **方法接收者（S4.8）**：`Type.method` 的 `self: &Type` / `&mut Type` 在签名解析时把
  `Ref<TypeRef("Point")>` 透明映射成 `ScalarType::Struct`。帧前段里的借用参数槽记进
  `borrowed_frame_slots`；从该槽读出的 SSA 值记进
  `borrowed_values`，发射层跳过这些值的拷贝 retain 与 `Drop` 释放；若在 `Ret`
  位置交出，按 R3 的复制口径补一次 retain。`&mut`
  方法的字段写直接修改共享句柄，调用方在返回后看到新值；临时接收者由调用方释放。
- **回收与边界**：句柄按 R1–R4 记账；`Drop(Value/Local)`、R2 拷贝、R3 返回与 `Phi`
  单用 incoming 的转移规则同样适用于 Struct。Struct 作参数/返回值与 `Phi`
  汇合值在支持集内；Struct 全局由 S4.7 的退出钩子回收；`Ref<Struct>`
  方法接收者在 S4.8 支持集内，其余 `Ref<T>`
  签名在分析层拒绝；作为 Vec/Dict/Tuple 元素、运行期字段索引与顺序比较在分析层带位置拒绝。判据见「施工顺序」S4.5 条目；后端单元判据覆盖字段形状接受/拒绝。

### 比较、浮点与控制台入口（批次 4.1 / 4.5 / 4.6 与 S4.4 已实现）

| 入口                           | 签名                                               | 语义                                                                                                                                                                                                          |
| ------------------------------ | -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `__yx_rt_str_eq`               | `i64(i8*, i64, i8*, i64)`                          | 长度相同且逐字节相等返回 1，否则 0                                                                                                                                                                            |
| `__yx_rt_str_cmp`              | `i64(i8*, i64, i8*, i64)`                          | 按 UTF-8 字节字典序返回 -1 / 0 / 1                                                                                                                                                                            |
| `__yx_rt_str_contains`         | `i64(i8*, i64, i8*, i64)`                          | 子串判定：空 needle 恒真，按显式长度逐字节扫描；命中返回 1，否则 0                                                                                                                                            |
| `__yx_rt_str_starts_with`      | `i64(i8*, i64, i8*, i64)`                          | 前缀判定：空 prefix 恒真，hay 短于 prefix 返回 0；命中返回 1                                                                                                                                                  |
| `__yx_rt_str_ends_with`        | `i64(i8*, i64, i8*, i64)`                          | 后缀判定：空 suffix 恒真，hay 短于 suffix 返回 0；命中返回 1                                                                                                                                                  |
| `__yx_rt_floor_mod_f64`        | `f64(f64, f64)`                                    | floor 取模：符号随除数（`fmod` + 符号修正）                                                                                                                                                                   |
| `__yx_rt_print_i64`            | `void(i64, i64)`                                   | 十进制输出；第二参数非 0 时追加 `\n`                                                                                                                                                                          |
| `__yx_rt_print_bool`           | `void(i64, i64)`                                   | `true`/`false` 输出；第二参数非 0 时追加 `\n`                                                                                                                                                                 |
| `__yx_rt_print_str`            | `void(i8*, i64, i64)`                              | 按显式长度输出原始 UTF-8 字节；第三参数非 0 时追加 `\n`                                                                                                                                                       |
| `__yx_rt_print_space`          | `void()`                                           | 多参数 `print`/`println` 的单个空格分隔符                                                                                                                                                                     |
| `__yx_rt_read_line`            | `{i8*, i64}()`                                     | 读一行（去 `\n`/`\r\n`），EOF 返回空串；返回新建 owned 字符串                                                                                                                                                 |
| `__yx_rt_int_to_string`        | `{i8*, i64}(i64)`                                  | 十进制格式化 Int，返回新建 owned 字符串                                                                                                                                                                       |
| `__yx_rt_bool_to_string`       | `{i8*, i64}(i64)`                                  | `true`/`false`，返回新建 owned 字符串                                                                                                                                                                         |
| `__yx_rt_string_copy`          | `{i8*, i64}(i8*, i64)`                             | 复制 String，返回新建 owned 字符串                                                                                                                                                                            |
| `__yx_rt_fs_temp_dir`          | `{i8*, i64}()`                                     | 系统临时目录（`$TMPDIR` 或 `/tmp`）                                                                                                                                                                           |
| `__yx_rt_fs_mkdtemp`           | `{i8*, i64}(i8*, i64)`                             | 创建临时目录并返回路径（不自动回收）                                                                                                                                                                          |
| `__yx_rt_fs_tmpfile`           | `{i8*, i64}(i8*, i64)`                             | 创建空临时文件并返回路径（不自动回收）                                                                                                                                                                        |
| `__yx_rt_fs_read_file`         | `{i8*, i64}(i8*, i64)`                             | 整体读取文件，返回新建 owned 字符串；错误 E6007 退出 1                                                                                                                                                        |
| `__yx_rt_fs_write_file`        | `i64(i8*, i64, i8*, i64, i64)`                     | 写/追加文件（最后参数 1 = append）；成功 1，错误 E6007 退出 1                                                                                                                                                 |
| `__yx_rt_fs_stat`              | `i64(i8*, i64, i64)`                               | exists/is_file/is_dir（kind 0/1/2），返回 1/0                                                                                                                                                                 |
| `__yx_rt_fs_path_join`         | `{i8*, i64}(i8*, i64, i8*, i64)`                   | 拼接路径：rel 绝对时替换 base，空 base 取 rel；返回新建 owned 字符串                                                                                                                                          |
| `__yx_rt_fs_path_basename`     | `{i8*, i64}(i8*, i64)`                             | 最终分量；根/dot/dotdot 返回空                                                                                                                                                                                |
| `__yx_rt_fs_path_dirname`      | `{i8*, i64}(i8*, i64)`                             | 父目录；无分隔符返回空                                                                                                                                                                                        |
| `__yx_rt_fs_path_extension`    | `{i8*, i64}(i8*, i64)`                             | 扩展名；dotfile/无点返回空                                                                                                                                                                                    |
| `__yx_rt_fs_mkdir`             | `i64(i8*, i64, i64)`                               | mkdir / mkdir_all（最后参数 1 = recursive）；成功 1，失败 E6007 退出 1                                                                                                                                        |
| `__yx_rt_fs_rmdir`             | `i64(i8*, i64)`                                    | 删除空目录；失败 E6007 退出 1                                                                                                                                                                                 |
| `__yx_rt_fs_remove`            | `i64(i8*, i64)`                                    | 删除文件（unlink）；失败 E6007 退出 1                                                                                                                                                                         |
| `__yx_rt_fs_copy`              | `i64(i8*, i64, i8*, i64)`                          | 复制文件内容；失败 E6007 退出 1                                                                                                                                                                               |
| `__yx_rt_fs_rename`            | `i64(i8*, i64, i8*, i64)`                          | 改名/移动；失败 E6007 退出 1                                                                                                                                                                                  |
| `__yx_rt_fs_read_dir`          | `ptr(i8*, i64)`                                    | 返回排序后的 `Vec(String)`，不含 `.`/`..`；元素为独立 owned 字符串                                                                                                                                            |
| `__yx_rt_fs_walk`              | `ptr(i8*, i64)`                                    | 深度优先遍历，返回目录项自身与全部后代路径的 `Vec(String)`                                                                                                                                                    |
| `__yx_rt_math_abs_i64`         | `i64(i64)`                                         | 整数绝对值（INT64_MIN 用无符号取负，避免有符号溢出 UB）                                                                                                                                                       |
| `__yx_rt_math_max_i64`         | `i64(i64, i64)`                                    | 整数较大值                                                                                                                                                                                                    |
| `__yx_rt_math_min_i64`         | `i64(i64, i64)`                                    | 整数较小值                                                                                                                                                                                                    |
| `__yx_rt_math_clamp_i64`       | `i64(i64, i64, i64, i8*, i64, i64, i64)`           | 整数 clamp；`min > max` 写 E6007 + 位置并退出 1                                                                                                                                                               |
| `__yx_rt_math_fabs`            | `f64(f64)`                                         | `fabs`                                                                                                                                                                                                        |
| `__yx_rt_math_fmax`            | `f64(f64, f64)`                                    | `fmax`（IEEE maxNum）                                                                                                                                                                                         |
| `__yx_rt_math_fmin`            | `f64(f64, f64)`                                    | `fmin`（IEEE minNum）                                                                                                                                                                                         |
| `__yx_rt_math_sqrt`            | `f64(f64)`                                         | `sqrt`                                                                                                                                                                                                        |
| `__yx_rt_math_floor`           | `f64(f64)`                                         | `floor`                                                                                                                                                                                                       |
| `__yx_rt_math_ceil`            | `f64(f64)`                                         | `ceil`                                                                                                                                                                                                        |
| `__yx_rt_math_round`           | `f64(f64)`                                         | `round`（远离零取整）                                                                                                                                                                                         |
| `__yx_rt_math_pow`             | `f64(f64, f64)`                                    | `pow`                                                                                                                                                                                                         |
| `__yx_rt_math_sin`             | `f64(f64)`                                         | `sin`                                                                                                                                                                                                         |
| `__yx_rt_math_cos`             | `f64(f64)`                                         | `cos`                                                                                                                                                                                                         |
| `__yx_rt_math_tan`             | `f64(f64)`                                         | `tan`                                                                                                                                                                                                         |
| `__yx_rt_str_len_codepoints`   | `i64(i8*, i64)`                                    | 码点数（`std.string.len` 的口径）                                                                                                                                                                             |
| `__yx_rt_str_concat`           | `ptr(i8*, i64, i8*, i64)`                          | owned 字符串拼接：新分配带头对象，返回载荷指针；**永远新分配**（空操作数也不复用操作数指针，否则释放结果会把操作数的缓冲区一起 free 掉）；分配失败写 stderr 并退出 1                                          |
| `__yx_rt_str_index_of`         | `i64(i8*, i64, i8*, i64)`                          | 首次出现位置的**码点下标**（不是字节偏移）；未命中 -1，空 needle 0                                                                                                                                            |
| `__yx_rt_str_char_code`        | `i64(i8*, i64, i64)`                               | 第 i 个码点的标量值；越界或非法 UTF-8 返回 -1                                                                                                                                                                 |
| `__yx_rt_str_repeat`           | `ptr(i8*, i64, i64)`                               | 按次数重复，返回新建 owned 字符串载荷指针；负次数/长度溢出写 stderr 并退出 1                                                                                                                                  |
| `__yx_rt_str_substring`        | `{i8*, i64}(i8*, i64, i64, i64)`                   | 码点区间 `[start, end)` 切片，端点按 VM clamp；返回新建 owned `{ptr, len}`                                                                                                                                    |
| `__yx_rt_str_split`            | `ptr(i8*, i64, i8*, i64)`                          | 切分成新的 `Vec(String)` 句柄；空分隔符按码点切，非空分隔符保留空段；元素为独立 owned 字符串                                                                                                                  |
| `__yx_rt_str_replace`          | `{i8*, i64}(i8*, i64, i8*, i64, i8*, i64)`         | 替换全部不重叠出现；空 old 返回原串的新 owned 副本；结果长度溢出写 stderr 并退出 1                                                                                                                            |
| `__yx_rt_str_trim`             | `{i8*, i64}(i8*, i64)`                             | 去掉首尾 Unicode White_Space，返回新建 owned 字符串                                                                                                                                                           |
| `__yx_rt_env_alloc`            | `ptr(i64, ptr)`                                    | 带头分配，返回 refcount = 1 的载荷指针；第二参数是环境析构 `void(ptr)`（按布局只 release 字符串字段，无字符串字段时为 null）；失败写 stderr 并退出 1                                                          |
| `__yx_rt_retain`               | `void(ptr)`                                        | 取走一个引用（对象头 refcount +1）；null 空转                                                                                                                                                                 |
| `__yx_rt_release`              | `void(ptr)`                                        | 释放一个引用（计数归零时先调用析构、再毒化与 free）；null 空转                                                                                                                                                |
| `__yx_rt_register_global`      | `void(ptr)`                                        | 登记模块级堆根槽位（参数是全局变量的地址）；首个注册挂 `atexit` 释放钩子，根表按需扩容                                                                                                                        |
| `__yx_rt_release_global_roots` | `void()`                                           | 释放所有已登记根槽：读槽值、槽写 NULL、`__yx_rt_release`；main 返回前调用，`atexit` 兜底，重复调用幂等（槽已 NULL 即跳过）                                                                                    |
| `__yx_rt_vec_alloc`            | `ptr(i64 elem_size, i64 len, ptr destroy)`         | 容器分配：32 字节头 + 状态块（data/len/cap/elem_size）+ **至少 4 个元素容量**的零初始化数据区，返回 refcount = 1 的状态块指针；第三参数是容器析构；失败写 stderr 并退出 1                                     |
| `__yx_rt_vec_data`             | `ptr(ptr handle)`                                  | 元素数据指针：扩容会搬动数据区，调用点每次索引重新取，不缓存；null 返回 null                                                                                                                                  |
| `__yx_rt_vec_len`              | `i64(ptr handle)`                                  | 元素数 = 状态块的 `len`；null 句柄返回 0                                                                                                                                                                      |
| `__yx_rt_vec_read_check`       | `void(ptr handle, i64 index, location)`            | 读路径检查 `0 <= index < len`：越界写 `error[E6003]` + 源码位置并 exit 1；范围内正常返回                                                                                                                      |
| `__yx_rt_vec_write_check`      | `void(ptr handle, i64 index, location)`            | 写路径检查 `0 <= index <= len`：`index == len` 时至少 2 倍扩容、`len += 1`（VM 的 append 语义）；负索引与 `index > len` 写 E6003 + 位置并 exit 1                                                              |
| `__yx_rt_vec_destroy`          | `void(ptr handle)`                                 | 标量容器的析构：free 数据区（数据区不是托管对象）                                                                                                                                                             |
| `__yx_rt_vec_string_destroy`   | `void(ptr handle)`                                 | `Vec(String)` 的容器析构：计数归零时逐元素 release 一次，再 free 数据区（登记进对象头）                                                                                                                       |
| `__yx_rt_vec_eq`               | `i64(ptr lhs, ptr rhs, i64 elem_kind)`             | Vec 内容判等：先比句柄、再比长度，最后按元素种类逐元素比较；相等返回 1，否则 0。`String` 按内容、`Float` 按 VM deep_eq 的位模式；`elem_kind` 与 Dict 的槽位标签共用一张表                                     |
| `__yx_rt_dict_alloc`           | `ptr(i64 key_kind, i64 value_kind)`                | 字典分配：32 字节头 + 状态块（data/len/cap/key_kind/value_kind）+ **至少 4 个条目容量**的零初始化条目区，返回 refcount = 1 的状态块指针；析构内部登记 `__yx_rt_dict_destroy`；失败写 stderr 并退出 1          |
| `__yx_rt_dict_get`             | `ptr(ptr handle, i64 key_kind, ptr key, location)` | 按键线性查找，返回值槽地址；缺键写 `error[E6008] key not found: {key}` + 源码位置并 exit 1；null 句柄按缺键处理（key_kind 由调用点给出，用于格式化键）                                                        |
| `__yx_rt_dict_insert`          | `void(ptr handle, ptr key, ptr value)`             | 插入或更新（重复键 last-wins）：String 键/值在条目区 retain（更新路径先 retain 新值→覆盖→release 旧值）；null 句柄写 stderr 并退出 1                                                                          |
| `__yx_rt_dict_contains`        | `i64(ptr handle, ptr key)`                         | 键成员判定：命中 1 / 未命中 0；null 句柄返回 0，不释放键                                                                                                                                                      |
| `__yx_rt_dict_len`             | `i64(ptr handle)`                                  | 条目数 = 状态块的 `len`；null 句柄返回 0                                                                                                                                                                      |
| `__yx_rt_dict_destroy`         | `void(ptr handle)`                                 | 字典析构：计数归零时按状态块的键/值种类逐条目 release（String 才有引用计数），再 free 条目区（登记进对象头）                                                                                                  |
| `__yx_rt_tuple_alloc`          | `ptr(i64 bytes, ptr destroy)`                      | 元组分配：32 字节头 + 按形状排序的零初始化字段区，返回 refcount = 1 的载荷指针；第二参数是按形状生成的 `void(ptr)` 析构（只 release String 字段，无 String 字段时为 null）；失败写 stderr 并退出 1            |
| `__yx_rt_struct_alloc`         | `ptr(i64 bytes, ptr destroy)`                      | Struct 分配（S4.5/S4.6）：32 字节头 + 按形状排序的零初始化字段区，kind = Struct；`destroy` 是发射层按形状生成的 `void(ptr)`（String/嵌套 Struct 字段 release），没有拥有字段时为 null；失败写 stderr 并退出 1 |

- 模块级容器/Struct 全局（S4.7）：module init 的 `Store(Global)` 是转移（不再 retain），
  函数内的全局赋值是拷贝（先 release 旧根、再 retain 新值）；`emit_c_main` 在 init 后为每个
  容器/Struct 全局调用 `__yx_rt_register_global`，在 entry 返回后调用
  `__yx_rt_release_global_roots`。`String` 全局仍是借用视图，不登记根。
- `String` 的六个比较算子都落到这两个入口：`Eq`/`Ne` 用 `__yx_rt_str_eq` 的结果与 0 比较，
  `Lt`/`Le`/`Gt`/`Ge` 用 `__yx_rt_str_cmp` 的结果与 0 比较。
- 语义是**内容**比较：比较只读 `{ptr, len}` 指向的字节，不看地址。
- 指针身份在语言层**不可观察**：S3.2 起字面量各自是带 32 字节对象头的只读全局
  （头必须紧贴载荷，因此不再是可合并的 `.rodata.str1.1` 字符串常量），owned 字符串
  更是每次拼接各自分配——两个内容相同的 `String` 可以有两个地址。判等与顺序一律走
  运行时按内容比较的入口（`__yx_rt_str_eq`/`__yx_rt_str_cmp`），判据
  `test_native_string_equality_matches_vm` 与
  `test_native_string_phi_merge_compares_by_content`。
- 容器判等（S4.4）：`Vec` 走 `__yx_rt_vec_eq`；`Tuple` 在发射层按形状逐字段比较
  （同一句柄先短路，不同句柄要求所有字段都相等）。`String` 元素/字段按内容比较；
  `Float` 元素/字段按 VM 容器 deep_eq 的位模式比较（`NaN == NaN`、`0.0 != -0.0`），
  与标量 `Float` 的 IEEE `fcmp` 语义不同。`Dict` 判等仍不在支持集。
- `Int` 与 `Bool` 的比较仍由 LLVM `icmp` 直接发射，不经过运行时；`Float` 比较用 `fcmp`，
  `Ne` 取无序 `UNE`，其余取 ordered 谓词，以便 `NaN` 与任何值（含自身）比较都「不等于」、
  四种序比较全假——与 VM 的 Rust `f64` 比较逐项一致。
- `__yx_rt_floor_mod_f64` 用 `fmod` 实现，构建期由系统 C 工具链编译并**显式链接 `-lm`**：
  不依赖目标环境的默认库组合。`NaN` 输入与除数为 0 时返回 `NaN`，与 VM 的
  `crate::util::arith::floor_mod_f64` 同结果。
- VM 侧 `exec_compare` 的 `String` 分支是 Rust `str` 比较（字节序），本节的入口与之同结果。

### 错误 ABI（现状）

- 可能失败的运行时入口在参数末尾接收位置：`i8* file, i64 file_len, i64 line, i64 column`。
- 失败的可观察面固定为：`error[E%04llu]: message`、` --> file:line:column`、退出码 1。等价判据只比较 E 码、文件与行，不比较译文。
- 批次 4.1 不新增错误通道，也不引入 `trap` 指令；后续切片统一失败入口时，可观察面不变。
- 错误码的权威源是 `src/util/diagnostic/codes/`，运行时按码与位置对齐，不复制诊断文案。

### 后续切片的预留

以下形状在本节固定，具体切片按此实现；改动这些形状属于对外契约变更，单独评审。

- **容器**：共享堆对象加头（种类、长度、引用计数），拷贝共享、原地写对别名可见；不得用内联值语义。布局事实取
  `TypeDeclBody.fields` 与 `ValueInfo.ty`。**S4.1 已落地 `Vec(T)`
  的第一片**（列表字面量、索引读写、可增长追加、`.length`、元素所有权；见「容器（Vec）」）；**S4.2 已落地
  `Dict(K, V)` 的第一片**（字面量、键查/写、`contains`、`.length`、E6008 缺键、`String`
  键值所有权与别名；见「容器（Dict）」）；**S4.3 已落地 `Tuple` 的第一片**（1–4 个
  标量/`String` 字段、常量索引、字段所有权；见「容器（Tuple）」）；**S4.4 已落地
  容器判等**（`Vec`/`Tuple` 的 `Eq`/`Ne`）；**S4.5 已落地 `Struct`，S4.6 扩展到
  `String`/嵌套/任意字段数/泛型实例与递归判等**（构造调用、字段读写、参数/返回/`Phi`、
  句柄所有权）。`Set`/`Range`、迭代/嵌套容器与其余 `std.list`/`std.dict` 库函数
  留给后续切片；`std.list` 的 `push`/`append`/`len`/`contains` 已随 S4.9 进入
  支持集。结构体构造器的 IR
  （`Load`/`CreateStruct`/`Ret`）已收拢到 `middle/lower/constructor.rs` 的唯一
  合成点：字节码翻译器消费该 `FunctionIR`，AOT 在分析期把同一份 blocks 预生成成
  内部构造器发射；S4.5 的 Struct 值类型已接上。合成本身不再由某个后端的翻译器
  各写一份。
- **构造器进 IR（A 方案，独立重构批次，暂缓）**：当前 B 方案只把合成逻辑收拢到
  `middle/lower/constructor.rs`，构造器仍不是 `ModuleIR` 的正式函数。若后续出现第三个
  消费者、构造器需要参与 IR 级优化/快照，或其他后端也要消费 `Struct`，单独立项把构造器
  提升为 IR 一等函数体；表示先裁决（`TypeDecl` 携带构造体，或把类型元数据移出
  `FunctionBody`、构造器成为独立 `Code` 函数并重写调用目标）。该重构不塞进 Struct
  类型切片，也不在 B 的提交里预埋半套 IR 表示。
- **闭包**：`{ fnptr, envptr }`
  与隐藏 env 指针的 ABI 已由批次 5.1 与 S6.2a 固定（见「闭包值」与「闭包环境（curry）」）。环境释放由 S3.1 落地；`spawn`
  捕获的环境布局仍未落定（属 S9，当前 `Spawn` 指令本身被拒绝）。
- **FFI**：独立的 C
  ABI 转换层，按目标 ABI 编组；不把 Rust 枚举或闭包布局当 C 布局。当前 VM 的 C 机制只实现
  `() -> i32` 且库需预加载，真实签名在 VM 侧没有等价 oracle。
- **并作**：先顺序执行——空闭包列表的 `Spawn` 是退化指令（与 VM 的 Embedded 模式同语义），目标是消费
  `ExecutionPlan` 的单线程执行器；线程调度器单独裁决。
- **所有权与释放**：闭包环境（S3.1）、owned 字符串（S3.2）、按 #614 唯一释放事实回收的局部槽（S3.3）、闭包环境字段（S3.4）、容器（S4.1/S4.2/S4.3）与容器/Struct 全局根（S4.7）已落地；`Drop(Global)`
  的发射消费也已落地（S3.4），但 lower 没有生产过程，String 全局槽回收不成立。String 全局槽与
  `spawn`
  捕获环境的释放仍未落定（见「堆对象头与引用计数」）。AOT 不为其余形态声明资源已按约定释放。

### 与其它文档的关系

本节是运行时接口的唯一权威，`src/backends/llvm/runtime.c`
的实测入口以本节为准。平台 ABI 与发布门槛见 RFC-018 附录 B 与「发布与回退」。

## 如何判定两个后端等价

验证负责人在同一修订、同一目标与同一输入上比较 **VM / 原生 O0
/ 原生 O2**。复用[语料探针](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/examples/corpus_probe.rs)的三类预期：正常行为、编译错误、运行时错误。分别记录编译退出状态和运行退出状态，防止把“没编出来”错计成“按预期运行失败”。对已支持的语料不允许跳过。

| 要防的错误                 | 输入与判定                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| -------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 整数语义变成 LLVM 默认行为 | 用函数参数制造运行期计算：`-7 % 3 == 2`、`7 % -3 == -2`；除零报 E6001，最大有符号整数加一报 E6007，最小值除以 -1 走溢出诊断。不可无保护地发射 `sdiv` 或把裸 `srem` 当数学取模。现成对照：[取模](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/01-syntax/basics/modulo_math.yx)、[除零](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/div_zero.yx)、[溢出](https://github.com/ChenXu233/YaoXiang/blob/e64139dc3d10fb6e376ac6980a04a2ef2e296432/tests/yaoxiang/06-compile-errors/runtime/int_overflow.yx)。 |
| 优化改变了行为             | 将 O0 和 O2 的可观察值、错误路径与 VM 各自比较。浮点扩面时加入 NaN、有符号零及混合数值运算；不启用会改变这些结果的 fast-math 假设。LLVM verifier 通过只说明结构合法。                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 顺序或位置错误被归一化掩盖 | 比较退出码、输出和结构化诊断的码、文件、行，不比较译文、机器码或整份 LLVM IR 的文本。现有探针对标准输出按行排序；初始化、析构等有序副作用另用有序事件记录或最终状态断言。                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 错把“不支持”当成“通过”     | 每次扩面记录支持的语料、应成功数、预期错误数、尚未支持的特性及其对应施工批次。已支持项出现后端拒绝即回归；不能把它移出集合使门禁变绿。前端已拒绝的程序，两条构建路径都不产出文件。                                                                                                                                                                                                                                                                                                                                                                                                                                                            |

沿用等价性判据及[实现者手册](../HOWTO.md)的快照、语料和资源预算规则。用受控变异证明关键探针有效，例如把数学取模替换成截断余数，负操作数用例必须变红。原生路径新增时，VM 基线不因 AOT 结果不同而更新。若发现语言规范与 VM 冲突，记录最小源程序并按 D59 分流；不在后端自行裁决语言语义。

## 发布与回退

- **原型、受限预览、正式支持分开标示。**
  原型只证明单平台链路。预览随发行说明列出支持范围及明确拒绝项。正式支持某一目标前，按 RFC-018 承诺逐项对账，包括标准库依赖、反射元数据以及声明支持的运行时模式；未交付项不计完成。
- **逐目标验收。** Linux ELF 通过后，再分别验证 Windows x64
  MSVC 的 COFF 与 macOS 的 Mach-O。每个目标在对应系统上实际编译、链接、运行；检查架构、动态库依赖和 FFI 调用约定。Windows 验
  `x86_64-pc-windows-msvc`；macOS 的 `x86_64-apple-darwin` 与 `aarch64-apple-darwin`
  分开记录。单独登记编译耗时、产物大小、启动与运行耗时；没有实测值不作提速承诺。
- **失败时的动作。**
  未发布的切片按批次回退；暂不发布未过门禁的平台，保留字节码默认直到「构建产物契约」的迁移条件达成。已发布的显式选项继续给出明确诊断，不能偷偷改回字节码。默认产物按已裁决的迁移序列切换；改变既有成功程序结果、对外公开 ABI 或改变已承诺的 ABI，仍单独评审。
- **移交证据。**
  每批交付关联提交或 PR、可公开复现的源码、工具链版本、目标三元组、命令及预期/实际结果。独立验证者复跑正反例后才扩大支持范围。文档通过评审不等于批准排期或发布。
