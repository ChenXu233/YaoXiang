//! CLI 子命令端到端测试（子进程级）
//!
//! 通过 `CARGO_BIN_EXE_yaoxiang-rs` 调用编译出来的二进制，
//! 验证用户真实路径：命令行参数解析、退出码、stdout/stderr。
//!
//! 规范来源：
//! - RFC-014: 包管理系统 (init/new/add/rm/install/list/update)
//! - RFC-029f: 编译目标角色与入口语义（Bin 入口按绑定存在性判定，#388 定案）
//! - docs/src/design/language-spec.md: 执行与编译章节
//! - docs/src/dev/test-specification.md §集成测试规范规则 9.1: E2E 三条路径
//! - docs/superpowers/specs/2026-07-26-issue231-bytecode-run-magic-probe-design.md: 魔数探针
//! 覆盖命令：run / build / check / init
//! 函数级 API 契约见 `cli.rs`，本文件只验证"二进制入口"行为。

#![cfg(feature = "cli")]

use std::path::PathBuf;
use std::process::{Command, Stdio};
use tempfile::TempDir;

/// 编译产物路径（cargo 在测试构建时注入）
fn yx_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_yaoxiang-rs"))
}

/// 在临时目录写一个 .yx 源文件
///
/// T4 入口语义：Script 模式下 `main` 不再隐式执行，想跑得写 `main()`。
/// 本 helper 经 `fixture::with_main_invoked` 适配：只对**定义了 main 但未调用**
/// 的夹具追加调用，使它们真正执行；未定义 main 的源（如故意写坏的语法用例）
/// 原样写入，不会因追加而掩盖错误。
fn write_yx(
    dir: &std::path::Path,
    name: &str,
    content: &str,
) -> PathBuf {
    let content = crate::fixture::with_main_invoked_in(dir, content);
    let path = dir.join(name);
    std::fs::write(&path, content).unwrap_or_else(|e| panic!("write {name}: {e}"));
    path
}

/// 跑一个子进程，捕获 stdout/stderr，返回 (退出码, stdout, stderr)
fn run_yx(
    args: &[&str],
    cwd: &std::path::Path,
) -> (i32, String, String) {
    run_yx_env(args, cwd, &[])
}

/// 同上，但可注入环境变量（用于验证 `YAOXIANG_LANG` 语言选择）
fn run_yx_env(
    args: &[&str],
    cwd: &std::path::Path,
    envs: &[(&str, &str)],
) -> (i32, String, String) {
    let mut cmd = Command::new(yx_bin());
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let output = cmd
        .output()
        .unwrap_or_else(|e| panic!("failed to spawn yaoxiang: {e}"));
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    (code, stdout, stderr)
}

// run 命令 — 退出码契约：成功 0，编译/运行错误 1
// 规范来源：language-spec.md 执行章节

#[test]
fn test_e2e_run_valid_program_exits_zero() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(tmp.path(), "ok.yx", "main = () => { print(42) }");

    // Act
    let (code, stdout, _stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "valid program should exit 0");
    assert!(
        stdout.contains("42"),
        "stdout should contain program output, got: {stdout:?}"
    );
}

#[test]
fn test_e2e_run_compile_error_exits_nonzero() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(tmp.path(), "bad.yx", "x: Int = ");

    // Act
    let (code, _stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_ne!(code, 0, "compile error should exit non-zero");
    assert!(
        !stderr.is_empty(),
        "stderr should have error diagnostics on compile error"
    );
}

#[test]
fn test_e2e_run_nonexistent_file_exits_nonzero() {
    // Arrange
    let tmp = TempDir::new().unwrap();

    // Act
    let (code, _stdout, _stderr) = run_yx(&["run", "/nonexistent/path.yx"], tmp.path());

    // Assert
    assert_ne!(code, 0, "missing file should exit non-zero");
}

// run 命令 + .42 字节码文件
// 规范来源：design spec — 魔数探针判定字节码 vs 源码 (issue #231)

#[test]
fn test_e2e_run_42_file() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(tmp.path(), "prog.yx", "main = () => { print(42) }");
    let out = tmp.path().join("prog.42");

    // 先 build
    let (code, _, _) = run_yx(
        &[
            "build",
            "--emit",
            "bytecode",
            src.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ],
        tmp.path(),
    );
    assert_eq!(code, 0, "build should succeed before running .42 file");

    // Act: run .42 文件
    let (code, stdout, stderr) = run_yx(&["run", out.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "run .42 should exit 0; stderr: {stderr:?}");
    assert!(
        stdout.contains("42"),
        "stdout should contain program output, got: {stdout:?}"
    );
}

#[test]
fn test_e2e_run_bytecode_by_content_not_extension() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(tmp.path(), "prog.yx", "main = () => { print(1) }");
    let out_42 = tmp.path().join("prog.42");
    let out_bin = tmp.path().join("prog.bin");

    // 先 build 为 .42，再 cp 为 .bin（无 .42 扩展名）
    let (code, _, _) = run_yx(
        &[
            "build",
            "--emit",
            "bytecode",
            src.to_str().unwrap(),
            "-o",
            out_42.to_str().unwrap(),
        ],
        tmp.path(),
    );
    assert_eq!(
        code, 0,
        "build should succeed before testing content-based detection"
    );
    std::fs::copy(&out_42, &out_bin).expect("copy .42 to .bin");

    // Act: run .bin 文件（无 .42 扩展名）
    let (code, stdout, stderr) = run_yx(&["run", out_bin.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(
        code, 0,
        "run .bin (with YXBC magic) should exit 0; stderr: {stderr:?}"
    );
    assert!(
        stdout.contains("1"),
        "stdout should contain program output, got: {stdout:?}"
    );
}

#[test]
fn test_e2e_run_non_42_binary_file_exits_nonzero() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let not_bytecode = tmp.path().join("not_bytecode.bin");
    std::fs::write(&not_bytecode, b"garbage data that is not bytecode").expect("write garbage");

    // Act
    let (code, _stdout, stderr) = run_yx(&["run", not_bytecode.to_str().unwrap()], tmp.path());

    // Assert
    assert_ne!(code, 0, "non-bytecode binary should exit non-zero");
    assert!(
        !stderr.is_empty(),
        "stderr should have error diagnostics: {stderr:?}"
    );
}

// build 命令 — 退出码契约 + 输出文件存在性
// 规范来源：language-spec.md 编译章节

#[test]
fn test_e2e_build_valid_source_produces_bytecode_file() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(tmp.path(), "prog.yx", "main = () => { print(1) }");
    let out = tmp.path().join("prog.42");

    // Act
    let (code, _stdout, _stderr) = run_yx(
        &[
            "build",
            "--emit",
            "bytecode",
            src.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ],
        tmp.path(),
    );

    // Assert
    assert_eq!(code, 0, "build on valid source should exit 0");
    assert!(out.exists(), "bytecode output file should exist");
    assert!(
        out.metadata().unwrap().len() > 0,
        "bytecode file should not be empty"
    );
}

#[test]
fn test_e2e_build_compile_error_exits_nonzero() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(tmp.path(), "bad.yx", "x: Int = ");
    let out = tmp.path().join("bad.42");

    // Act
    let (code, _stdout, _stderr) = run_yx(
        &[
            "build",
            "--emit",
            "bytecode",
            src.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ],
        tmp.path(),
    );

    // Assert
    assert_ne!(code, 0, "build on compile error should exit non-zero");
    assert!(
        !out.exists(),
        "bytecode file should not be produced on compile error"
    );
}

// check 命令 — 退出码契约：无错 0，有错 1，无 .yx 文件 2
// 规范来源：language-spec.md 类型检查章节

#[test]
fn test_e2e_check_valid_file_exits_zero() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(tmp.path(), "ok.yx", "main = () => { x = 1 }");

    // Act
    let (code, _stdout, _stderr) = run_yx(&["check", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "check on valid file should exit 0");
}

#[test]
fn test_e2e_check_type_error_exits_one() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(tmp.path(), "bad.yx", "x: Int = \"not an int\"");

    // Act
    let (code, _stdout, stderr) = run_yx(&["check", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 1, "check on type error should exit 1");
    assert!(
        !stderr.is_empty(),
        "stderr should contain diagnostics on type error"
    );
}

#[test]
fn test_e2e_check_nonexistent_file_exits_nonzero() {
    // Arrange
    let tmp = TempDir::new().unwrap();

    // Act
    let (code, _stdout, _stderr) = run_yx(&["check", "/nonexistent/path.yx"], tmp.path());

    // Assert
    assert_ne!(code, 0, "check on missing file should exit non-zero");
}

// check 命令 — 警告通道（#321 M2 / 定案 B）
// 验收契约：触发 W 码的源文件编译成功（exit 0）且输出 `warning[W####]`；
// `--deny-warnings` 将警告升级为失败（exit 1）。

#[test]
fn test_e2e_check_unused_private_fn_warns_but_exits_zero() {
    // Arrange: 函数无任何引用 → W1001（RFC-029g 后无 pub 豁免；引用池未命中）
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "dead_fn.yx",
        "dead_fn = (x: Int) => x\nmain = () => { x = 1 }",
    );

    // Act
    let (code, _stdout, stderr) = run_yx(&["check", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "存在警告不构成错误，check 应 exit 0");
    assert!(
        stderr.contains("warning [W1001]"),
        "stderr 应含 warning[W1001] 前缀渲染，实际: {stderr:?}"
    );
}

// run 命令 — 项目模式警告面的「项目内文件」过滤（#578）
//
// 病史：find_project_root 对相对入口（run main.yx，cwd = 项目根）返回空路径，
// 消费方 canonicalize("") 失败后退化为空路径；Path::starts_with("") 对任意
// 路径恒真，std 虚拟单元 <std/list> 被判成项目内文件，run 对 std 内部函数
// 误报 23-25 条 W1001（check 链入口恒为绝对路径，不复现）。
// 判据双面：std 内部函数不得报；项目内真正的未引用函数仍须报。

#[test]
fn test_e2e_run_project_relative_entry_reports_only_project_dead_code() {
    // Arrange：项目模式 + 相对入口（#578 触发形态）
    let tmp = TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("yaoxiang.toml"),
        "[package]\nname = \"w1001-scope\"\nversion = \"0.1.0\"\n\n[run]\nmain = \"main.yx\"\n",
    )
    .expect("写 manifest");
    std::fs::write(
        tmp.path().join("main.yx"),
        "dead_fn = () => { 1 }\nmain = () => { 1 }\n",
    )
    .expect("写入口");

    // Act
    let (code, _stdout, stderr) = run_yx(&["run", "main.yx"], tmp.path());

    // Assert
    assert_eq!(code, 0, "警告不阻断运行，run 应 exit 0: {stderr}");
    assert_eq!(
        stderr.matches("warning [W1001]").count(),
        1,
        "只有项目内的 dead_fn 可报 W1001；std 虚拟单元不在项目内（#578）: {stderr}"
    );
    assert!(
        stderr.contains("unused function: 'dead_fn'"),
        "项目内未引用函数仍须报 W1001（过滤面不得整体关掉）: {stderr}"
    );
}

