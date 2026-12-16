# benches/shootout 语言摩擦项核验清单

本文件记录编写 `benches/shootout/` 基准时暴露的 7 项 YaoXiang 语言与标准库问题及其当前状态。

## 汇总表

| # | 问题 | 当前状态 | 对应验证 / 说明 |
|---|------|----------|-----------------|
| 1 | `Result` / `Option` 方法调用语法 | 已解决 | `src/std/result.yx` 与 `src/std/option.yx` 已提供 `is_ok` / `is_err` / `unwrap` / `unwrap_or` / `unwrap_err` 与 `is_some` / `is_none` / `unwrap` / `unwrap_or`；`src/std/tests/result_ops.yx` 与 `option_ops.yx` 覆盖 |
| 2 | `Result` / 和类型限定路径 `match` 变体解构 | 已解决 | 支持 `Result.ok(v)` / `result.Result.err(_)` 与非限定 `ok(v)` 变体模式（注意变体名全小写 `ok`/`err`）；`tests/yaoxiang/02-type-system/sum-types/sum_type_qualified_match.yx` 覆盖 |
| 3 | 嵌套列表链式索引 `c[0][0]` | 已解决 | `benches/shootout/src/matrix/matrix.yx` 已直接使用 `val = c[0][0]` |
| 4 | `for` 循环变量在迭代体内多次使用被误判 move | 待专项核验 | `tests/yaoxiang/01-syntax/control-flow/for.yx` 覆盖 `Int` 遍历累加；`String` 与记录循环变量的多次使用尚无直驱回归，不能用基础覆盖代替该结论 |
| 5 | 容器与字符串通用长度接口 | 已解决 | 统一提供零参方法 `.len()`（`Vec` / `Array` / `Dict` / `String`，无需额外 `use` 且不消费接收者）；`tests/yaoxiang/02-type-system/aggregates/container_len_method.yx` 覆盖 |
| 6 | `while k < list.len(nums)` / `while k < nums.len()` 终止证明误报 | 已解决 | ① 默认 `--verify l1`（惰性精化 + 显式 `Terminates(m)`）不对未标注精化循环隐式触发 `E4021`，纯代码零 Z3 开销；② `--verify l2` 严格终止检查已识别循环不变的纯长度调用边界（`list.len(nums)` / `nums.len()`），`tests/yaoxiang/02-type-system/termination/list_len_bound_loop.yx` 覆盖 |
| 7 | `for i in 2..(n + 1)` 范围上界加法类型推断 | 待专项核验 | `tests/yaoxiang/01-syntax/operators/range_compound_bound.yx` 覆盖一般复合上界；`result.unwrap_or(parsed, 1000)` 直接流入范围上界尚无直驱回归 |
