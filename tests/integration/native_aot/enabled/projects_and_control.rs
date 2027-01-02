//! 项目入口、诊断、多文件与基础控制流测试（自 native_aot.rs 拆分）
//! 非拥有引用跨单元：SPEC §12 / RFC-009 §2.1–2.2。
//! 终结析构：SPEC §11.4 / RFC-009 §3.2。

use super::*;

#[test]
fn test_native_project_bin_entry_function_is_called() {
    // Arrange：Bin 项目只定义 main，顶层不调用；入口必须由 entry_function 驱动。
    let root = TempDir::new().expect("bin entry project");
    write_project(
        root.path(),
        &[
            (
                "yaoxiang.toml",
                "[package]\nname = \"bin_entry\"\nversion = \"0.1.0\"\n",
            ),
            ("main.yx", "main = () => {\n    10 / 0\n}\n"),
        ],
    );
    let entry = root.path().join("main.yx");
    let output = root.path().join("bin_entry");

    // Act
    build_native_project_with_options(&entry, &output, false, false, CompileConfig::default())
        .unwrap_or_else(|e| panic!("build Bin entry fixture: {e:#}"));
    let native = run_native(&output);
    let vm = Command::new(test_yx_bin())
        .current_dir(root.path())
        .arg("run")
        .arg(&entry)
        .output()
        .expect("run VM Bin entry fixture");

    // Assert
    assert_eq!(native.status.code(), Some(1), "Bin entry native exit");
    assert_eq!(vm.status.code(), Some(1), "Bin entry VM exit");
    assert_diagnostic(&native.stderr, "E6001", &entry, 2);
    assert_diagnostic(&vm.stderr, "E6001", &entry, 2);
}

#[test]
fn test_native_script_unused_main_is_rejected() {
    // Arrange：单文件 Script 只定义 main、顶层不调用；native 必须在构建期拒绝。
    let dir = TempDir::new().expect("script no-entry tempdir");
    let source = dir.path().join("script.yx");
    let executable = dir.path().join("script");
    std::fs::write(&source, "main = () => {\n    10 / 0\n}\n").expect("write Script fixture");

    // Act
    let error = build_native_with_options(&source, &executable, false, false)
        .expect_err("Script with uncalled main must fail at AOT build time");
    let detail = format!("{error:#}");
    let vm = Command::new(test_yx_bin())
        .current_dir(dir.path())
        .arg("run")
        .arg(&source)
        .output()
        .expect("run VM Script no-entry fixture");

    // Assert
    assert!(
        detail.contains("Script defines main but never calls it")
            && detail.contains("AOT does not call main implicitly"),
        "diagnostic must explain the Script/main boundary: {detail}"
    );
    assert!(
        detail.contains(&format!("{}:2:", source.display())),
        "diagnostic must carry the main definition position: {detail}"
    );
    assert!(
        !executable.exists(),
        "AOT must not write an artifact for rejected Script/main input"
    );
    assert_eq!(vm.status.code(), Some(1), "VM #476 hint still exits 1");
    let vm_diagnostic = String::from_utf8_lossy(&vm.stderr);
    assert!(
        vm_diagnostic.contains("不会自动执行 main") && vm_diagnostic.contains("main 未被调用"),
        "VM script hint must remain unchanged: {vm_diagnostic}"
    );
}

#[test]
fn test_native_script_without_main_still_builds() {
    // Arrange：无 main 的 Script 不属于 F1 拒绝边界。
    let dir = TempDir::new().expect("script no-main tempdir");
    let source = dir.path().join("plain.yx");
    let executable = dir.path().join("plain");
    std::fs::write(&source, "1 + 1\n").expect("write Script no-main fixture");

    // Act
    build_native_with_options(&source, &executable, false, false)
        .unwrap_or_else(|e| panic!("Script without main must build: {e:#}"));
    let native = run_native(&executable);

    // Assert
    assert!(
        native.status.success(),
        "Script without main should build and run: {}",
        String::from_utf8_lossy(&native.stderr)
    );
}

#[test]
fn test_native_multifile_dependency_init_diagnostic_uses_real_file() {
    // Arrange
    let root = TempDir::new().expect("dependency init project");
    write_project(
        root.path(),
        &[
            (
                "yaoxiang.toml",
                "[package]\nname = \"diag_init\"\nversion = \"0.1.0\"\n",
            ),
            ("main.yx", "use dep.{bad}\n\nmain = () => {\n}\n"),
            ("dep.yx", "bad: Int = 10 / 0\n"),
        ],
    );
    let entry = root.path().join("main.yx");
    let dep = root.path().join("dep.yx");

    // Act
    assert_project_diagnostic(root.path(), &entry, &dep);

    // Assert
    // helper 已断言 VM 与 native O0/O2 的 E6001 均指向 dep.yx:1。
}