#[test]
fn test_e2e_check_unused_import_warns_but_exits_zero() {
    // Arrange: 整模块导入且未被引用 → W1003
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "dead_import.yx",
        "use std.io\nmain = () => { x = 1 }",
    );

    // Act
    let (code, _stdout, stderr) = run_yx(&["check", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "存在警告不构成错误，check 应 exit 0");
    assert!(
        stderr.contains("warning [W1003]"),
        "stderr 应含 warning[W1003] 前缀渲染，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_unused_private_method_warns_but_exits_zero() {
    // Arrange: 私有方法绑定无任何引用 → W1005（接收者已算类型引用，不连带 W1002）
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "dead_method.yx",
        "Widget: Type = { name: String }\nWidget.render: (self: &Widget) -> Void = {}\nmain = () => { x = 1 }",
    );

    // Act
    let (code, _stdout, stderr) = run_yx(&["check", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "存在警告不构成错误，check 应 exit 0");
    assert!(
        stderr.contains("warning [W1005]"),
        "stderr 应含 warning[W1005] 前缀渲染，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_deny_warnings_exits_one() {
    // Arrange: 同一警告文件，--deny-warnings 升级为失败（CI 严格模式）
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "dead_fn.yx",
        "dead_fn = (x: Int) => x\nmain = () => { x = 1 }",
    );

    // Act
    let (code, _stdout, _stderr) = run_yx(
        &["check", "--deny-warnings", src.to_str().unwrap()],
        tmp.path(),
    );

    // Assert
    assert_eq!(code, 1, "--deny-warnings 存在警告时应以非零码退出");
}

#[test]
fn test_e2e_check_deny_warnings_clean_file_exits_zero() {
    // Arrange: 无警告文件在 --deny-warnings 下仍应通过
    let tmp = TempDir::new().unwrap();
    let src = write_yx(tmp.path(), "clean.yx", "main = () => { x = 1 }");

    // Act
    let (code, _stdout, _stderr) = run_yx(
        &["check", "--deny-warnings", src.to_str().unwrap()],
        tmp.path(),
    );

    // Assert
    assert_eq!(code, 0, "无警告文件在 --deny-warnings 下应 exit 0");
}

// check 命令 — `--allow` W 码逐条抑制（issue #499，用户 2026-10-24 裁决 A / 2026-11-20 甲案）
// 契约：`--allow <CODE>` 只抑制指定码——该码不输出、不计入 warning_count、
// 不触发 `--deny-warnings` / `--deny-shadowing` 升级；其他码照常；未知码与
// 非 W 族码 = 参数错误（clap exit 2）。抑制语义 = 对用户完全不可见，过滤闸
// 单点在 `run_check_command_once`（先过滤后消费）。
// 对照锚：`test_e2e_check_without_allow_prints_and_counts_all_warnings` 钉住
// 不带 flag 的逐字基线；本文件上方既有 W1001/W1003/`--deny-warnings` 锚
// 与下方补齐的 `--deny-shadowing` 锚共同守住零漂移。

#[test]
fn test_e2e_check_without_allow_prints_and_counts_all_warnings() {
    // Arrange: 双码夹具（W1001 死函数 + W1003 未使用导入）
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "two_codes.yx",
        "use std.io\ndead_fn = (x: Int) => x\nmain = () => { x = 1 }",
    );

    // Act: 不带 --allow（对照面——过滤闸必须对此形态零行为变化）
    let (code, _stdout, stderr) = run_yx(&["check", src.to_str().unwrap()], tmp.path());

    // Assert: 两码照常输出且都计入摘要
    assert_eq!(code, 0, "存在警告不构成错误，check 应 exit 0");
    assert!(
        stderr.contains("warning [W1001]"),
        "不带 --allow 时 W1001 应照常输出，实际: {stderr:?}"
    );
    assert!(
        stderr.contains("warning [W1003]"),
        "不带 --allow 时 W1003 应照常输出，实际: {stderr:?}"
    );
    assert!(
        stderr.contains("Summary: 0 error(s), 2 warning(s)"),
        "不带 --allow 时两码都计入 warning_count，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_allow_suppresses_named_code_only_and_count() {
    // Arrange: 双码夹具（W1001 死函数 + W1003 未使用导入）
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "two_codes.yx",
        "use std.io\ndead_fn = (x: Int) => x\nmain = () => { x = 1 }",
    );

    // Act: --allow W1001。参数序：变参 flag（num_args = 1..）置于位置参数
    // 之后——空格形式在前会把位置参数吞进值表（--exclude 同款先例，见
    // test_e2e_check_explicit_path_under_target_is_honored 的参数序注释）
    let (code, _stdout, stderr) = run_yx(
        &["check", src.to_str().unwrap(), "--allow", "W1001"],
        tmp.path(),
    );

    // Assert: W1001 不输出、不计数；未被允许的 W1003 照常
    assert_eq!(code, 0, "--allow 不改变其余警告的退出码语义");
    assert!(
        !stderr.contains("warning [W1001]"),
        "被允许的码 W1001 应完全不输出，实际: {stderr:?}"
    );
    assert!(
        stderr.contains("warning [W1003]"),
        "未被允许的码 W1003 应照常输出，实际: {stderr:?}"
    );
    assert!(
        stderr.contains("Summary: 0 error(s), 1 warning(s)"),
        "被允许的码不计入 warning_count（摘要只剩 W1003 一条），实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_allow_equals_form_works_before_path() {
    // Arrange: 单码夹具（仅 W1001）。裁决验收例的调用形态
    // `check --allow=W1007 <项目>`——等号形式单值不吞后续位置参数
    // （空格形式在前会吞，见 --exclude 先例实测与本文件参数序注释）
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "only1001.yx",
        "dead_fn = (x: Int) => x\nmain = () => { x = 1 }",
    );

    // Act
    let (code, _stdout, stderr) = run_yx(
        &["check", "--allow=W1001", src.to_str().unwrap()],
        tmp.path(),
    );

    // Assert
    assert_eq!(code, 0, "等号形式的 --allow 应正常抑制，实际: {stderr:?}");
    assert!(
        !stderr.contains("warning [W1001]"),
        "等号形式 --allow=W1001 应使 W1001 不输出，实际: {stderr:?}"
    );
    assert!(
        stderr.contains("Summary: 0 error(s), 0 warning(s)"),
        "等号形式 --allow=W1001 应使 W1001 不计数，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_allow_repeatable_flag_suppresses_all_named_codes() {
    // Arrange: 双码夹具（W1001 死函数 + W1003 未使用导入）。裁决原文「可重复」
    // 分支（#499，2026-10-24 裁决 A：CLI 级 --allow=<CODE>（可重复））的行为
    // 锚——help 文本示例形态（--allow W1007 --allow W1003）由此获得 e2e 钉
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "two_codes.yx",
        "use std.io\ndead_fn = (x: Int) => x\nmain = () => { x = 1 }",
    );

    // Act: 两个 --allow 各带一码——可重复 flag 形态
    let (code, _stdout, stderr) = run_yx(
        &[
            "check",
            src.to_str().unwrap(),
            "--allow",
            "W1001",
            "--allow",
            "W1003",
        ],
        tmp.path(),
    );

    // Assert: 两码都被抑制——不输出、不计数
    assert_eq!(code, 0, "可重复形态下两码全抑制，应 exit 0");
    assert!(
        !stderr.contains("warning [W1001]"),
        "可重复形态下 W1001 应不输出，实际: {stderr:?}"
    );
    assert!(
        !stderr.contains("warning [W1003]"),
        "可重复形态下 W1003 应不输出，实际: {stderr:?}"
    );
    assert!(
        stderr.contains("Summary: 0 error(s), 0 warning(s)"),
        "可重复形态下两码都不计入 warning_count，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_allow_space_multi_value_suppresses_all_named_codes() {
    // Arrange: 双码夹具（W1001 死函数 + W1003 未使用导入）。num_args = 1..
    // 空格多值形态（--exclude 同款先例，#499 甲案）——单个 --allow 后跟
    // 两个码值，两码都进抑制表
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "two_codes.yx",
        "use std.io\ndead_fn = (x: Int) => x\nmain = () => { x = 1 }",
    );

    // Act: 单个 --allow 带两个空格分隔的码。参数序：变参 flag 置于位置参数
    // 之后——空格形式在前会把位置参数吞进值表（见上方 --allow W1001 锚的
    // 参数序注释）
    let (code, _stdout, stderr) = run_yx(
        &["check", src.to_str().unwrap(), "--allow", "W1001", "W1003"],
        tmp.path(),
    );

    // Assert: 两码都被抑制——不输出、不计数
    assert_eq!(code, 0, "空格多值形态下两码全抑制，应 exit 0");
    assert!(
        !stderr.contains("warning [W1001]"),
        "空格多值形态下 W1001 应不输出，实际: {stderr:?}"
    );
    assert!(
        !stderr.contains("warning [W1003]"),
        "空格多值形态下 W1003 应不输出，实际: {stderr:?}"
    );
    assert!(
        stderr.contains("Summary: 0 error(s), 0 warning(s)"),
        "空格多值形态下两码都不计入 warning_count，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_allow_with_deny_warnings_exits_zero_when_only_allowed_code() {
    // Arrange: 单码夹具（仅 W1001）。裁决钉住的组合：
    // `--deny-warnings --allow=W1007`——抑制语义 = 完全不可见 ⇒ 升级判定
    // 看到的 warning_count 已不含被允许的码
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "only1001.yx",
        "dead_fn = (x: Int) => x\nmain = () => { x = 1 }",
    );

    // Act
    let (code, _stdout, stderr) = run_yx(
        &[
            "check",
            "--deny-warnings",
            src.to_str().unwrap(),
            "--allow",
            "W1001",
        ],
        tmp.path(),
    );

    // Assert
    assert_eq!(
        code, 0,
        "--deny-warnings --allow W1001：被允许的码不触发升级，应 exit 0；stderr: {stderr:?}"
    );
    assert!(
        stderr.contains("Summary: 0 error(s), 0 warning(s)"),
        "计数在升级判定前已被过滤，摘要应为零警告，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_allow_with_deny_warnings_exits_one_for_unallowed_code() {
    // Arrange: 双码夹具，只允许 W1001
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "two_codes.yx",
        "use std.io\ndead_fn = (x: Int) => x\nmain = () => { x = 1 }",
    );

    // Act
    let (code, _stdout, stderr) = run_yx(
        &[
            "check",
            "--deny-warnings",
            src.to_str().unwrap(),
            "--allow",
            "W1001",
        ],
        tmp.path(),
    );

    // Assert: 未被允许的 W1003 仍触发 --deny-warnings 升级
    assert_eq!(
        code, 1,
        "未被允许的 W1003 仍应触发 --deny-warnings 升级；stderr: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_allow_unknown_code_is_rejected() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(tmp.path(), "ok.yx", "main = () => { x = 1 }");

    // Act: 未知码——静默忽略会让 typo 后的 flag 毫无效果，故设计为参数错误
    let (code, _stdout, stderr) = run_yx(
        &["check", src.to_str().unwrap(), "--allow", "W9999"],
        tmp.path(),
    );

    // Assert: clap 参数错误 exit 2，消息点名未知码
    assert_eq!(code, 2, "未知码必须是参数错误（clap exit 2）");
    assert!(
        stderr.contains("unknown diagnostic code 'W9999'"),
        "错误消息应点名未知码，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_allow_error_family_code_is_rejected() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(tmp.path(), "ok.yx", "main = () => { x = 1 }");

    // Act: 非 W 族码——--allow 是 W 码抑制机制，错误不可被 CLI 旗标静音
    let (code, _stdout, stderr) = run_yx(
        &["check", src.to_str().unwrap(), "--allow", "E1001"],
        tmp.path(),
    );

    // Assert: clap 参数错误 exit 2，消息说明只接受 W 族
    assert_eq!(code, 2, "E 族码必须是参数错误（clap exit 2）");
    assert!(
        stderr.contains("not a W-family warning code"),
        "错误消息应说明 --allow 只接受 W 族码，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_deny_shadowing_upgrades_w1006_to_failure() {
    // Arrange: 本地模块 foo.yx + vendor 中同名包目录 ⇒ W1006 遮蔽（RFC-014）。
    // 本 flag 此前无 e2e 覆盖——随 #499 过滤闸入库补齐对照锚：过滤闸位于
    // --deny-shadowing 判定之前，本锚钉住其既有行为零漂移
    let tmp = TempDir::new().unwrap();
    let proj = tmp.path().join("proj");
    std::fs::create_dir_all(proj.join(".yaoxiang").join("vendor").join("foo-1.0.0"))
        .expect("create vendor package dir");
    std::fs::write(
        proj.join("yaoxiang.toml"),
        "[package]\nname = \"proj\"\nversion = \"0.1.0\"\n",
    )
    .expect("write manifest");
    std::fs::write(proj.join("foo.yx"), "helper = () => 42\n").expect("write foo.yx");
    let main_yx = proj.join("main.yx");
    std::fs::write(
        &main_yx,
        "use foo\n\nmain = () => { print(foo.helper()) }\n",
    )
    .expect("write main.yx");

    // Act: ① 不带 flag（W1006 是普通警告）② --deny-shadowing（升级为失败）
    let (code_plain, _out_plain, stderr_plain) =
        run_yx(&["check", main_yx.to_str().unwrap()], &proj);
    let (code_deny, _out_deny, stderr_deny) = run_yx(
        &["check", main_yx.to_str().unwrap(), "--deny-shadowing"],
        &proj,
    );

    // Assert
    assert_eq!(
        code_plain, 0,
        "W1006 是警告，不带 flag 不阻断退出码；stderr: {stderr_plain:?}"
    );
    assert!(
        stderr_plain.contains("warning [W1006]"),
        "遮蔽应先以 W1006 警告呈现，实际: {stderr_plain:?}"
    );
    assert_ne!(code_deny, 0, "--deny-shadowing 应以非零码退出");
    assert!(
        stderr_deny.contains("shadow vendored dependencies"),
        "--deny-shadowing 失败消息应说明原因，实际: {stderr_deny:?}"
    );
}

#[test]
fn test_e2e_check_allow_with_deny_shadowing_exits_zero_when_only_allowed_code() {
    // Arrange: 与上方 deny-shadowing 对照锚同一夹具——本地模块 foo.yx + vendor
    // 同名包目录 ⇒ W1006 遮蔽（RFC-014）。#499 过滤闸（suppress_codes，先于
    // --deny-shadowing 消费面）吞掉被允许的 W1006 后，遮蔽计数为 0，升级
    // 判定不应触发——单点闸的交互面由此钉住
    let tmp = TempDir::new().unwrap();
    let proj = tmp.path().join("proj");
    std::fs::create_dir_all(proj.join(".yaoxiang").join("vendor").join("foo-1.0.0"))
        .expect("create vendor package dir");
    std::fs::write(
        proj.join("yaoxiang.toml"),
        "[package]\nname = \"proj\"\nversion = \"0.1.0\"\n",
    )
    .expect("write manifest");
    std::fs::write(proj.join("foo.yx"), "helper = () => 42\n").expect("write foo.yx");
    let main_yx = proj.join("main.yx");
    std::fs::write(
        &main_yx,
        "use foo\n\nmain = () => { print(foo.helper()) }\n",
    )
    .expect("write main.yx");

    // Act: --deny-shadowing 与 --allow W1006 组合——被允许的码必须同样逃过
    // 升级判定（抑制 = 对全部消费面不可见）
    let (code, _stdout, stderr) = run_yx(
        &[
            "check",
            "--deny-shadowing",
            main_yx.to_str().unwrap(),
            "--allow",
            "W1006",
        ],
        &proj,
    );

    // Assert: W1006 被抑制后无遮蔽可升级，exit 0
    assert_eq!(
        code, 0,
        "--allow W1006 抑制后 --deny-shadowing 无遮蔽可升级，应 exit 0；stderr: {stderr:?}"
    );
    assert!(
        !stderr.contains("warning [W1006]"),
        "被允许的码 W1006 应完全不输出，实际: {stderr:?}"
    );
    assert!(
        !stderr.contains("shadow vendored dependencies"),
        "W1006 被抑制后不应出现 --deny-shadowing 失败消息，实际: {stderr:?}"
    );
    assert!(
        stderr.contains("Summary: 0 error(s), 0 warning(s)"),
        "被允许的码不计入 warning_count（计数面同样先过滤），实际: {stderr:?}"
    );
}

// init 命令 — 目录结构契约 + 退出码
// 规范来源：RFC-014 包管理系统 — 项目初始化

#[test]
fn test_e2e_init_binary_project_creates_expected_files() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let project_dir = tmp.path().join("my_app");

    // Act
    let (code, _stdout, _stderr) = run_yx(&["init", "my_app"], tmp.path());

    // Assert
    assert_eq!(code, 0, "init should exit 0 on success");
    assert!(
        project_dir.join("src/main.yx").exists(),
        "should have src/main.yx"
    );
    assert!(
        project_dir.join("yaoxiang.toml").exists(),
        "should have yaoxiang.toml"
    );
    assert!(
        project_dir.join("yaoxiang.lock").exists(),
        "should have yaoxiang.lock"
    );
    assert!(
        project_dir.join(".gitignore").exists(),
        "should have .gitignore"
    );
    assert!(
        !project_dir.join("src/lib.yx").exists(),
        "binary project should not have src/lib.yx"
    );
}

/// init 模板的 `main = () => { ... }` 必须能直接 run——Bin 模式入口要求函数
/// 形态，值块形态（`main = { ... }`，初始化期求值）会被 E3021 拒绝。
/// 模板曾生成值块形态，开箱即坏（E3021），此测试防回归。
#[test]
fn test_e2e_init_template_main_runs_out_of_box() {
    // Arrange - init 默认（binary）项目
    let tmp = TempDir::new().unwrap();
    let project_dir = tmp.path().join("boot_app");
    let (code, _stdout, _stderr) = run_yx(&["init", "boot_app"], tmp.path());
    assert_eq!(code, 0, "init should succeed");

    let main_yx = project_dir.join("src/main.yx");

    // Act - 模板原样 run
    let (code, stdout, stderr) = run_yx(&["run", main_yx.to_str().unwrap()], tmp.path());

    // Assert - 零修改可运行且打印问候（问候文本随项目名变化）
    assert_eq!(
        code, 0,
        "template main should run out of box, stderr: {stderr:?}"
    );
    assert!(
        stdout.contains("boot_app"),
        "should print greeting, stdout: {stdout:?}"
    );
}

#[test]
fn test_e2e_init_library_project_creates_lib_yx() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let project_dir = tmp.path().join("my_lib");

    // Act
    let (code, _stdout, _stderr) = run_yx(&["init", "my_lib", "--lib"], tmp.path());

    // Assert
    assert_eq!(code, 0, "init --lib should exit 0");
    assert!(
        project_dir.join("src/lib.yx").exists(),
        "library should have src/lib.yx"
    );
    assert!(
        !project_dir.join("src/main.yx").exists(),
        "library project should not have src/main.yx"
    );
}

#[test]
fn test_e2e_init_on_existing_directory_exits_nonzero() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let existing = tmp.path().join("dup");
    std::fs::create_dir_all(&existing).unwrap();
    std::fs::write(existing.join("placeholder.txt"), "").unwrap();

    // Act
    let (code, _stdout, stderr) = run_yx(&["init", "dup"], tmp.path());

    // Assert
    assert_ne!(code, 0, "init on existing dir should exit non-zero");
    assert!(!stderr.is_empty(), "stderr should explain why init failed");
}

