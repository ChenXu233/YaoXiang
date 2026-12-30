//! S4.1 Vec 与 S4.2 Dict 容器原生执行测试（自 native_aot.rs 拆分）

use super::*;

#[test]
fn test_native_vec_int_literal_index_and_length_matches_vm() {
    // Arrange：Vec(Int) 列表字面量的常量长度分配、索引读、.length 与循环累加
    // （索引结果参与受检算术；累加器用具名槽，与 VM 同结果）。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    xs = [10, 20, 30]\n",
        "    assert.assert(xs[0] == 10, \"literal index\")\n",
        "    assert.assert(xs[2] == 30, \"last element\")\n",
        "    assert.assert(xs.length == 3, \"length\")\n",
        "    mut total = 0\n",
        "    mut i = 0\n",
        "    while i < xs.length {\n",
        "        total = total + xs[i]\n",
        "        i = i + 1\n",
        "    }\n",
        "    assert.assert(total == 60, \"loop sum\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "vec_int_literal");

    // Assert
    // assert_native_matches_vm 已逐字节比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_vec_bool_float_literal_matches_vm() {
    // Arrange：Bool 与 Float 元素各自的字面量、索引读与长度。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    flags = [true, false, true]\n",
        "    values = [1.5, 2.5]\n",
        "    assert.assert(flags[0] == true, \"bool first\")\n",
        "    assert.assert(flags.length == 3, \"bool length\")\n",
        "    assert.assert(values[1] == 2.5, \"float second\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "vec_bool_float_literal");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_vec_alias_copy_releases_with_last_reference() {
    // Arrange：容器句柄是共享的堆对象——别名读共享元素区，形参原地写对
    // 调用方的句柄可见；两个引用都释放之后容器恰好回收一次。
    let source = concat!(
        "use std.assert\n",
        "set_first: (xs: Vec(Int)) -> Vec(Int) = (xs) => {\n",
        "    xs[0] = 99\n",
        "    xs\n",
        "}\n",
        "main: () -> Void = {\n",
        "    xs = [1, 2, 3]\n",
        "    ys = xs\n",
        "    assert.assert(ys[0] == 1, \"alias read\")\n",
        "    zs = set_first(ys)\n",
        "    assert.assert(zs[0] == 99, \"in-place write through the parameter\")\n",
        "    assert.assert(zs.length == 3, \"length after write\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "vec_alias_release");

    // Assert
    // alloc == free、live == 0：别名引用全部释放后容器恰好回收一次。
}

#[test]
fn test_native_vec_string_elements_are_released_exactly_once() {
    // Arrange：Vec(String) 的元素是容器持有的一份引用——字面量填充 retain、
    // 原地替换先 retain 新值再 release 旧值、容器回收时析构逐元素 release。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    xs = [\"a\" + \"b\", \"c\" + \"d\"]\n",
        "    xs[0] = \"e\" + \"f\"\n",
        "    assert.assert(xs[0] == \"ef\", \"replaced element\")\n",
        "    assert.assert(xs[1] == \"cd\", \"second element\")\n",
        "    assert.assert(xs.length == 2, \"length\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "vec_string_ownership");

    // Assert
    // alloc == free（4 个对象：3 个 owned 字符串 + 1 个容器）、live == 0。
}

#[test]
fn test_native_vec_borrowed_element_read_is_not_leaked() {
    // Arrange：表达式位置的索引结果在值表里没有类型证据、IR 也没有它的
    // Drop(Value) 释放事实；AOT 按借用读取，不另造一个没有释放点的持有者。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    xs = [\"a\" + \"b\"]\n",
        "    assert.assert(xs[0] == \"ab\", \"read-only element\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "vec_string_borrow");

    // Assert
    // alloc == free（owned 字符串 + 容器各一次）、live == 0。
}

#[test]
fn test_native_vec_string_element_returned_is_owned_exactly_once() {
    // Arrange：callee 把索引结果作返回值交出（R3 转移）——值在那里必须自带
    // 一份引用，否则调用方收养的是容器持有的那一份。
    let source = concat!(
        "use std.assert\n",
        "first: (xs: Vec(String)) -> String = (xs) => xs[0]\n",
        "main: () -> Void = {\n",
        "    xs = [\"a\" + \"b\", \"c\" + \"d\"]\n",
        "    s = first(xs)\n",
        "    assert.assert(s == \"ab\", \"returned element\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "vec_string_element_return");

    // Assert
    // alloc == free（两个元素 + 容器）、live == 0。
}

#[test]
fn test_native_vec_phi_single_use_transfer_releases_exactly_once() {
    // Arrange：两个 if 臂各分配一个 Vec，单用 incoming 把引用直接交给 Phi
    // （S4.1 把 Vec 纳入 S3.5 的转移规则），随最后一个引用回收。
    let source = concat!(
        "use std.assert\n",
        "pick: (flag: Bool) -> Vec(Int) = (flag) => {\n",
        "    if flag { [7, 8] } else { [9] }\n",
        "}\n",
        "main: () -> Void = {\n",
        "    xs = pick(true)\n",
        "    assert.assert(xs[0] == 7, \"true arm\")\n",
        "    ys = pick(false)\n",
        "    assert.assert(ys[0] == 9, \"false arm\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "vec_phi_transfer");

    // Assert
    // alloc == free（每次调用执行一个 if 臂的分配）、live == 0。
}

#[test]
fn test_native_vec_index_out_of_bounds_matches_vm_diagnostic() {
    // Arrange：索引读越界——E 码、文件与行必须与 VM 一致。
    let dir = TempDir::new().expect("vec oob tempdir");
    let source = dir.path().join("vec_oob.yx");
    let o0_path = dir.path().join("vec_oob_o0");
    let o2_path = dir.path().join("vec_oob_o2");
    std::fs::write(
        &source,
        concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    xs = [1, 2, 3]\n",
            "    i = 5\n",
            "    assert.assert(xs[i] == 1, \"never\")\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write vec oob fixture");

    // Act
    build_native_with_options(&source, &o0_path, false, false)
        .unwrap_or_else(|e| panic!("build vec oob O0: {e:#}"));
    build_native_with_options(&source, &o2_path, false, true)
        .unwrap_or_else(|e| panic!("build vec oob O2: {e:#}"));
    let vm = Command::new(test_yx_bin())
        .arg("run")
        .arg(&source)
        .output()
        .expect("run VM vec oob fixture");
    let vm_line = diagnostic_line(&vm.stderr, &source);

    // Assert
    assert_eq!(vm.status.code(), Some(1), "VM out-of-bounds exit must be 1");
    for (optimize, path) in [("O0", &o0_path), ("O2", &o2_path)] {
        let native = run_native(path);
        assert_eq!(
            native.status.code(),
            Some(1),
            "native {optimize} out-of-bounds exit must be 1: {}",
            String::from_utf8_lossy(&native.stderr)
        );
        assert_diagnostic(&native.stderr, "E6003", &source, 5);
        assert_eq!(
            diagnostic_line(&native.stderr, &source),
            vm_line,
            "native {optimize} E6003 line must match the VM line ({vm_line:?})"
        );
        let text = String::from_utf8_lossy(&native.stderr);
        assert!(
            text.contains("found 5") && text.contains("0..3"),
            "E6003 must name the index and the length: {text:?}"
        );
    }
}

#[test]
fn test_native_vec_store_index_out_of_bounds_matches_vm_diagnostic() {
    // Arrange：索引写越界（负索引同归 E6003）。VM 的元素写诊断不带源码位置
    // （字节码侧 span 缺口，不在 AOT 层），因此这里比对 E 码与退出码，
    // 原生侧仍带位置。
    let dir = TempDir::new().expect("vec store oob tempdir");
    let source = dir.path().join("vec_store_oob.yx");
    let executable = dir.path().join("vec_store_oob");
    std::fs::write(
        &source,
        concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    xs = [1, 2, 3]\n",
            "    i = -1\n",
            "    xs[i] = 7\n",
            "    assert.assert(true, \"never\")\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write vec store oob fixture");

    // Act
    build_native_with_options(&source, &executable, false, false)
        .unwrap_or_else(|e| panic!("build vec store oob: {e:#}"));
    let native = run_native(&executable);
    let vm = Command::new(test_yx_bin())
        .arg("run")
        .arg(&source)
        .output()
        .expect("run VM vec store oob fixture");

    // Assert
    assert_eq!(
        vm.status.code(),
        Some(1),
        "VM store out-of-bounds exit must be 1"
    );
    assert_eq!(
        native.status.code(),
        Some(1),
        "native store out-of-bounds exit must be 1: {}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_diagnostic(&native.stderr, "E6003", &source, 5);
    let text = String::from_utf8_lossy(&native.stderr);
    assert!(
        text.contains("found -1") && text.contains("0..3"),
        "E6003 must name the negative index and the length: {text:?}"
    );
    assert!(
        String::from_utf8_lossy(&vm.stderr).contains("E6003"),
        "VM store out-of-bounds must use E6003 too"
    );
}

#[test]
fn test_native_vec_append_at_length_matches_vm() {
    // Arrange：写 idx == len 是追加（VM 的 StoreElement 对 List 在此增长），
    // 原生侧走写路径检查的扩容分支，与 VM 同结果。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    xs = [1, 2, 3]\n",
        "    xs[xs.length] = 4\n",
        "    assert.assert(xs.length == 4, \"length after append\")\n",
        "    assert.assert(xs[3] == 4, \"appended element\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "vec_append_at_length");

    // Assert
    // assert_native_matches_vm 已逐字节比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_vec_repeated_append_grows_and_matches_vm() {
    // Arrange：连续追加越过初始容量（至少 2 倍增长），旧元素保持、长度递增。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    xs = [1, 2]\n",
        "    mut i = 0\n",
        "    while i < 10 {\n",
        "        xs[xs.length] = i\n",
        "        i = i + 1\n",
        "    }\n",
        "    assert.assert(xs.length == 12, \"length after growth\")\n",
        "    assert.assert(xs[11] == 9, \"last appended\")\n",
        "    assert.assert(xs[0] == 1, \"first preserved\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "vec_repeated_append");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_vec_append_through_parameter_alias_matches_vm() {
    // Arrange：形参是同一容器的借用——callee 追加后调用方的句柄看到新长度与
    // 新元素（共享状态块）；容器引用全部释放后恰好回收一次。
    let source = concat!(
        "use std.assert\n",
        "bump: (xs: Vec(Int), v: Int) -> Vec(Int) = (xs, v) => {\n",
        "    xs[xs.length] = v\n",
        "    xs\n",
        "}\n",
        "main: () -> Void = {\n",
        "    xs = [1, 2]\n",
        "    ys = bump(xs, 3)\n",
        "    assert.assert(ys.length == 3, \"alias length\")\n",
        "    assert.assert(ys[2] == 3, \"alias appended\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "vec_append_alias");

    // Assert
    // alloc == free、live == 0：追加不改变容器对象计数，别名释放后恰好回收。
}

#[test]
fn test_native_vec_string_append_is_released_exactly_once() {
    // Arrange：Vec(String) 的追加跨越初始容量（至少 2 倍增长）——扩容不改变
    // 元素引用计数，容器析构逐元素 release，最后 alloc == free、live == 0。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    xs = [\"a\" + \"b\"]\n",
        "    xs[xs.length] = \"c\" + \"d\"\n",
        "    xs[xs.length] = \"e\" + \"f\"\n",
        "    xs[xs.length] = \"g\" + \"h\"\n",
        "    xs[xs.length] = \"i\" + \"j\"\n",
        "    xs[xs.length] = \"k\" + \"l\"\n",
        "    assert.assert(xs.length == 6, \"string length after growth\")\n",
        "    assert.assert(xs[5] == \"kl\", \"last string element\")\n",
        "    assert.assert(xs[1] == \"cd\", \"second string element\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "vec_string_append");

    // Assert
    // alloc == free（6 个 owned 字符串 + 1 个容器）、live == 0。
}

#[test]
fn test_native_vec_store_index_beyond_length_is_rejected_with_location() {
    // Arrange：写 idx > len 仍是 E6003（VM 的 StoreElement 也只允许 == len
    // 追加）。VM 的元素写诊断不带源码位置（字节码侧 span 缺口），这里比对
    // E 码与退出码，原生侧仍带位置。
    let dir = TempDir::new().expect("vec store beyond tempdir");
    let source = dir.path().join("vec_store_beyond.yx");
    let executable = dir.path().join("vec_store_beyond");
    std::fs::write(
        &source,
        concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    xs = [1, 2, 3]\n",
            "    i = 5\n",
            "    xs[i] = 7\n",
            "    assert.assert(true, \"never\")\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write vec store beyond fixture");

    // Act
    build_native_with_options(&source, &executable, false, false)
        .unwrap_or_else(|e| panic!("build vec store beyond: {e:#}"));
    let native = run_native(&executable);
    let vm = Command::new(test_yx_bin())
        .arg("run")
        .arg(&source)
        .output()
        .expect("run VM vec store beyond fixture");

    // Assert
    assert_eq!(
        vm.status.code(),
        Some(1),
        "VM store beyond length must be E6003 with exit 1"
    );
    assert_eq!(
        native.status.code(),
        Some(1),
        "native store beyond length exit must be 1: {}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_diagnostic(&native.stderr, "E6003", &source, 5);
    let text = String::from_utf8_lossy(&native.stderr);
    assert!(
        text.contains("found 5") && text.contains("0..3"),
        "E6003 must name the out-of-range index and the length: {text:?}"
    );
    assert!(
        String::from_utf8_lossy(&vm.stderr).contains("E6003"),
        "VM store beyond length must use E6003 too"
    );
}

#[test]
fn test_native_std_list_push_and_append_match_vm() {
    // Arrange：mono 特化后的 std.list.push / append 体进入 AOT 分析；
    // 值语义由 VM 定义，调用方只保留返回的新列表引用。
    let source = concat!(
        "use std.assert\n",
        "use std.list\n",
        "main: () -> Void = {\n",
        "    xs = [1, 2, 3]\n",
        "    ys = list.push(xs, 4)\n",
        "    assert.assert(list.len(ys) == 4, \"push length\")\n",
        "    assert.assert(list.contains(ys, 3), \"contains\")\n",
        "    zs = list.append(ys, 5)\n",
        "    assert.assert(list.len(zs) == 5, \"append length\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "std_list_push");
}

#[test]
fn test_native_std_list_borrowed_queries_match_vm() {
    // Arrange：len / contains 的 &Vec 参数映射成借用句柄；查询只读，
    // 不改变列表的引用计数。
    let source = concat!(
        "use std.assert\n",
        "use std.list\n",
        "main: () -> Void = {\n",
        "    xs = [10, 20, 30]\n",
        "    assert.assert(list.len(xs) == 3, \"len\")\n",
        "    assert.assert(list.contains(xs, 20), \"contains hit\")\n",
        "    assert.assert(!list.contains(xs, 99), \"contains miss\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "std_list_queries");
}

#[test]
fn test_native_std_list_push_matches_vm() {
    // Arrange：std.list.push/std.list.append 自 lowering 起（b4635bfe0）展开为
    // StringLength+StoreIndex 末尾写入，IR 中不再有协议 Call，AOT 按已支持的
    // 「写 idx == len」通道等价执行——支持集从带位置拒绝改为与 VM 同结果
    // （2026-12-16 用户裁决，取代账本第 16 条原「std.list 库函数拒绝」条款）。
    // 本判据换用 list.append 变体：同一展开通道的第二个公开入口，覆盖命名实参重排后的形态。
    let source = concat!(
        "use std.list\n",
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    xs = [1, 2]\n",
        "    ys = list.append(xs, 3)\n",
        "    assert.assert(ys.length == 3, \"append length\")\n",
        "    assert.assert(ys[2] == 3, \"appended element\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "std_list_append");

    // Assert
    // assert_native_matches_vm 已逐字节比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_vec_nested_container_is_rejected_with_location() {
    // Arrange：嵌套 Vec 元素在分析层带位置拒绝。
    let dir = TempDir::new().expect("nested vec tempdir");
    let source = dir.path().join("nested_vec.yx");
    let executable = dir.path().join("nested_vec");
    std::fs::write(
        &source,
        concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    xs = [[1, 2], [3, 4]]\n",
            "    assert.assert(xs.length == 2, \"nested\")\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write nested vec fixture");

    // Act
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("nested Vec elements must stay outside the support set");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("container slot type must be Int, Bool, Float or String"),
        "rejection must name the element boundary: {detail}"
    );
    assert!(
        detail.contains(&format!("{}:3:5", source.display())),
        "rejection must carry the literal position: {detail}"
    );
    assert!(
        !executable.exists(),
        "rejected build must not write a native artifact"
    );
}

#[test]
fn test_native_vec_closure_env_matches_vm() {
    // Arrange：闭包环境捕获 Vec(Int) 句柄；创建点 retain、环境析构 release，
    // 环境对象与 Vec 对象各回收一次。
    let source = concat!(
        "use std.assert\n",
        "prefix: (p: Vec(Int)) -> (Int) -> Vec(Int) = { p }\n",
        "main: () -> Void = {\n",
        "    f = prefix([1, 2])\n",
        "    xs = f(0)\n",
        "    assert.assert(xs[0] == 1, \"captured vec\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "vec_env");
}

#[test]
fn test_native_vec_global_matches_vm() {
    // Arrange：模块级 Vec 全局是程序生命周期的堆根；初始化写入、函数内
    // 读索引，程序退出时根槽 release 一次。
    let source = concat!(
        "use std.io\n",
        "xs: Vec(Int) = [1, 2, 3]\n",
        "main: () -> Void = {\n",
        "    io.println(xs[1])\n",
        "    io.println(xs.length)\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "vec_global");
}

#[test]
fn test_native_dict_string_key_read_update_insert_matches_vm() {
    // Arrange：Dict(String, Int) 字面量的按键读、已有键更新与缺键新增；
    // 源码面的键只能是字符串字面量（`{ "k": v }` 文法），Int/Bool 键的
    // 正例由下面的合成 IR 判据覆盖。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    mut d = {\"a\": 1, \"b\": 2}\n",
        "    assert.assert(d[\"a\"] == 1, \"literal read\")\n",
        "    assert.assert(d[\"b\"] == 2, \"second key\")\n",
        "    d[\"a\"] = 9\n",
        "    assert.assert(d[\"a\"] == 9, \"update existing key\")\n",
        "    d[\"c\"] = 3\n",
        "    assert.assert(d[\"c\"] == 3, \"insert new key\")\n",
        "    assert.assert(d[\"b\"] == 2, \"untouched key\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "dict_read_update_insert");

    // Assert
    // assert_native_matches_vm 已逐字节比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_dict_bool_float_values_match_vm() {
    // Arrange：Bool 与 Float 值各自的字面量、按键读与更新（Dict 的键/值
    // 各自同型，因此两份字典分开构造）。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    mut flags = {\"b\": true}\n",
        "    mut values = {\"f\": 1.5}\n",
        "    assert.assert(flags[\"b\"], \"bool value\")\n",
        "    assert.assert(values[\"f\"] == 1.5, \"float value\")\n",
        "    values[\"f\"] = 2.5\n",
        "    assert.assert(values[\"f\"] == 2.5, \"updated float value\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "dict_bool_float_values");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_dict_contains_true_and_false_matches_vm() {
    // Arrange：`k in d` 是 Dict 的**键**成员判定——命中 true、未命中 false；
    // 新增键之后立即可见。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    mut d = {\"a\": 1, \"b\": 2}\n",
        "    assert.assert(\"a\" in d, \"key hit\")\n",
        "    assert.assert(!(\"x\" in d), \"key miss\")\n",
        "    d[\"c\"] = 3\n",
        "    assert.assert(\"c\" in d, \"inserted key visible\")\n",
        "    assert.assert(!(\"c\" in {\"a\": 1}), \"membership is per dict\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "dict_contains");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_dict_duplicate_key_last_wins_matches_vm() {
    // Arrange：字面量里的重复键按 VM 的 HashMap::insert 语义 last-wins。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    d = {\"a\": 1, \"a\": 2}\n",
        "    assert.assert(d[\"a\"] == 2, \"last wins\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "dict_duplicate_key");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_dict_missing_key_matches_vm_diagnostic() {
    // Arrange：缺键读必须报 E6008（`key not found: {key}`）且与 VM 同码、
    // 同文件、同行；原生侧另带列位置。
    let dir = TempDir::new().expect("dict missing key tempdir");
    let source = dir.path().join("dict_missing_key.yx");
    let o0_path = dir.path().join("dict_missing_key_o0");
    let o2_path = dir.path().join("dict_missing_key_o2");
    std::fs::write(
        &source,
        concat!(
            "main: () -> Void = {\n",
            "    d = {\"a\": 1}\n",
            "    v = d[\"nope\"]\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write dict missing key fixture");

    // Act
    build_native_with_options(&source, &o0_path, false, false)
        .unwrap_or_else(|e| panic!("build dict missing key O0: {e:#}"));
    build_native_with_options(&source, &o2_path, false, true)
        .unwrap_or_else(|e| panic!("build dict missing key O2: {e:#}"));
    let vm = Command::new(test_yx_bin())
        .arg("run")
        .arg(&source)
        .output()
        .expect("run VM dict missing key fixture");
    let vm_line = diagnostic_line(&vm.stderr, &source);

    // Assert
    assert_eq!(vm.status.code(), Some(1), "VM missing-key exit must be 1");
    assert_diagnostic(&vm.stderr, "E6008", &source, 3);
    for (optimize, path) in [("O0", &o0_path), ("O2", &o2_path)] {
        let native = run_native(path);
        assert_eq!(
            native.status.code(),
            Some(1),
            "native {optimize} missing-key exit must be 1: {}",
            String::from_utf8_lossy(&native.stderr)
        );
        assert_diagnostic(&native.stderr, "E6008", &source, 3);
        assert_eq!(
            diagnostic_line(&native.stderr, &source),
            vm_line,
            "native {optimize} E6008 line must match the VM line ({vm_line:?})"
        );
        let text = String::from_utf8_lossy(&native.stderr);
        assert!(
            text.contains("key not found: nope"),
            "E6008 must name the missing key: {text:?}"
        );
    }
}

#[test]
fn test_native_dict_alias_copy_releases_with_last_reference() {
    // Arrange：字典句柄是共享的堆对象——callee 的形参是同一状态块，按键写
    // 对调用方的句柄可见；引用全部释放之后字典恰好回收一次。
    let source = concat!(
        "use std.assert\n",
        "fill: (m: Dict(String, Int), k: String, v: Int) -> Dict(String, Int) = (m, k, v) => {\n",
        "    m[k] = v\n",
        "    m\n",
        "}\n",
        "main: () -> Void = {\n",
        "    d = {\"a\": 1}\n",
        "    e = fill(d, \"b\", 2)\n",
        "    assert.assert(e[\"b\"] == 2, \"insert through the callee parameter\")\n",
        "    assert.assert(e[\"a\"] == 1, \"first key preserved\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "dict_alias_release");

    // Assert
    // alloc == free、live == 0：别名引用全部释放后字典恰好回收一次。
}

#[test]
fn test_native_dict_string_values_are_released_exactly_once() {
    // Arrange：String 值由字典持有——字面量填充 retain、原地替换先 retain
    // 新值再 release 旧值、字典回收时析构逐条目 release。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    mut d = {\"k\": \"a\" + \"b\", \"j\": \"c\" + \"d\"}\n",
        "    d[\"k\"] = \"e\" + \"f\"\n",
        "    assert.assert(d[\"k\"] == \"ef\", \"replaced value\")\n",
        "    assert.assert(d[\"j\"] == \"cd\", \"second value\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_owned_rc_counts(source, "dict_string_values", 4);

    // Assert
    // alloc == 4（3 个 owned 字符串 + 1 个字典）、free == alloc、live == 0。
}

#[test]
fn test_native_dict_overwrite_from_own_string_value_is_memory_safe() {
    // Arrange: 新字典的值借自 dst 当前持有的旧字典；全部插入完成前不得释放旧槽。
    let source = concat!(
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    mut d = {\"k\": \"a\" + \"b\"}\n",
        "    d = {\"k\": d[\"k\"]}\n",
        "    assert.assert(d[\"k\"] == \"ab\", \"value from overwritten dict\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert: O0/O2 均与 VM 同结果，且旧字典、新字典和字符串的 RC 全部结清。
    assert_native_rc_balanced(source, "dict_overwrite_own_value");
}

#[test]
fn test_native_dict_phi_transfer_releases_exactly_once() {
    // Arrange：两个 if 臂各分配一个 Dict，单用 incoming 把引用直接交给 Phi
    // （S4.2 把 Dict 纳入 S3.5 的转移规则），随最后一个引用回收。
    let source = concat!(
        "use std.assert\n",
        "pick: (flag: Bool) -> Dict(String, Int) = (flag) => {\n",
        "    if flag {\n",
        "        a = {\"a\": 1}\n",
        "        a\n",
        "    } else {\n",
        "        b = {\"b\": 2}\n",
        "        b\n",
        "    }\n",
        "}\n",
        "main: () -> Void = {\n",
        "    d = pick(true)\n",
        "    assert.assert(d[\"a\"] == 1, \"true arm\")\n",
        "    e = pick(false)\n",
        "    assert.assert(e[\"b\"] == 2, \"false arm\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "dict_phi_transfer");

    // Assert
    // alloc == free（每次调用执行一个 if 臂的分配）、live == 0。
}

#[test]
fn test_native_dict_nested_value_is_rejected_with_location() {
    // Arrange：嵌套 Dict（值位置）不在 S4.2 支持集——构建期带位置拒绝、
    // 不产生产物，不静默猜布局。
    let dir = TempDir::new().expect("nested dict tempdir");
    let source = dir.path().join("nested_dict.yx");
    let executable = dir.path().join("nested_dict");
    std::fs::write(
        &source,
        concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    d = {\"a\": {\"b\": 1}}\n",
            "    assert.assert(true, \"nested\")\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write nested dict fixture");

    // Act
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("nested Dict values must stay outside the S4.2 slice");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("Dict value must be Int, Bool, Float or String"),
        "rejection must name the value boundary: {detail}"
    );
    assert!(
        detail.contains(&format!("{}:3:5", source.display())),
        "rejection must carry the literal position: {detail}"
    );
    assert!(
        !executable.exists(),
        "rejected build must not write a native artifact"
    );
}

#[test]
fn test_native_vec_global_write_replaces_root_matches_vm() {
    // Arrange：函数把新的 Vec 写进全局根；旧根在 store 时 release，新根
    // 由程序退出钩子 release。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "mut xs: Vec(Int) = [1, 2, 3]\n",
        "replace: () -> Void = { xs = [7, 8] }\n",
        "main: () -> Void = {\n",
        "    replace()\n",
        "    io.println(xs[0])\n",
        "    assert.assert(xs.length == 2, \"vec global replaced\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "vec_global_write");
}

#[test]
fn test_native_struct_global_write_replaces_root_matches_vm() {
    // Arrange：只读 Struct 是扁平 SSA 值，函数替换全局槽内嵌值（无堆根可释放）。
    let source = concat!(
        "use std.assert\n",
        "Point: Type = { x: Int, y: Int }\n",
        "mut g: Point = Point(1, 2)\n",
        "replace: () -> Void = { g = Point(3, 4) }\n",
        "main: () -> Void = {\n",
        "    replace()\n",
        "    assert.assert(g.x == 3 and g.y == 4, \"struct global replaced\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "struct_global_write");
}

#[test]
fn test_native_dict_global_matches_vm() {
    // Arrange：模块级 Dict 全局是程序生命周期的堆根；函数内按键读取。
    let source = concat!(
        "use std.io\n",
        "d: Dict(String, Int) = {\"a\": 1}\n",
        "main: () -> Void = {\n",
        "    io.println(d[\"a\"])\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "dict_global");
}

#[test]
fn test_native_tuple_closure_env_matches_vm() {
    // Arrange：闭包环境捕获 Tuple(Int, String)；环境析构 release 元组句柄，
    // 元组析构再 release 自己的 String 字段。
    let source = concat!(
        "use std.assert\n",
        "first: (t: (Int, String)) -> (() -> Int) = (t) => () => t[0]\n",
        "main: () -> Void = {\n",
        "    f = first((7, \"x\"))\n",
        "    assert.assert(f() == 7, \"captured tuple\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "tuple_env");
}

#[test]
fn test_native_dict_closure_env_matches_vm() {
    // Arrange：闭包环境捕获 Dict(String, Int)；环境析构 release 字典句柄，
    // 字典析构再逐条目 release 字符串键。
    let source = concat!(
        "use std.assert\n",
        "make: (m: Dict(String, Int)) -> (() -> Int) = (m) => () => m[\"a\"]\n",
        "main: () -> Void = {\n",
        "    d = {\"a\": 7}\n",
        "    f = make(d)\n",
        "    assert.assert(f() == 7, \"captured\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "dict_env");
}

#[test]
fn test_native_std_dict_function_is_rejected_with_location() {
    // Arrange：`std.dict` 的库函数不在 S4.2 支持集——在调用点带位置拒绝，
    // 不静默生成一个与 VM 行为不同的产物。
    let dir = TempDir::new().expect("std dict tempdir");
    let source = dir.path().join("std_dict.yx");
    let executable = dir.path().join("std_dict");
    std::fs::write(
        &source,
        concat!(
            "use std.dict\n",
            "main: () -> Void = {\n",
            "    d = {\"a\": 1}\n",
            "    n = dict.len(&d)\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write std dict fixture");

    // Act
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("std.dict functions must stay outside the AOT support set");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("std.dict.len"),
        "rejection must name the unsupported std function: {detail}"
    );
    assert!(
        detail.contains(&format!("{}:4:", source.display())),
        "rejection must carry the call position: {detail}"
    );
    assert!(
        !executable.exists(),
        "rejected build must not write a native artifact"
    );
}

#[test]
fn test_native_dict_length_field_is_frontend_rejected_like_vm() {
    // Arrange：源码面的 `d.length` 没有生产端——前端按「非结构体字段访问」
    // 报 E1053（VM 与原生构建同一条前端诊断）。`.length` 的条目数口径由
    // 合成 IR 的 StringLength 判据覆盖（见下），L4 不替前端造语法。
    let dir = TempDir::new().expect("dict length tempdir");
    let source = dir.path().join("dict_length.yx");
    let executable = dir.path().join("dict_length");
    std::fs::write(
        &source,
        concat!(
            "main: () -> Void = {\n",
            "    d = {\"a\": 1}\n",
            "    n = d.length\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write dict length fixture");

    // Act
    let vm = Command::new(test_yx_bin())
        .arg("run")
        .arg(&source)
        .output()
        .expect("run VM dict length fixture");
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("the frontend rejects d.length on a Dict");

    // Assert
    let vm_text = String::from_utf8_lossy(&vm.stderr);
    let native_text = format!("{error:#}");
    assert!(
        vm.status.code() == Some(1) && vm_text.contains("E1053"),
        "VM must reject the field access with E1053: {vm_text}"
    );
    assert!(
        native_text.contains("E1053"),
        "native build must surface the same frontend diagnostic: {native_text}"
    );
    assert!(
        !executable.exists(),
        "compile-rejected input must not write a native artifact"
    );
}

#[test]
fn test_native_dict_int_key_ir_module_matches_expected_behavior() {
    // Arrange：源码面的字典键只能是字符串字面量，Int 键的读取/更新/插入、
    // contains 与 `.length`（StringLength）由合成 IR 直接驱动发射层；
    // 断言经 `std.assert.assert` 落在产物退出码上。
    let value = |id: u32| Operand::Value(ValueId(id));
    let function = FunctionIR {
        name: "dict_int".to_string(),
        def: None,
        params: vec![],
        return_type: MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Load {
                        dst: value(0),
                        src: Operand::Const(ConstValue::Int(1)),
                        span: Span::dummy(),
                    },
                    Instruction::Load {
                        dst: value(1),
                        src: Operand::Const(ConstValue::Int(10)),
                        span: Span::dummy(),
                    },
                    Instruction::Load {
                        dst: value(2),
                        src: Operand::Const(ConstValue::Int(2)),
                        span: Span::dummy(),
                    },
                    Instruction::Load {
                        dst: value(3),
                        src: Operand::Const(ConstValue::Int(20)),
                        span: Span::dummy(),
                    },
                    Instruction::NewDict {
                        dst: value(4),
                        keys: vec![value(0), value(2)],
                        values: vec![value(1), value(3)],
                        span: Span::dummy(),
                    },
                    Instruction::StoreIndex {
                        dst: value(4),
                        index: value(0),
                        src: Operand::Const(ConstValue::Int(11)),
                        span: Span::dummy(),
                    },
                    Instruction::LoadIndex {
                        dst: value(5),
                        src: value(4),
                        index: value(2),
                        span: Span::dummy(),
                    },
                    Instruction::LoadIndex {
                        dst: value(12),
                        src: value(4),
                        index: value(0),
                        span: Span::dummy(),
                    },
                    Instruction::StringLength {
                        dst: value(6),
                        src: value(4),
                        span: Span::dummy(),
                    },
                    Instruction::Contains {
                        dst: value(7),
                        elem: value(2),
                        container: value(4),
                        span: Span::dummy(),
                    },
                    Instruction::Eq {
                        dst: value(8),
                        lhs: value(5),
                        rhs: Operand::Const(ConstValue::Int(20)),
                        span: Span::dummy(),
                    },
                    Instruction::Eq {
                        dst: value(9),
                        lhs: value(6),
                        rhs: Operand::Const(ConstValue::Int(2)),
                        span: Span::dummy(),
                    },
                    Instruction::Eq {
                        dst: value(13),
                        lhs: value(12),
                        rhs: Operand::Const(ConstValue::Int(11)),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![value(7)],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![value(8)],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![value(9)],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![value(13)],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Contains {
                        dst: value(10),
                        elem: Operand::Const(ConstValue::Int(99)),
                        container: value(4),
                        span: Span::dummy(),
                    },
                    Instruction::Not {
                        dst: value(11),
                        src: value(10),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![value(11)],
                        def: None,
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: value(4),
                        span: Span::dummy(),
                    },
                    Instruction::Ret {
                        value: None,
                        span: Span::dummy(),
                    },
                ],
                successors: vec![],
            }],
            entry: 0,
            locals: vec![],
            values: vec![
                ir_int_value_info(0),
                ir_int_value_info(0),
                ir_int_value_info(0),
                ir_int_value_info(0),
                dict_ir_value_info(MonoType::Int(64), MonoType::Int(64), 0),
                ir_int_value_info(0),
                ir_int_value_info(0),
                ir_bool_value_info(0),
                ir_bool_value_info(0),
                ir_bool_value_info(0),
                ir_bool_value_info(0),
                ir_bool_value_info(0),
                ir_int_value_info(0),
                ir_bool_value_info(0),
            ],
            value_slots: vec![],
        },
    };
    let module = module_with_entry(function);

    // Act
    assert_synthetic_module_releases(&module, "dict_int_keys", 1);

    // Assert
    // 退出码 0 即全部 assert 通过；alloc == free == 1（只有字典对象）。
}