#[test]
fn test_native_multifile_dependency_function_diagnostic_uses_real_file() {
    // Arrange
    let root = TempDir::new().expect("dependency function project");
    write_project(
        root.path(),
        &[
            (
                "yaoxiang.toml",
                "[package]\nname = \"diag_fn\"\nversion = \"0.1.0\"\n",
            ),
            (
                "main.yx",
                "use dep.{boom}\n\nmain = () => {\n    boom()\n}\n",
            ),
            ("dep.yx", "boom: () -> Int = () => 10 / 0\n"),
        ],
    );
    let entry = root.path().join("main.yx");
    let dep = root.path().join("dep.yx");

    // Act
    assert_project_diagnostic(root.path(), &entry, &dep);

    // Assert
    // helper 已断言 VM 与 native O0/O2 的 E6001 均指向 dep.yx:1。
}

fn assert_project_diagnostic(
    root: &Path,
    entry: &Path,
    dependency: &Path,
) {
    let vm = Command::new(test_yx_bin())
        .current_dir(root)
        .arg("run")
        .arg(entry)
        .output()
        .expect("run VM dependency-error fixture");
    assert_eq!(
        vm.status.code(),
        Some(1),
        "VM dependency error exit: {}",
        String::from_utf8_lossy(&vm.stderr)
    );
    assert_diagnostic(&vm.stderr, "E6001", dependency, 1);

    let dir = TempDir::new().expect("dependency diagnostic tempdir");
    for optimize in [false, true] {
        let output = dir.path().join(format!("native_o{}", u8::from(optimize)));
        build_native_project_with_options(
            entry,
            &output,
            false,
            optimize,
            CompileConfig::default(),
        )
        .unwrap_or_else(|e| panic!("project diagnostic build {optimize}: {e:#}"));
        let native = run_native(&output);
        assert_eq!(
            native.status.code(),
            Some(1),
            "native dependency error exit (optimize={optimize}): {}",
            String::from_utf8_lossy(&native.stderr)
        );
        assert_diagnostic(&native.stderr, "E6001", dependency, 1);
    }
}

#[test]
fn test_native_multifile_use_constant_cli_and_api() {
    // Arrange
    let (project, entry) = repo_project("use-constant");

    // Act
    assert_native_project_matches_vm(&project, &entry);

    // Assert
    // helper 已断言 CLI 与 API 的 native/VM 状态码和 stdout 一致。
}

#[test]
fn test_native_multifile_returned_reference_writes_only_selected_owner() {
    // Arrange
    let (project, entry) = repo_project("borrow-choose-mutable");

    // Act & Assert — 源码断言覆盖两条路径、未选择对象不变及最后使用后写入。
    assert_native_project_matches_vm(&project, &entry);
}