// RFC-029f：编译目标角色与导入面语义（check 命令端到端）

/// 写一个最小的 yaoxiang.toml（[package] 头）
fn write_manifest(
    dir: &std::path::Path,
    name: &str,
    extra: &str,
) {
    std::fs::write(
        dir.join("yaoxiang.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n{extra}"),
    )
    .unwrap();
}

#[test]
fn test_e2e_check_bin_role_reports_unused_fn() {
    // Arrange: 无声明面项目——含 main 且无人 use 的入口文件推断为 Bin，
    // 其未使用的顶层函数可报（RFC-029f 角色语义；RFC-029g 前 pub 豁免时此测试红）
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "");
    let src = write_yx(
        tmp.path(),
        "main.yx",
        "dead_api = (x: Int) => x\nmain = () => { x = 1 }",
    );

    // Act
    let (code, _stdout, stderr) = run_yx(&["check", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "警告不构成错误，check 应 exit 0");
    assert!(
        stderr.contains("W1001"),
        "Bin 角色未使用的顶层函数应报 W1001，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_lib_file_unused_fn_reports() {
    // Arrange: [lib] 声明的库文件——RFC-029g 后不再有 pub 绝对豁免，
    // 未被任何文件引用的 lib_dead 应报（引用池只救活 lib_fn）
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "[lib]\npath = \"lib.yx\"\n");
    let _main = write_yx(
        tmp.path(),
        "main.yx",
        "use lib\nmain = () => { lib.lib_fn(1) }",
    );
    let lib = write_yx(
        tmp.path(),
        "lib.yx",
        "lib_fn = (x: Int) => x\nlib_dead = (y: Int) => y",
    );

    // Act
    let (code, _stdout, stderr) = run_yx(&["check", lib.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0);
    assert!(
        stderr.contains("W1001") && stderr.contains("lib_dead"),
        "引用池未命中的 Lib 顶层函数应报 W1001，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_tests_dir_exempt_from_dead_code() {
    // Arrange: tests/ 目录文件是 Test 角色——不参与死代码判定
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "");
    let _main = write_yx(tmp.path(), "main.yx", "main = () => { x = 1 }");
    let test_file = tmp.path().join("tests");
    std::fs::create_dir(&test_file).unwrap();
    let test_src = test_file.join("util_test.yx");
    std::fs::write(&test_src, "helper = (x: Int) => x\nmain = () => { x = 1 }").unwrap();

    // Act: check 目录——tests/ 下的文件作为入口被检查
    let (code, _stdout, stderr) = run_yx(&["check", tmp.path().to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0);
    assert!(
        !stderr.contains("W1001"),
        "Test 角色文件不应报死代码警告，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_vendor_import_surface_allows_exported() {
    // Arrange: vendor 依赖声明 [exports] 只露 src/dep.yx——
    // use dep（导出面内）应正常解析
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "");
    let dep = tmp.path().join(".yaoxiang/vendor/dep-0.1.0");
    std::fs::create_dir_all(dep.join("src")).unwrap();
    write_manifest(&dep, "dep", "[exports]\n\".\" = \"src/dep.yx\"\n");
    std::fs::write(dep.join("src/dep.yx"), "api = (x: Int) => x").unwrap();
    std::fs::write(dep.join("src/hidden.yx"), "secret = (x: Int) => x").unwrap();
    let src = write_yx(
        tmp.path(),
        "main.yx",
        "use dep\nmain = () => { dep.api(1) }",
    );

    // Act
    let (code, _stdout, stderr) = run_yx(&["check", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "导出面内的 use 应正常解析，实际: {stderr:?}");
}

#[test]
fn test_e2e_check_vendor_import_surface_blocks_hidden() {
    // Arrange: use dep.hidden 不在依赖包导出面内 → 模块未找到（越界不可见）
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "");
    let dep = tmp.path().join(".yaoxiang/vendor/dep-0.1.0");
    std::fs::create_dir_all(dep.join("src")).unwrap();
    write_manifest(&dep, "dep", "[exports]\n\".\" = \"src/dep.yx\"\n");
    std::fs::write(dep.join("src/dep.yx"), "api = (x: Int) => x").unwrap();
    std::fs::write(dep.join("src/hidden.yx"), "secret = (x: Int) => x").unwrap();
    let src = write_yx(
        tmp.path(),
        "main.yx",
        "use dep.hidden\nmain = () => { x = 1 }",
    );

    // Act
    let (code, _stdout, stderr) = run_yx(&["check", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_ne!(code, 0, "越界 use 应失败");
    assert!(
        stderr.contains("E5001"),
        "越界 use 应报既有 module_not_found（E5001），实际: {stderr:?}"
    );
}

// RFC-029f Phase 2：Internal pub 收紧 + [tool.test] patterns 级 Test 判定

#[test]
fn test_e2e_check_internal_unused_fn_reports() {
    // Arrange: internal.yx 无人 use、无 main → Internal 角色；其顶层函数无引用
    // （RFC-029f 包内 use 图不可达即报）
    //
    // 声明面（#334）：引用池的根 = 包目标。本夹具补 `[run].main`
    // 指向入口文件，成为 RFC-029f 意义上的合法包——池 = 入口 discover_with_used
    // 的编译集（main.yx 未 use internal.yx ⇒ internal 仍不在包内 use 图里）。
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "[run]\nmain = \"main.yx\"\n");
    let _main = write_yx(tmp.path(), "main.yx", "main = () => { x = 1 }");
    let internal = write_yx(
        tmp.path(),
        "internal.yx",
        "orphan = (x: Int) => x\nconst_used = 1",
    );

    // Act: 单文件入口检查 internal.yx
    let (code, _stdout, stderr) = run_yx(&["check", internal.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0);
    assert!(
        stderr.contains("W1001"),
        "Internal 角色未被引用的顶层函数应报 W1001，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_internal_fn_used_elsewhere_alive() {
    // Arrange: 同样的顶层定义，但被其他文件具名导入并调用——引用池的根 =
    // **包目标**（#334「包内 use 图」）：本夹具补 `[run].main`
    // 指向入口文件，池 = 入口 discover_with_used 的编译集，于是使用方（入口
    // 文件）不在被检文件的发现集里也能救活这条定义。
    // （旧实现靠项目根目录递归扫描达成同一效果；本轮把扫描面改成编译面——
    // 目录里从未参与编译的文件不再算消费者，见 RFC-029f 缺陷 1。）
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "[run]\nmain = \"main.yx\"\n");
    let _main = write_yx(
        tmp.path(),
        "main.yx",
        "use internal.{util}\nmain = () => { util(1) }",
    );
    let internal = write_yx(tmp.path(), "internal.yx", "util = (x: Int) => x");

    // Act
    let (code, _stdout, stderr) = run_yx(&["check", internal.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0);
    assert!(
        !stderr.contains("W1001"),
        "被包内其他文件使用的 Internal 顶层函数不应报，实际: {stderr:?}"
    );
}

#[test]
fn test_e2e_check_custom_test_patterns() {
    // Arrange: [tool.test] 自定义 patterns 指向 checks/ 目录——
    // 该目录下文件按 Test 角色处理（不参与死代码判定）
    let tmp = TempDir::new().unwrap();
    write_manifest(
        tmp.path(),
        "app",
        "[tool.test]\npatterns = [\"checks/**/*.yx\"]\n",
    );
    let _main = write_yx(tmp.path(), "main.yx", "main = () => { x = 1 }");
    let checks = tmp.path().join("checks");
    std::fs::create_dir(&checks).unwrap();
    let guard = checks.join("guard.yx");
    std::fs::write(&guard, "ensure = (x: Int) => x\nmain = () => { x = 1 }").unwrap();

    // Act
    let (code, _stdout, stderr) = run_yx(&["check", guard.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0);
    assert!(
        !stderr.contains("W1001"),
        "自定义 patterns 命中的文件应按 Test 角色豁免，实际: {stderr:?}"
    );
}

// dump 命令 — 字节码 ↔ 源码行对照（RFC-034 阶段零：ip→span 映射可见）

#[test]
fn test_e2e_dump_annotates_instructions_with_source_line() {
    // Arrange: 单文件模式 module.source_files 为空，translator 固定 file_id 0，
    // 文件名退化为 <src>；io.println(1) 落在第 4 行第 15 列。
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "loc.yx",
        "use std.io\n\nmain = () => {\n    io.println(1)\n}\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["dump", src.to_str().unwrap()], tmp.path());

    // Assert: dump 走 tracing（stdout sink）
    assert_eq!(code, 0, "dump should exit 0; stderr: {stderr:?}");
    assert!(
        stdout.contains("CallNative"),
        "dump should list instructions; stdout: {stdout:?}"
    );
    assert!(
        stdout.contains("; <src>:4:15"),
        "dump should annotate instructions with ip→span; stdout: {stdout:?}"
    );
}

#[test]
fn test_e2e_dump_bytecode_file_carries_source_path() {
    // Arrange: .42 携带 debug section 时，dump 应解析出真实文件路径而非 <src>
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "loc.yx",
        "use std.io\n\nmain = () => {\n    io.println(1)\n}\n",
    );
    let out = tmp.path().join("loc.42");

    // Act
    let (build_code, _o, build_err) = run_yx(
        &[
            "build",
            "--emit",
            "bytecode",
            src.to_str().unwrap(),
            "--debug-info",
            "-o",
            out.to_str().unwrap(),
        ],
        tmp.path(),
    );
    assert_eq!(
        build_code, 0,
        "build --debug-info should exit 0; {build_err:?}"
    );

    let (code, stdout, stderr) = run_yx(&["dump", out.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "dump .42 should exit 0; stderr: {stderr:?}");
    assert!(
        stdout.contains("; ") && stdout.contains("loc.yx:4:15"),
        "dump .42 should resolve real source path; stdout: {stdout:?}"
    );
}

// T4：入口点语义（RFC-029f 角色驱动）

/// Bin 角色（有 manifest）缺 main → E3020 编译错误。
///
/// 此前 `find_entry_point` 找不到 main 就静默返回 0——执行函数表里任意
/// 第一个函数（用户以为在跑 main，实际跑了 helper）。属 #271 静默错误族。
#[test]
fn test_e2e_bin_missing_main_reports_e3020() {
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "");
    let src = write_yx(tmp.path(), "main.yx", "helper: () -> Void = { }\n");

    let (code, _stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    assert_ne!(code, 0, "Bin 缺 main 应编译失败");
    assert!(
        stderr.contains("E3020"),
        "应报 E3020（缺入口），实际 stderr: {stderr:?}"
    );
}

/// Bin 角色值绑定 main 是合法入口（#388 定案：入口按绑定存在性判定）。
///
/// 值 main 在初始化期求值即执行——`main = { io.println("1") }` 直接产出输出。
/// 此前（T4 原始语义）无注解块 main 报 E3021「入口不是函数」。
#[test]
fn test_e2e_bin_value_main_runs_eagerly() {
    // Arrange: Bin 角色（有 manifest）+ 无注解块值绑定 main
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "");
    let src = write_yx(
        tmp.path(),
        "main.yx",
        "use std.io\nmain = { io.println(\"1\") }\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert: 值 main 初始化期求值，副作用可见
    assert_eq!(code, 0, "值 main 应是合法入口；stderr: {stderr:?}");
    assert!(
        stdout.contains("1"),
        "值 main 应在初始化期求值执行；stdout: {stdout:?}"
    );
}

/// 值 main 不要求可调用：`main: Int = 5` 是合法但无观察效果的程序。
///
/// 对标 Rust 空 `fn main() {}`——合法、无意义、不报错。此前该写法被
/// E3021 拒绝（更早还被编成零参访问器静默“成功”）。
#[test]
fn test_e2e_bin_value_main_non_callable_is_legal() {
    // Arrange: Bin 角色 + 不可调用的值绑定 main
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "");
    let src = write_yx(tmp.path(), "main.yx", "main: Int = 5\n");

    // Act
    let (code, _stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert: 编译运行皆成功（求值 `5`，程序正常退出）
    assert_eq!(code, 0, "不可调用的值 main 也应合法；stderr: {stderr:?}");
}

/// Bin 角色入口 main 带参数 → E3022（#357）。
///
/// 入口总是以**零参**调用（`execute_module` 传 `&[]`）。带参 main 此前
/// 静默运行：参数位是未初始化值（读成 Void），
/// `main: (x: Int) -> Void = (x) => { io.println(x) }` 打出 "void" 且退出码 0。
#[test]
fn test_e2e_bin_main_with_params_reports_e3022() {
    // Arrange: Bin 角色（有 manifest）+ 带参 main
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "");
    let src = write_yx(
        tmp.path(),
        "main.yx",
        "use std.io\nmain: (x: Int) -> Void = (x) => { io.println(x) }\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert: 必须编译失败，且不得静默运行
    assert_ne!(code, 0, "带参 main 应编译失败");
    assert!(
        stderr.contains("E3022"),
        "应报 E3022（入口签名不符），实际 stderr: {stderr:?}"
    );
    assert!(
        !stdout.contains("void"),
        "不得静默把未初始化参数当 Void 打印；stdout: {stdout:?}"
    );
}

/// Bin 角色重复定义 main → E2002（#358）。
///
/// 此前两个同名 main 都进函数表，静默取第一个作入口。
#[test]
fn test_e2e_bin_duplicate_main_reports_e2002() {
    // Arrange: Bin 角色 + 两个同名同签名的 main
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "");
    let src = write_yx(
        tmp.path(),
        "main.yx",
        "use std.io\nmain: () -> Void = { io.println(\"first\") }\nmain: () -> Void = { io.println(\"second\") }\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert: 必须编译失败，且不得静默执行第一个定义
    assert_ne!(code, 0, "重复 main 应编译失败");
    assert!(
        stderr.contains("E2002"),
        "应报 E2002（重复定义），实际 stderr: {stderr:?}"
    );
    assert!(
        !stdout.contains("first"),
        "不得静默执行第一个定义；stdout: {stdout:?}"
    );
}

/// Script 角色（无 manifest）：顶层语句即程序主体，无入口概念。
///
/// 这条覆盖「默认情况零门槛」——单文件直跑不需要 main。
#[test]
fn test_e2e_script_top_level_statement_runs() {
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "script.yx",
        "use std.io\n\nio.println(\"script ran\")\n",
    );

    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    assert_eq!(code, 0, "Script 顶层语句应正常执行; stderr: {stderr:?}");
    assert!(
        stdout.contains("script ran"),
        "顶层语句应被执行，实际 stdout: {stdout:?}"
    );
}

/// Script 角色无 main 时**不得**执行函数表里第一个函数。
///
/// 这是 T4 的核心修复：旧实现 `find_entry_point` 兜底返回 0，
/// 于是「只有 helper 没有 main」的文件会打印 helper 的输出。
#[test]
fn test_e2e_script_no_main_does_not_run_arbitrary_function() {
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "nomain.yx",
        "use std.io\n\nhelper: () -> Void = { io.println(\"helper ran\") }\n",
    );

    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    assert_eq!(code, 0, "无 main 的 Script 不应失败; stderr: {stderr:?}");
    assert!(
        !stdout.contains("helper ran"),
        "无 main 时不得执行任意函数（旧兜底行为），实际 stdout: {stdout:?}"
    );
}

#[test]
fn test_e2e_dump_covers_statement_level_instructions() {
    // Arrange: 无可提取 span 的算术/加载指令此前无位置（#阶段零缺口）。
    // 语句侧表落地后，整条语句覆盖的指令都应带上源码行。
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "stmt.yx",
        "use std.io\n\nmain = () => {\n    a = 1\n    b = a + 2\n    io.println(b)\n}\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["dump", src.to_str().unwrap()], tmp.path());

    // Assert: 第 5 行 `b = a + 2` 的 I64Add（无可提取 span）应归属到该语句
    assert_eq!(code, 0, "dump should exit 0; stderr: {stderr:?}");
    assert!(
        stdout.contains("; <src>:5:"),
        "语句级位置应覆盖算术指令；stdout: {stdout:?}"
    );
    assert!(
        stdout.contains("; <src>:6:"),
        "语句级位置应覆盖调用语句；stdout: {stdout:?}"
    );
}

#[test]
fn test_e2e_dump_lists_local_variable_names() {
    // Arrange: 变量名在生成期由 register_local 就地对写入 IR 槽位。
    // dump 应列出具名槽位（名字@槽位号），临时寄存器不入表。
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "names.yx",
        "main = () => {\n    alpha = 1\n    beta = alpha + 2\n}\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["dump", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "dump should exit 0; stderr: {stderr:?}");
    // 不锚定标签文案：locales/*.json 由 i18n 自动翻译机器人维护，
    // 断言 "locals:" 会被它改名（实测已改成 "Local Variables:"）而误报。
    // 断言值本身：名字@槽位才是本功能的契约。
    assert!(
        stdout.contains("alpha@0"),
        "应列出 alpha 及其槽位号；stdout: {stdout:?}"
    );
    // 槽位号不需断言具体值：临时寄存器会占位（此例 beta 落在 2），
    // 断言"名字带上某个槽位号"即可，避免把寄存器分配细节写进测试。
    assert!(
        stdout.contains("beta@"),
        "应列出 beta 及其槽位号；stdout: {stdout:?}"
    );
}

#[test]
fn test_e2e_dump_local_names_survive_bytecode_roundtrip() {
    // Arrange: 名字只存在于 .42 调试段（代码段不序列化）。
    // build --debug-info 写出的文件，dump 读回后名字必须还在。
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "roundtrip.yx",
        "main = () => {\n    gamma = 7\n    gamma\n}\n",
    );
    let out = tmp.path().join("roundtrip.42");

    // Act: 先编译落盘，再对 .42 做 dump（走的是读取路径而非重新编译）
    let (build_code, _, build_err) = run_yx(
        &[
            "build",
            "--emit",
            "bytecode",
            "--debug-info",
            src.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ],
        tmp.path(),
    );
    assert_eq!(build_code, 0, "build should exit 0; stderr: {build_err:?}");

    let (dump_code, stdout, dump_err) = run_yx(&["dump", out.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(dump_code, 0, "dump .42 should exit 0; stderr: {dump_err:?}");
    assert!(
        stdout.contains("gamma@0"),
        "名字应经 .42 往返保持；stdout: {stdout:?}"
    );
}

#[test]
fn test_e2e_runtime_bounds_error_names_the_variable() {
    // Arrange: 索引来自具名局部变量时，E6003 应指出是哪个变量越界，
    // 而不只是给数值——`(idx)` 比 `10` 好定位得多。
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "oob.yx",
        "use std.io\n\nmain = () => {\n    a = [1, 2, 3]\n    idx = 10\n    io.println(a[idx])\n}\n\nmain()\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());
    let combined = format!("{stdout}{stderr}");

    // Assert
    assert_ne!(
        code, 0,
        "越界应是非零退出；stdout: {stdout:?} stderr: {stderr:?}"
    );
    assert!(
        combined.contains("E6003"),
        "应报 E6003 索引越界；combined: {combined:?}"
    );
    assert!(
        combined.contains("(idx)"),
        "错误信息应指出越界变量名；combined: {combined:?}"
    );
}

#[test]
fn test_e2e_runtime_bounds_error_omits_clause_for_literals() {
    // Arrange: 字面量索引没有变量名——不能留下空的 "( )" 子句。
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "lit.yx",
        "use std.io\n\nmain = () => {\n    a = [1, 2, 3]\n    io.println(a[10])\n}\n\nmain()\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());
    let combined = format!("{stdout}{stderr}");

    // Assert
    assert_ne!(code, 0, "越界应是非零退出");
    assert!(
        combined.contains("E6003"),
        "应报 E6003；combined: {combined:?}"
    );
    assert!(
        !combined.contains("()"),
        "无变量名时不应留空子句；combined: {combined:?}"
    );
}

#[test]
fn test_e2e_script_mode_top_level_diagnostic_has_span_and_var_name() {
    // Arrange: #368——顶层语句编入合成函数 `__yx_module_init`。
    // 此前该函数的调试元数据整段为空：运行期错误既没有 `-->` 源码行，
    // 也报不出索引变量名（只有数值）。不是函数体内专属问题。
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "top_oob.yx",
        "use std.io\n\na = [1, 2, 3]\ni = 5\nio.println(a[i])\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());
    let combined = format!("{stdout}{stderr}");

    // Assert
    assert_ne!(
        code, 0,
        "顶层越界应是非零退出；stdout: {stdout:?} stderr: {stderr:?}"
    );
    assert!(
        combined.contains("E6003"),
        "应报 E6003 索引越界；combined: {combined:?}"
    );
    assert!(
        combined.contains("--> "),
        "顶层语句的错误应带 `-->` 源码位置（此前完全缺失）；combined: {combined:?}"
    );
    assert!(
        combined.contains("top_oob.i"),
        "顶层绑定的索引变量名应可见（走全局槽位名表；4.10.3 统一编排后按单元键限定为 top_oob.i）；combined: {combined:?}"
    );
}

#[test]
fn test_e2e_script_mode_top_level_for_loop_completes() {
    // Arrange: #368 附带修复——顶层 `for` 的循环出口跳转目标落在
    // 初始化序列段尾，`translate_init_sequence` 缺段尾哨兵时该目标查不到，
    // 偏移停在占位 0 → 运行时 E6007「跳转偏移非法」。
    // 函数体内的同名循环一直正常，差别只在合成函数的回填表。
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "top_for.yx",
        "use std.io\n\nfor i in 0..3 {\n    io.println(i)\n}\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());
    let combined = format!("{stdout}{stderr}");

    // Assert
    assert_eq!(code, 0, "顶层 for 应正常跑完；combined: {combined:?}");
    assert!(
        !combined.contains("E6007"),
        "不应出现跳转回填错误 E6007；combined: {combined:?}"
    );
    assert!(
        stdout.contains('0') && stdout.contains('1') && stdout.contains('2'),
        "循环体应执行三次（0/1/2）；stdout: {stdout:?}"
    );
}

/// 提取 std 栈帧声明的行号（`at std.list.remove_at(int64) (<std/list>:行:列)`）。
/// 解析不出时返回 None——由调用方带着 combined 上下文断言。
fn std_frame_line(combined: &str) -> Option<usize> {
    combined
        .split("at std.list.remove_at(int64) (<std/list>:")
        .nth(1)
        .and_then(|rest| rest.split(':').next())
        .and_then(|num| num.parse::<usize>().ok())
}

#[test]
fn test_e2e_std_frame_error_names_std_virtual_path() {
    // Arrange: issue #443——运行期错误发生在内嵌 std 函数体内时，诊断位置
    // 此前是「用户文件路径 + std 源行号」（file_id 按特化名查 function_files
    // 落空回退 0），指向用户文件里不存在的行。修法：mono 建特化件时继承
    // 定义方文件归属，std 帧以 RFC-036 §4 的虚拟路径（`<std/list>`）呈现。
    // 夹具 = issue 同族形态：std.list.remove_at 上界越界（错误落 std
    // 体内 `probe = list[index]` 入口探测行；issue 原文用空表、此处用
    // [1, 2, 3] 取 5，同一发射点同一错配机理）。
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "std_span.yx",
        "use std.io\nuse std.list\n\nio.println(list.remove_at([1, 2, 3], 5))\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());
    let combined = format!("{stdout}{stderr}");

    // Assert: 运行期失败面不变（退出码、错误码）
    assert_ne!(
        code, 0,
        "越界应是非零退出；stdout: {stdout:?} stderr: {stderr:?}"
    );
    assert!(
        combined.contains("E6003"),
        "应报 E6003 索引越界；combined: {combined:?}"
    );

    // Assert: 主错误与 std 栈帧的文件字段 = std 虚拟路径。行号数值不冻结
    //（编辑 std/list.yx 会平移行号——正是 #443 指出的「错误绑定源码行号」
    // 腐化模式），存在性由下方按嵌入源行数校验。
    assert!(
        combined.contains("--> <std/list>:"),
        "主错误的文件字段应是 std 虚拟路径（#443）；combined: {combined:?}"
    );
    assert!(
        combined.contains("(<std/list>:"),
        "std 栈帧的位置应落在虚拟路径上（#443）；combined: {combined:?}"
    );

    // Assert: 修前错配形态不得复现——std 帧位置不得渲染成用户文件路径
    let user_path = src.to_str().unwrap();
    assert!(
        !combined.contains(&format!("at std.list.remove_at(int64) ({user_path}")),
        "std 帧不得把 std 行号贴到用户文件路径上（#443 修前形态）；combined: {combined:?}"
    );

    // Assert: 位置存在性（issue #443 验收判据 1）——声明的行号必须能在其
    // 声明的文件中解析到行。std 源文本取自嵌入表（`<std/list>` 读盘必失败，
    // 渲染由 #327 的嵌入回填承载）。
    let std_line = std_frame_line(&combined).unwrap_or_else(|| {
        panic!("std 栈帧应携带 <std/list>:行:列形态的位置；combined: {combined:?}")
    });
    let std_source = yaoxiang::std::yx_sources::embedded_source_by_virtual_path("<std/list>")
        .expect("std/list 应在嵌入源表内（RFC-036 §4）");
    let total_lines = std_source.lines().count();
    assert!(
        (1..=total_lines).contains(&std_line),
        "std 帧行号 {std_line} 应落在 std/list.yx 行数范围内（1..={total_lines}）——位置存在性"
    );

    // Assert: 对照锚——用户单元初始化帧的位置仍指向用户文件路径
    //（本修只给特化名补归属，用户文件诊断零变化）
    assert!(
        combined.contains(&format!("at __yx_module_init ({user_path}")),
        "用户单元初始化帧的位置应仍指向用户文件；combined: {combined:?}"
    );
}

#[test]
fn test_e2e_bin_mode_top_level_statement_is_user_error() {
    // Arrange: 规范 §3.11——Bin 角色（有 yaoxiang.toml）顶层不允许可执行语句。
    // 这是**文档化的用户写法错误**，必须报可行动的编译错误；
    // 此前它挨 E3005「IR 内部错误，请报告此问题」并把 `Discriminant(N)` 泄给用户，
    // 既指错方向又误导提单（同族：#360 索引赋值、#311 break）。
    let tmp = TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("yaoxiang.toml"),
        "[package]\nname = \"bintl\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    let src = write_yx(
        tmp.path(),
        "main.yx",
        "use std.io\n\nio.println(\"top level\")\n\nmain: () -> Void = {\n    io.println(\"main\")\n}\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());
    let combined = format!("{stdout}{stderr}");

    // Assert
    assert_ne!(code, 0, "编译应失败；combined: {combined:?}");
    assert!(
        combined.contains("E3023"),
        "应报专门的 E3023 顶层语句错误码；combined: {combined:?}"
    );
    assert!(
        !combined.contains("E3005"),
        "不应再落入 IR 内部错误码 E3005；combined: {combined:?}"
    );
    assert!(
        !combined.contains("Discriminant"),
        "不应把内部判别式泄给用户；combined: {combined:?}"
    );
    assert!(
        !combined.contains("please report this issue"),
        "用户写法错误不应叫用户提单；combined: {combined:?}"
    );
}

#[test]
fn test_e2e_multifile_init_failure_points_at_owning_file() {
    // Arrange: #368 遗留项——多文件下各文件的初始化序列被拼成一条 `init`，
    // 而 `Instruction` 只带 Span（行/列）不带文件。没有逐条 file_id 表时，
    // 所有段的错误都指向同一个（错的）文件：用户按报出的位置去看，
    // 那里根本没有那行代码。
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "mfsrc", "");
    std::fs::write(tmp.path().join("liba.yx"), "a_val: Int = 1\n").unwrap();
    // 出错的绑定在第二个库里——报错须指向 libb.yx，而非 main.yx 或 liba.yx。
    std::fs::write(tmp.path().join("libb.yx"), "b_val: Int = 2 / 0\n").unwrap();
    let src = write_yx(
        tmp.path(),
        "main.yx",
        "use std.assert\nuse liba.{a_val}\nuse libb.{b_val}\n\nmain: () -> Void = {\n    assert.assert(a_val == 1, \"a\")\n}\n",
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());
    let combined = format!("{stdout}{stderr}");

    // Assert
    assert_ne!(
        code, 0,
        "libb 的 2 / 0 应让运行失败；combined: {combined:?}"
    );
    assert!(
        combined.contains("E6001"),
        "应报除零错误 E6001；combined: {combined:?}"
    );
    assert!(
        combined.contains("libb.yx"),
        "报错应指向拥有该绑定的 libb.yx；combined: {combined:?}"
    );
    assert!(
        !combined.contains("liba.yx:"),
        "不应把错误归到 liba.yx；combined: {combined:?}"
    );
}

/// `YAOXIANG_LANG` 必须能选中所有随包发布的语言。
///
/// 回归：`src/main.rs` 曾硬编码白名单 `["en","zh","zh-x-miao","zh-miao"]`，
/// `ja`/`ru`/`zh-classical` 被静默丢弃后回落 `en`——译文就在 locales/*.json 里，
/// 用户却永远看到英文。`zh-miao` 更是个**从未存在**的语言（locales 里只有
/// `zh-x-miao`）。白名单现已改为从 `i18n::available_langs()` 派生。
#[test]
fn test_e2e_yaoxiang_lang_env_selects_every_shipped_language() {
    // Arrange: 取一个必然报错的源，借错误文案判定实际生效的语言
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "lang_probe.yx",
        "pick: (xs: List[Int]) -> Int = (xs) => xs[0]\nmain: () -> Void = { }\n",
    );

    // 锚定纪律（#325 定案 + test-specification 原则 0）：bot 产物译文
    // （en/ja/ru/zh-classical/zh-x-miao）只锚定结构不断言精确文本——bot
    // 全权重译，精确片段随每次重译漂移（aafc8db1 实证弄断过本测试）。
    // 结构判据 = 与 en 基线逐字节不同 + 无英文特征串：语言命中专属译文
    // 必然异于回落目标，且不依赖任何措辞。zh 是唯一人工翻译源，保留
    // 精确片段锚定。
    let (_, en_stdout, en_stderr) = run_yx_env(
        &["check", src.to_str().unwrap()],
        tmp.path(),
        &[("YAOXIANG_LANG", "en")],
    );
    let en_baseline = format!("{en_stdout}{en_stderr}");
    let languages = &["zh", "ja", "ru", "zh-classical", "zh-x-miao"];
    // en 的 template 特征——它是回落目标，出现即说明语言选择失效
    let english_marker = "is not type syntax";

    // Act & Assert
    for lang in languages {
        let (_, stdout, stderr) = run_yx_env(
            &["check", src.to_str().unwrap()],
            tmp.path(),
            &[("YAOXIANG_LANG", lang)],
        );
        let combined = format!("{stdout}{stderr}");

        assert!(
            combined.contains("E1103"),
            "应报 E1103；lang={lang} combined: {combined:?}"
        );
        assert!(
            !combined.contains(english_marker),
            "YAOXIANG_LANG={lang} 不应回落英文；combined: {combined:?}"
        );
        if *lang == "zh" {
            assert!(
                combined.contains("不是类型语法"),
                "YAOXIANG_LANG=zh 应显示人工源译文（精确锚定）；combined: {combined:?}"
            );
        }
        assert!(
            combined != en_baseline,
            "YAOXIANG_LANG={lang} 应命中专属译文而非回落 en（与 en 基线全等）；combined: {combined:?}"
        );
    }
}

/// `explain --json` 必须带 `language` 字段（RFC-013「JSON 输出格式」）。
///
/// 回归：`render_explain_output` 解析出最终语言后只用于取译文，JSON 里
/// 没有回传——语言是运行期决定的（CLI > env > 配置 > 默认链），JSON
/// 消费者无法得知各文本字段实际用的语言。
#[test]
fn test_e2e_explain_json_reports_resolved_language() {
    // Arrange: `language` 是机器字段（非 bot 译文），可以精确断言。
    // 显式设 YAOXIANG_LANG 压掉测试机上可能存在的用户级配置，保证链路确定。
    let tmp = TempDir::new().unwrap();

    // Act & Assert: 无 --lang 时回落 env 链的结果
    let (code, stdout, stderr) = run_yx_env(
        &["explain", "E1001", "--json"],
        tmp.path(),
        &[("YAOXIANG_LANG", "en")],
    );
    assert_eq!(code, 0, "explain 应成功；stderr: {stderr}");
    let json: serde_json::Value =
        serde_json::from_str(stdout.trim()).expect("explain --json 应输出合法 JSON");
    assert_eq!(
        json["language"].as_str(),
        Some("en"),
        "无 --lang 时 language 应为 env 链解析结果；json: {json}"
    );

    // --lang 显式优先于 env（语言链最高位）
    let (code, stdout, stderr) = run_yx_env(
        &["explain", "E1001", "--json", "--lang", "zh"],
        tmp.path(),
        &[("YAOXIANG_LANG", "en")],
    );
    assert_eq!(code, 0, "explain 应成功；stderr: {stderr}");
    let json: serde_json::Value =
        serde_json::from_str(stdout.trim()).expect("explain --json 应输出合法 JSON");
    assert_eq!(
        json["language"].as_str(),
        Some("zh"),
        "--lang 应压过 env；json: {json}"
    );
}

// Lib 角色非 pub 死代码判定（029f「宁漏报」补遗，RFC-014 项目模式盘出）：
// 被 use 的文件推断为 Lib，其消费者在文件外——非 pub 定义必须看包内引用池，
// 否则跨文件引用判死（W1001 误报）。pub 维持绝对豁免不受影响。

#[test]
fn test_e2e_lib_non_pub_fn_used_cross_file_not_flagged() {
    // Arrange: main 使用 util.g —— util 是 Lib 角色，g 非 pub 但有跨文件引用
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "");
    std::fs::create_dir_all(tmp.path().join("src/util")).unwrap();
    write_yx(tmp.path(), "src/util/mod.yx", "g = () => 2\n");
    write_yx(
        tmp.path(),
        "src/main.yx",
        "use util;\n\nmain = () => { print(util.g()) }\n",
    );

    // Act
    let (code, _stdout, stderr) = run_yx(&["check", "src/main.yx"], tmp.path());

    // Assert
    assert_eq!(code, 0, "check should pass, stderr: {stderr:?}");
    assert!(
        !stderr.contains("W1001"),
        "cross-file used non-pub fn must not be flagged, stderr: {stderr:?}"
    );
}

#[test]
fn test_e2e_lib_truly_dead_non_pub_fn_still_flagged() {
    // Arrange: util 里两个函数，g 被跨文件引用，dead_g 无人引用
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "");
    std::fs::create_dir_all(tmp.path().join("src/util")).unwrap();
    write_yx(
        tmp.path(),
        "src/util/mod.yx",
        "g = () => 2\ndead_g = () => 3\n",
    );
    write_yx(
        tmp.path(),
        "src/main.yx",
        "use util;\n\nmain = () => { print(util.g()) }\n",
    );

    // Act
    let (_code, _stdout, stderr) = run_yx(&["check", "src/main.yx"], tmp.path());

    // Assert - 引用池只豁免 g；真死的 dead_g 仍报
    assert!(
        stderr.contains("W1001") && stderr.contains("dead_g"),
        "truly dead non-pub fn should still be flagged, stderr: {stderr:?}"
    );
    assert!(
        !stderr.contains("'g'"),
        "referenced g must not be flagged, stderr: {stderr:?}"
    );
}

#[test]
fn test_e2e_lib_unused_fn_reports() {
    // Arrange: Lib 文件的顶层函数无人引用——RFC-029g 后不再有绝对豁免，按引用池判定
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "app", "");
    std::fs::create_dir_all(tmp.path().join("src/util")).unwrap();
    write_yx(tmp.path(), "src/util/mod.yx", "api = () => 9\n");
    write_yx(
        tmp.path(),
        "src/main.yx",
        "use util;\n\nmain = () => { print(1) }\n",
    );

    // Act
    let (code, _stdout, stderr) = run_yx(&["check", "src/main.yx"], tmp.path());

    // Assert
    assert_eq!(code, 0);
    assert!(
        stderr.contains("W1001") && stderr.contains("api"),
        "unreferenced top-level fn in Lib must be reported, stderr: {stderr:?}"
    );
}

