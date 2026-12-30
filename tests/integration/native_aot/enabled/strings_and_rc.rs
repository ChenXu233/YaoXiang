//! 字符串所有权、比较、拼接与引用计数测试（自 native_aot.rs 拆分）

use super::*;

#[test]
fn test_native_curry_env_local_slot_is_released_exactly_once() {
    // Arrange：curry 值落具名局部槽，槽在出口块最后一次使用之后由
    // `Drop(Local)` 释放（S3.3 第一片）；两次调用必须都读到各自的环境值。
    let source = concat!(
        "use std.assert\n",
        "add: (a: Int) -> (b: Int) -> Int = { a + b }\n",
        "main: () -> Void = {\n",
        "    add5 = add(5)\n",
        "    assert.assert(add5(1) == 6, \"first use of a local curry binding\")\n",
        "    assert.assert(add5(2) == 7, \"second use keeps the environment alive\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    let traces = native_owned_rc_traces(source, "curry_env_local_release");

    // Assert
    for (index, (alloc, free, live)) in traces.into_iter().enumerate() {
        let optimize = ["O0", "O2"][index];
        assert_eq!(
            alloc, 1,
            "the local curry binding allocates exactly one environment ({optimize})"
        );
        assert_eq!(
            free, 1,
            "the env is released exactly once at the exit-block Drop(Local) ({optimize}): \
             alloc={alloc} free={free} live={live}"
        );
        assert_eq!(
            live, 0,
            "no environment may stay live after the program ends ({optimize})"
        );
    }
}

#[test]
fn test_native_rc_trace_is_silent_without_env_var() {
    // Arrange：`YX_RC_TRACE` 未置位时必须零输出（测试诊断不是对外的 stderr
    // 契约）；置位时同一产物在 stderr 打一行计数。
    let source = concat!(
        "use std.assert\n",
        "add: (a: Int) -> (b: Int) -> Int = { a + b }\n",
        "main: () -> Void = {\n",
        "    assert.assert(add(10)(10) == 20, \"rc trace silence\")\n",
        "}\n",
        "main()\n",
    );
    let (_dir, _source, executable) = build(source, "rc_trace_silence", false);

    // Act
    let quiet = run_native(&executable);
    let traced = run_native_with_rc_trace(&executable);

    // Assert
    assert!(
        quiet.status.success(),
        "quiet native run failed: {}",
        String::from_utf8_lossy(&quiet.stderr)
    );
    assert!(
        !String::from_utf8_lossy(&quiet.stderr).contains("yx-rc:"),
        "RC trace must stay silent unless YX_RC_TRACE is set: {}",
        String::from_utf8_lossy(&quiet.stderr)
    );
    assert!(
        String::from_utf8_lossy(&traced.stderr).contains("yx-rc: alloc="),
        "traced run must report the allocation/free counters: {}",
        String::from_utf8_lossy(&traced.stderr)
    );
}

#[test]
fn test_native_curry_function_env_is_rejected() {
    // Arrange：curry 第一层形参是函数值——env 字段落在本片支持集
    // （Int/Bool/Float/String）之外，必须带位置拒绝，不静默当 Void。
    let dir = TempDir::new().expect("curry fn env tempdir");
    let source = dir.path().join("curry_fn_env.yx");
    let executable = dir.path().join("curry_fn_env");
    std::fs::write(
        &source,
        concat!(
            "use std.assert\n",
            "apply: (h: (Int) -> Int) -> (x: Int) -> Int = { h(x) }\n",
            "main: () -> Void = {\n",
            "    assert.assert(apply((v) => v + 1)(2) == 3, \"function-valued env\")\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write curry fn env fixture");

    // Act
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("a function-valued curry environment must be rejected");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("closure environment boundary covers"),
        "rejection must name the environment type boundary: {detail}"
    );
    assert!(
        detail.contains(&format!("{}:", source.display())),
        "rejection must carry the creation-site position: {detail}"
    );
    assert!(
        !executable.exists(),
        "rejected build must not write a native artifact"
    );
}

#[test]
fn test_native_expression_lambda_load_upvalue_matches_vm() {
    // Arrange：表达式位置的 lambda 在**创建点**把外层值固化进 env（#254 已交付
    // 机制，与「嵌套函数体隐式捕获外层帧」的 E1001 判定不是同一条规则）；闭包体
    // 的 `LoadUpvalue` 按创建点给出的 env 布局取字段，与 curry 共用同一套隐藏
    // env ABI。`capture_int(9)` 的 env[0] 必须是 9（不是 0/未初始化）。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "capture_int: (base: Int) -> Int = ((n: Int) => n + base)(1)\n",
        "main: () -> Void = {\n",
        "    assert.assert(capture_int(41) == 42, \"expression lambda captures an Int parameter\")\n",
        "    io.println(capture_int(9))\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "closure_load_upvalue");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout（末行 10）。
}

#[test]
fn test_native_embedded_nul_stdout_matches_vm() {
    // Arrange：字符串常量含**内嵌 NUL 字节**——`String` 是 `{ptr,len}` 借用视图，长度是
    // 真实字节数，输出按显式长度落字节（不追加 NUL、不以 NUL 为界）。
    // 注：含 NUL 的形态三种写法都可达——源码里的裸 NUL 字节，以及 `\\0` / `\\u{0}`
    // 两种转义拼写（前端 `decode_escape` 的 `0` 臂与 `u{...}` 解码都会解成真实 NUL
    // 字节并进入 IR），三种写法的字节由同一条 `{ptr,len}` 物化路径承载；这里用裸字节
    // 钉端到端契约（VM 与 AOT 输出同为 `61 00 62 0a`）。
    let source = concat!(
        "use std.io\n",
        "main: () -> Void = {\n",
        "    io.println(\"a\u{0}b\")\n",
        "    io.print(\"x\u{0}y\")\n",
        "    io.println(\"\")\n",
        "    io.println(\"\u{0}\")\n",
        "    io.println(\"h\\u{00e9}\u{0}z\\u{4e16}\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "embedded_nul_stdout");

    // Assert
    // assert_native_matches_vm 已逐字节比对 VM 与 O0/O2 的 stdout：VM 侧 a<NUL>b 是
    // `61 00 62 0a`；常量若在 NUL 处截断会只剩 `61`，输出按 NUL 为界则整段消失。
}

#[test]
fn test_native_embedded_nul_comparison_matches_vm() {
    // Arrange：含内嵌 NUL 的串参与判等与长度——比较按显式长度的内容，不看 NUL。
    let source = concat!(
        "use std.string\n",
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    assert.assert(\"a\u{0}b\" != \"a\u{0}c\", \"differ after NUL\")\n",
        "    assert.assert(\"a\u{0}b\" == \"a\u{0}b\", \"equal with NUL\")\n",
        "    assert.assert(\"a\u{0}b\" != \"a\u{0}b\u{0}\", \"length matters\")\n",
        "    assert.assert(string.len(\"a\u{0}b\") == 3, \"NUL is one code point\")\n",
        "    assert.assert(\"\u{0}\" != \"\", \"NUL string is not empty\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "embedded_nul_compare");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_println_stdout_matches_vm() {
    // Arrange：println 的 Int/Bool/String（含 UTF-8）显示、print 无换行、多次拼接。
    // 判据是 stdout 逐字节相等（assert_native_matches_vm 比对 VM 与 O0/O2）。
    let source = concat!(
        "use std.io\n",
        "main: () -> Void = {\n",
        "    io.println(42)\n",
        "    io.println(true)\n",
        "    io.println(\"h\u{00e9}llo \u{4e16}\u{754c}\")\n",
        "    io.print(\"a\")\n",
        "    io.print(\"b\")\n",
        "    io.println(\"\")\n",
        "    io.print(-7)\n",
        "    io.println(\"\")\n",
        "    io.println(false)\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "stdout_println");

    // Assert
    // assert_native_matches_vm 已逐字节比对 VM 与 O0/O2 的 stdout 与退出码。
}

#[test]
fn test_native_multi_argument_print_matches_vm() {
    // Arrange: 多参数按 VM 的单个空格拼接；println 只在最后一个参数后换行，
    // print 不加换行，后续输出直接接上。
    let source = concat!(
        "use std.io\n",
        "main: () -> Void = {\n",
        "    io.print(\"a\", 1, true, \"\u{00e9}\")\n",
        "    io.println(\"x\", false, 2)\n",
        "    io.println(\"done\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "multi_print");
}

#[test]
fn test_native_fs_path_ops_match_vm() {
    // Arrange: path_join 的绝对/相对/空基准与尾斜杠，basename/dirname/
    // extension 的常规与 dotfile 边界。分隔符按平台（规格 §std.fs）：Windows
    // 的 path_join 产反斜杠，其余输入在两种平台同结果。
    let join_basic = if cfg!(windows) { "/tmp\\\\x" } else { "/tmp/x" };
    let source = concat!(
        "use std.assert\n",
        "use std.fs\n",
        "main: () -> Void = {\n",
        "    assert.assert(fs.path_join(\"/tmp\", \"x\") == \"JOIN_BASIC\", \"join basic\")\n",
        "    assert.assert(fs.path_join(\"/tmp/\", \"x\") == \"/tmp/x\", \"join trailing slash\")\n",
        "    assert.assert(fs.path_join(\"/tmp\", \"/abs\") == \"/abs\", \"join absolute\")\n",
        "    assert.assert(fs.path_join(\"\", \"x\") == \"x\", \"join empty base\")\n",
        "    assert.assert(fs.path_basename(\"/a/b.txt\") == \"b.txt\", \"basename\")\n",
        "    assert.assert(fs.path_basename(\"/a/b/\") == \"b\", \"basename trailing\")\n",
        "    assert.assert(fs.path_dirname(\"/a/b.txt\") == \"/a\", \"dirname\")\n",
        "    assert.assert(fs.path_dirname(\"b\") == \"\", \"dirname bare\")\n",
        "    assert.assert(fs.path_extension(\"a.tar.gz\") == \"gz\", \"extension\")\n",
        "    assert.assert(fs.path_extension(\".gitignore\") == \"\", \"extension dotfile\")\n",
        "}\n",
        "main()\n",
    )
    .replace("JOIN_BASIC", join_basic);

    // Act / Assert
    assert_native_matches_vm(&source, "fs_path_ops");
}

#[test]
fn test_native_fs_dir_and_entry_ops_match_vm() {
    // Arrange: mkdir_all 建三层目录后逐层 rmdir；再 mkdir + write/copy/rename/
    // remove 一个普通文件，最后清空目录。每次运行都从干净路径开始。
    let dir = TempDir::new().expect("fs ops tempdir");
    let root = dir.path().join("fs-ops");
    let nested = root.join("a").join("b");
    let file1 = root.join("one.txt");
    let file2 = root.join("two.txt");
    let file3 = root.join("three.txt");
    let escape = |path: &std::path::Path| {
        path.display()
            .to_string()
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
    };
    let source = format!(
        "use std.assert\n\
         use std.fs\n\
         main: () -> Void = {{\n\
             assert.assert(fs.mkdir_all(\"{nested}\"), \"mkdir_all\")\n\
             assert.assert(fs.is_dir(\"{nested}\"), \"nested is_dir\")\n\
             assert.assert(fs.rmdir(\"{nested}\"), \"rmdir b\")\n\
             assert.assert(fs.rmdir(\"{root}/a\"), \"rmdir a\")\n\
             assert.assert(fs.rmdir(\"{root}\"), \"rmdir root\")\n\
             assert.assert(fs.mkdir(\"{root}\"), \"mkdir\")\n\
             assert.assert(fs.write_file(\"{file1}\", \"payload\"), \"write\")\n\
             assert.assert(fs.copy(\"{file1}\", \"{file2}\"), \"copy\")\n\
             assert.assert(fs.rename(\"{file2}\", \"{file3}\"), \"rename\")\n\
             assert.assert(fs.read_file(\"{file3}\") == \"payload\", \"read copied\")\n\
             assert.assert(fs.remove(\"{file1}\"), \"remove one\")\n\
             assert.assert(fs.remove(\"{file3}\"), \"remove three\")\n\
             assert.assert(fs.rmdir(\"{root}\"), \"rmdir clean\")\n\
         }}\n\
         main()\n",
        nested = escape(&nested),
        root = escape(&root),
        file1 = escape(&file1),
        file2 = escape(&file2),
        file3 = escape(&file3),
    );

    // Act / Assert
    assert_native_matches_vm(&source, "fs_dir_ops");
}

#[test]
fn test_native_fs_read_dir_matches_vm() {
    // Arrange: 目录内放两个文件，read_dir 返回按名称排序的 Vec(String)；
    // 结果元素与容器都必须在作用域出口释放。
    let dir = TempDir::new().expect("fs read_dir tempdir");
    let root = dir.path().join("entries");
    let literal = |path: &std::path::Path| {
        path.display()
            .to_string()
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
    };
    let source = format!(
        "use std.assert\n\
         use std.fs\n\
         main: () -> Void = {{\n\
             assert.assert(fs.mkdir(\"{root}\"), \"mkdir\")\n\
             assert.assert(fs.write_file(fs.path_join(\"{root}\", \"b.txt\"), \"\"), \"write b\")\n\
             assert.assert(fs.write_file(fs.path_join(\"{root}\", \"a.txt\"), \"\"), \"write a\")\n\
             entries = fs.read_dir(\"{root}\")\n\
             assert.assert(entries.length == 2, \"length\")\n\
             assert.assert(entries[0] == \"a.txt\", \"first sorted\")\n\
             assert.assert(entries[1] == \"b.txt\", \"second sorted\")\n\
             assert.assert(fs.remove(fs.path_join(\"{root}\", \"a.txt\")), \"remove a\")\n\
             assert.assert(fs.remove(fs.path_join(\"{root}\", \"b.txt\")), \"remove b\")\n\
             assert.assert(fs.rmdir(\"{root}\"), \"rmdir\")\n\
         }}\n\
         main()\n",
        root = literal(&root),
    );

    // Act / Assert
    assert_native_rc_balanced(&source, "fs_read_dir");
}

#[test]
fn test_native_fs_walk_matches_vm() {
    // Arrange: 目录树 root/a.txt + root/sub/b.txt；walk 先推目录项自身，
    // 再深度优先进入子目录，层内按名称排序。
    let dir = TempDir::new().expect("fs walk tempdir");
    let root = dir.path().join("tree");
    let literal = |path: &std::path::Path| {
        path.display()
            .to_string()
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
    };
    let source = format!(
        "use std.assert\n\
         use std.fs\n\
         main: () -> Void = {{\n\
             assert.assert(fs.mkdir(\"{root}\"), \"mkdir root\")\n\
             sub = fs.path_join(\"{root}\", \"sub\")\n\
             assert.assert(fs.mkdir(sub), \"mkdir sub\")\n\
             a = fs.path_join(\"{root}\", \"a.txt\")\n\
             b = fs.path_join(sub, \"b.txt\")\n\
             assert.assert(fs.write_file(a, \"\"), \"write a\")\n\
             assert.assert(fs.write_file(b, \"\"), \"write b\")\n\
             entries = fs.walk(\"{root}\")\n\
             assert.assert(entries.length == 3, \"length\")\n\
             assert.assert(entries[0] == a, \"file first\")\n\
             assert.assert(entries[1] == sub, \"dir second\")\n\
             assert.assert(entries[2] == b, \"nested file third\")\n\
             assert.assert(fs.remove(a), \"remove a\")\n\
             assert.assert(fs.remove(b), \"remove b\")\n\
             assert.assert(fs.rmdir(sub), \"rmdir sub\")\n\
             assert.assert(fs.rmdir(\"{root}\"), \"rmdir root\")\n\
         }}\n\
         main()\n",
        root = literal(&root),
    );

    // Act / Assert
    assert_native_rc_balanced(&source, "fs_walk");
}

#[test]
fn test_native_std_list_container_ops_match_vm() {
    // Arrange: concat/slice/reverse 都是泛型 std 函数，局部 Vec 的类型事实
    // 由声明注解带进 IR，并在单态化时替换为 Vec(Int)。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "use std.list\n",
        "main: () -> Void = {\n",
        "    xs = [1, 2, 3]\n",
        "    ys = [4, 5]\n",
        "    joined = list.concat(xs, ys)\n",
        "    assert.assert(joined.length == 5, \"concat length\")\n",
        "    assert.assert(joined[0] == 1, \"concat first\")\n",
        "    assert.assert(joined[4] == 5, \"concat last\")\n",
        "    part = list.slice(xs, 1, 3)\n",
        "    assert.assert(part.length == 2, \"slice length\")\n",
        "    assert.assert(part[0] == 2, \"slice first\")\n",
        "    assert.assert(part[1] == 3, \"slice last\")\n",
        "    reversed = list.reverse(xs)\n",
        "    assert.assert(list.first(xs) == 1, \"first\")\n",
        "    assert.assert(reversed.length == 3, \"reverse length\")\n",
        "    assert.assert(reversed[0] == 3, \"reverse first\")\n",
        "    assert.assert(reversed[2] == 1, \"reverse last\")\n",
        "    io.println(joined.length)\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "std_list_container_ops");
}

#[test]
fn test_native_std_list_higher_order_match_vm() {
    // Arrange: get 与 map/filter/reduce 都通过泛型 std 函数特化执行；
    // 闭包无捕获，Vec 与闭包环境都必须在出口释放。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "use std.list\n",
        "main: () -> Void = {\n",
        "    xs = [1, 2, 3]\n",
        "    assert.assert(list.get(xs, 1) == 2, \"get\")\n",
        "    doubled = list.map(xs, x => x * 2)\n",
        "    assert.assert(doubled.length == 3, \"map length\")\n",
        "    assert.assert(doubled[0] == 2, \"map first\")\n",
        "    assert.assert(doubled[2] == 6, \"map last\")\n",
        "    evens = list.filter(xs, x => x % 2 == 0)\n",
        "    assert.assert(evens.length == 1, \"filter length\")\n",
        "    assert.assert(evens[0] == 2, \"filter first\")\n",
        "    assert.assert(list.last(xs) == 3, \"last\")\n",
        "    total = list.reduce(xs, (acc, x) => acc + x, 0)\n",
        "    assert.assert(total == 6, \"reduce\")\n",
        "    scaled = list.reduce(xs, (acc, x) => acc + x * 2, 0)\n",
        "    assert.assert(scaled == 12, \"reduce twice\")\n",
        "    io.println(total)\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "std_list_higher_order");
}

#[test]
fn test_native_std_list_string_higher_order_match_vm() {
    // Arrange: String 元素的 concat/map/filter；每个中间列表与元素都是
    // 独立 owned 字符串，作用域出口必须全部释放。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "use std.list\n",
        "main: () -> Void = {\n",
        "    xs = [\"a\", \"b\"]\n",
        "    ys = [\"c\"]\n",
        "    joined = list.concat(xs, ys)\n",
        "    assert.assert(joined.length == 3, \"concat length\")\n",
        "    upper = list.map(xs, s => s + \"!\")\n",
        "    assert.assert(upper[0] == \"a!\", \"map string\")\n",
        "    kept = list.filter(xs, s => s == \"b\")\n",
        "    assert.assert(kept[0] == \"b\", \"filter string\")\n",
        "    io.println(upper[1])\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "std_list_string_higher_order");
}

#[test]
fn test_native_std_list_string_reduce_releases_reassigned_accumulator() {
    // Arrange：String 元素的 reduce 循环每轮把新返回值赋回 acc。旧累加器
    // 在覆写时释放；返回终值由调用方的局部槽回收，不再泄漏每轮中间串。
    let source = concat!(
        "use std.assert\n",
        "use std.io\n",
        "use std.list\n",
        "main: () -> Void = {\n",
        "    xs = [\"a\", \"b\", \"c\"]\n",
        "    joined = list.reduce(xs, (acc, s) => acc + s, \"\")\n",
        "    assert.assert(joined == \"abc\", \"string reduce\")\n",
        "    io.println(joined)\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_rc_balanced(source, "std_list_string_reduce");

    // Assert
    // alloc == free == 4、live == 0：三个拼接结果与 Vec 各恰好回收一次。
}

#[test]
fn test_native_convert_to_string_scalars_match_vm() {
    // Arrange: Int/Bool/String 三个标量分支分别格式化后输出；
    // 结果都是新建 owned 字符串，作用域出口必须全部释放。
    let source = concat!(
        "use std.convert\n",
        "use std.io\n",
        "main: () -> Void = {\n",
        "    io.println(convert.to_string(42))\n",
        "    io.println(convert.to_string(true))\n",
        "    io.println(convert.to_string(false))\n",
        "    io.println(convert.to_string(\"hello\"))\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "convert_to_string");
}

#[test]
fn test_native_fs_temp_apis_match_vm() {
    // Arrange: 依次取系统临时目录、创建临时目录与临时文件，验证存在性后清理；
    // 路径本身不比较（随机后缀不同），只比较 VM/O0/O2 的断言结果与 RC。
    let source = concat!(
        "use std.assert\n",
        "use std.fs\n",
        "main: () -> Void = {\n",
        "    assert.assert(fs.is_dir(fs.temp_dir()), \"temp_dir is dir\")\n",
        "    dir = fs.mkdtemp(\"yx-aot-temp-\")\n",
        "    assert.assert(fs.is_dir(dir), \"mkdtemp is dir\")\n",
        "    file = fs.tmpfile(\"yx-aot-temp-\")\n",
        "    assert.assert(fs.is_file(file), \"tmpfile is file\")\n",
        "    assert.assert(fs.remove(file), \"remove tmpfile\")\n",
        "    assert.assert(fs.rmdir(dir), \"rmdir mkdtemp\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "fs_temp_apis");
}

#[test]
fn test_native_fs_file_io_matches_vm() {
    // Arrange: 同一临时文件上依次 write/append/read，再查 exists/is_file/is_dir；
    // VM 与原生 O0/O2 每次都会覆盖写，不会跨运行累积。
    let dir = TempDir::new().expect("fs io tempdir");
    let path = dir.path().join("data.txt");
    let literal = path
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let source = format!(
        "use std.assert\n\
         use std.fs\n\
         use std.io\n\
         main: () -> Void = {{\n\
             assert.assert(fs.write_file(\"{literal}\", \"hello\"), \"write\")\n\
             assert.assert(fs.append_file(\"{literal}\", \" world\"), \"append\")\n\
             assert.assert(fs.read_file(\"{literal}\") == \"hello world\", \"read\")\n\
             assert.assert(fs.exists(\"{literal}\"), \"exists\")\n\
             assert.assert(fs.is_file(\"{literal}\"), \"is_file\")\n\
             assert.assert(!fs.is_dir(\"{literal}\"), \"is_dir\")\n\
             io.println(fs.read_file(\"{literal}\"))\n\
         }}\n\
         main()\n"
    );

    // Act / Assert
    assert_native_matches_vm(&source, "fs_file_io");
}

#[test]
fn test_native_read_line_matches_vm() {
    // Arrange: 三行输入覆盖普通行、CRLF 行与 EOF 空行；结果逐行输出，
    // 同时断言 read_line 的 owned 字符串 alloc == free。
    let source = concat!(
        "use std.io\n",
        "main: () -> Void = {\n",
        "    io.println(io.read_line())\n",
        "    io.println(io.read_line())\n",
        "    io.println(io.read_line())\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm_with_stdin(source, "read_line", b"hello\nworld\r\n");
}

#[test]
fn test_native_math_clamp_matches_vm() {
    // Arrange: clamp 的 in-range/below/above 三条路径；min > max 的诊断
    // 由运行时 E6007 入口负责，本判据只覆盖成功语义。
    let source = concat!(
        "use std.assert\n",
        "use std.math\n",
        "main: () -> Void = {\n",
        "    assert.assert(math.clamp(5, 1, 10) == 5, \"inside\")\n",
        "    assert.assert(math.clamp(-1, 0, 10) == 0, \"below\")\n",
        "    assert.assert(math.clamp(20, 0, 10) == 10, \"above\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "math_clamp");
}

#[test]
fn test_native_math_scalar_builtins_match_vm() {
    // Arrange: std.math 的整数 abs/max/min 与浮点 fabs/fmax/fmin/sqrt/
    // floor/ceil/round 直接转 libm；NaN/符号零不计入本判据。
    let source = concat!(
        "use std.assert\n",
        "use std.math\n",
        "main: () -> Void = {\n",
        "    assert.assert(math.abs(-5) == 5, \"abs\")\n",
        "    assert.assert(math.max(2, 7) == 7, \"max\")\n",
        "    assert.assert(math.min(2, 7) == 2, \"min\")\n",
        "    assert.assert(math.fabs(-1.5) == 1.5, \"fabs\")\n",
        "    assert.assert(math.fmax(1.0, 2.0) == 2.0, \"fmax\")\n",
        "    assert.assert(math.fmin(1.0, 2.0) == 1.0, \"fmin\")\n",
        "    assert.assert(math.sqrt(9.0) == 3.0, \"sqrt\")\n",
        "    assert.assert(math.floor(1.7) == 1.0, \"floor\")\n",
        "    assert.assert(math.ceil(1.2) == 2.0, \"ceil\")\n",
        "    assert.assert(math.round(2.5) == 3.0, \"round\")\n",
        "    assert.assert(math.round(-2.5) == -3.0, \"round negative\")\n",
        "    assert.assert(math.pow(2.0, 3.0) == 8.0, \"pow\")\n",
        "    assert.assert(math.sin(0.0) == 0.0, \"sin\")\n",
        "    assert.assert(math.cos(0.0) == 1.0, \"cos\")\n",
        "    assert.assert(math.tan(0.0) == 0.0, \"tan\")\n",
        "    assert.assert(math.PI == 3.141592653589793, \"PI\")\n",
        "    assert.assert(math.E == 2.718281828459045, \"E\")\n",
        "    assert.assert(math.TAU == 6.283185307179586, \"TAU\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "math_scalars");
}

#[test]
fn test_native_string_len_matches_vm() {
    // Arrange：`std.string.len` 是码点数口径（#385 D1/D2），不是 UTF-8 字节数；
    // 结果要能参与比较与断言的整型运算。
    let source = concat!(
        "use std.string\n",
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    assert.assert(string.len(\"\") == 0, \"empty string\")\n",
        "    assert.assert(string.len(\"abc\") == 3, \"ascii\")\n",
        "    assert.assert(string.len(\"h\u{00e9}llo\") == 5, \"five code points, six bytes\")\n",
        "    assert.assert(string.len(\"\u{4e16}\u{754c}\") == 2, \"two code points\")\n",
        "    assert.assert(string.len(\"abcd\") - string.len(\"ab\") == 2, \"arithmetic\")\n",
        "    assert.assert(string.len(\"ab\") < string.len(\"abc\"), \"ordering\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "string_len");

    // Assert
    // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
}

#[test]
fn test_native_string_predicates_match_vm() {
    // Arrange: contains/starts_with/ends_with/is_empty 按显式字节长度比较；
    // 空 needle/prefix/suffix 恒真，UTF-8 多字节子串按字节匹配。
    let source = concat!(
        "use std.string\n",
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    assert.assert(string.contains(\"abc\", \"bc\"), \"contains suffix\")\n",
        "    assert.assert(string.contains(\"abc\", \"\"), \"empty needle\")\n",
        "    assert.assert(!string.contains(\"abc\", \"z\"), \"missing needle\")\n",
        "    assert.assert(string.contains(\"h\u{00e9}llo\", \"\u{00e9}\"), \"utf8 needle\")\n",
        "    assert.assert(string.starts_with(\"abc\", \"ab\"), \"prefix\")\n",
        "    assert.assert(string.starts_with(\"abc\", \"\"), \"empty prefix\")\n",
        "    assert.assert(!string.starts_with(\"abc\", \"b\"), \"wrong prefix\")\n",
        "    assert.assert(string.ends_with(\"abc\", \"bc\"), \"suffix\")\n",
        "    assert.assert(string.ends_with(\"abc\", \"\"), \"empty suffix\")\n",
        "    assert.assert(!string.ends_with(\"abc\", \"b\"), \"wrong suffix\")\n",
        "    assert.assert(string.is_empty(\"\"), \"empty string\")\n",
        "    assert.assert(!string.is_empty(\"a\"), \"non-empty string\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_matches_vm(source, "string_predicates");
}

#[test]
fn test_native_string_predicates_owned_match_vm() {
    // Arrange: owned 拼接结果作为谓词参数；谓词只读，不改变字符串引用计数。
    let source = concat!(
        "use std.string\n",
        "use std.assert\n",
        "main: () -> Void = {\n",
        "    s = \"a\" + \"b\" + \"c\"\n",
        "    assert.assert(string.contains(s, \"bc\"), \"owned contains\")\n",
        "    assert.assert(string.starts_with(s, \"ab\"), \"owned prefix\")\n",
        "    assert.assert(string.ends_with(s, \"bc\"), \"owned suffix\")\n",
        "    assert.assert(!string.is_empty(s), \"owned non-empty\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "string_predicates_owned");
}

#[test]
fn test_native_string_query_builtins_match_vm() {
    // Arrange: concat 新建 owned 字符串；index_of 返回码点下标（不是字节偏移）；
    // char_code 返回第 i 个码点，越界为 -1。
    let source = concat!(
        "use std.assert\n",
        "use std.string\n",
        "main: () -> Void = {\n",
        "    s = string.concat(\"ab\", \"cd\")\n",
        "    assert.assert(s == \"abcd\", \"concat\")\n",
        "    assert.assert(string.concat(\"\", \"\") == \"\", \"empty concat\")\n",
        "    assert.assert(string.index_of(\"a\u{00e9}bc\", \"bc\") == 2, \"index_of utf8\")\n",
        "    assert.assert(string.index_of(\"abc\", \"\") == 0, \"empty needle\")\n",
        "    assert.assert(string.index_of(\"abc\", \"z\") == -1, \"missing\")\n",
        "    assert.assert(string.char_code(\"a\u{00e9}\", 0) == 97, \"ascii code\")\n",
        "    assert.assert(string.char_code(\"a\u{00e9}\", 1) == 233, \"utf8 code\")\n",
        "    assert.assert(string.char_code(\"a\", 1) == -1, \"out of range\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "string_query");
}

#[test]
fn test_native_string_repeat_and_substring_match_vm() {
    // Arrange: repeat 按字节重复；substring 的端点是码点下标并按 VM 语义
    // clamp（负 start 空、负 end 取总数、start > end 空）。
    let source = concat!(
        "use std.assert\n",
        "use std.string\n",
        "main: () -> Void = {\n",
        "    assert.assert(string.repeat(\"ab\", 3) == \"ababab\", \"repeat\")\n",
        "    assert.assert(string.repeat(\"\", 5) == \"\", \"repeat empty\")\n",
        "    assert.assert(string.repeat(\"x\", 0) == \"\", \"repeat zero\")\n",
        "    assert.assert(string.substring(\"a\u{00e9}bc\", 1, 3) == \"\u{00e9}b\", \"substring utf8\")\n",
        "    assert.assert(string.substring(\"abc\", -1, 2) == \"\", \"negative start\")\n",
        "    assert.assert(string.substring(\"abc\", 1, -1) == \"bc\", \"negative end\")\n",
        "    assert.assert(string.substring(\"abc\", 2, 1) == \"\", \"start after end\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "string_repeat_substring");
}

#[test]
fn test_native_string_split_and_chars_match_vm() {
    // Arrange: split 返回 Vec(String)，空段保留；chars 按码点切成单字符
    // 字符串，UTF-8 多字节字符占一个元素。
    let source = concat!(
        "use std.assert\n",
        "use std.string\n",
        "main: () -> Void = {\n",
        "    parts = string.split(\"a,b,c\", \",\")\n",
        "    assert.assert(parts.length == 3, \"split length\")\n",
        "    assert.assert(parts[0] == \"a\", \"split first\")\n",
        "    assert.assert(parts[2] == \"c\", \"split last\")\n",
        "    empty = string.split(\"a,,b\", \",\")\n",
        "    assert.assert(empty.length == 3, \"split empty segment length\")\n",
        "    assert.assert(empty[1] == \"\", \"split empty segment\")\n",
        "    chars = string.chars(\"a\u{00e9}\")\n",
        "    assert.assert(chars.length == 2, \"chars length\")\n",
        "    assert.assert(chars[0] == \"a\", \"chars ascii\")\n",
        "    assert.assert(chars[1] == \"\u{00e9}\", \"chars utf8\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "string_split_chars");
}

#[test]
fn test_native_string_replace_matches_vm() {
    // Arrange: replace 是全部不重叠出现；old 为空返回 s 的新 owned 副本，
    // 未命中、删除替换与 UTF-8 都走同一路径。
    let source = concat!(
        "use std.assert\n",
        "use std.string\n",
        "main: () -> Void = {\n",
        "    assert.assert(string.replace(\"a,b,a\", \",\", \"-\") == \"a-b-a\", \"replace all\")\n",
        "    assert.assert(string.replace(\"abc\", \"\", \"x\") == \"abc\", \"empty old\")\n",
        "    assert.assert(string.replace(\"abc\", \"z\", \"y\") == \"abc\", \"missing\")\n",
        "    assert.assert(string.replace(\"aaa\", \"aa\", \"b\") == \"ba\", \"non-overlapping\")\n",
        "    assert.assert(string.replace(\"abc\", \"b\", \"\") == \"ac\", \"delete\")\n",
        "    assert.assert(string.replace(\"a\u{00e9}b\", \"\u{00e9}\", \"X\") == \"aXb\", \"utf8\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "string_replace");
}

#[test]
fn test_native_string_trim_matches_vm() {
    // Arrange: trim 去掉首尾 Unicode White_Space（含 NBSP/表意空格），
    // 中间空白保留；全空白得到新的空字符串。
    let source = concat!(
        "use std.assert\n",
        "use std.string\n",
        "main: () -> Void = {\n",
        "    assert.assert(string.trim(\"  abc  \") == \"abc\", \"ascii trim\")\n",
        "    assert.assert(string.trim(\"\\t\\nabc\\r\") == \"abc\", \"control trim\")\n",
        "    assert.assert(string.trim(\"\u{00a0}abc\u{3000}\") == \"abc\", \"unicode trim\")\n",
        "    assert.assert(string.trim(\"abc\") == \"abc\", \"no trim\")\n",
        "    assert.assert(string.trim(\" \\t\\n\") == \"\", \"all whitespace\")\n",
        "    assert.assert(string.trim(\"a b\") == \"a b\", \"inner space kept\")\n",
        "}\n",
        "main()\n",
    );

    // Act / Assert
    assert_native_rc_balanced(source, "string_trim");
}

/// RFC-011 §2.4 / C2：AtomicShared 仍在原生支持集之外，必须定位到构造调用；
/// LocalShared 的纵向切片由下方 RC 平衡与 VM/AOT 等价测试覆盖。
#[test]
fn test_native_shared_constructor_rejected_at_call_without_artifact() {
    // Arrange
    let dir = TempDir::new().expect("shared handle boundary fixture");
    for owner in ["AtomicShared"] {
        let path = dir.path().join(format!("{owner}.yx"));
        let text = format!("use std.ownership\nmain: () -> Void = {{\n    x = ownership.{owner}.new(7)\n    y = x\n    return\n}}\nmain()\n");
        std::fs::write(&path, text).expect("write shared constructor fixture");

        // Act
        let vm = std::process::Command::new(test_yx_bin())
            .current_dir(dir.path())
            .arg("run")
            .arg(&path)
            .output()
            .expect("execute shared VM fixture");
        assert!(
            vm.status.success(),
            "{owner} must execute on the VM: {}",
            String::from_utf8_lossy(&vm.stderr)
        );
        for level in ["O0", "O2"] {
            let output = dir.path().join(format!("{owner}_{level}.exe"));
            let native = std::process::Command::new(test_yx_bin())
                .current_dir(dir.path())
                .arg("build")
                .arg(&path)
                .args(["--emit", "exe", "--opt-level", level, "-o"])
                .arg(&output)
                .output()
                .expect("attempt native shared build");

            // Assert
            let error = String::from_utf8_lossy(&native.stderr);
            assert!(
                !native.status.success(),
                "{owner} must not silently fall back at {level}"
            );
            assert!(
                error.contains(&format!("{owner}.new"))
                    && error.contains(&format!("{}:3:", path.display())),
                "{level} must name the constructor and its location: {error}"
            );
            assert!(
                !output.exists(),
                "rejection must not leave an executable for {owner} at {level}"
            );
        }
    }
}

/// C2：LocalShared 标量载荷的构造、dup、get、drop 在 VM/AOT 输出一致且控制块 RC 归零。
#[test]
fn test_native_local_shared_scalar_dup_get_drop_rc_balanced() {
    // Arrange
    let source = r#"use std.io
use std.ownership
main: () -> Void = {
    x = ownership.LocalShared.new(42)
    y = x
    io.println(ownership.LocalShared.get(&x))
    io.println(ownership.LocalShared.get(&y))
    return
}
main()
"#;

    // Act
    let stdout = assert_native_matches_vm(source, "local_shared_int");

    // Assert
    assert_eq!(stdout, b"42\n42\n", "LocalShared(Int) must match VM output");
    assert_native_rc_balanced(source, "local_shared_int");
}

/// C2：LocalShared(String) 的最后持有者销毁时必须释放内部字符串缓冲（零泄漏）。
#[test]
fn test_native_local_shared_string_dup_get_drop_rc_balanced() {
    // Arrange
    let source = r#"use std.io
use std.ownership
main: () -> Void = {
    msg = "hello" + " " + "c2"
    x = ownership.LocalShared.new(msg)
    y = x
    io.println(ownership.LocalShared.get(&y))
    return
}
main()
"#;

    // Act
    let stdout = assert_native_matches_vm(source, "local_shared_string");

    // Assert
    assert_eq!(
        stdout, b"hello c2\n",
        "LocalShared(String) must match VM output"
    );
    assert_native_rc_balanced(source, "local_shared_string");
}

/// C2：Weak 在强引用存活时 upgrade 返回 Some，强引用释放后返回 None，且控制块最终回收。
#[test]
fn test_native_local_shared_weak_upgrade_some_and_none_rc_balanced() {
    // Arrange
    let source = r#"use std.io
use std.option
use std.ownership
use std.ownership.{LocalShared, Weak}
make_dead_weak: () -> Weak(LocalShared(Int)) = {
    temp = ownership.LocalShared.new(99)
    return ownership.LocalShared.downgrade(&temp)
}
main: () -> Void = {
    alive = ownership.LocalShared.new(7)
    w_alive = ownership.LocalShared.downgrade(&alive)
    match ownership.Weak.upgrade(&w_alive) {
        some(s) -> io.println(ownership.LocalShared.get(&s)),
        none() -> io.println(0),
    }
    w_dead = make_dead_weak()
    match ownership.Weak.upgrade(&w_dead) {
        some(_) -> io.println(1),
        none() -> io.println(-1),
    }
    return
}
main()
"#;

    // Act
    let stdout = assert_native_matches_vm(source, "local_shared_weak");

    // Assert
    assert_eq!(
        stdout, b"7\n-1\n",
        "Weak.upgrade must return Some while alive and None after last strong drop"
    );
    assert_native_rc_balanced(source, "local_shared_weak");
}

#[test]
fn test_native_std_call_outside_allowlist_is_rejected() {
    // Arrange：白名单外的 std 调用仍带位置拒绝，不静默 Void。
    let dir = TempDir::new().expect("std allowlist tempdir");
    let source = dir.path().join("outside.yx");
    let executable = dir.path().join("outside");
    std::fs::write(
        &source,
        concat!(
            "use std.string\n",
            "main: () -> Void = {\n",
            "    n = string.len(\"abc\")\n",
            "    upper = string.upper(\"abc\")\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write std allowlist fixture");

    // Act
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("std call outside the allowlist must be rejected at build time");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("std.string.upper"),
        "rejection must name the unsupported std call: {detail}"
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
fn test_native_std_print_unsupported_arguments_are_rejected() {
    // Arrange：Float 实参在控制台支持集（Int/Bool/String）之外；多参数已支持。
    let fixtures: [(&str, &str, &str); 1] = [(
        "float_arg",
        concat!(
            "use std.io\n",
            "main: () -> Void = {\n",
            "    io.println(1.5)\n",
            "}\n",
            "main()\n",
        ),
        "accepts",
    )];

    for (stem, program, expected) in fixtures {
        let dir = TempDir::new().expect("std print argument tempdir");
        let source = dir.path().join(format!("{stem}.yx"));
        let executable = dir.path().join(stem);
        std::fs::write(&source, program).expect("write std print argument fixture");

        // Act
        let error = build_native_with_options(&source, &executable, false, false)
            .expect_err("unsupported console argument must be rejected");

        // Assert
        let detail = format!("{error:#}");
        assert!(
            detail.contains("std.io.println") && detail.contains(expected),
            "rejection must name the console boundary ({expected}): {detail}"
        );
        assert!(
            detail.contains(&format!("{}:3:", source.display())),
            "rejection must carry the call position: {detail}"
        );
        assert!(
            !executable.exists(),
            "rejected build must not write a native artifact"
        );
    }
}

#[test]
fn test_native_float_arithmetic_matches_vm() {
    // Arrange：四则、Neg、floor 取模（四个符号组合）、Float 局部/形参/返回与 Phi。
    let source = concat!(
        "use std.assert\n",
        "add: (a: Float, b: Float) -> Float = (a, b) => a + b\n",
        "sub: (a: Float, b: Float) -> Float = (a, b) => a - b\n",
        "mul: (a: Float, b: Float) -> Float = (a, b) => a * b\n",
        "div: (a: Float, b: Float) -> Float = (a, b) => a / b\n",
        "rem: (a: Float, b: Float) -> Float = (a, b) => a % b\n",
        "neg: (a: Float) -> Float = (a) => -a\n",
        "pick: (flag: Bool, a: Float, b: Float) -> Float = (flag, a, b) => { if flag { a } else { b } }\n",
        "scaled: (x: Float) -> Float = (x) => { y = x * 2.0; y + 0.5 }\n",
        "main: () -> Void = {\n",
        "    assert.assert(add(1.5, 2.25) == 3.75, \"fadd\")\n",
        "    assert.assert(sub(1.5, 2.25) == -0.75, \"fsub\")\n",
        "    assert.assert(mul(1.5, 2.0) == 3.0, \"fmul\")\n",
        "    assert.assert(div(7.0, 2.0) == 3.5, \"fdiv\")\n",
        "    assert.assert(neg(2.5) == -2.5, \"fneg\")\n",
        "    assert.assert(rem(7.5, 2.0) == 1.5, \"floor mod positive\")\n",
        "    assert.assert(rem(-7.5, 2.0) == 0.5, \"floor mod negative dividend\")\n",
        "    assert.assert(rem(7.5, -2.0) == -0.5, \"floor mod negative divisor\")\n",
        "    assert.assert(rem(-7.5, -2.0) == -1.5, \"floor mod both negative\")\n",
        "    assert.assert(scaled(1.25) == 3.0, \"float local\")\n",
        "    assert.assert(pick(true, 1.0, 2.0) == 1.0 and pick(false, 1.0, 2.0) == 2.0, \"float phi\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "float_arith");

    // Assert
    // assert_native_matches_vm 已断言 VM 与 O0/O2 的退出码与 stdout 一致。
}

#[test]
fn test_native_float_nan_and_infinity_match_vm() {
    // Arrange：NaN 与 ±Inf 的六种比较。VM 用 Rust f64 比较，NaN 与自身「不等于」
    // 且四种序比较全假——AOT 的谓词必须逐项对齐（Ne 用无序 UNE）。
    let source = concat!(
        "use std.assert\n",
        "eq: (a: Float, b: Float) -> Bool = (a, b) => a == b\n",
        "ne: (a: Float, b: Float) -> Bool = (a, b) => a != b\n",
        "lt: (a: Float, b: Float) -> Bool = (a, b) => a < b\n",
        "le: (a: Float, b: Float) -> Bool = (a, b) => a <= b\n",
        "gt: (a: Float, b: Float) -> Bool = (a, b) => a > b\n",
        "ge: (a: Float, b: Float) -> Bool = (a, b) => a >= b\n",
        "nan: () -> Float = () => 0.0 / 0.0\n",
        "inf: () -> Float = () => 1.0 / 0.0\n",
        "main: () -> Void = {\n",
        "    n = nan()\n",
        "    i = inf()\n",
        "    assert.assert(ne(n, n), \"NaN != NaN\")\n",
        "    assert.assert(!eq(n, n), \"not (NaN == NaN)\")\n",
        "    assert.assert(!lt(n, 1.0) and !le(n, 1.0) and !gt(n, 1.0) and !ge(n, 1.0), \"NaN ordered comparisons are false\")\n",
        "    assert.assert(eq(i, i) and ge(i, i) and le(i, i), \"inf == inf\")\n",
        "    assert.assert(gt(i, 1000000.0) and lt(-i, 0.0), \"infinity ordering\")\n",
        "    assert.assert(eq(1.0, 1.0) and le(1.0, 1.0) and ge(1.0, 1.0) and !lt(1.0, 1.0), \"finite comparisons\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "float_nan_inf");

    // Assert
    // assert_native_matches_vm 已断言 VM 与 O0/O2 的退出码与 stdout 一致。
}

#[test]
fn test_native_float_mixed_int_operands_are_rejected() {
    // Arrange：Int×Float 混合算术——VM 在 typecheck 层把 Int 提升成 f64，但 IR 不落
    // 显式 widening 指令，AOT 侧无法判出提升点，因此带位置拒绝而不是猜一种语义。
    let dir = TempDir::new().expect("mixed float tempdir");
    let source = dir.path().join("mixed_float.yx");
    let executable = dir.path().join("mixed_float");
    std::fs::write(
        &source,
        concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    a = 1\n",
            "    b = 2.5\n",
            "    assert.assert(a + b == 3.5, \"mixed arithmetic\")\n",
            "}\n",
            "main()\n",
        ),
    )
    .expect("write mixed float fixture");

    // Act
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("mixed Int/Float arithmetic must be rejected at AOT build time");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains("mixed Int/Float"),
        "rejection must name the mixed operand boundary: {detail}"
    );
    assert!(
        detail.contains(&format!("{}:5:", source.display())),
        "rejection must carry the arithmetic position: {detail}"
    );
    assert!(
        !executable.exists(),
        "rejected build must not write a native artifact"
    );
    let vm = Command::new(test_yx_bin())
        .arg("run")
        .arg(&source)
        .output()
        .expect("run VM mixed float fixture");
    assert_eq!(
        vm.status.code(),
        Some(0),
        "VM widens Int/Float, so the fixture must run there: {}",
        String::from_utf8_lossy(&vm.stderr)
    );
}

#[test]
fn test_native_global_scalars_match_vm() {
    // Arrange：模块级 Int/Bool/String 全局；b 的初始化读 a，钉住初始化顺序。
    let source = concat!(
        "use std.assert\n",
        "a: Int = 1\n",
        "b: Int = a + 1\n",
        "c: Bool = b == 2\n",
        "s: String = \"one\"\n",
        "main: () -> Void = {\n",
        "    assert.assert(a == 1, \"int global initial value\")\n",
        "    assert.assert(b == 2, \"initializer sees earlier globals in order\")\n",
        "    assert.assert(c, \"bool global initializer\")\n",
        "    assert.assert(s == \"one\", \"string global initial value\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "global_scalars");

    // Assert
    // assert_native_matches_vm 已断言 VM 与 O0/O2 的退出码与 stdout 一致。
}

#[test]
fn test_native_global_writes_from_function_match_vm() {
    // Arrange：三个全局各由另一个函数写入，回到 main 后必须看见新值。
    let source = concat!(
        "use std.assert\n",
        "mut n: Int = 3\n",
        "mut f: Bool = false\n",
        "mut s: String = \"start\"\n",
        "set: () -> Void = {\n",
        "    n = 42\n",
        "    f = true\n",
        "    s = \"changed\"\n",
        "}\n",
        "main: () -> Void = {\n",
        "    set()\n",
        "    assert.assert(n == 42, \"int global write\")\n",
        "    assert.assert(f, \"bool global write\")\n",
        "    assert.assert(s == \"changed\", \"string global write\")\n",
        "}\n",
        "main()\n",
    );

    // Act
    assert_native_matches_vm(source, "global_writes");

    // Assert
    // assert_native_matches_vm 已断言 VM 与 O0/O2 的退出码与 stdout 一致。
}

#[test]
fn test_native_project_global_mutation_matches_vm() {
    // Arrange：多文件项目——依赖单元的 Int/Bool/String 全局由其自身函数改写，
    // 入口单元经 import 读到新值。
    let root = TempDir::new().expect("global project tempdir");
    write_project(
        root.path(),
        &[
            (
                "yaoxiang.toml",
                "[package]\nname = \"global_project\"\nversion = \"0.1.0\"\n",
            ),
            (
                "lib.yx",
                concat!(
                    "mut counter: Int = 0\n",
                    "label: String = \"lib\"\n",
                    "flag: Bool = true\n",
                    "bump: () -> Int = {\n",
                    "    counter = counter + 1\n",
                    "    return counter\n",
                    "}\n",
                ),
            ),
            (
                "main.yx",
                concat!(
                    "use std.assert\n",
                    "use lib.{bump, counter, label, flag}\n",
                    "main: () -> Void = {\n",
                    "    assert.assert(counter == 0, \"dependency global initial\")\n",
                    "    assert.assert(label == \"lib\", \"dependency string global\")\n",
                    "    assert.assert(flag, \"dependency bool global\")\n",
                    "    assert.assert(bump() == 1, \"dependency global write via its own fn\")\n",
                    "    assert.assert(counter == 1, \"dependency global write visible\")\n",
                    "}\n",
                ),
            ),
        ],
    );
    let entry = root.path().join("main.yx");

    // Act
    let vm = Command::new(test_yx_bin())
        .current_dir(root.path())
        .arg("run")
        .arg(&entry)
        .output()
        .expect("run VM global project fixture");

    // Assert
    assert_eq!(
        vm.status.code(),
        Some(0),
        "VM global project exit: {}",
        String::from_utf8_lossy(&vm.stderr)
    );
    for optimize in [false, true] {
        let output = root
            .path()
            .join(format!("global_project_o{}", u8::from(optimize)));
        build_native_project_with_options(
            &entry,
            &output,
            false,
            optimize,
            CompileConfig::default(),
        )
        .unwrap_or_else(|e| panic!("global project build (O{}): {e:#}", u8::from(optimize)));
        let native = run_native(&output);
        assert_eq!(
            native.status.code(),
            vm.status.code(),
            "global project status mismatch (O{}): {}",
            u8::from(optimize),
            String::from_utf8_lossy(&native.stderr)
        );
        assert_eq!(
            native.stdout,
            vm.stdout,
            "global project stdout mismatch (O{})",
            u8::from(optimize)
        );
    }
}

#[test]
fn test_native_unsupported_global_type_is_rejected() {
    // Arrange：Float 全局不在支持集——必须带源码位置拒绝且不产生产物。
    let dir = TempDir::new().expect("float global tempdir");
    let source = dir.path().join("float_global.yx");
    let executable = dir.path().join("float_global");
    std::fs::write(&source, "pi: Float = 3.5\nmain: () -> Void = { }\nmain()\n")
        .expect("write float global fixture");

    // Act
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("Float global must stay outside the support set");

    // Assert
    let detail = format!("{error:#}");
    assert!(
        detail.contains(&format!("{}:1:", source.display())),
        "rejection must carry the initializer position: {detail}"
    );
    assert!(
        !executable.exists(),
        "rejected build must not write a native artifact"
    );
}
