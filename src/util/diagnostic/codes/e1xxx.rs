//! 错误码定义（define_codes! 单源条目，#326）

use super::{DiagnosticBuilder, ErrorCategory, ErrorCodeDefinition};

define_codes!(E1XXX, {
    // E1001 未知变量
    ("E1001", TypeCheck, false, unknown_variable(name: &str) => .param("name", name)),
    // E1002 类型不匹配
    ("E1002", TypeCheck, false, type_mismatch(expected: &str, found: &str) => .param("expected", expected) .param("found", found)),
    // E1003 未知类型
    ("E1003", TypeCheck, false, unknown_type(type_: &str) => .param("type", type_)),
    // E1010 参数数量不匹配
    ("E1010", TypeCheck, false, argument_count_mismatch(func: &str, expected: usize, found: usize) => .param("func", func) .param("expected", expected.to_string()) .param("found", found.to_string())),
    // E1011 参数类型不匹配
    ("E1011", TypeCheck, false, parameter_type_mismatch(expected: &str, found: &str) => .param("expected", expected) .param("found", found)),
    // E1012 返回类型不匹配
    ("E1012", TypeCheck, false, return_type_mismatch(expected: &str, found: &str) => .param("expected", expected) .param("found", found)),
    // E1013 函数未找到
    ("E1013", TypeCheck, false, function_not_found(func: &str) => .param("func", func)),
    // E1014 命名参数名未知（与调用者写的名字不在形参表里）
    ("E1014", TypeCheck, false, unknown_argument(func: &str, name: &str, params: &str) => .param("func", func) .param("name", name) .param("params", params)),
    // E1015 同一形参被命名实参重复指定（位置+命名争同一槽位、命名后接位置走 E1111）
    ("E1015", TypeCheck, false, duplicate_argument(func: &str, name: &str) => .param("func", func) .param("name", name)),
    // E1020 无法推断类型
    ("E1020", TypeCheck, false, cannot_infer_type(expr: &str) => .param("expr", expr)),
    // E1021 类型推断冲突
    ("E1021", TypeCheck, false, type_inference_conflict(reason: &str) => .param("reason", reason)),
    // E1030 模式穷举不足
    ("E1030", TypeCheck, false, pattern_non_exhaustive(patterns: &str) => .param("patterns", patterns)),
    // E1031 不可达模式
    ("E1031", TypeCheck, false, unreachable_pattern(pattern: &str) => .param("pattern", pattern)),
    // E1032 模式重复绑定（RFC-010b：同一模式内同名绑定出现多次）
    ("E1032", TypeCheck, false, duplicate_pattern_binding(name: &str) => .param("name", name)),
    // E1033 或模式绑定不一致（RFC-010b：各备选绑定的名字集不同）
    ("E1033", TypeCheck, false, or_pattern_binding_mismatch() => ),
    // E1034 结构体模式缺字段（RFC-010b：字段须完整覆盖，`..` 略名未支持）
    ("E1034", TypeCheck, false, struct_pattern_missing_field(struct_: &str, field: &str) => .param("struct", struct_) .param("field", field)),
    // E1040 不支持的操作
    ("E1040", TypeCheck, false, unsupported_operation(op: &str, type_: &str) => .param("op", op).param("type", type_)),
    // E1041 数组越界
    ("E1041", TypeCheck, false, index_out_of_bounds(max: usize, index: i64) => .param("max", max.to_string()) .param("index", index.to_string())),
    // E1042 字段未找到
    ("E1042", TypeCheck, false, field_not_found(field: &str, struct_: &str) => .param("field", field).param("struct", struct_)),
    // E1043 模块成员未找到（#396：模块别名上取成员失败。模块不是 struct，
    // 不得借道 E1042 的 field/struct 语义——#289 口径：码义精确）
    ("E1043", TypeCheck, false, module_has_no_export(module: &str, name: &str, available: &str) => .param("module", module).param("name", name).param("available", available)),
    // E1050 逻辑运算需要布尔操作数
    ("E1050", TypeCheck, false, logical_operand_type_mismatch(left: &str, right: &str) => .param("left", left).param("right", right)),
    // E1051 逻辑 NOT 需要布尔操作数
    ("E1051", TypeCheck, false, logical_not_type_mismatch(type_: &str) => .param("type", type_)),
    // E1052 不能解引用非指针类型
    ("E1052", TypeCheck, false, invalid_deref(type_: &str) => .param("type", type_)),
    // E1053 不能在非结构体类型上访问字段
    ("E1053", TypeCheck, false, field_access_on_non_struct(type_: &str) => .param("type", type_)),
    // E1054 条件必须是布尔类型
    ("E1054", TypeCheck, false, condition_type_mismatch(type_: &str) => .param("type", type_)),
    // E1055 约束类型只能在泛型上下文中使用
    ("E1055", TypeCheck, false, constraint_not_in_generic(type_: &str) => .param("type", type_)),
    // E1060 类型参数数量不匹配
    ("E1060", TypeCheck, false, type_argument_count_mismatch(expected: usize, found: usize) => .param("expected", expected.to_string()) .param("found", found.to_string())),
    // E1061 无法实例化泛型类型
    ("E1061", TypeCheck, false, cannot_instantiate_generic() => ),
    // E1062 const 泛型约束失败
    ("E1062", TypeCheck, false, const_constraint_failed(constraint: &str) => .param("constraint", constraint)),
    // E1064 绑定位置索引无效（RFC-004）
    ("E1064", TypeCheck, false, invalid_binding_position(positions: &str, total: usize) => .param("positions", positions) .param("total", total.to_string())),
    // E1065 对非函数值调用
    ("E1065", TypeCheck, false, not_callable(type_: &str) => .param("type", type_)),
    // E1071 类型定义只能在模块级
    ("E1071", TypeCheck, false, type_def_only_at_module_level(name: &str) => .param("name", name)),
    // E1081 `?` 仅允许在返回 Result 的函数内使用
    ("E1081", TypeCheck, false, try_only_allowed_in_result() => ),
    // E1082 `?` 只能用于 Result 表达式
    ("E1082", TypeCheck, false, try_requires_result(type_: &str) => .param("type", type_)),
    // E1083 `?` 的错误类型不匹配
    ("E1083", TypeCheck, false, try_error_type_mismatch(expected: &str, found: &str) => .param("expected", expected) .param("found", found)),
    // E1090 彩蛋（返回占位符，由 i18n 的 zen_message 提供实际消息）
    ("E1090", TypeCheck, false, type_self_reference_easter_egg() => ),
    // E1091 泛型元类型自指错误
    ("E1091", TypeCheck, false, invalid_generic_self_reference(decl: &str) => .param("decl", decl)),
    // E1092 精化类型实参形态非法（RFC-027，#263）
    ("E1092", TypeCheck, false, refined_arg_not_const(name: &str) => .param("name", name)),
    // E1093 精化类型实参个数不匹配（RFC-027，#263）
    // E1093 精化类型参数数量不匹配
    ("E1093", TypeCheck, false, refined_arity_mismatch(name: &str, expected: usize, found: usize) => .param("name", name) .param("expected", expected.to_string()) .param("found", found.to_string())),
    // E1094 编译期值参数未在类型体引用（#297/F）
    ("E1094", TypeCheck, false, unused_const_param(param: &str, type_: &str) => .param("param", param) .param("type", type_)),
    // E1095 未知接口（RFC-011a）
    ("E1095", TypeCheck, false, unknown_interface(name: &str) => .param("name", name)),
    // E1096 接口实例化类型实参个数不匹配（RFC-011a）
    ("E1096", TypeCheck, false, interface_arity_mismatch(name: &str, expected: usize, found: usize) => .param("name", name) .param("expected", expected.to_string()) .param("found", found.to_string())),
    // E1097 接口成员与类型已有字段共享命名空间（RFC-011a §1.2）
    ("E1097", TypeCheck, false, interface_member_conflict(type_: &str, member: &str) => .param("type", type_) .param("member", member)),
    // E1098 接口方法未实现（RFC-011a 完整性检查）
    ("E1098", TypeCheck, false, interface_method_missing(type_: &str, interface: &str, method: &str) => .param("type", type_) .param("interface", interface) .param("method", method)),
    // E1099 接口方法签名不匹配（RFC-011a）
    ("E1099", TypeCheck, false, interface_method_mismatch(type_: &str, method: &str, expected: &str, found: &str) => .param("type", type_) .param("method", method) .param("expected", expected) .param("found", found)),
    // E1100 同签名接口方法重复实现（RFC-011a §3 覆盖禁止）
    ("E1100", TypeCheck, false, interface_method_duplicate(type_: &str, method: &str) => .param("type", type_) .param("method", method)),
    // E1101 具体类型未实现目标接口（RFC-011a §6.3 存在类型成员检查）
    ("E1101", TypeCheck, false, type_does_not_implement_interface(type_: &str, interface: &str) => .param("type", type_) .param("interface", interface)),
    // E1102 break/continue 出现在循环外（#311：仅 while/for 体内允许循环控制流）
    ("E1102", TypeCheck, false, break_outside_loop(keyword: &str) => .param("keyword", keyword)),
    // E1103 类型位置的方括号写法（#371）。
    // `List[Int]` 会被解析成索引表达式 → 占位类型 `<const-expr>`，
    // 注解处无诊断，错误拖到使用处才爆（且报的是「不可索引」这种无关信息）。
    // 本码专给这个误解，直接给出正确写法。
    ("E1103", TypeCheck, true, bracket_in_type_position(name: &str) => .param("name", name)),
    // E1104 接口实现写在了非定义模块（RFC-011b 孤儿规则：实现跟随类型的
    // 定义模块——`Int` 的定义在核心，只有核心能给 `Int` 登记运算符接口；
    // 用户只能为本模块定义的类型登记）
    ("E1104", TypeCheck, false, interface_impl_outside_defining_module(type_: &str, interface: &str) => .param("type", type_) .param("interface", interface)),
    // E1105 变体构造器被当作字段访问（RFC-010 记录式和类型：变体名升格，
    // 构造只以 `类型.变体(...)` 调用形态存在，值上无变体数据字段）
    ("E1105", TypeCheck, false, variant_used_as_field(type_: &str, variant: &str) => .param("type", type_) .param("variant", variant)),
    // E1106 约束方法派发失败（发射面：mono 特化改写——src/middle/passes/mono/mod.rs
    // specialize_function 的派发改写循环。2026-11-01 用户裁决甲案续篇，
    // issue #519 / WBS 3.20.7）：约束泛型定义体的 `T.add` 按类型实参改写为
    // `实现.add` 时，改写名不在全程序函数表——mono 不再把裸名放进 IR 等
    // 运行期 E6006，而是当场报本码（首个未命中即报，fail-fast）。detail 按
    // 全表后缀命中做**提示性**区分（判据不区分同名异型、看不见函数表外
    // 来源，归因句为可能性非断言）：全表无同名登记 = 通常即约束未满足
    // （成因 A）；存在其他单元键下的同名条目 = 可能为跨模块类型身份缺口
    // （成因 B，WBS 3.18，候选键随诊断列出），同名异型时条目无关。
    ("E1106", TypeCheck, false, constraint_dispatch_failed(dispatch: &str, detail: &str) => .param("dispatch", dispatch) .param("detail", detail)),
    // E1107 方法重载歧义（RFC-011a §3：多候选且无期望类型可区分）
    ("E1107", TypeCheck, false, ambiguous_method_overload(key: &str, count: usize) => .param("key", key) .param("count", count.to_string())),
    // E1108 空块 `{}` 落入容器期望位（#394：B 方案定案的 `{}` = 空块 Void，
    // SPEC syntax §1.6.4；诊断必须把钦定写法传递给用户而非裸报 found void）
    ("E1108", TypeCheck, true, empty_block_as_container() => ),
    // E1109 return 出现在函数外（RFC-010a 规则②边界条件：`return` 退出最近的
    // 函数边界，Script 顶层=模块初始化层没有函数边界——编译期拒绝，
    // 不再运行期静默终止初始化、跳过后续顶层语句）
    ("E1109", TypeCheck, false, return_outside_function() => ),
    // E1110 方法绑定缺少签名标注（WBS 3.13.1 / issue #451，D59 A 类：旧行为是
    // ir_gen 对 None 标注执行 `unwrap()` ⇒ 进程 panic、exit 101）。方法绑定的
    // 签名是绑定语义的唯一来源（接收者位、形参名、返回类型都取自它）：无标注时
    // 既不能生成方法 IR、也无法确定重绑定位置，故编译期公开拒绝而非崩溃。
    ("E1110", TypeCheck, false, method_binding_without_signature(type_: &str, method: &str) => .param("type", type_) .param("method", method)),
    // E1111 一个形参收到多个实参 / 实参顺序非法（#452 复审 F2：争槽位与
    // 「命名实参之后又写位置实参」两类，用户每个实参只写了一次，用「参数重复
    // 指定」（E1015）描述与代码事实矛盾；E1015 只保留字面重复命名）。
    ("E1111", TypeCheck, false, argument_order_invalid(func: &str, name: &str) => .param("func", func) .param("name", name)),
    // E1112 实现形参个数超出声明（WBS 6.8.2a / D54：声明驱动的 Fn 标注 ↔ 函数体
    // 对照）。声明是权威源：函数能收几个运行期值由**声明**的形参位决定，实现头
    // （=> 之后的形参表）只是位置绑定器。实现写的形参多于声明的运行期形参位时，
    // 多出的位没有值可绑——旧行为是静默接受：实测 f: () -> Int = (a: Int) => a
    // check 绿，运行期 f() 拿到 void、f() + 1 到运行期才报 E6007。
    // 反向（实现少于声明）不报：缺席的位由声明名补上，函数照常按声明元数调用。
    ("E1112", TypeCheck, false, implementation_param_count_mismatch(name: &str, expected: usize, found: usize) => .param("name", name) .param("expected", expected.to_string()) .param("found", found.to_string())),
    // E1113 编译期值参数缺少编译期证据（RFC-039 D62 / issue #533，6.9.2-B；
    // 2026-11-10 用户裁决甲案新增）。q=0 形参的实参必须是**编译期可确定**的值
    // （字面量 / 值环境 / 单值钉住 / 可求值单值表达式）——特化与依赖类型等式都
    // 建立在「这个值在编译期已知」之上。旧行为是静默按运行期传参：`f(y)` 里
    // `y` 未定时内层 `n: N` 的约束从未生效（静默失败），且特化永不发生。
    ("E1113", TypeCheck, false, missing_compile_time_evidence(param: &str) => .param("param", param)),
    // E1114 witness 字段不可值级读取（6.9.5-B.1b / B.2；RFC-039 D62 / issue #536 的 B 路线，
    // H0=B）。witness = 记录层 q=0 字段，运行期没有数据槽；**类型级**使用（`b.w` 作证据项
    // 参与证明）是合法方向（RFC-027 §14.5，B.3 落 `ConstExpr::FieldPath`），本码只拒绝
    // **值级读取**：`b.w` 出现在任何取值位置一律报本码，而不是生成一个读不到数据槽的
    // LoadField。B.2 起声明期分类产出 witness，本码用户可达。
    ("E1114", TypeCheck, false, witness_field_not_readable(type_: &str, field: &str) => .param("type", type_) .param("field", field)),
    // E1115 witness-bearing 记录不可变（6.9.5-B.1c / 5A 整体不可变；RFC-039 D62 /
    // issue #536）。witness 记录的证据依赖「构造后字段不变」，故四类写入点统一
    // 拒绝：声明 mut 字段、字段赋值、&mut 借用、需要写借用的方法接收者。这些写法
    // 在无 witness 的记录上本来就合法，本码只对 witness-bearing 记录生效；B.2 起
    // 声明期分类产出 witness，本码用户可达。
    ("E1115", TypeCheck, false, witness_record_immutable(type_: &str) => .param("type", type_)),
    // E1116 裸名与多个标准库单元的导出同名（issue #577，用户裁决乙案；与 #477
    // 「用户定义优先 + 显式限定消歧」同一哲学——std vs std 的同名短名没有权威
    // 赢家）。旧行为是「check 绿、run 二义」：check 面按静态序赢家（几乎恒为
    // std.list）的签名检查通过，lower 侧 short_to_qualified_map 按注册表
    // HashMap 迭代序随机覆盖，同一源码多次编译运行随机派发到不同单元——实参
    // 兼容时静默给错值（exit 0），不兼容时运行期 E6007（exit 1）。修前实测
    // 裸名 concat 20 连跑 = 12 红（E6007 indexing not supported，派到
    // std.list.concat 对 String 做列表索引）+ 8 绿（派到 std.string.concat）。
    // 编译期拒绝、强制显式消歧；发射点 = check 面 Var 臂单点（歧义短名的短名
    // 键注册在生产端跳过——生产端一次调用内先枚举后注册、三表对齐，全限定名
    // 键与单一导出不受影响）。
    // 分组键 = export.name（与 lower 侧 short_to_qualified_map 的实际键同源，
    // registry.std_code_exports() 单一迭代源），单元归属 = 模块路径。交集合
    // （ModuleRegistry.with_std()，2026-11-29）：concat / contains / filter /
    // get / has_next / is_empty / iter / len / map / new / next / reduce /
    // reverse / set / sleep 共 15 名；其中 contains / is_empty / len 为三单元
    // 交集。to_string **不在**交集合：它只由 std.convert 一个单元以裸名导出；
    // `int.to_string` / `float.to_string` 等是点式 FFI 导出的**整名**（export!
    // 第一参数，src/std/convert.rs），其 full_path 前缀是 FFI 名片段不是模块
    // ——按 full_path 末段反推会把它们拆成裸名 to_string、误判 11 单元歧名
    // （歧义枚举曾因按末段分组犯过这个假阳性：裸名 to_string 本确定解析到
    // std.convert.to_string，不得拒）。`x.to_string()` 方法形态不经裸名
    // 臂，不受影响；只拦裸名引用。
    ("E1116", TypeCheck, false, ambiguous_std_export(name: &str, units: &str) => .param("name", name) .param("units", units)),
});