// workspace list（RFC-014c Phase 6a）

#[test]
fn test_e2e_workspace_list_from_member_dir() {
    // Arrange - 两成员工作空间
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    std::fs::create_dir_all(ws.join("packages/core")).unwrap();
    std::fs::create_dir_all(ws.join("packages/utils")).unwrap();
    std::fs::write(
        ws.join("yaoxiang.toml"),
        "[workspace.members]\ncore = \"packages/core/yaoxiang.toml\"\nutils = \"packages/utils/yaoxiang.toml\"\n",
    )
    .unwrap();
    std::fs::write(
        ws.join("packages/core/yaoxiang.toml"),
        "[package]\nname = \"core\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        ws.join("packages/utils/yaoxiang.toml"),
        "[package]\nname = \"utils\"\nversion = \"0.2.0\"\n",
    )
    .unwrap();

    // Act - 从成员目录执行（向上探测）
    let (code, stdout, stderr) = run_yx(&["workspace", "list"], &ws.join("packages/core"));

    // Assert
    assert_eq!(code, 0, "workspace list should succeed, stderr: {stderr:?}");
    assert!(stdout.contains("core"), "should list core: {stdout:?}");
    assert!(stdout.contains("utils"), "should list utils: {stdout:?}");
    assert!(
        stdout.contains("0.2.0"),
        "should show member version: {stdout:?}"
    );
}