#[test]
fn test_native_multifile_returned_reference_does_not_own_payload() {
    // Arrange
    let (_, entry) = repo_project("borrow-choose-mutable");
    let dir = TempDir::new().expect("record borrow trace tempdir");
    for optimize in [false, true] {
        let exe = dir
            .path()
            .join(format!("borrow_trace_{}", u8::from(optimize)));

        // Act
        build_native_project_with_options(&entry, &exe, false, optimize, CompileConfig::default())
            .unwrap_or_else(|error| panic!("build record borrow fixture: {error:#}"));
        let output = run_native_with_rc_trace(&exe);

        // Assert
        assert!(
            output.status.success(),
            "record borrow must execute: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let trace = parse_rc_trace(&output.stderr);
        assert!(
            trace.alloc <= 4,
            "the four source records are the only possible allocations; got {}",
            trace.alloc
        );
        assert_eq!(
            trace.free, trace.alloc,
            "every owning allocation must be freed once"
        );
        assert_eq!(
            trace.live, 0,
            "no borrower may retain a record after owner exit"
        );
    }
}

const TERMINAL_DROP_SOURCE: &str = r#"
use std.assert
use std.io
mut count = 0
Token: Type = { code: Int, Drop(Token), }
Token.drop: (part: Token) -> Void = {
    io.println(part.code)
    count = count + 1
    return
}
Owner: Type = { code: Int, left: Token, right: Token, Drop(Owner), }
Owner.drop: (item: Owner) -> Void = {
    io.println(item.code)
    count = count + 1
    return
}
test_drop: () -> Void = {
    record = Owner(99, Token(11), Token(22))
    assert.assert(record.code == 99, "the record is alive before scope exit")
    assert.assert(count == 0, "no resource may be finalized before its owner exits")
    return
}
test_drop()
assert.assert(count == 3, "parent and two children must each be finalized")
"#;

fn assert_terminal_drop_events(output: &[u8]) {
    let output = std::str::from_utf8(output).expect("destructor events are UTF-8");
    let mut events = output.lines();
    assert_eq!(events.next(), Some("99"), "the parent body must run first");
    let mut fields: Vec<_> = events.collect();
    fields.sort_unstable();
    assert_eq!(
        fields,
        ["11", "22"],
        "each child identity must appear exactly once"
    );
}

/// SPEC §11.4 / RFC-009 §3.2：自定义析构先运行，仍持有的字段各结算一次。
#[test]
fn test_terminal_drop_runs_before_owned_fields() {
    // Arrange
    let source = TERMINAL_DROP_SOURCE;

    // Act
    let output = assert_native_matches_vm(source, "terminal_drop_order");

    // Assert
    assert_terminal_drop_events(&output);
}

/// SPEC §11.4 / RFC-009 §3.2：显式结算已注册析构的拥有值也要回收实体载荷。
#[test]
fn test_terminal_drop_explicit_releases_heap_payload() {
    // Arrange
    let source = TERMINAL_DROP_SOURCE
        .replace(
            "code: Int, Drop(Token)",
            "code: Int, label: String, Drop(Token)",
        )
        .replace(
            "Token(11), Token(22)",
            "Token(11, \"left\"), Token(22, \"right\")",
        )
        .replace(
            "    return\n}\ntest_drop()",
            "    record.drop()\n    return\n}\ntest_drop()",
        );

    // Act & Assert：字段各结算一次，两个原生档的物理持有全部回收。
    assert_native_rc_balanced(&source, "terminal_drop_explicit_heap");
}

/// RFC-004 / RFC-009 §3.2：显式析构命中外部绑定目标，不按方法名另造调用。
#[test]
fn test_terminal_drop_uses_bound_function_target() {
    // Arrange
    let source = TERMINAL_DROP_SOURCE
        .replace(
            "right: Token, Drop(Owner),",
            "right: Token, Drop(Owner), drop = observe_owner[0],",
        )
        .replace("Owner.drop:", "observe_owner:")
        .replace(
            "    return\n}\ntest_drop()",
            "    record.drop()\n    return\n}\ntest_drop()",
        );

    // Act
    let events = assert_native_matches_vm(&source, "terminal_drop_bound_target");

    // Assert
    assert_terminal_drop_events(&events);
}

/// SPEC §11.4 / RFC-009 §3.2：跨模块结算调用定义侧析构，不会遗失或重复字段。
#[test]
fn test_terminal_drop_uses_definition_module_for_nested_fields() {
    // Arrange
    let root = TempDir::new().expect("cross-module terminal drop project");
    write_project(
        root.path(),
        &[
            (
                "yaoxiang.toml",
                "[package]\nname = \"terminal-drop-project\"\nversion = \"0.1.0\"\n",
            ),
            (
                "lib.yx",
                r#"
use std.io
Token: Type = { tag: Int, Drop(Token), }
Token.drop: (piece: Token) -> Void = { io.println(piece.tag); return }
Owner: Type = { tag: Int, left: Token, right: Token, Drop(Owner), }
Owner.drop: (thing: Owner) -> Void = { io.println(thing.tag); return }
"#,
            ),
            (
                "main.yx",
                r#"
use lib.{Token, Owner}
use std.assert
main = () => {
    record = Owner(99, Token(11), Token(22))
    assert.assert(record.tag == 99, "the imported owner starts alive")
    return
}
"#,
            ),
        ],
    );

    // Act
    let events = assert_native_project_matches_vm(root.path(), &root.path().join("main.yx"));

    // Assert
    assert_terminal_drop_events(&events);
}

#[test]
fn test_native_multifile_subdirectory_module_cli_and_api() {
    // Arrange
    let (project, entry) = repo_project("subdirectory-module");

    // Act
    assert_native_project_matches_vm(&project, &entry);

    // Assert
    // helper 已断言 CLI 与 API 的 native/VM 状态码和 stdout 一致。
}

#[test]
fn test_native_multifile_init_order_cli_and_api() {
    // Arrange
    let (project, entry) = repo_project("init-order-entry-reads-dep-value");

    // Act
    assert_native_project_matches_vm(&project, &entry);

    // Assert
    // helper 已断言 CLI 与 API 的 native/VM 状态码和 stdout 一致。
}

#[test]
fn test_native_arithmetic_matches_o0_and_o2() {
    // Arrange
    let source = concat!(
        "use std.assert\n",
        "add: (a: Int, b: Int) -> Int = (a, b) => a + b\n",
        "modulo: (a: Int, b: Int) -> Int = (a, b) => a % b\n",
        "assert.assert(add(20, 22) == 42, \"add result\")\n",
        "assert.assert(modulo(-7, 3) == 2, \"negative dividend\")\n",
        "assert.assert(modulo(7, -3) == -2, \"negative divisor\")\n",
    );

    for optimize in [false, true] {
        // Act
        let (_dir, _source, executable) = build(source, "arithmetic", optimize);
        let output = run_native(&executable);

        // Assert
        assert!(
            output.status.success(),
            "native run failed (optimize={optimize}): {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn test_native_assert_failure_matches_vm_diagnostic() {
    // Arrange
    let source = "use std.assert\nassert.assert(false, \"boom\")\n";

    for optimize in [false, true] {
        // Act
        let (_dir, source_path, executable) = build(source, "assert_failure", optimize);
        let native = run_native(&executable);
        let vm = Command::new(test_yx_bin())
            .arg("run")
            .arg(&source_path)
            .output()
            .expect("run VM assertion fixture");

        // Assert
        assert_eq!(native.status.code(), Some(1), "native assertion exit");
        assert_eq!(vm.status.code(), Some(1), "VM assertion exit");
        assert_diagnostic(&native.stderr, "E6005", &source_path, 2);
        assert_diagnostic(&vm.stderr, "E6005", &source_path, 2);
    }
}

#[test]
fn test_native_loop_division_by_zero_matches_vm_diagnostic() {
    // Arrange：循环调用会除零的函数；无 Phi、无 std 调用、无合并 Local。
    let source = concat!(
        "broken: (n: Int) -> Int = (n) => 10 / n\n",
        "main: () -> Void = {\n",
        "    mut i = 1\n",
        "    mut sum = 0\n",
        "    while i < 3 {\n",
        "        sum = sum + broken(i - 1)\n",
        "        i = i + 1\n",
        "    }\n",
        "}\n",
        "\n",
        "main()\n",
    );
    let dir = TempDir::new().expect("loop division tempdir");
    let source_path = dir.path().join("loop_div_zero.yx");
    std::fs::write(&source_path, source).expect("write loop division fixture");
    let o0_path = dir.path().join("loop_div_zero_o0");
    let o2_path = dir.path().join("loop_div_zero_o2");

    // Act
    build_native_with_options(&source_path, &o0_path, false, false)
        .unwrap_or_else(|e| panic!("build loop division O0: {e:#}"));
    build_native_with_options(&source_path, &o2_path, false, true)
        .unwrap_or_else(|e| panic!("build loop division O2: {e:#}"));
    let vm = Command::new(test_yx_bin())
        .arg("run")
        .arg(&source_path)
        .output()
        .expect("run VM loop division fixture");
    let native_o0 = run_native(&o0_path);
    let native_o2 = run_native(&o2_path);

    // Assert
    for (optimize, native) in [("O0", &native_o0), ("O2", &native_o2)] {
        assert_eq!(
            native.status.code(),
            Some(1),
            "native {optimize} loop division exit: {}",
            String::from_utf8_lossy(&native.stderr)
        );
        assert_eq!(
            vm.status.code(),
            Some(1),
            "VM loop division exit: {}",
            String::from_utf8_lossy(&vm.stderr)
        );
        assert_diagnostic(&native.stderr, "E6001", &source_path, 1);
        assert_diagnostic(&vm.stderr, "E6001", &source_path, 1);
    }
}

#[test]
fn test_native_division_by_zero_reports_source() {
    // Arrange
    let source = concat!(
        "use std.assert\n",
        "divide: (a: Int, b: Int) -> Int = (a, b) => a / b\n",
        "assert.assert(divide(1, 0) == 0)\n",
    );
    let (_dir, source_path, executable) = build(source, "div_zero", false);

    // Act
    let output = run_native(&executable);

    // Assert
    assert_eq!(output.status.code(), Some(1), "division by zero exit");
    assert_diagnostic(&output.stderr, "E6001", &source_path, 2);
}

#[test]
fn test_native_add_overflow_reports_source() {
    // Arrange
    let source = concat!(
        "use std.assert\n",
        "add: (a: Int, b: Int) -> Int = (a, b) => a + b\n",
        "assert.assert(add(9223372036854775807, 1) == 0)\n",
    );
    let (_dir, source_path, executable) = build(source, "add_overflow", false);

    // Act
    let output = run_native(&executable);
    let vm = Command::new(test_yx_bin())
        .arg("run")
        .arg(&source_path)
        .output()
        .expect("run VM overflow fixture");

    // Assert
    assert_eq!(output.status.code(), Some(1), "overflow exit");
    assert_eq!(vm.status.code(), Some(1), "VM overflow exit");
    assert_diagnostic(&output.stderr, "E6007", &source_path, 3);
    assert_diagnostic(&vm.stderr, "E6007", &source_path, 3);
}

#[test]
fn test_native_min_divided_by_minus_one_reports_overflow() {
    // Arrange
    let source = concat!(
        "use std.assert\n",
        "divide: (a: Int, b: Int) -> Int = (a, b) => a / b\n",
        "assert.assert(divide(-9223372036854775807 - 1, -1) == 0)\n",
    );
    let (_dir, source_path, executable) = build(source, "div_overflow", true);

    // Act
    let output = run_native(&executable);

    // Assert
    assert_eq!(output.status.code(), Some(1), "division overflow exit");
    assert_diagnostic(&output.stderr, "E6007", &source_path, 2);
}

#[test]
fn test_native_min_literal_negation_reports_overflow() {
    // Arrange
    let source = "use std.assert\nassert.assert(-9223372036854775808 == 0)\n";
    let (_dir, _source, executable) = build(source, "neg_overflow", false);

    // Act
    let output = run_native(&executable);

    // Assert
    assert_eq!(
        output.status.code(),
        Some(1),
        "literal negation overflow exit"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("E6007"),
        "literal negation should report E6007: {:?}",
        output.stderr
    );
}

#[test]
fn test_native_if_tail_value_matches_vm() {
    // Arrange：if 表达式作尾值 → 汇合值；批次 3.5 起映射为 Phi/边拷贝，
    // 不再是原生能力边界（原拒绝用例转正向，见 test_native_missing_linker
    // 与 test_native_debug_info 仍守「失败构建不覆盖上次产物」）。
    let source = concat!(
        "use std.assert\n",
        "choose: (a: Int) -> Int = (a) => if a == 0 { 1 } else { 2 }\n",
        "assert.assert(choose(0) == 1, \"tail if true\")\n",
        "assert.assert(choose(5) == 2, \"tail if false\")\n",
    );

    // Act
    assert_native_matches_vm(source, "if_tail");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的退出码与 stdout 一致。
}

#[test]
fn test_native_unreachable_unsupported_function_is_ignored() {
    // Arrange
    let source = concat!(
        "use std.assert\n",
        "choose: (a: Int) -> Int = (a) => if a == 0 { 1 } else { 2 }\n",
        "assert.assert(true)\n",
    );
    let (_dir, _source, executable) = build(source, "unreachable_branch", false);

    // Act
    let output = run_native(&executable);

    // Assert
    assert!(
        output.status.success(),
        "unreachable unsupported functions must not block AOT: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_native_debug_info_is_not_silently_ignored() {
    // Arrange
    let dir = TempDir::new().expect("native test tempdir");
    let source_path = dir.path().join("debug.yx");
    let output_path = dir.path().join("debug");
    std::fs::write(&source_path, "use std.assert\nassert.assert(true)\n")
        .expect("write debug fixture");

    // Act
    let error = build_native_with_options(&source_path, &output_path, true, false)
        .expect_err("AOT-1 has no native debug-info emitter");

    // Assert
    assert!(
        error.to_string().contains("--debug-info"),
        "error should name the unsupported option: {error:#}"
    );
    assert!(
        !output_path.exists(),
        "rejected build must not create output"
    );
}

#[test]
fn test_native_missing_linker_preserves_output() {
    // Arrange
    let dir = TempDir::new().expect("native test tempdir");
    let source_path = dir.path().join("ok.yx");
    let output_path = dir.path().join("ok");
    std::fs::write(&source_path, "use std.assert\nassert.assert(true)\n")
        .expect("write linker fixture");
    std::fs::write(&output_path, b"previous-good-output").expect("seed output");
    let missing = dir.path().join("definitely-no-such-cc");

    // Act
    let output = Command::new(test_yx_bin())
        .arg("build")
        .arg(&source_path)
        .arg("--emit")
        .arg("exe")
        .arg("-o")
        .arg(&output_path)
        .env("YAOXIANG_CC", &missing)
        .output()
        .expect("run native build with missing linker");

    // Assert
    assert!(!output.status.success(), "missing linker must fail");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("toolchain"),
        "error should identify the toolchain: {:?}",
        output.stderr
    );
    assert_eq!(
        std::fs::read(&output_path).expect("read preserved output"),
        b"previous-good-output",
        "missing linker must not overwrite previous output"
    );
}

#[test]
fn test_native_cli_optimize_builds_equivalent_executable() {
    // Arrange
    let dir = TempDir::new().expect("native CLI optimize tempdir");
    let source = dir.path().join("optimized.yx");
    let executable = dir.path().join("optimized-o2");
    std::fs::write(
        &source,
        "use std.io\nmain: () -> Void = {\n    io.println(42)\n}\nmain()\n",
    )
    .expect("write optimize fixture");

    let vm = Command::new(test_yx_bin())
        .current_dir(dir.path())
        .arg("run")
        .arg(&source)
        .output()
        .expect("run optimize fixture on VM");

    // Act
    let cli = Command::new(test_yx_bin())
        .current_dir(dir.path())
        .arg("build")
        .arg(&source)
        .arg("--emit")
        .arg("exe")
        .arg("--opt-level")
        .arg("O2")
        .arg("-o")
        .arg(&executable)
        .output()
        .expect("run optimized CLI build");

    // Assert
    assert!(
        vm.status.success(),
        "VM optimize fixture failed: {}",
        String::from_utf8_lossy(&vm.stderr)
    );
    assert!(
        cli.status.success(),
        "optimized CLI build failed: {}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let native = run_native(&executable);
    assert!(
        native.status.success(),
        "optimized native fixture failed: {}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        native.status.code(),
        vm.status.code(),
        "optimized native/VM status mismatch"
    );
    assert_eq!(
        native.stdout, vm.stdout,
        "optimized native/VM stdout mismatch"
    );
}

#[test]
fn test_native_cli_emit_exe_uses_source_stem() {
    // Arrange
    let dir = TempDir::new().expect("native test tempdir");
    let source_path = dir.path().join("demo.yx");
    let executable = dir.path().join("demo");
    std::fs::write(&source_path, "use std.assert\nassert.assert(true)\n")
        .expect("write CLI fixture");

    // Act
    let output = Command::new(test_yx_bin())
        .current_dir(dir.path())
        .arg("build")
        .arg(&source_path)
        .arg("--emit")
        .arg("exe")
        .output()
        .expect("run native CLI build");

    // Assert
    assert!(
        output.status.success(),
        "CLI native build failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(executable.is_file(), "default native output should exist");
    assert!(
        run_native(&executable).status.success(),
        "default native output should run"
    );
}

fn value_module() -> ModuleIR {
    let function = FunctionIR {
        name: "value_destination".to_string(),
        def: None,
        params: vec![],
        return_type: yaoxiang::frontend::core::sema::MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![BasicBlock {
                label: 0,
                instructions: vec![
                    Instruction::Load {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        src: Operand::Const(ConstValue::Int(41)),
                        span: Span::dummy(),
                    },
                    Instruction::Add {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                        lhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                        rhs: Operand::Const(ConstValue::Int(1)),
                        span: Span::dummy(),
                    },
                    Instruction::Eq {
                        dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
                        lhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                        rhs: Operand::Const(ConstValue::Int(42)),
                        span: Span::dummy(),
                    },
                    Instruction::Call {
                        dst: None,
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                        args: vec![Operand::Value(yaoxiang::middle::ir::ir::ValueId(2))],
                        def: None,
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
                yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                },
                yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                },
                yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::Bool,
                    debug_name: None,
                    defining_block: 0,
                },
            ],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(function);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("value_destination".to_string())),
        args: vec![],
        def: None,
        span: Span::dummy(),
    });
    module
}

fn branch_module(condition: bool) -> ModuleIR {
    let function = FunctionIR {
        name: "branch".to_string(),
        def: None,
        params: vec![yaoxiang::frontend::core::sema::MonoType::Bool],
        return_type: yaoxiang::frontend::core::sema::MonoType::Void,
        generic_params: None,
        body: FunctionBody::Code {
            blocks: vec![
                BasicBlock {
                    label: 0,
                    instructions: vec![Instruction::JmpIfNot {
                        cond: Operand::Arg(0),
                        target: 3,
                        span: Span::dummy(),
                    }],
                    successors: vec![1, 2],
                },
                BasicBlock {
                    label: 1,
                    instructions: vec![
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![Operand::Const(ConstValue::Bool(true))],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Ret {
                            value: None,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![],
                },
                BasicBlock {
                    label: 2,
                    instructions: vec![
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![Operand::Const(ConstValue::Bool(false))],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Ret {
                            value: None,
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![],
                },
            ],
            entry: 0,
            locals: vec![],
            values: vec![],
            value_slots: vec![],
        },
    };
    let mut module = ModuleIR::default();
    module.functions.push(function);
    module.init.push(Instruction::Call {
        dst: None,
        func: Operand::Const(ConstValue::String("branch".to_string())),
        args: vec![Operand::Const(ConstValue::Bool(condition))],
        def: None,
        span: Span::dummy(),
    });
    module
}

#[test]
fn test_native_local_multi_arm_merge_matches_vm() {
    // Arrange：同一 Local 在两臂各写、汇合后读；批次 3.5 起由入口块 alloca
    // 支持，原 AOT-3.5 拒绝用例转为正向等价用例（能力扩展，不是放宽判据）。
    let source = concat!(
        "use std.assert\n",
        "test: (c: Bool) -> Int = (c) => {\n",
        "    a = if c { 42 } else { 0 }\n",
        "    b = a + 1\n",
        "    b\n",
        "}\n",
        "assert.assert(test(true) == 43, \"true arm merges 42\")\n",
        "assert.assert(test(false) == 1, \"false arm merges 0\")\n",
    );

    // Act
    assert_native_matches_vm(source, "local_merge");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的退出码与 stdout 一致。
}

#[test]
fn test_native_value_destination_readback() {
    // Arrange
    let module = value_module();

    // Act
    let (_dir, executable) = build_synthetic(&module, "value_destination", false);
    let output = run_native(&executable);

    // Assert
    assert!(
        output.status.success(),
        "Value 产出/读回链路应运行成功：{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_native_no_phi_loop_matches_vm() {
    // Arrange：循环只有 Local 存储与 Int/Bool 值，不产生 Phi。
    let source = concat!(
        "main: () -> Void = {\n",
        "    mut i = 0\n",
        "    while i < 3 {\n",
        "        i = i + 1\n",
        "    }\n",
        "}\n",
        "\n",
        "main()\n",
    );
    let (_vm_dir, source_path, _) = build(source, "no_phi_loop_vm", false);

    // Act
    let vm = Command::new(test_yx_bin())
        .arg("run")
        .arg(&source_path)
        .output()
        .expect("run VM no-Phi loop fixture");

    // Assert
    for optimize in [false, true] {
        let (_dir, _source, executable) = build(source, "no_phi_loop", optimize);
        let native = run_native(&executable);
        assert!(
            native.status.success(),
            "native no-Phi loop failed (optimize={optimize}): {}",
            String::from_utf8_lossy(&native.stderr)
        );
        assert_eq!(
            native.status.success(),
            vm.status.success(),
            "native and VM must agree on no-Phi loop (optimize={optimize}): native={}, vm={}",
            String::from_utf8_lossy(&native.stderr),
            String::from_utf8_lossy(&vm.stderr)
        );
    }
}

#[test]
fn test_native_no_phi_branch_executes_both_edges() {
    // Arrange：条件真走 fallthrough（assert true），条件假走 target（assert false）。
    let cases = [(true, true), (false, false)];
    let mut outcomes = Vec::new();

    // Act
    for (condition, expected_success) in cases {
        let module = branch_module(condition);
        let (_dir, executable) = build_synthetic(&module, "branch", false);
        let output = run_native(&executable);
        outcomes.push((condition, expected_success, output));
    }

    // Assert
    for (condition, expected_success, output) in outcomes {
        assert_eq!(
            output.status.success(),
            expected_success,
            "condition={condition} 的无 Phi 分支应走预期边：{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// RFC-011 §2.4：临时值与局部持有者在各自的生命周期终点各执行一次用户析构。
#[test]
fn test_native_user_drop_local_and_temporary_match_vm() {
    // Arrange
    let source = r#"use std.io
Box: Type = { value: Int, Drop(Box), drop = drop_box }
drop_box: (self: Box) -> Void = (self) => { io.println(self.value) }
main: () -> Void = {
held = Box(5)
Box(7)
io.println(held.value)
return
}
main()
"#;

    // Act
    let stdout = assert_native_matches_vm(source, "typed_drop");

    // Assert
    assert_eq!(
        stdout, b"7\n5\n5\n",
        "temporary must drop before the local is read and released"
    );
}

/// RFC-009 §1.2：局部绑定复用 Dup 类型时执行用户 Dup，两个持有者各释放一次。
#[test]
fn test_native_user_dup_local_match_vm() {
    // Arrange
    let source = r#"use std.io
Box: Type = { value: Int, Dup(Box), Drop(Box), dup = dup_box, drop = drop_box }
dup_box: (self: &Box) -> Box = (self) => { return Box(self.value) }
drop_box: (self: Box) -> Void = (self) => { io.println(self.value); return }
main: () -> Void = { a = Box(5); b = a; return }
main()
"#;

    // Act
    let stdout = assert_native_matches_vm(source, "typed_dup");

    // Assert
    assert_eq!(
        stdout, b"5\n5\n",
        "user Dup must produce a second holder so both holders drop"
    );
}

#[test]
fn test_native_break_continue_matches_vm() {
    // Arrange
    let source = concat!(
        "use std.assert\n",
        "main: () -> Int = {\n",
        "    mut i = 0\n",
        "    while i < 10 {\n",
        "        i = i + 1\n",
        "        break\n",
        "    }\n",
        "    while i < 10 {\n",
        "        i = i + 1\n",
        "        continue\n",
        "    }\n",
        "    i\n",
        "}\n",
        "assert.assert(main() == 10, \"break/continue final i is 10\")\n",
    );

    // Act
    assert_native_matches_vm(source, "break_continue");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_nested_if_else_matches_vm() {
    // Arrange
    let source = concat!(
        "use std.assert\n",
        "nested: (c: Bool) -> Int = (c) => {\n",
        "    mut v = 0\n",
        "    if c {\n",
        "        if 1 < 2 {\n",
        "            v = 1\n",
        "        } else {\n",
        "            v = 2\n",
        "        }\n",
        "    } else {\n",
        "        v = 3\n",
        "    }\n",
        "    v\n",
        "}\n",
        "assert.assert(nested(true) == 1, \"nested if/else selects inner true\")\n",
    );

    // Act
    assert_native_matches_vm(source, "nested_if");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_nested_while_matches_vm() {
    // Arrange
    let source = concat!(
        "use std.assert\n",
        "nested: () -> Int = {\n",
        "    mut i = 0\n",
        "    mut sum = 0\n",
        "    while i < 3 {\n",
        "        mut j = 0\n",
        "        while j < 2 {\n",
        "            sum = sum + 1\n",
        "            j = j + 1\n",
        "        }\n",
        "        i = i + 1\n",
        "    }\n",
        "    sum\n",
        "}\n",
        "assert.assert(nested() == 6, \"nested while executes 3 x 2\")\n",
    );

    // Act
    assert_native_matches_vm(source, "nested_while");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_loop_local_update_matches_vm() {
    // Arrange
    let source = concat!(
        "use std.assert\n",
        "loop_update: () -> Int = {\n",
        "    mut i = 0\n",
        "    while i < 3 {\n",
        "        i = i + 1\n",
        "    }\n",
        "    i\n",
        "}\n",
        "assert.assert(loop_update() == 3, \"loop Local update\")\n",
    );

    // Act
    assert_native_matches_vm(source, "loop_update");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}

#[test]
fn test_native_cross_block_value_matches_vm() {
    // Arrange
    let source = concat!(
        "use std.assert\n",
        "cross: () -> Int = {\n",
        "    v = 21\n",
        "    mut i = 0\n",
        "    while i < 2 {\n",
        "        i = i + 1\n",
        "    }\n",
        "    v\n",
        "}\n",
        "assert.assert(cross() == 21, \"cross-block Value direct use\")\n",
    );

    // Act
    assert_native_matches_vm(source, "cross_value");

    // Assert
    // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
}