#[test]
fn test_e2e_workspace_list_outside_workspace_fails() {
    // Arrange - 普通项目（无 [workspace]）
    let tmp = TempDir::new().unwrap();
    write_manifest(tmp.path(), "plain", "");

    // Act
    let (code, _stdout, stderr) = run_yx(&["workspace", "list"], tmp.path());

    // Assert
    assert_ne!(code, 0, "plain project is not a workspace");
    assert!(
        stderr.contains("not a YaoXiang workspace"),
        "stderr: {stderr:?}"
    );
}

// workspace 成员管理（RFC-014c：init 自动注册 + workspace add/remove）

#[test]
fn test_e2e_init_inside_workspace_auto_registers() {
    // Arrange - 单成员工作空间
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    std::fs::create_dir_all(ws.join("packages/seed")).unwrap();
    std::fs::write(
        ws.join("yaoxiang.toml"),
        "[workspace.members]\nseed = \"packages/seed/yaoxiang.toml\"\n",
    )
    .unwrap();
    std::fs::write(
        ws.join("packages/seed/yaoxiang.toml"),
        "[package]\nname = \"seed\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();

    // Act - 在工作空间内 init
    let (code, _stdout, stderr) = run_yx(&["init", "newapp"], &ws);
    assert_eq!(code, 0, "init should succeed, stderr: {stderr:?}");

    // Assert - 根 toml 自动登记（存 toml 文件路径而非目录）
    let root_toml = std::fs::read_to_string(ws.join("yaoxiang.toml")).unwrap();
    assert!(
        root_toml.contains("newapp = \"newapp/yaoxiang.toml\""),
        "root toml should register member with toml file path: {root_toml:?}"
    );

    // workspace list 能看到（登记格式合法的旁证）
    let (code, stdout, stderr) = run_yx(&["workspace", "list"], &ws);
    assert_eq!(
        code, 0,
        "list should work after auto-registration, stderr: {stderr:?}"
    );
    assert!(
        stdout.contains("newapp"),
        "list should show new member: {stdout:?}"
    );
}

#[test]
fn test_e2e_workspace_add_remove_roundtrip() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    std::fs::create_dir_all(ws.join("packages/extra")).unwrap();
    std::fs::write(ws.join("yaoxiang.toml"), "[workspace.members]\n").unwrap();
    std::fs::write(
        ws.join("packages/extra/yaoxiang.toml"),
        "[package]\nname = \"extra\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();

    // Act - add（默认 key = [package].name）
    let (code, _stdout, stderr) = run_yx(&["workspace", "add", "packages/extra"], &ws);
    assert_eq!(code, 0, "add should succeed, stderr: {stderr:?}");
    let root_toml = std::fs::read_to_string(ws.join("yaoxiang.toml")).unwrap();
    assert!(
        root_toml.contains("extra = \"packages/extra/yaoxiang.toml\""),
        "{root_toml:?}"
    );

    // add 重复 key 失败
    let (code, _stdout, _stderr) = run_yx(&["workspace", "add", "packages/extra"], &ws);
    assert_ne!(code, 0, "duplicate key should fail");

    // remove
    let (code, _stdout, stderr) = run_yx(&["workspace", "remove", "extra"], &ws);
    assert_eq!(code, 0, "remove should succeed, stderr: {stderr:?}");
    let root_toml = std::fs::read_to_string(ws.join("yaoxiang.toml")).unwrap();
    assert!(
        !root_toml.contains("extra"),
        "member should be gone: {root_toml:?}"
    );
}

// publish — 发布前测试（RFC-014a 校验 3）：真二进制跑 runner 路径
// （单测形态下 current_exe 是 libtest harness，不能触发 run_test_command）

fn write_publish_project(
    dir: &std::path::Path,
    test_content: &str,
) {
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("tests")).unwrap();
    std::fs::write(
        dir.join("yaoxiang.toml"),
        "[package]
name = \"demo\"
version = \"1.0.0\"
description = \"demo pkg\"
",
    )
    .unwrap();
    std::fs::write(dir.join("src/main.yx"), "main = () => { print(1) }").unwrap();
    std::fs::write(dir.join("tests/it.yx"), test_content).unwrap();
}

#[test]
fn test_e2e_publish_dry_run_with_passing_tests() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    write_publish_project(tmp.path(), "main = () => { print(\"ok\") }");

    // Act
    let (code, stdout, stderr) = run_yx(&["publish", "--dry-run"], tmp.path());

    // Assert
    assert_eq!(
        code, 0,
        "stdout: {stdout}
stderr: {stderr}"
    );
    // 提示行的首字母大小写随实现变动过（实为 `Running pre-publish tests…`），
    // 故只钉不可变的实词部分——本用例要验的是「确实跑了发布前测试」。
    assert!(
        stdout.contains("pre-publish tests"),
        "stdout 应含发布前测试的提示行；stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(
        tmp.path().join("target/yxpkg/demo-1.0.0.yxpkg").is_file(),
        "产物应写入 target/yxpkg/"
    );
}

#[test]
fn test_e2e_publish_aborts_on_failing_tests() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    write_publish_project(tmp.path(), "let ??? broken");

    // Act
    let (code, _stdout, _stderr) = run_yx(&["publish", "--dry-run"], tmp.path());

    // Assert：测试失败 → 非零退出，不产生产物
    assert_ne!(code, 0, "failing tests must abort publish");
    assert!(!tmp.path().join("target/yxpkg").exists());
}

#[test]
fn test_e2e_publish_no_test_skips_failing_tests() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    write_publish_project(tmp.path(), "let ??? broken");

    // Act
    let (code, _stdout, stderr) = run_yx(&["publish", "--dry-run", "--no-test"], tmp.path());

    // Assert
    assert_eq!(code, 0, "--no-test should skip, stderr: {stderr}");
    assert!(tmp.path().join("target/yxpkg/demo-1.0.0.yxpkg").is_file());
}

// run 命令 — standalone（无 manifest）编排统一（4.2.5 裁决 A 的 run 半边）
// 规范来源：#413（T4 入口语义）、#356（防双跑）、01-architecture §阶段模型

#[test]
fn test_e2e_run_standalone_relative_use_resolves() {
    // Arrange - 无 manifest：a.yx 相对导入 b.yx，Script 语义显式顶层调用 main()
    let tmp = TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join("b.yx"),
        "f: (x: Int) -> Int = (x) => x + 1\n",
    )
    .unwrap();
    let src = tmp.path().join("a.yx");
    std::fs::write(
        &src,
        "use b.{f}\nmain = () => {\n    print(f(1))\n}\nmain()\n",
    )
    .unwrap();

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert - 旧路径（Compiler::compile 单文件管线）对相对 use 报 E5001；
    // 统一编排后与 check 一致解析，程序真实执行
    assert_eq!(
        code, 0,
        "standalone 相对导入的 run 应成功；stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(
        stdout.contains("2"),
        "f(1) 的求值结果应输出 2；stdout: {stdout}\nstderr: {stderr}"
    );
}

#[test]
fn test_e2e_run_standalone_top_level_script_executes() {
    // Arrange - 无 manifest 纯脚本：顶层语句即程序主体（Script 语义保持）
    let tmp = TempDir::new().unwrap();
    let src = tmp.path().join("script.yx");
    std::fs::write(&src, "print(\"script-top-level\")\n").unwrap();

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert - 统一编排后不得被 E3023 误杀
    assert_eq!(
        code, 0,
        "Script 顶层语句应正常执行（不得报 E3023）；stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(
        stdout.contains("script-top-level"),
        "顶层语句输出应出现；stdout: {stdout}"
    );
}

#[test]
fn test_e2e_run_standalone_uncalled_main_hints_then_exits_one() {
    // Arrange - 无 manifest：定义 main 但从不调用（#413 提示钉板 + #476 退出码）
    let tmp = TempDir::new().unwrap();
    let src = tmp.path().join("hint.yx");
    std::fs::write(&src, "main = () => {\n    print(\"MAIN_RAN\")\n}\n").unwrap();

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert - #413 T4：Script 不自动执行 main + 显式两行提示（文案逐字钉死）
    assert!(
        !stdout.contains("MAIN_RAN"),
        "Script 不得自动执行 main（#356 防双跑）；stdout: {stdout}"
    );
    let hint_first = "提示：当前以 script 模式运行（文件不在 yaoxiang 项目内），顶层语句即程序主体，不会自动执行 main。";
    let hint_second = "提示：文件中定义的 main 未被调用——如需运行，请在文件中显式调用 main()，或使用 `yaoxiang init` 建项目后运行。";
    assert!(
        stderr.contains(hint_first),
        "#413 第一行提示不得改动（逐字钉板）；stderr: {stderr}"
    );
    assert!(
        stderr.contains(hint_second),
        "#413 第二行提示不得改动（逐字钉板）；stderr: {stderr}"
    );
    let hint_line_count = stderr.lines().filter(|l| l.starts_with("提示：")).count();
    assert_eq!(
        hint_line_count, 2,
        "#476：只保留既有两行提示，不得新增第二条诊断；stderr: {stderr}"
    );
    // Assert - #476：main 的体从未运行不是成功——以 1 结束（与运行期错误同族）
    assert_eq!(
        code, 1,
        "#476：定义 main 未调用应以退出码 1 结束（此前为假成功的 0）；stdout: {stdout}\nstderr: {stderr}"
    );
}

/// #476 的反向判据：值型 main 的块体**已在初始化期求值**（#422 对账），它的效果
/// 已经发生，不得被「未调用」误判成退出码 1。
#[test]
fn test_e2e_run_standalone_value_main_evaluated_at_init_exits_zero() {
    // Arrange - 无 manifest：值型块体 main（初始化期求值，非惰性 lambda）
    let tmp = TempDir::new().unwrap();
    let src = tmp.path().join("value_main.yx");
    std::fs::write(&src, "main = {\n    print(\"VALUE_MAIN\")\n}\n").unwrap();

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert - 初始化期求值即执行：输出可见、无提示、退出码 0
    assert_eq!(
        code, 0,
        "值型 main 已在初始化期求值，不得被判「未调用」而退出 1；stderr: {stderr}"
    );
    assert!(
        stdout.contains("VALUE_MAIN"),
        "值型 main 的块体应在初始化期执行并输出；stdout: {stdout}"
    );
    assert!(
        !stderr.contains("提示："),
        "值型 main 不应触发提示；stderr: {stderr}"
    );
}
#[test]
fn test_e2e_check_explicit_path_under_target_is_honored() {
    // Arrange - issue #463：默认排除表（`.git`/`.yaoxiang`/`target`）只应作用于**遍历到的子项**，
    // 不应作用于**用户显式给出的路径**——AGENTS.md 团队编排约定「验证证据」要求零散探针可放 `target/yx-scratch/<batch>/` 下直接跑。
    // 夹具写在仓库 `target/` 下（这正是判据要覆盖的位置），含①显式文件 ②显式目录 ③嵌套默认排除子项三形态。
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = repo
        .join("target")
        .join("cli-e2e-probe")
        .join("explicit-path");
    let nested_default_excluded = root.join("nested").join("target");
    std::fs::create_dir_all(&nested_default_excluded).expect("create probe dirs");
    let probe = root.join("p.yx");
    std::fs::write(&probe, "main: () -> Void = {}\n\nmain()\n").expect("write probe");
    let nested_probe = nested_default_excluded.join("inner.yx");
    std::fs::write(&nested_probe, "main: () -> Void = {}\n\nmain()\n").expect("write nested probe");

    // Act - ① 显式文件 ② 显式目录 ③ 显式目录 + 用户 --exclude 指向它自己
    let (code_file, _out_file, err_file) = run_yx(&["check", probe.to_str().unwrap()], &repo);
    let (code_dir, _out_dir, err_dir) = run_yx(&["check", root.to_str().unwrap()], &repo);
    // 注意参数序：`--exclude` 是变参（`num_args = 1..`），必须放在位置参数**之后**，
    // 否则它会把位置参数一并吞进排除表（本会话踩过：写成 `--exclude A B` 会变成零 paths）。
    let (code_excluded, _out_ex, err_ex) = run_yx(
        &[
            "check",
            root.to_str().unwrap(),
            "--exclude",
            root.to_str().unwrap(),
        ],
        &repo,
    );

    // Assert - 显式路径不再被默认排除表拦下（#463 的绿态）
    assert_eq!(
        code_file, 0,
        "显式给出的 target/ 下文件应被收集并检查通过；stderr: {err_file:?}"
    );
    assert_eq!(
        code_dir, 0,
        "显式给出的 target/ 下目录应被遍历（不是只看文件分支）；stderr: {err_dir:?}"
    );
    // Assert - 反向判据：嵌套在显式目录里的 `target/` 子目录仍须跳过（探针位置见 AGENTS.md 团队编排约定「验证证据」）
    let nested_content = std::fs::read_to_string(&nested_probe).expect("nested probe readable");
    assert!(
        nested_content.contains("main"),
        "嵌套探针应存在但**不被收集**——它写在 nested/target/ 下"
    );
    // Assert - 用户显式 --exclude 仍优先于显式路径（判据序：--exclude > 显式路径 > 默认排除表）
    assert_ne!(
        code_excluded, 0,
        "显式 --exclude 命中的路径仍应被排除（零发现 ⇒ 非零退出）；stderr: {err_ex:?}"
    );
    assert!(
        err_ex.contains("No .yx files found"),
        "被 --exclude 排除后应报零发现；stderr: {err_ex:?}"
    );
}

// ==================== 深表达式崩溃面锚（issue #540） ====================
//
// 规范来源：RFC-013 错误码规范 E0019/E3014 + 语义修正分流 C 类崩溃面直修授权
// （用户裁决：编排层大栈线程 + 解析深度闸 1024）。
//
// 修前崩溃形态逐字留档（debug 构建 / 1MB 主线程栈实测）：
//   Checking 1 file(s)...
//
//   thread 'main' has overflowed its stack
//   （Windows 原生退出码 3221225725 = 0xC00000FD；Git Bash 呈现 127）
//
// 本节锚在子进程级验证用户真实路径：崩溃退出码不得再现。

/// Windows 栈溢出的原生进程退出码（STATUS_STACK_OVERFLOW）
const STATUS_STACK_OVERFLOW: i32 = -1_073_741_571;

/// 深表达式夹具（issue #540 主锚 + 裁决 ② 的 1100 项变体）：300 项二元链作
/// 普通函数实参，必须**编译并运行成功**。
///
/// 7b.4 起 E3014 只表示「分配后帧槽 >255」（具名基址 + 同时活跃值）：扁平左
/// 结合链每层只活一个左值 ⇒ 活跃值是常数级 ⇒ 帧槽远小于上限。修前的崩溃形态
/// （0xC00000FD）与「被 E3014 假拒绝」的中间态都不得再现（语义修正分流 C 类假拒绝直修，
/// 用户 2026-11-22 裁决 ②）。
fn assert_deep_binop_chain_runs(
    terms: usize,
    expected_stdout: &str,
) {
    let dir = TempDir::new().expect("temp dir");
    let expr = "1 + ".repeat(terms) + "1";
    let file = dir.path().join(format!("deep{terms}.yx"));
    std::fs::write(
        &file,
        format!(
            "id: (Int) -> Int = (x) => x\nmain = () => {{\n    y = id({expr})\n    print(y)\n}}\nmain()\n"
        ),
    )
    .expect("write fixture");

    // Act
    let output = Command::new(yx_bin())
        .arg("run")
        .arg(&file)
        .output()
        .expect("run yaoxiang-rs");

    // Assert
    assert_eq!(
        output.status.code(),
        Some(0),
        "{terms} 项扁平链必须编译并运行成功，不得再现 0xC00000FD 或被资源闸拒绝"
    );
    assert_ne!(
        output.status.code(),
        Some(STATUS_STACK_OVERFLOW),
        "修前崩溃形态不得再现"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("E3014"),
        "帧槽装得下的形态不得再被 E3014 拒绝: {stderr}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.trim(),
        expected_stdout,
        "运行时结果必须是逐项相加的正确值: {stdout}"
    );
}

#[test]
fn test_run_deep_binop_argument_300_terms_compiles_and_runs() {
    assert_deep_binop_chain_runs(300, "301");
}

#[test]
fn test_run_deep_binop_argument_1100_terms_compiles_and_runs() {
    // 裁决 ② 条件②：1100 项变体——解析闸不触发（扁平链是迭代），分配器把
    // 活跃值压到常数级，故编译 + 运行成功且非栈溢出。
    assert_deep_binop_chain_runs(1100, "1101");
}

#[test]
fn test_check_parser_recursive_deep_nesting_reports_e0019_once() {
    // Arrange：1100 层一元链（解析真递归形态，闸值 1024）。修前 1MB 栈
    // 在 282 层即崩溃；修后解析闸在拒绝点给出恰 1 条 E0019。
    let dir = TempDir::new().expect("temp dir");
    let expr = format!("{}1", "- ".repeat(1100));
    let file = dir.path().join("deep_unary.yx");
    std::fs::write(
        &file,
        format!("main = () => {{\n    y = {expr}\n    print(y)\n}}\n"),
    )
    .expect("write fixture");

    // Act
    let output = Command::new(yx_bin())
        .arg("check")
        .arg(&file)
        .output()
        .expect("run yaoxiang-rs check");

    // Assert
    assert_eq!(output.status.code(), Some(1), "超限形态必须以正式诊断退出");
    assert_ne!(
        output.status.code(),
        Some(STATUS_STACK_OVERFLOW),
        "修前崩溃形态不得再现"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr.matches("E0019").count(),
        1,
        "恰 1 条 E0019（禁止恢复级联）: {stderr}"
    );
}

#[test]
fn test_run_deep_fstring_interpolation_reports_e0019_not_literal_text() {
    // Arrange：顶层 f-string 内嵌 1100 层括号（外层+内层合计超解析闸 1024）。
    // 修前实测留档（探针，HEAD 3dab6db6）：check 0 错误、
    // run exit 0 且 stdout 输出字面插值源文本「{(((…1…)))}」——内层闸拒绝
    // 推进内嵌实例自己的 errors、实例随字面文本回退被整体丢弃（语义修正分流 C 类
    // 静默给错答案）。修后：内层拒绝传导到外层诊断集，恰 1 条 E0019。
    let dir = TempDir::new().expect("temp dir");
    let expr = format!("{}1{}", "(".repeat(1100), ")".repeat(1100));
    let file = dir.path().join("deep_fstring.yx");
    std::fs::write(&file, format!("s = f\"{{{expr}}}\"\nprint(s)\n")).expect("write fixture");

    // Act
    let output = Command::new(yx_bin())
        .arg("run")
        .arg(&file)
        .output()
        .expect("run yaoxiang-rs");

    // Assert：不得再以「编译成功 + 字面改写」静默通过
    assert_eq!(output.status.code(), Some(1), "深内插必须以正式诊断退出");
    assert_ne!(
        output.status.code(),
        Some(STATUS_STACK_OVERFLOW),
        "修前崩溃形态不得再现"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr.matches("E0019").count(),
        1,
        "恰 1 条 E0019（内层拒绝传导、同因不得双诊断）: {stderr}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("{(((("),
        "运行输出不得再出现字面插值源文本（静默给错答案）: {stdout}"
    );
}

#[test]
fn test_check_deep_call_razor_125_compiles_in_subprocess() {
    // Arrange：125 层调用嵌套——修前崩溃区内（1MB 主线程实测崩溃起点
    // 124 层），修后大栈线程编译成功。既有 razor 锚（check.rs 的
    // razor_call 形态）在内联测试线程上跑、无法机械复现修前崩溃；本锚
    // 在子进程级钉住 crash→success 的披露面：用户真实路径上 exit 0。
    let dir = TempDir::new().expect("temp dir");
    let expr = format!("{}1{}", "id(".repeat(125), ")".repeat(125));
    let file = dir.path().join("razor_call125.yx");
    std::fs::write(
        &file,
        format!("id: (Int) -> Int = (x) => x\nmain = () => {{\n    y = {expr}\n    print(y)\n}}\n"),
    )
    .expect("write fixture");

    // Act
    let output = Command::new(yx_bin())
        .arg("check")
        .arg(&file)
        .output()
        .expect("run yaoxiang-rs check");

    // Assert：非崩溃且零错误（修前 exit 0xC00000FD 零诊断）
    assert_eq!(
        output.status.code(),
        Some(0),
        "125 层调用嵌套在用户真实路径上必须编译成功（修前崩溃区内形态）"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("E0019") && !stderr.contains("E3014"),
        "razor 区形态不得触发任何资源闸: {stderr}"
    );
}

// ── #403 主锚运行时面：`List(Int)` 注解值的迭代取值 ─────────
// 条款门：SPEC syntax.md §1.6.4——裸字面量与 `List(Int)` 注解落可增长列表。
// 病史门：issue #403——修前注解落幽灵面 Generic{"List"} 被 E1002 假拒绝，
// 程序根本无法运行；修后迭代取值/计数/求和与空构造长度在运行时逐项正确。
// 修前红态（CLI 探针逐字留档，2026-11-18，dev@8ff9f21d）：check 报
// error [E1002] Expected type 'List(int64)', found type 'Vec(int64)'
// error [E1002] Expected type 'List/Array/Range/String/Dict/Tuple（可迭代）',
// found type 'never'（run 同因编译失败退出非零）。

#[test]
fn test_e2e_run_list_type_annotation_iteration_prints_counts_and_sums() {
    // Arrange - 注解值迭代 + 计数/求和 + 空列表构造（stdout 三行：2 / 3 / 0）
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "list_annot_iteration.yx",
        r#"
use std.io

main: () -> Void = {
    v: List(Int) = [1, 2]
    mut count = 0
    mut total = 0
    for x in v {
        count = count + 1
        total = total + x
    }
    io.println(count)
    io.println(total)

    w: List(Int) = []
    io.println(w.length)
}
main()
"#,
    );

    // Act
    let (code, stdout, stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert - 编译零诊断（修前 E1002 双条），运行时迭代值/计数/求和/空构造正确
    assert_eq!(
        code, 0,
        "List(Int)-annotated iteration must compile and run after the landing-face unification; stderr: {stderr:?}"
    );
    assert!(
        stdout.contains("2\n3\n0"),
        "iteration over a List(Int)-annotated value must yield the elements (count 2, sum 3) and the empty construction must report length 0; got: {stdout:?}"
    );
}

// run 命令 — 用户自定义 print/println 与零开销特例的分发优先级
// 规范来源：issue #477（用户裁决乙案：用户定义优先，lower 面对齐 check 面）
// +（print 零开销特例入口闸：本单元已声明的函数名不走特例）。

/// 修前形态（CLI 探针实测）：用户 `print(s: String)` 的 **Var 实参**裸名调用被
/// print 零开销特例拦截，Stringable 路直接派发 `std.io.print`——stdout 原样
/// "hi"、自定义前缀缺席，check 绿 exit 0（静默错配）。修后：用户函数执行。
/// 归因修正（按实测锚定）：字面量实参 `print("hi")` 的类型在特例入口不可取
/// （`get_expr_mono_type` 对字面量落 `_ => None`，query.rs），走「无法获取类型」
/// 默认路径、#477 乙案已覆盖——真正红态是 Var 实参形态（local_var_types 命中
/// → Some(String)），与 2268543d 锚定修正任务前提归因同款处理。
#[test]
fn test_e2e_user_defined_print_shadowed_bare_call_executes_user_function() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "user_print.yx",
        r#"
use std.io

print: (String) -> () = (s) => { io.print(f"[user]{s}") }

main = () => {
    s = "hi"
    print(s)
}
        "#,
    );

    // Act
    let (code, stdout, _stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "user-defined print program should exit 0");
    assert!(
        stdout.contains("[user]hi"),
        "bare print call with a local variable argument must execute the user-defined print (custom prefix), got: {stdout:?}"
    );
}

/// println 同面抽一锚：用户 `println(s: String)` 的 Var 实参裸名调用修前被
/// 特例 Stringable 路派发 `std.io.println`（原样输出），修后执行用户函数。
#[test]
fn test_e2e_user_defined_println_shadowed_bare_call_executes_user_function() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "user_println.yx",
        r#"
use std.io

println: (String) -> () = (s) => { io.print(f"[user]{s}\n") }

main = () => {
    s = "yo"
    println(s)
}
        "#,
    );

    // Act
    let (code, stdout, _stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "user-defined println program should exit 0");
    assert!(
        stdout.contains("[user]yo"),
        "bare println call with a local variable argument must execute the user-defined println (custom prefix), got: {stdout:?}"
    );
}

/// 对照锚：**非遮蔽** print 的两条路径都还在——Stringable 路（Var 实参 String
/// → `std.io.print` 原样输出）与兜底路（Var 实参 List → `std.io.format_fallback`
/// 类型前缀）。判据是**两条路径的输出形态不同**（一条原样、一条带前缀），
/// 而不是前缀的具体拼写。
///
/// 历史：#622 之前兜底路对列表字面量变量印出 `unknown([1, 2])`——字面量
/// `[1, 2]` 的静态类型是 `Vec(Int)`，不在 `get_type_fallback_string` 的白名单
/// 里，直接落到 `unknown` 出口；#622 补上 `Array`/`Vec` 并让引用按被引用类型
/// 取前缀后，这里变成 `vec([1, 2])`。本锚随该行为变更同步更新，仍然钉住
/// 「兜底路带类型前缀」这一形态。
#[test]
fn test_e2e_std_print_stringable_and_fallback_paths_unaffected() {
    // Arrange
    let tmp = TempDir::new().unwrap();
    let src = write_yx(
        tmp.path(),
        "std_print.yx",
        r#"
use std.io

main = () => {
    s = "hi"
    print(s)
    xs = [1, 2]
    print(xs)
}
        "#,
    );

    // Act
    let (code, stdout, _stderr) = run_yx(&["run", src.to_str().unwrap()], tmp.path());

    // Assert
    assert_eq!(code, 0, "std print program should exit 0");
    assert!(
        stdout.contains("hi"),
        "Stringable path (String var) must keep printing the value, got: {stdout:?}"
    );
    assert!(
        stdout.contains("vec([1, 2])"),
        "fallback path (list literal var) must keep printing the value with its type prefix, got: {stdout:?}"
    );
    assert!(
        !stdout.contains("[user]"),
        "no user-defined print exists in this program, so no custom prefix may appear, got: {stdout:?}"
    );
}
