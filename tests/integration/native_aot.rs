//! LLVM AOT-0/AOT-1 构建与运行判据。
//!
//! 规范来源：RFC-018 §编译流程、附录 B；llvm-aot-execution §1/§2/双后端等价。
//! 所有权契约：RFC-009 §1.1（Move/返回接管）与 §3.2（Drop、release 与递归 destroy）。
//! C1 跨后端边界：RFC-011 §2.4（类型契约与任务失败语义）、RFC-024 §1.3（TaskScope/spawn）、
//! `shared-ownership-and-structured-concurrency` §7（C1 跨后端证据范围）。
//! 测试经公共构建 API 与 CLI 驱动真实 Driver，不手工构造 LLVM 或 ModuleIR。

use std::path::PathBuf;

fn test_yx_bin() -> PathBuf {
    std::env::var_os("YAOXIANG_TEST_BIN").map_or_else(
        || PathBuf::from(env!("CARGO_BIN_EXE_yaoxiang-rs")),
        PathBuf::from,
    )
}

#[test]
fn test_build_default_remains_bytecode_during_migration() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("build default tempdir");
    let source = dir.path().join("demo.yx");
    let output = dir.path().join("demo.42");
    std::fs::write(&source, "main = () => { print(42) }").expect("write default fixture");

    // Act
    let status = std::process::Command::new(test_yx_bin())
        .current_dir(dir.path())
        .arg("build")
        .arg(&source)
        .status()
        .expect("run default build");

    // Assert
    assert!(status.success(), "default bytecode build must succeed");
    let bytes = std::fs::read(&output).expect("default output must be .42");
    assert_eq!(
        &bytes[..4],
        b"YXBC",
        "default output must keep YXBC identity"
    );
}

#[test]
fn test_build_opt_level_o2_rejects_bytecode_emit() {
    // Arrange
    let dir = tempfile::TempDir::new().expect("optimize bytecode tempdir");
    let source = dir.path().join("demo.yx");
    let bytecode = dir.path().join("demo.42");
    std::fs::write(&source, "main = () => { print(42) }").expect("write optimize fixture");

    // Act
    let output = std::process::Command::new(test_yx_bin())
        .current_dir(dir.path())
        .arg("build")
        .arg(&source)
        .arg("--opt-level")
        .arg("O2")
        .output()
        .expect("run optimize bytecode build");

    // Assert
    assert!(
        !output.status.success(),
        "bytecode build must reject --opt-level O2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--opt-level O2") && stderr.contains("--emit exe"),
        "error should point at the native-only scope: {stderr:?}"
    );
    assert!(
        !bytecode.exists(),
        "rejected build must not create a bytecode artifact"
    );
}

#[cfg(all(
    feature = "llvm",
    any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
))]
mod enabled {
    use super::test_yx_bin;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};

    use tempfile::TempDir;
    use yaoxiang::backends::llvm::compile_ir_to_executable;
    use yaoxiang::build_native_project_with_options;
    use yaoxiang::build_native_with_options;
    use yaoxiang::frontend::config::CompileConfig;
    use yaoxiang::frontend::core::sema::MonoType;
    use yaoxiang::middle::ir::ir::{
        BasicBlock, ConstValue, FunctionBody, FunctionIR, GlobalSlot, Instruction, LocalSlot,
        ModuleIR, Operand, ValueId, ValueInfo,
    };
    use yaoxiang::util::span::{Position, Span};

    fn build(
        source: &str,
        stem: &str,
        optimize: bool,
    ) -> (TempDir, PathBuf, PathBuf) {
        let dir = TempDir::new().expect("native test tempdir");
        let source_path = dir.path().join(format!("{stem}.yx"));
        let output_path = dir.path().join(stem);
        std::fs::write(&source_path, source)
            .unwrap_or_else(|e| panic!("write native fixture {stem}: {e}"));
        build_native_with_options(&source_path, &output_path, false, optimize)
            .unwrap_or_else(|e| panic!("build native fixture {stem}: {e:#}"));
        (dir, source_path, output_path)
    }

    fn run_native(path: &Path) -> Output {
        Command::new(path)
            .output()
            .unwrap_or_else(|e| panic!("run native executable {}: {e}", path.display()))
    }

    /// 运行时 `YX_RC_TRACE=1` 的测试诊断：stderr 上的一行分配/释放计数。
    ///
    /// 该通道只在环境变量置位时输出（未置位零输出），不属于对外契约；语义
    /// 等价的判据仍只看退出码与 stdout。
    struct RcTrace {
        alloc: u64,
        free: u64,
        live: u64,
    }

    fn run_native_with_rc_trace(path: &Path) -> Output {
        Command::new(path)
            .env("YX_RC_TRACE", "1")
            .output()
            .unwrap_or_else(|e| panic!("run traced native executable {}: {e}", path.display()))
    }

    fn run_command_with_stdin(
        mut command: Command,
        input: &[u8],
    ) -> Output {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().expect("spawn stdin fixture");
        child
            .stdin
            .as_mut()
            .expect("stdin fixture pipe")
            .write_all(input)
            .expect("write stdin fixture");
        child.wait_with_output().expect("wait stdin fixture")
    }

    fn assert_native_matches_vm_with_stdin(
        source: &str,
        stem: &str,
        input: &[u8],
    ) {
        let (_vm_dir, vm_source, _) = build(source, &format!("{stem}_vm"), false);
        let mut vm_command = Command::new(test_yx_bin());
        vm_command.arg("run").arg(&vm_source);
        let vm = run_command_with_stdin(vm_command, input);
        assert!(
            vm.status.success(),
            "VM stdin fixture {stem} failed: {}",
            String::from_utf8_lossy(&vm.stderr)
        );

        for optimize in [false, true] {
            let (_dir, _source, executable) = build(source, stem, optimize);
            let mut native_command = Command::new(&executable);
            native_command.env("YX_RC_TRACE", "1");
            let native = run_command_with_stdin(native_command, input);
            assert!(
                native.status.success(),
                "native stdin fixture {stem} failed (optimize={optimize}): {}",
                String::from_utf8_lossy(&native.stderr)
            );
            assert_eq!(
                native.status.code(),
                vm.status.code(),
                "VM/native status mismatch for {stem} (optimize={optimize})"
            );
            assert_eq!(
                native.stdout, vm.stdout,
                "VM/native stdout mismatch for {stem} (optimize={optimize})"
            );
            let trace = parse_rc_trace(&native.stderr);
            assert!(
                trace.alloc > 0,
                "read_line must allocate owned strings (optimize={optimize}): alloc={} free={} live={}",
                trace.alloc, trace.free, trace.live
            );
            assert_eq!(
                trace.alloc, trace.free,
                "read_line strings must be released exactly once (optimize={optimize}): alloc={} free={} live={}",
                trace.alloc, trace.free, trace.live
            );
            assert_eq!(
                trace.live, 0,
                "read_line strings must not stay live (optimize={optimize})"
            );
        }
    }

    fn parse_rc_trace(stderr: &[u8]) -> RcTrace {
        let text = String::from_utf8_lossy(stderr);
        let line = text
            .lines()
            .find(|line| line.starts_with("yx-rc: alloc="))
            .unwrap_or_else(|| panic!("traced native run must report an yx-rc line: {text:?}"));
        let mut trace = RcTrace {
            alloc: 0,
            free: 0,
            live: 0,
        };
        for part in line.split_whitespace() {
            if let Some(value) = part.strip_prefix("alloc=") {
                trace.alloc = value.parse().expect("yx-rc alloc count is a u64");
            } else if let Some(value) = part.strip_prefix("free=") {
                trace.free = value.parse().expect("yx-rc free count is a u64");
            } else if let Some(value) = part.strip_prefix("live=") {
                trace.live = value.parse().expect("yx-rc live count is a u64");
            }
        }
        trace
    }

    /// 返回同一源码在 VM/AOT 边界上的失败列表；空列表表示 VM 成功、AOT O0/O2
    /// 均以带源码位置的诊断拒绝且不产生产物。
    fn native_aot_rejection_failures(
        source: &str,
        stem: &str,
        expected_position: &str,
        expected_details: &[&str],
    ) -> Vec<String> {
        let mut failures = Vec::new();
        let dir = TempDir::new().expect("AOT rejection tempdir");
        let source_path = dir.path().join(format!("{stem}.yx"));
        std::fs::write(&source_path, source)
            .unwrap_or_else(|e| panic!("write AOT rejection fixture {stem}: {e}"));

        let vm = Command::new(test_yx_bin())
            .arg("run")
            .arg(&source_path)
            .output()
            .expect("run VM fixture for AOT rejection boundary");
        if !vm.status.success() {
            failures.push(format!(
                "VM must accept {stem} so the rejection is AOT-specific: {}",
                String::from_utf8_lossy(&vm.stderr)
            ));
        }

        for optimize in [false, true] {
            let stage = if optimize { "O2" } else { "O0" };
            let executable = dir.path().join(format!("{stem}_{stage}"));
            let Err(error) = build_native_with_options(&source_path, &executable, false, optimize)
            else {
                failures.push(format!("{stem} must be rejected at AOT {stage}"));
                continue;
            };
            let detail = format!("{error:#}");
            let expected_location = format!("{}:{expected_position}", source_path.display());
            if !detail.contains("native AOT unsupported input") {
                failures.push(format!(
                    "{stem} at {stage} must fail with an AOT diagnostic rather than ICE or silent success: {detail}"
                ));
            }
            if !detail.contains(&expected_location) {
                failures.push(format!(
                    "{stem} at {stage} must carry source position {expected_location}: {detail}"
                ));
            }
            for expected in expected_details {
                if !detail.contains(expected) {
                    failures.push(format!(
                        "{stem} at {stage} must name {expected:?}: {detail}"
                    ));
                }
            }
            if executable.exists() {
                failures.push(format!(
                    "{stem} rejected at {stage} must not write a native artifact"
                ));
            }
        }
        failures
    }

    /// 返回用户 Drop 夹具在 VM/O0/O2 的输出与跨后端一致性失败列表。
    fn native_stdout_matches_vm_failures(
        source: &str,
        stem: &str,
        expected_stdout: &str,
    ) -> Vec<String> {
        let mut failures = Vec::new();
        let vm_dir = TempDir::new().expect("user Drop VM tempdir");
        let vm_source = vm_dir.path().join(format!("{stem}_vm.yx"));
        std::fs::write(&vm_source, source).expect("write user Drop VM fixture");
        let vm = Command::new(test_yx_bin())
            .arg("run")
            .arg(&vm_source)
            .output()
            .expect("run user Drop VM fixture");
        if !vm.status.success() {
            failures.push(format!(
                "VM user Drop fixture {stem} failed: {}",
                String::from_utf8_lossy(&vm.stderr)
            ));
        }
        if vm.stdout != expected_stdout.as_bytes() {
            failures.push(format!(
                "VM user Drop fixture {stem} must print {expected_stdout:?}, got {:?}",
                String::from_utf8_lossy(&vm.stdout)
            ));
        }
        for optimize in [false, true] {
            let stage = if optimize { "O2" } else { "O0" };
            let (_dir, _source, executable) = build(source, &format!("{stem}_{stage}"), optimize);
            let native = run_native(&executable);
            if !native.status.success() {
                failures.push(format!(
                    "native user Drop fixture {stem} at {stage} failed: {}",
                    String::from_utf8_lossy(&native.stderr)
                ));
                continue;
            }
            if native.stdout != vm.stdout {
                failures.push(format!(
                    "native/VM stdout mismatch for {stem} at {stage}: native={:?} vm={:?}",
                    String::from_utf8_lossy(&native.stdout),
                    String::from_utf8_lossy(&vm.stdout)
                ));
            }
        }
        failures
    }

    /// 要求同一条源码在 O0 与 O2 下都「恰好释放一次」：VM 与 O0/O2 的退出码、
    /// stdout 一致，原生 trace 的 alloc == free 且 live == 0。
    fn assert_native_rc_release(
        source: &str,
        stem: &str,
    ) {
        let vm_dir = TempDir::new().expect("native rc vm tempdir");
        let vm_source = vm_dir.path().join(format!("{stem}_vm.yx"));
        std::fs::write(&vm_source, source).expect("write native rc vm fixture");
        let vm = Command::new(test_yx_bin())
            .arg("run")
            .arg(&vm_source)
            .output()
            .expect("run native rc VM fixture");
        assert!(
            vm.status.success(),
            "VM native rc fixture {stem} failed: {}",
            String::from_utf8_lossy(&vm.stderr)
        );

        for optimize in [false, true] {
            let (_dir, _source, executable) = build(source, stem, optimize);
            let native = run_native_with_rc_trace(&executable);
            assert!(
                native.status.success(),
                "traced native fixture {stem} failed (optimize={optimize}): {}",
                String::from_utf8_lossy(&native.stderr)
            );
            assert_eq!(
                native.status.code(),
                vm.status.code(),
                "VM/native status mismatch for {stem} (optimize={optimize})"
            );
            assert_eq!(
                native.stdout, vm.stdout,
                "VM/native stdout mismatch for {stem} (optimize={optimize})"
            );
            let trace = parse_rc_trace(&native.stderr);
            assert!(
                trace.alloc > 0,
                "fixture {stem} must allocate a closure environment (optimize={optimize}): alloc={} free={}",
                trace.alloc,
                trace.free
            );
            assert_eq!(
                trace.alloc, trace.free,
                "closure environments must be released exactly once (optimize={optimize}): alloc={} free={} live={}",
                trace.alloc, trace.free, trace.live
            );
            assert_eq!(
                trace.live, 0,
                "no closure environment may stay live after the program ends (optimize={optimize})"
            );
        }
    }

    /// 跑一份源码的 VM 与原生 O0/O2，返回两组 RC 计数（O0, O2 的 alloc/free/live）。
    ///
    /// 只服务 owned 字符串判据：`alloc/free/live` 是运行时对象头计数，不是对外
    /// 契约；VM 与原生 O0/O2 的退出码与 stdout 仍逐项比对。
    fn native_owned_rc_traces(
        source: &str,
        stem: &str,
    ) -> [(u64, u64, u64); 2] {
        let vm_dir = TempDir::new().expect("owned rc vm tempdir");
        let vm_source = vm_dir.path().join(format!("{stem}_vm.yx"));
        std::fs::write(&vm_source, source).expect("write owned rc vm fixture");
        let vm = Command::new(test_yx_bin())
            .arg("run")
            .arg(&vm_source)
            .output()
            .expect("run owned rc VM fixture");
        assert!(
            vm.status.success(),
            "VM owned rc fixture {stem} failed: {}",
            String::from_utf8_lossy(&vm.stderr)
        );
        let mut traces = [(0, 0, 0); 2];
        for (index, optimize) in [false, true].into_iter().enumerate() {
            let (_dir, _source, executable) = build(source, stem, optimize);
            let native = run_native_with_rc_trace(&executable);
            assert!(
                native.status.success(),
                "traced native fixture {stem} failed (optimize={optimize}): {}",
                String::from_utf8_lossy(&native.stderr)
            );
            assert_eq!(
                native.status.code(),
                vm.status.code(),
                "VM/native status mismatch for {stem} (optimize={optimize})"
            );
            assert_eq!(
                native.stdout, vm.stdout,
                "VM/native stdout mismatch for {stem} (optimize={optimize})"
            );
            let trace = parse_rc_trace(&native.stderr);
            traces[index] = (trace.alloc, trace.free, trace.live);
        }
        traces
    }

    /// 断言带对象头的值（owned 字符串 / 容器 / 闭包环境）在**直值路径**上恰好
    /// 回收一次：alloc > 0、alloc == free、live == 0（与 S3.1 的闭包环境判据
    /// 同一口径，但不依赖闭包）。
    fn assert_native_rc_balanced(
        source: &str,
        stem: &str,
    ) {
        let traces = native_owned_rc_traces(source, stem);
        for (index, (alloc, free, live)) in traces.into_iter().enumerate() {
            let optimize = ["O0", "O2"][index];
            assert!(
                alloc > 0,
                "fixture {stem} must allocate a heap object ({optimize})"
            );
            assert_eq!(
                free, alloc,
                "heap objects on the value path are released exactly once ({optimize}): alloc={alloc} free={free} live={live}"
            );
            assert_eq!(
                live, 0,
                "no heap object may stay live after the program ends ({optimize})"
            );
        }
    }

    /// 断言 owned 字符串在**指定分配数**下恰好回收：alloc == expected、
    /// alloc == free、live == 0；VM/O0/O2 的退出码与 stdout 比对沿用
    /// `native_owned_rc_traces`。
    fn assert_native_owned_rc_counts(
        source: &str,
        stem: &str,
        expected_alloc: u64,
    ) {
        let traces = native_owned_rc_traces(source, stem);
        for (index, (alloc, free, live)) in traces.into_iter().enumerate() {
            let optimize = ["O0", "O2"][index];
            assert_eq!(
                alloc, expected_alloc,
                "fixture {stem} must allocate {expected_alloc} owned string(s) ({optimize}): alloc={alloc} free={free} live={live}"
            );
            assert_eq!(
                free, alloc,
                "every owned string must be released exactly once ({optimize}): alloc={alloc} free={free} live={live}"
            );
            assert_eq!(
                live, 0,
                "no owned string may stay live after the program ends ({optimize})"
            );
        }
    }

    fn repo_project(name: &str) -> (PathBuf, PathBuf) {
        let project = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("yaoxiang-multifile")
            .join(name);
        let entry = project.join("main.yx");
        (project, entry)
    }

    fn assert_native_project_matches_vm(
        project: &Path,
        entry: &Path,
    ) {
        let vm = Command::new(test_yx_bin())
            .current_dir(project)
            .arg("run")
            .arg(entry)
            .output()
            .expect("run VM multi-file fixture");
        assert!(
            vm.status.success(),
            "VM multi-file fixture failed: {}",
            String::from_utf8_lossy(&vm.stderr)
        );

        let dir = TempDir::new().expect("multi-file API tempdir");
        for optimize in [false, true] {
            let output = dir.path().join(format!("api_o{}", u8::from(optimize)));
            build_native_project_with_options(
                entry,
                &output,
                false,
                optimize,
                CompileConfig::default(),
            )
            .unwrap_or_else(|e| panic!("API multi-file build {optimize}: {e:#}"));
            let native = run_native(&output);
            assert!(
                native.status.success(),
                "API multi-file native failed (optimize={optimize}): {}",
                String::from_utf8_lossy(&native.stderr)
            );
            assert_eq!(
                native.status.code(),
                vm.status.code(),
                "API native/VM status mismatch (optimize={optimize})"
            );
            assert_eq!(
                native.stdout, vm.stdout,
                "API native/VM stdout mismatch (optimize={optimize})"
            );
        }

        let cli_output = dir.path().join("cli");
        let cli = Command::new(test_yx_bin())
            .current_dir(project)
            .arg("build")
            .arg(entry)
            .arg("--emit")
            .arg("exe")
            .arg("--output")
            .arg(&cli_output)
            .output()
            .expect("run CLI multi-file build");
        assert!(
            cli.status.success(),
            "CLI multi-file build failed: {}",
            String::from_utf8_lossy(&cli.stderr)
        );
        let native = run_native(&cli_output);
        assert!(
            native.status.success(),
            "CLI multi-file native failed: {}",
            String::from_utf8_lossy(&native.stderr)
        );
        assert_eq!(
            native.status.code(),
            vm.status.code(),
            "CLI native/VM status mismatch"
        );
        assert_eq!(native.stdout, vm.stdout, "CLI native/VM stdout mismatch");
    }

    fn assert_diagnostic(
        stderr: &[u8],
        code: &str,
        file: &Path,
        line: usize,
    ) {
        let text = String::from_utf8_lossy(stderr);
        assert!(
            text.contains(code),
            "diagnostic should contain {code}: {text:?}"
        );
        let location = format!("{}:{line}:", file.display());
        assert!(
            text.contains(&location),
            "diagnostic should contain {location}: {text:?}"
        );
    }

    /// 从诊断文本里取该文件的第一个 `file:line:` 位置行号；没有时返回 None。
    /// 用于把原生诊断的位置与 VM 诊断逐项比对，而不是在测试里另抄一份行号。
    fn diagnostic_line(
        stderr: &[u8],
        file: &Path,
    ) -> Option<usize> {
        let text = String::from_utf8_lossy(stderr);
        let marker = format!("{}:", file.display());
        let start = text.find(&marker)? + marker.len();
        let digits: String = text[start..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().ok()
    }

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

    fn write_project(
        root: &Path,
        files: &[(&str, &str)],
    ) {
        std::fs::create_dir_all(root).expect("create temp project");
        for (name, source) in files {
            std::fs::write(root.join(name), source)
                .unwrap_or_else(|e| panic!("write project file {name}: {e}"));
        }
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

    fn build_synthetic(
        module: &ModuleIR,
        stem: &str,
        optimize: bool,
    ) -> (TempDir, PathBuf) {
        let dir = TempDir::new().expect("synthetic native tempdir");
        let output = dir.path().join(format!("{stem}_{}", u8::from(optimize)));
        let source = dir.path().join(format!("{stem}.yx"));
        compile_ir_to_executable(module, &source.display().to_string(), &output, optimize)
            .unwrap_or_else(|e| {
                panic!(
                    "build synthetic native fixture {stem} (O{}): {e:#}",
                    u8::from(optimize)
                )
            });
        (dir, output)
    }

    /// 合成 IR：闭包环境在拷贝后的生命周期。
    ///
    /// 真实 Driver 没有「把闭包值拷贝到另一个 SSA 值、先释放源、再取用拷贝」
    /// 的生产者（闭包值要么落到局部槽，要么作为实参/返回值转移），所以 R2 的
    /// 「拷贝即 retain」用合成 IR 钉：`Move` 之后再 `Drop` 源值，拷贝必须仍然
    /// 有效；末尾 `Drop` 拷贝时恰好回收一次。缺 retain 时第二次 `Drop` 会变成
    /// 重复释放（trace 通道报错退出），或层函数读到已毒化的环境字段而断言失败。
    fn closure_copy_module() -> ModuleIR {
        let closure_type = || yaoxiang::frontend::core::sema::MonoType::Fn {
            params: vec![],
            return_type: Box::new(yaoxiang::frontend::core::sema::MonoType::Int(64)),
        };
        let layer = FunctionIR {
            name: "copy_layer".to_string(),
            def: None,
            params: vec![],
            return_type: yaoxiang::frontend::core::sema::MonoType::Int(64),
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::LoadUpvalue {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            upvalue_idx: 0,
                            span: Span::dummy(),
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![],
                }],
                entry: 0,
                locals: vec![LocalSlot::temp(
                    yaoxiang::frontend::core::sema::MonoType::Int(64),
                )],
                values: vec![yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                }],
                value_slots: vec![],
            },
        };
        let function = FunctionIR {
            name: "copy_closure".to_string(),
            def: None,
            params: vec![],
            return_type: yaoxiang::frontend::core::sema::MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::MakeClosure {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            func: "copy_layer".to_string(),
                            def: None,
                            env: vec![Operand::Const(ConstValue::Int(7))],
                            span: Span::dummy(),
                        },
                        Instruction::Move {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            span: Span::dummy(),
                        },
                        Instruction::CallDyn {
                            dst: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(2))),
                            func: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            args: vec![],
                            span: Span::dummy(),
                        },
                        Instruction::Load {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(3)),
                            src: Operand::Const(ConstValue::Int(7)),
                            span: Span::dummy(),
                        },
                        Instruction::Eq {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(4)),
                            lhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
                            rhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(3)),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![
                                Operand::Value(yaoxiang::middle::ir::ir::ValueId(4)),
                                Operand::Const(ConstValue::String(
                                    "closure env survives a copy".to_string(),
                                )),
                            ],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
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
                        ty: closure_type(),
                        debug_name: None,
                        defining_block: 0,
                    },
                    yaoxiang::middle::ir::ir::ValueInfo {
                        ty: closure_type(),
                        debug_name: None,
                        defining_block: 0,
                    },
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
        ModuleIR {
            entry_function: Some("copy_closure".to_string()),
            functions: vec![function, layer],
            ..ModuleIR::default()
        }
    }

    /// 合成 IR：**字符串环境字段**在环境拷贝后的生命周期（S3.4）。
    ///
    /// 性质：字符串字段是环境对象持有的那份引用；环境析构在**最后一个环境引用**
    /// 释放时执行，字段随环境回收，程序结束时 alloc == free、live == 0。这条性质
    /// 与实现选择无关——「每份持有者恰好 release 一次」由引用计数语义直接推出：
    /// 拷贝使环境计数 +1，源值释放不减少字段引用，字段只在环境计数归零时释放。
    ///
    /// 两个变异各自破坏其中一条：环境析构漏掉字段 release → live == 1（泄漏）；
    /// 字段 release 提前到最后一次环境引用之前 → 层函数读到已释放缓冲区，断言
    /// 失败或 trace 通道报重复释放。
    ///
    /// 真实 Driver 不生产「拷贝闭包值 → 释放源值 → 调用拷贝」这条顺序（闭包值
    /// 要么直接调用、要么落局部槽），因此用合成 IR 直接驱动
    /// `compile_ir_to_executable`，把判据钉在环境析构与运行时记账上。
    fn closure_string_env_copy_module() -> ModuleIR {
        let string_type = || yaoxiang::frontend::core::sema::MonoType::Generic {
            name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
                .expect("String is a valid bare type name"),
            args: Vec::new(),
        };
        let layer = FunctionIR {
            name: "string_copy_layer".to_string(),
            def: None,
            params: vec![],
            return_type: string_type(),
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::LoadUpvalue {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            upvalue_idx: 0,
                            span: Span::dummy(),
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![],
                }],
                entry: 0,
                locals: vec![],
                values: vec![string_value_info(0)],
                value_slots: vec![],
            },
        };
        let function = FunctionIR {
            name: "string_env_copy".to_string(),
            def: None,
            params: vec![],
            return_type: yaoxiang::frontend::core::sema::MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        // owned 字符串：环境字段的那一份引用由创建点 retain。
                        Instruction::Add {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            lhs: Operand::Const(ConstValue::String("a".to_string())),
                            rhs: Operand::Const(ConstValue::String("b".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::MakeClosure {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            func: "string_copy_layer".to_string(),
                            def: None,
                            env: vec![Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))],
                            span: Span::dummy(),
                        },
                        Instruction::Move {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            span: Span::dummy(),
                        },
                        // 先释放源字符串与源闭包：环境仍持有字符串的一份引用，
                        // 拷贝（ValueId(2)）持有环境的第二份引用。
                        Instruction::Drop {
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            span: Span::dummy(),
                        },
                        Instruction::CallDyn {
                            dst: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(3))),
                            func: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
                            args: vec![],
                            span: Span::dummy(),
                        },
                        Instruction::Eq {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(4)),
                            lhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(3)),
                            rhs: Operand::Const(ConstValue::String("ab".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![
                                Operand::Value(yaoxiang::middle::ir::ir::ValueId(4)),
                                Operand::Const(ConstValue::String(
                                    "the captured string survives the copy".to_string(),
                                )),
                            ],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(3)),
                            span: Span::dummy(),
                        },
                        // 最后一个环境引用：环境回收时析构释放字符串字段。
                        Instruction::Drop {
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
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
                    string_value_info(0),
                    yaoxiang::middle::ir::ir::ValueInfo {
                        ty: yaoxiang::frontend::core::sema::MonoType::Fn {
                            params: vec![],
                            return_type: Box::new(string_type()),
                        },
                        debug_name: None,
                        defining_block: 0,
                    },
                    yaoxiang::middle::ir::ir::ValueInfo {
                        ty: yaoxiang::frontend::core::sema::MonoType::Fn {
                            params: vec![],
                            return_type: Box::new(string_type()),
                        },
                        debug_name: None,
                        defining_block: 0,
                    },
                    string_value_info(0),
                    bool_value_info(0),
                ],
                value_slots: vec![],
            },
        };
        ModuleIR {
            entry_function: Some("string_env_copy".to_string()),
            functions: vec![function, layer],
            ..ModuleIR::default()
        }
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
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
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

    fn assert_native_matches_vm(
        source: &str,
        stem: &str,
    ) {
        let (_vm_dir, source_path, _) = build(source, &format!("{stem}_vm"), false);
        let vm = Command::new(test_yx_bin())
            .arg("run")
            .arg(&source_path)
            .output()
            .expect("run VM control-flow fixture");

        for optimize in [false, true] {
            let (_dir, _source, executable) = build(source, stem, optimize);
            let native = run_native(&executable);
            assert!(
                native.status.success(),
                "native control-flow fixture {stem} failed (optimize={optimize}): {}",
                String::from_utf8_lossy(&native.stderr)
            );
            assert!(
                vm.status.success(),
                "VM control-flow fixture {stem} failed: {}",
                String::from_utf8_lossy(&vm.stderr)
            );
            assert_eq!(
                native.status.code(),
                vm.status.code(),
                "native/VM status mismatch for {stem} (optimize={optimize})"
            );
            assert_eq!(
                native.stdout, vm.stdout,
                "native/VM stdout mismatch for {stem} (optimize={optimize})"
            );
        }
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

    #[test]
    fn test_native_if_value_merge_matches_vm() {
        // Arrange：if 表达式作值 → 两臂写同一 Local，汇合后读（批次 3.5 前被拒）。
        let source = concat!(
            "use std.assert\n",
            "pick: (c: Bool) -> Int = (c) => {\n",
            "    x = if c { 42 } else { 7 }\n",
            "    x + 1\n",
            "}\n",
            "assert.assert(pick(true) == 43, \"if true yields 43\")\n",
            "assert.assert(pick(false) == 8, \"if false yields 8\")\n",
        );

        // Act
        assert_native_matches_vm(source, "if_value");

        // Assert
        // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
    }

    #[test]
    fn test_native_while_merge_value_matches_vm() {
        // Arrange：while 条件里的 and 短路合流产生 Phi（循环头带显式未知 incoming），
        // 汇合值按前驱边登记并由布局落空边进入。
        let source = concat!(
            "use std.assert\n",
            "count: () -> Int = () => {\n",
            "    mut i = 0\n",
            "    while i < 5 and i != 3 {\n",
            "        i = i + 1\n",
            "    }\n",
            "    i\n",
            "}\n",
            "assert.assert(count() == 3, \"while and-merge exits at 3\")\n",
        );

        // Act
        assert_native_matches_vm(source, "while_merge");

        // Assert
        // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
    }

    #[test]
    fn test_native_nested_merge_value_matches_vm() {
        // Arrange：嵌套 if 表达式作值 → 两级 Phi 链 + 汇合后的 Local 读。
        let source = concat!(
            "use std.assert\n",
            "score: (s: Int) -> Int = (s) => {\n",
            "    grade = if s >= 90 { 1 } else { if s >= 80 { 2 } else { 3 } }\n",
            "    grade\n",
            "}\n",
            "assert.assert(score(95) == 1, \"grade A\")\n",
            "assert.assert(score(85) == 2, \"grade B\")\n",
            "assert.assert(score(70) == 3, \"grade C\")\n",
        );

        // Act
        assert_native_matches_vm(source, "nested_merge");

        // Assert
        // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
    }

    #[test]
    fn test_native_phi_short_circuit_merge_matches_vm() {
        // Arrange：and/or 短路合流产生 Phi（合流块经块尾落空边进入，无 Jmp）。
        let source = concat!(
            "use std.assert\n",
            "both: (a: Bool, b: Bool) -> Bool = (a, b) => a and b\n",
            "either: (a: Bool, b: Bool) -> Bool = (a, b) => a or b\n",
            "assert.assert(both(true, true), \"and tt\")\n",
            "assert.assert(both(true, false) == false, \"and tf\")\n",
            "assert.assert(either(false, true), \"or ft\")\n",
            "assert.assert(either(false, false) == false, \"or ff\")\n",
        );

        // Act
        assert_native_matches_vm(source, "phi_short_circuit");

        // Assert
        // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
    }

    #[test]
    fn test_native_phi_failure_path_matches_vm_diagnostic() {
        // Arrange：含 Phi 汇合的函数里发生运行期失败，诊断码与源码行必须与 VM 一致。
        let source = concat!(
            "use std.assert\n",
            "broken: (n: Int) -> Int = (n) => 10 / n\n",
            "choose: (c: Bool) -> Int = (c) => if c { broken(0) } else { 1 }\n",
            "assert.assert(choose(true) == 0)\n",
        );
        let dir = TempDir::new().expect("phi failure tempdir");
        let source_path = dir.path().join("phi_failure.yx");
        std::fs::write(&source_path, source).expect("write phi failure fixture");

        // Act
        let vm = Command::new(test_yx_bin())
            .arg("run")
            .arg(&source_path)
            .output()
            .expect("run VM phi failure fixture");
        let mut outcomes = Vec::new();
        for optimize in [false, true] {
            let output = dir
                .path()
                .join(format!("phi_failure_o{}", u8::from(optimize)));
            build_native_with_options(&source_path, &output, false, optimize)
                .unwrap_or_else(|e| panic!("build phi failure native {optimize}: {e:#}"));
            outcomes.push((optimize, run_native(&output)));
        }

        // Assert
        assert_eq!(
            vm.status.code(),
            Some(1),
            "VM phi failure exit: {}",
            String::from_utf8_lossy(&vm.stderr)
        );
        assert_diagnostic(&vm.stderr, "E6001", &source_path, 2);
        for (optimize, native) in outcomes {
            assert_eq!(
                native.status.code(),
                Some(1),
                "native phi failure exit (optimize={optimize}): {}",
                String::from_utf8_lossy(&native.stderr)
            );
            assert_diagnostic(&native.stderr, "E6001", &source_path, 2);
        }
    }

    fn simple_value_module(
        ty: yaoxiang::frontend::core::sema::MonoType,
        duplicate: bool,
    ) -> ModuleIR {
        let mut instructions = vec![Instruction::Load {
            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
            src: Operand::Const(ConstValue::Int(1)),
            span: Span::dummy(),
        }];
        if duplicate {
            instructions.push(Instruction::Load {
                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                src: Operand::Const(ConstValue::Int(2)),
                span: Span::dummy(),
            });
        }
        instructions.push(Instruction::Ret {
            value: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
            span: Span::dummy(),
        });
        let function = FunctionIR {
            name: "value".to_string(),
            def: None,
            params: vec![],
            return_type: yaoxiang::frontend::core::sema::MonoType::Int(64),
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions,
                    successors: vec![],
                }],
                entry: 0,
                locals: vec![],
                values: vec![yaoxiang::middle::ir::ir::ValueInfo {
                    ty,
                    debug_name: None,
                    defining_block: 0,
                }],
                value_slots: vec![],
            },
        };
        let mut module = ModuleIR::default();
        module.functions.push(function);
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("value".to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });
        module
    }

    fn phi_module() -> ModuleIR {
        let function = FunctionIR {
            name: "phi".to_string(),
            def: None,
            params: vec![],
            return_type: yaoxiang::frontend::core::sema::MonoType::Int(64),
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![
                    BasicBlock {
                        label: 0,
                        instructions: vec![Instruction::Jmp {
                            target: 1,
                            span: Span::dummy(),
                        }],
                        successors: vec![1],
                    },
                    BasicBlock {
                        label: 1,
                        instructions: vec![
                            Instruction::Phi {
                                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                                incoming: vec![(0, Operand::Const(ConstValue::Int(1)))],
                                span: Span::dummy(),
                            },
                            Instruction::Ret {
                                value: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
                                span: Span::dummy(),
                            },
                        ],
                        successors: vec![],
                    },
                ],
                entry: 0,
                locals: vec![],
                values: vec![yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
                    debug_name: None,
                    defining_block: 1,
                }],
                value_slots: vec![],
            },
        };
        let mut module = ModuleIR::default();
        module.functions.push(function);
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("phi".to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });
        module
    }

    fn compile_error(module: &ModuleIR) -> String {
        let dir = TempDir::new().expect("synthetic error tempdir");
        let output = dir.path().join("rejected");
        let source = dir.path().join("rejected.yx");
        compile_ir_to_executable(module, &source.display().to_string(), &output, false)
            .expect_err("synthetic IR must be rejected")
            .to_string()
    }

    #[test]
    fn test_native_rejected_synthetic_ir_preserves_previous_output() {
        // Arrange：先放一个上次成功的产物；不支持类型的合成 IR 仍须在分析层被拒，
        // 且失败构建不得覆盖旧产物——能力扩展不放宽失败语义。
        let dir = TempDir::new().expect("synthetic preserve tempdir");
        let output = dir.path().join("preserved");
        let source = dir.path().join("preserved.yx");
        std::fs::write(&output, b"previous-good-output").expect("seed output");
        let module =
            simple_value_module(yaoxiang::frontend::core::sema::MonoType::Float(64), false);

        // Act
        let error =
            compile_ir_to_executable(&module, &source.display().to_string(), &output, false)
                .expect_err("unsupported value type must be rejected");

        // Assert
        assert!(
            error.to_string().contains("ValueId(0)"),
            "rejection must name the unsupported value: {error:#}"
        );
        assert_eq!(
            std::fs::read(&output).expect("read preserved output"),
            b"previous-good-output",
            "rejected build must not overwrite previous output"
        );
    }

    /// 活的合并值 + 显式未知 incoming：`ssa::materialize_undef` 的 `Load Void`
    /// 作为一个前驱的 Phi incoming，Phi 的 dst 被返回（可观察）。
    fn live_unknown_incoming_phi_module() -> ModuleIR {
        let function = FunctionIR {
            name: "live_unknown_phi".to_string(),
            def: None,
            params: vec![],
            return_type: yaoxiang::frontend::core::sema::MonoType::Int(64),
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![
                    BasicBlock {
                        label: 0,
                        instructions: vec![
                            Instruction::Load {
                                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                                src: Operand::Const(ConstValue::Void),
                                span: Span::dummy(),
                            },
                            Instruction::Jmp {
                                target: 2,
                                span: Span::dummy(),
                            },
                        ],
                        successors: vec![1],
                    },
                    BasicBlock {
                        label: 1,
                        instructions: vec![
                            Instruction::Phi {
                                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                                incoming: vec![(
                                    0,
                                    Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                                )],
                                span: Span::new(Position::new(5, 13), Position::new(5, 14)),
                            },
                            Instruction::Ret {
                                value: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(1))),
                                span: Span::dummy(),
                            },
                        ],
                        successors: vec![],
                    },
                ],
                entry: 0,
                locals: vec![],
                values: vec![
                    yaoxiang::middle::ir::ir::ValueInfo {
                        ty: yaoxiang::frontend::core::sema::MonoType::TypeRef(
                            yaoxiang::frontend::core::types::identity::Nominal::flat("?")
                                .expect("'?' is a valid bare type name"),
                        ),
                        debug_name: None,
                        defining_block: 0,
                    },
                    yaoxiang::middle::ir::ir::ValueInfo {
                        ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
                        debug_name: None,
                        defining_block: 1,
                    },
                ],
                value_slots: vec![],
            },
        };
        let mut module = ModuleIR::default();
        module.functions.push(function);
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("live_unknown_phi".to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });
        module
    }

    #[test]
    fn test_native_live_unknown_incoming_phi_is_rejected_with_location() {
        // Arrange：live Phi + 显式未知 incoming（materialize_undef 的 Load Void）——
        // undef 会成为可观察的未定义值，必须在分析层带位置拒绝，不产生产物。
        let dir = TempDir::new().expect("live unknown phi tempdir");
        let source = dir.path().join("live_unknown.yx");
        let output = dir.path().join("live_unknown");
        let module = live_unknown_incoming_phi_module();

        // Act
        let error =
            compile_ir_to_executable(&module, &source.display().to_string(), &output, false)
                .expect_err("a live Phi merging an explicit unknown incoming must be rejected");

        // Assert
        let detail = format!("{error:#}");
        assert!(
            detail.contains("native AOT unsupported input")
                && detail.contains(&format!("{}:5:13", source.display())),
            "diagnostic must carry the source position: {detail}"
        );
        assert!(
            detail.contains("explicitly unknown")
                && detail.contains("Void")
                && detail.contains("undef"),
            "diagnostic must explain the observability boundary: {detail}"
        );
        assert!(
            !output.exists(),
            "rejected build must not create a native artifact"
        );
    }

    #[test]
    fn test_native_explicit_unknown_value_is_rejected() {
        // Arrange
        let module = simple_value_module(
            yaoxiang::frontend::core::sema::MonoType::TypeRef(
                yaoxiang::frontend::core::types::identity::Nominal::flat("?")
                    .expect("'?' is a valid bare type name"),
            ),
            false,
        );

        // Act
        let detail = compile_error(&module);

        // Assert
        assert!(
            detail.contains("ValueId(0)") && detail.contains("TypeRef(\"?\")"),
            "unknown value diagnostic must name id/type: {detail}"
        );
    }

    #[test]
    fn test_native_unsupported_value_type_is_rejected() {
        // Arrange：容器切片只打开 Vec 与 Dict；Set/Tuple/结构体等其它容器仍在
        // 支持集外（Float 自批次 4.5 起已是标量支持集成员，Dict 自 S4.2 起也
        // 已进入支持集，都不能再当「不支持类型」的样例）。
        let module = simple_value_module(
            yaoxiang::frontend::core::sema::MonoType::Generic {
                name: yaoxiang::frontend::core::types::identity::Nominal::flat("Set")
                    .expect("Set is a valid bare type name"),
                args: vec![yaoxiang::frontend::core::sema::MonoType::Int(64)],
            },
            false,
        );

        // Act
        let detail = compile_error(&module);

        // Assert
        assert!(
            detail.contains("ValueId(0)") && detail.contains("Set"),
            "unsupported value diagnostic must name id/type: {detail}"
        );
    }

    #[test]
    fn test_native_multi_definition_value_is_rejected() {
        // Arrange
        let module = simple_value_module(yaoxiang::frontend::core::sema::MonoType::Int(64), true);

        // Act
        let detail = compile_error(&module);

        // Assert
        assert!(
            detail.contains("verification"),
            "multi-definition must fail SSA entry verification: {detail}"
        );
    }

    #[test]
    fn test_native_phi_module_builds_and_runs() {
        // Arrange：合成 IR 的单前驱 Phi（批次 3.5 前被 AOT-3.5 边界拒绝）。
        // O0 与 O2 都跑：优化器会重排汇合边，判据不能只钉在 O0。
        let module = phi_module();

        // Act & Assert
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "phi", optimize);
            let output = run_native(&executable);
            assert!(
                output.status.success(),
                "synthetic Phi module should build and run (O{}): {}",
                u8::from(optimize),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    /// 合成 IR：菱形 CFG 的 String Phi。两个前驱各载入内容相同的字面量，汇合块用
    /// `Phi` 取回并与第三个同内容字面量比较。三处字面量在 LLVM 里是三个不同的
    /// 全局，因此这条判据钉住「内容相等，不是指针相等」（批次 4.1）。
    fn string_phi_module() -> ModuleIR {
        let function = FunctionIR {
            name: "string_phi".to_string(),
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
                            Instruction::Load {
                                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                                src: Operand::Const(ConstValue::String("same".to_string())),
                                span: Span::dummy(),
                            },
                            Instruction::Jmp {
                                target: 5,
                                span: Span::dummy(),
                            },
                        ],
                        successors: vec![3],
                    },
                    BasicBlock {
                        label: 2,
                        instructions: vec![
                            Instruction::Load {
                                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                                src: Operand::Const(ConstValue::String("same".to_string())),
                                span: Span::dummy(),
                            },
                            Instruction::Jmp {
                                target: 5,
                                span: Span::dummy(),
                            },
                        ],
                        successors: vec![3],
                    },
                    BasicBlock {
                        label: 3,
                        instructions: vec![
                            Instruction::Phi {
                                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
                                incoming: vec![
                                    (1, Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
                                    (2, Operand::Value(yaoxiang::middle::ir::ir::ValueId(1))),
                                ],
                                span: Span::dummy(),
                            },
                            Instruction::Load {
                                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(3)),
                                src: Operand::Const(ConstValue::String("same".to_string())),
                                span: Span::dummy(),
                            },
                            Instruction::Eq {
                                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(4)),
                                lhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
                                rhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(3)),
                                span: Span::dummy(),
                            },
                            Instruction::Call {
                                dst: None,
                                func: Operand::Const(ConstValue::String(
                                    "std.assert.assert".to_string(),
                                )),
                                args: vec![Operand::Value(yaoxiang::middle::ir::ir::ValueId(4))],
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
                values: vec![
                    string_value_info(1),
                    string_value_info(2),
                    string_value_info(3),
                    string_value_info(3),
                    bool_value_info(3),
                ],
                value_slots: vec![],
            },
        };
        let mut module = ModuleIR::default();
        module.functions.push(function);
        for arm in [true, false] {
            module.init.push(Instruction::Call {
                dst: None,
                func: Operand::Const(ConstValue::String("string_phi".to_string())),
                args: vec![Operand::Const(ConstValue::Bool(arm))],
                def: None,
                span: Span::dummy(),
            });
        }
        module
    }

    fn string_value_info(block: usize) -> yaoxiang::middle::ir::ir::ValueInfo {
        yaoxiang::middle::ir::ir::ValueInfo {
            ty: yaoxiang::frontend::core::sema::MonoType::Generic {
                name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
                    .expect("String is a valid bare type name"),
                args: Vec::new(),
            },
            debug_name: None,
            defining_block: block,
        }
    }

    fn bool_value_info(block: usize) -> yaoxiang::middle::ir::ir::ValueInfo {
        yaoxiang::middle::ir::ir::ValueInfo {
            ty: yaoxiang::frontend::core::sema::MonoType::Bool,
            debug_name: None,
            defining_block: block,
        }
    }

    #[test]
    fn test_native_string_equality_matches_vm() {
        // Arrange：判等按内容比较——独立字面量、经形参、空串，以及同长度同前缀
        // 但后位不同的用例。指针身份在语言层不可观察：S3.2 起字面量各自是带对象
        // 头的只读全局（不再依赖链接器合并），owned 字符串更是各自独立分配——
        // 内容相等与地址相等无关，判据是内容本身。
        let source = concat!(
            "use std.assert\n",
            "same: (s: String) -> Bool = (s) => s == \"same\"\n",
            "differ: (s: String) -> Bool = (s) => s != \"same\"\n",
            "differ_shared: (s: String) -> Bool = (s) => s != \"sAme\"\n",
            "empty: (s: String) -> Bool = (s) => s == \"\"\n",
            "main: () -> Void = {\n",
            "    a = \"same\"\n",
            "    b = \"same\"\n",
            "    assert.assert(a == b, \"two independent literals with identical content compare equal\")\n",
            "    assert.assert(same(a), \"parameter carries the same content\")\n",
            "    assert.assert(differ(\"other\"), \"different content is not equal\")\n",
            "    assert.assert(differ_shared(\"same\"), \"same length and shared first byte still differ\")\n",
            "    assert.assert(empty(\"\"), \"empty strings are equal\")\n",
            "    assert.assert(differ(\"\"), \"empty differs from the non-empty literal\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "string_equality");

        // Assert
        // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
    }

    #[test]
    fn test_native_string_ordering_matches_vm() {
        // Arrange：六个算子的顺序语义——前缀、多字节、空串、大小写都是字节序。
        let source = concat!(
            "use std.assert\n",
            "lt: (a: String, b: String) -> Bool = (a, b) => a < b\n",
            "le: (a: String, b: String) -> Bool = (a, b) => a <= b\n",
            "gt: (a: String, b: String) -> Bool = (a, b) => a > b\n",
            "ge: (a: String, b: String) -> Bool = (a, b) => a >= b\n",
            "main: () -> Void = {\n",
            "    assert.assert(lt(\"abc\", \"abd\"), \"same prefix compares the next byte\")\n",
            "    assert.assert(lt(\"a\", \"ab\"), \"a prefix is smaller than its extension\")\n",
            "    assert.assert(gt(\"ab\", \"a\"), \"an extension is greater than its prefix\")\n",
            "    assert.assert(lt(\"\", \"a\"), \"the empty string is the smallest\")\n",
            "    assert.assert(le(\"abc\", \"abc\"), \"equal content is less-or-equal\")\n",
            "    assert.assert(ge(\"abc\", \"abc\"), \"equal content is greater-or-equal\")\n",
            "    assert.assert(gt(\"é\", \"z\"), \"multibyte compares by UTF-8 bytes\")\n",
            "    assert.assert(lt(\"Z\", \"a\"), \"uppercase bytes precede lowercase\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "string_ordering");

        // Assert
        // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
    }

    #[test]
    fn test_native_string_compare_through_return_matches_vm() {
        // Arrange：String 经返回值与 if 值汇合后再比较，来源不是字面量。
        let source = concat!(
            "use std.assert\n",
            "pick: (c: Bool) -> String = (c) => {\n",
            "    x = if c { \"yes\" } else { \"no\" }\n",
            "    x\n",
            "}\n",
            "main: () -> Void = {\n",
            "    assert.assert(pick(true) == \"yes\", \"if true merges yes\")\n",
            "    assert.assert(pick(false) != \"yes\", \"if false merges no\")\n",
            "    assert.assert(pick(false) == \"no\", \"merged value compares by content\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "string_return");

        // Assert
        // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
    }

    #[test]
    fn test_native_string_phi_merge_compares_by_content() {
        // Arrange：菱形 CFG 的 String Phi；合并值与第三个同内容字面量比较。
        // O0 与 O2 都跑：该判据不能只在 O0 单点成立。
        let module = string_phi_module();

        // Act & Assert
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "string_phi", optimize);
            let output = run_native(&executable);
            assert!(
                output.status.success(),
                "String Phi merged value must compare equal by content (O{}): {}",
                u8::from(optimize),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn test_native_string_operation_outside_slice_is_rejected() {
        // Arrange：`s[i]`（StringGetChar）不在批次 4.1 的支持集内，必须带位置拒绝。
        let dir = TempDir::new().expect("string slice tempdir");
        let source = dir.path().join("string_index.yx");
        let executable = dir.path().join("string_index");
        std::fs::write(
            &source,
            concat!(
                "use std.assert\n",
                "main: () -> Void = {\n",
                "    s = \"abc\"\n",
                "    c = s[0]\n",
                "    assert.assert(c == \"a\")\n",
                "}\n",
                "main()\n",
            ),
        )
        .expect("write unsupported string op fixture");

        // Act
        let error = build_native_with_options(&source, &executable, false, false)
            .expect_err("StringGetChar stays outside the batch 4.1 support set");

        // Assert
        let detail = format!("{error:#}");
        assert!(
            detail.contains(&format!("{}:4:", source.display())),
            "rejection must carry the string index position: {detail}"
        );
        assert!(
            detail.contains("StringGetChar"),
            "rejection must identify the unsupported instruction: {detail}"
        );
        assert!(
            !executable.exists(),
            "rejected build must not write a native artifact"
        );
    }

    #[test]
    fn test_native_string_concat_matches_vm() {
        // Arrange：String + String 的真实拼接线是 `Instruction::Add`（VM 在
        // `exec_binary_op` 的 `(String, String)` 分支新建字符串）。覆盖空串、
        // 多字节、内嵌 NUL、链式拼接，以及「owned 结果再与空串拼接」——最后这条
        // 钉住 concat 永远新分配：若空操作数直接返回另一侧的指针，内层缓冲区释放
        // 后外层读取就会悬空。
        let source = concat!(
            "use std.assert\n",
            "use std.io\n",
            "use std.string\n",
            "main: () -> Void = {\n",
            "    assert.assert((\"a\" + \"b\") == \"ab\", \"two literals\")\n",
            "    assert.assert((\"\" + \"abc\") == \"abc\", \"empty left operand\")\n",
            "    assert.assert((\"abc\" + \"\") == \"abc\", \"empty right operand\")\n",
            "    assert.assert((\"\" + \"\") == \"\", \"both operands empty\")\n",
            "    assert.assert((\"hé\" + \"llo\") == \"héllo\", \"multibyte payload\")\n",
            "    assert.assert((\"a\\u{0}b\" + \"\\u{0}\") == \"a\\u{0}b\\u{0}\", \"embedded NUL payload\")\n",
            "    assert.assert(((\"a\" + \"b\") + \"c\") == \"abc\", \"chained concat\")\n",
            "    s = (\"a\" + \"b\") + \"\"\n",
            "    assert.assert(string.len(s) == 2, \"empty operand must not alias the owned buffer\")\n",
            "    io.println(\"hello, \" + \"world\")\n",
            "    io.println((\"a\" + \"b\") + \"c\")\n",
            "    io.println(\"\" + \"only\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "string_concat");

        // Assert
        // assert_native_matches_vm 已逐字节比对 VM 与 O0/O2 的退出码与 stdout。
    }

    #[test]
    fn test_native_string_concat_of_parameters_matches_vm() {
        // Arrange：原「String + String 被拒绝」的夹具转正向——形参上的拼接是
        // 真实程序最常走的形态，必须与 VM 同结果（同一份源码在 VM 上可跑）。
        let source = concat!(
            "use std.assert\n",
            "use std.io\n",
            "join: (a: String, b: String) -> String = (a, b) => a + b\n",
            "main: () -> Void = {\n",
            "    assert.assert(join(\"hello, \", \"world\") == \"hello, world\", \"concat\")\n",
            "    io.println(join(\"a\", \"b\"))\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "string_concat_params");

        // Assert
        // assert_native_matches_vm 已断言 VM 与 O0/O2 的退出码与 stdout 一致。
    }

    #[test]
    fn test_native_string_concat_return_of_borrowed_parameter_matches_vm() {
        // Arrange：callee 把**借用**的形参交回调用方（RFC-009 的 Dup 表：String
        // 的返回是复制）。发射层必须先 retain 再交出——否则调用方收养的那份与
        // 形参的那份是同一个引用，两次 Drop 会把缓冲区释放两次。判据同时钉住
        // 直值路径上每份引用恰好释放一次（alloc == free）。
        let source = concat!(
            "use std.assert\n",
            "use std.io\n",
            "echo: (s: String) -> String = (s) => s\n",
            "main: () -> Void = {\n",
            "    assert.assert(echo(\"hi\") == \"hi\", \"echo a literal\")\n",
            "    assert.assert(echo(\"a\" + \"b\") == \"ab\", \"echo an owned string\")\n",
            "    io.println(echo(\"x\" + \"y\"))\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_balanced(source, "string_concat_echo");

        // Assert
        // 断言 VM/O0/O2 一致且 alloc == free：直值路径上每份引用恰好释放一次。
    }

    #[test]
    fn test_native_string_concat_is_freed_exactly_once() {
        // Arrange：直值路径——拼接结果只被消费一次（输出），随后由 Drop(Value)
        // 释放；alloc == free == 1。
        let source = concat!(
            "use std.io\n",
            "main: () -> Void = {\n",
            "    io.println(\"a\" + \"b\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_balanced(source, "string_concat_release");

        // Assert
        // 断言 alloc > 0 且 alloc == free、live == 0（恰好回收一次）。
    }

    #[test]
    fn test_native_string_concat_empty_operand_is_a_new_allocation() {
        // Arrange：concat **永远新分配**——空操作数也不返回操作数指针。判据必须
        // 用表达式形态（结果不落具名槽）：落槽会把槽位的 retain 叠上去，掩盖
        // 「结果与操作数是同一个分配」造成的双重释放。变异「rhs 为空时直接返回
        // lhs 指针」在本判据下必红（trace 报 release of a released object）。
        let source = concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    assert.assert(((\"a\" + \"b\") + \"\") == \"ab\", \"empty operand must not alias the owned buffer\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        let traces = native_owned_rc_traces(source, "string_concat_empty_operand");

        // Assert
        // 内层与外层各一个新分配：alloc == free == 2、live == 0。别名会让两次
        // 释放指向同一块内存，原生进程在 trace 通道直接以 double release 退出。
        for (index, (alloc, free, live)) in traces.into_iter().enumerate() {
            let optimize = ["O0", "O2"][index];
            assert_eq!(
                alloc, 2,
                "each concat allocates a fresh object, including the empty-operand one ({optimize})"
            );
            assert_eq!(
                free, 2,
                "both allocations are released exactly once ({optimize}): alloc={alloc} free={free} live={live}"
            );
            assert_eq!(
                live, 0,
                "no string may stay live after the program ends ({optimize})"
            );
        }
    }

    #[test]
    fn test_native_string_concat_phi_merge_compares_by_content() {
        // Arrange：两条分支各自交出字符串、汇合值经 Phi 与字面量按**内容**判等
        // （不是指针身份）；同时钉住 Phi incoming 的 retain 与汇合值的释放。
        let source = concat!(
            "use std.assert\n",
            "pick: (flag: Bool, a: String, b: String) -> String = (flag, a, b) => if flag { a } else { b }\n",
            "main: () -> Void = {\n",
            "    assert.assert(pick(true, \"a\" + \"b\", \"c\" + \"d\") == \"ab\", \"phi true arm\")\n",
            "    assert.assert(pick(false, \"a\" + \"b\", \"c\" + \"d\") == \"cd\", \"phi false arm\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "string_concat_phi");

        // Assert
        // 合并值经 Phi 后仍按内容比较（__yx_rt_str_eq 不看地址）。
    }

    #[test]
    fn test_native_string_concat_phi_single_use_true_arm_is_released_exactly_once() {
        // Arrange：pick 只走 then 臂——两个拼接实参各分配一次，被选中那份的
        // 引用经 Phi 边**转移**（不再边 retain），全部恰好回收。
        let source = concat!(
            "use std.assert\n",
            "pick: (flag: Bool, a: String, b: String) -> String = (flag, a, b) => if flag { a } else { b }\n",
            "main: () -> Void = {\n",
            "    assert.assert(pick(true, \"a\" + \"b\", \"c\" + \"d\") == \"ab\", \"phi true arm\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_owned_rc_counts(source, "string_concat_phi_true", 2);

        // Assert
        // 修复前 Phi 边 retain 后源值没有释放点：trace 为 alloc=2 free=1 live=1。
    }

    #[test]
    fn test_native_string_concat_phi_single_use_false_arm_is_released_exactly_once() {
        // Arrange：pick 只走 else 臂——该臂在 IR 里按布局落入汇合块（块尾没有
        // Jmp），这条无条件边同样转移；两个拼接各分配一次并恰好回收。
        let source = concat!(
            "use std.assert\n",
            "pick: (flag: Bool, a: String, b: String) -> String = (flag, a, b) => if flag { a } else { b }\n",
            "main: () -> Void = {\n",
            "    assert.assert(pick(false, \"a\" + \"b\", \"c\" + \"d\") == \"cd\", \"phi false arm\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_owned_rc_counts(source, "string_concat_phi_false", 2);

        // Assert
        // 修复前 trace 为 alloc=2 free=1 live=1。
    }

    #[test]
    fn test_native_string_concat_phi_single_use_computed_arms_is_released_exactly_once() {
        // Arrange：两条计算臂各自拼接字面量（字面量是 immortal，不参与计数）；
        // 两次调用各走一条臂：alloc=2、free=2、live=0。
        let source = concat!(
            "use std.assert\n",
            "choose: (flag: Bool) -> String = (flag) => if flag { \"a\" + \"b\" } else { \"c\" + \"d\" }\n",
            "main: () -> Void = {\n",
            "    assert.assert(choose(true) == \"ab\", \"computed true arm\")\n",
            "    assert.assert(choose(false) == \"cd\", \"computed false arm\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_owned_rc_counts(source, "string_concat_phi_computed", 2);

        // Assert
        // 修复前两条计算臂都走边 retain，trace 为 alloc=2 free=0 live=2。
    }

    #[test]
    fn test_native_string_concat_through_global_matches_vm() {
        // Arrange：模块级 String 全局由拼接初始化（批次 4.4 的全局路径与 S3.2
        // 的拼接路径交叉）：init 期分配、写入全局槽、函数内读出比较。
        let source = concat!(
            "use std.assert\n",
            "use std.io\n",
            "greeting: String = \"hello\" + \" world\"\n",
            "main: () -> Void = {\n",
            "    assert.assert(greeting == \"hello world\", \"global initializer concat\")\n",
            "    io.println(greeting)\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "string_concat_global");

        // Assert
        // assert_native_matches_vm 已断言 VM 与 O0/O2 的退出码与 stdout 一致。
    }

    #[test]
    fn test_native_string_concat_in_closure_env_is_freed_exactly_once() {
        // Arrange：表达式 lambda 捕获一个 **owned** 字符串——创建点必须 retain
        // 环境字段、LoadUpvalue 必须 retain 读出的值。任一处漏 retain，源值释放
        // 后环境字段（或读出值）就悬空，trace 通道会报重复释放或读到毒化字节。
        // S3.4 起环境析构在环境计数归零时 release 字符串字段，字段不再泄漏。
        let source = concat!(
            "use std.assert\n",
            "capture: (t: String) -> String = ((n: Int) => t)(0)\n",
            "main: () -> Void = {\n",
            "    assert.assert(capture(\"a\" + \"b\") == \"ab\", \"owned string captured by a lambda\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        let traces = native_owned_rc_traces(source, "string_concat_env");

        // Assert
        // 两个分配恰好回收两次：拼接对象由持有者的 Drop 释放，环境对象由
        // Drop(Value) 释放、环境里的字符串字段由环境析构释放（逐字段一次）。
        for (index, (alloc, free, live)) in traces.into_iter().enumerate() {
            let optimize = ["O0", "O2"][index];
            assert_eq!(
                alloc, 2,
                "owned string + closure env are the only allocations ({optimize})"
            );
            assert_eq!(
                free, 2,
                "the closure environment and its captured string reference are each released exactly once ({optimize}): alloc={alloc} free={free} live={live}"
            );
            assert_eq!(
                live, 0,
                "no captured reference may stay live after the program ends ({optimize})"
            );
        }
    }

    #[test]
    fn test_native_closure_env_with_two_string_fields_is_released_exactly_once() {
        // Arrange：一个表达式 lambda 同时捕获两个 **owned** 字符串——环境布局里
        // 有两个 String 字段（S3.4 的多字段形态）。环境析构逐字段 release 恰好
        // 一次：漏一个会留下一个 live 引用，释放两次会让 trace 通道以重复释放退出。
        let source = concat!(
            "use std.assert\n",
            "join: (a: String, b: String) -> String = ((n: Int) => a + b)(0)\n",
            "main: () -> Void = {\n",
            "    assert.assert(join(\"a\" + \"b\", \"c\" + \"d\") == \"abcd\", \"two captured strings\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_balanced(source, "closure_env_two_strings");

        // Assert
        // 断言 alloc == free、live == 0：两个环境字段各自 release 恰好一次。
    }

    #[test]
    fn test_native_closure_env_scalar_fields_are_not_released() {
        // Arrange：环境布局里 String 与 Int 字段混排——析构只 release String 字段，
        // 标量字段不参与引用计数、不被当作句柄。把 Int 字段当句柄释放会读到一个
        // 非指针值，trace 通道随即崩溃或报错退出。两个创建站点复用同一闭包目标。
        let source = concat!(
            "use std.assert\n",
            "mixed: (a: String, n: Int) -> String = ((m: Int) => { x = n; a })(0)\n",
            "main: () -> Void = {\n",
            "    assert.assert(mixed(\"a\" + \"b\", 1) == \"ab\", \"String field with an Int field\")\n",
            "    assert.assert(mixed(\"c\" + \"d\", 2) == \"cd\", \"second instance\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_balanced(source, "closure_env_mixed_fields");

        // Assert
        // 断言 alloc == free、live == 0：每次调用的 String 字段各释放一次，Int 字段不动。
    }

    #[test]
    fn test_native_curry_env_string_field_is_released_with_environment() {
        // Arrange：curry 包装层把 String 形参按值捕获进堆环境（S6.2a），环境析构
        // 在环境计数归零时 release 该字段（S3.4）。实参用 owned 字符串：字面量是
        // immortal，测不出字段回收；owned 字符串的引用计数归零才走 free。两个创建
        // 站点复用同一闭包目标，析构按目标缓存、只发射一次。
        let source = concat!(
            "use std.assert\n",
            "prefix: (p: String) -> (n: Int) -> String = { p }\n",
            "main: () -> Void = {\n",
            "    assert.assert(prefix(\"a\" + \"b\")(0) == \"ab\", \"owned string captured by a curry env\")\n",
            "    assert.assert(prefix(\"c\" + \"d\")(1) == \"cd\", \"second creation site reuses the environment destroyer\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_balanced(source, "curry_env_string_field");

        // Assert
        // 断言 alloc == free、live == 0：拼接对象与该环境字段随最后一个引用回收。
    }

    #[test]
    fn test_native_string_concat_local_slot_is_released_exactly_once() {
        // Arrange：owned 字符串落具名槽，在出口块的最后一次使用之后由
        // `Drop(Local)` 释放（S3.3 第一片）。判据是「恰好一次」，不再接受泄漏。
        let source = concat!(
            "use std.io\n",
            "main: () -> Void = {\n",
            "    s = \"a\" + \"b\"\n",
            "    io.println(s)\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_balanced(source, "string_concat_local_release");

        // Assert
        // alloc == free == 1、live == 0，且 VM/O0/O2 的退出码与 stdout 一致。
    }

    #[test]
    fn test_native_local_slot_in_loop_body_is_released_each_iteration() {
        // Arrange：#614 把 for/while 体内局部槽的释放点放在当次迭代作用域出口；
        // 三轮回合各分配一次、各释放一次，不再泄漏。
        let source = concat!(
            "use std.io\n",
            "main: () -> Void = {\n",
            "    mut i = 0\n",
            "    while i < 3 {\n",
            "        s = \"a\" + \"b\"\n",
            "        io.println(s)\n",
            "        i = i + 1\n",
            "    }\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_balanced(source, "loop_local_release");

        // Assert
        // alloc == free == 3、live == 0：每轮局部槽恰好回收一次。
    }

    #[test]
    fn test_native_local_slot_released_at_scope_exit_after_all_reads() {
        // Arrange：#614 的释放点在作用域出口，两次读都在 Drop 之前；释放/写零
        // 不得影响第二次读。
        let source = concat!(
            "use std.assert\n",
            "use std.string\n",
            "main: () -> Void = {\n",
            "    s = \"a\" + \"b\"\n",
            "    assert.assert(string.len(s) == 2, \"first use\")\n",
            "    assert.assert(string.len(s) == 2, \"second use\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_balanced(source, "local_release_after_reads");

        // Assert
        // alloc == free == 1、live == 0，且两次读都在释放点之前。
    }

    #[test]
    fn test_native_reassigned_string_local_releases_previous_value() {
        // Arrange：局部 String 槽两次重赋值。旧值必须在覆写前释放；终值由作用域
        // 出口的 Drop(Local) 回收，VM 与 O0/O2 的 stdout 仍逐字节一致。
        let source = concat!(
            "use std.io\n",
            "main: () -> Void = {\n",
            "    mut s = \"a\" + \"b\"\n",
            "    s = s + \"c\"\n",
            "    s = s + \"d\"\n",
            "    io.println(s)\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_balanced(source, "reassigned_string_local");

        // Assert
        // alloc == free == 3、live == 0：三个拼接结果各释放一次。
    }

    #[test]
    fn test_native_reassigned_vec_local_releases_previous_value() {
        // Arrange：局部 Vec 槽被新列表覆写；容器句柄与旧数据区都必须在写前释放。
        let source = concat!(
            "use std.io\n",
            "main: () -> Void = {\n",
            "    mut xs = [1, 2]\n",
            "    xs = [3, 4, 5]\n",
            "    io.println(xs[0])\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_balanced(source, "reassigned_vec_local");

        // Assert
        // alloc == free == 2、live == 0，且 VM/O0/O2 的退出码与 stdout 一致。
    }

    #[test]
    fn test_native_string_literal_local_slot_is_not_zeroed() {
        // Arrange：字面量槽在第一次消费之后有一条 `Drop(Local)`，但同块后面又读。
        // 字面量的 release 是 immortal 空转，但**写零**会改变行为：第二个断言
        // 会读到空串。判据钉住「写零只发生在释放点」。
        let source = concat!(
            "use std.assert\n",
            "use std.string\n",
            "main: () -> Void = {\n",
            "    s = \"héllo\"\n",
            "    assert.assert(string.len(s) == 5, \"len counts code points, not bytes\")\n",
            "    assert.assert(s == \"héllo\", \"literal slot stays readable\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "literal_local_not_zeroed");

        // Assert
        // assert_native_matches_vm 已断言 VM 与 O0/O2 的退出码与 stdout 一致。
    }

    /// 合成 IR：owned 字符串在**拷贝**与**借用返回**之后的生命周期。
    ///
    /// 真实 Driver 的 `Ret` 操作数恒为临时值（`Load` 产出的新值，拷贝点已
    /// retain），所以「拷贝后先释放源」（R2）与「借用操作数作 Ret」（R3 的
    /// Shared 分支）两条形态只能由合成 IR 钉住：
    ///
    /// - `Move` 之后 `Drop` 源值，拷贝必须仍然有效；
    /// - callee 把借用的形参交回调用方时必须先 retain 再交出，否则两边共享同一个
    ///   引用，两次 Drop 会把缓冲区释放两次；
    /// - 末尾两处 `Drop` 恰好回收一次（alloc == free == 1）。
    fn string_copy_module() -> ModuleIR {
        let caller = FunctionIR {
            name: "copy_string".to_string(),
            def: None,
            params: vec![],
            return_type: yaoxiang::frontend::core::sema::MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Add {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            lhs: Operand::Const(ConstValue::String("a".to_string())),
                            rhs: Operand::Const(ConstValue::String("b".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::Move {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(2))),
                            func: Operand::Const(ConstValue::String("return_borrowed".to_string())),
                            args: vec![Operand::Value(yaoxiang::middle::ir::ir::ValueId(1))],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Load {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(3)),
                            src: Operand::Const(ConstValue::String("ab".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::Eq {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(4)),
                            lhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
                            rhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(3)),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![
                                Operand::Value(yaoxiang::middle::ir::ir::ValueId(4)),
                                Operand::Const(ConstValue::String(
                                    "string buffer survives a copy and a borrowed return"
                                        .to_string(),
                                )),
                            ],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(2)),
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
                    string_value_info(0),
                    string_value_info(0),
                    string_value_info(0),
                    string_value_info(0),
                    bool_value_info(0),
                ],
                value_slots: vec![],
            },
        };
        let borrowed = FunctionIR {
            name: "return_borrowed".to_string(),
            def: None,
            params: vec![yaoxiang::frontend::core::sema::MonoType::Generic {
                name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
                    .expect("String is a valid bare type name"),
                args: Vec::new(),
            }],
            return_type: yaoxiang::frontend::core::sema::MonoType::Generic {
                name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
                    .expect("String is a valid bare type name"),
                args: Vec::new(),
            },
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        // 形参绑定是借用（不 retain）。
                        Instruction::Load {
                            dst: Operand::Local(0),
                            src: Operand::Arg(0),
                            span: Span::dummy(),
                        },
                        // 借用操作数作返回：Shared 口径下是复制（发射层 retain 后交出）。
                        Instruction::Ret {
                            value: Some(Operand::Local(0)),
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![],
                }],
                entry: 0,
                locals: vec![LocalSlot::temp(
                    yaoxiang::frontend::core::sema::MonoType::Generic {
                        name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
                            .expect("String is a valid bare type name"),
                        args: Vec::new(),
                    },
                )],
                values: vec![],
                value_slots: vec![],
            },
        };
        ModuleIR {
            entry_function: Some("copy_string".to_string()),
            functions: vec![caller, borrowed],
            ..ModuleIR::default()
        }
    }

    #[test]
    fn test_native_string_copy_and_borrowed_return_survive_release() {
        // Arrange：合成 IR 钉住 R2/R3 的两条字符串分支（形态说明见 string_copy_module）。
        let module = string_copy_module();

        // Act
        for (index, optimize) in [false, true].into_iter().enumerate() {
            let (_dir, executable) = build_synthetic(&module, "string_copy", optimize);
            let output = run_native_with_rc_trace(&executable);

            // Assert
            let stage = ["O0", "O2"][index];
            assert!(
                output.status.success(),
                "synthetic string copy fixture failed ({stage}): {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let trace = parse_rc_trace(&output.stderr);
            assert_eq!(
                trace.alloc, 1,
                "exactly one owned string is allocated ({stage})"
            );
            assert_eq!(
                trace.free, 1,
                "the string is released exactly once after every holder is dropped ({stage}): alloc={} free={} live={}",
                trace.alloc, trace.free, trace.live
            );
            assert_eq!(
                trace.live, 0,
                "no string may stay live after the program ends ({stage})"
            );
        }
    }

    #[test]
    fn test_native_int_bitwise_matches_vm() {
        // Arrange：And/Or/Xor 覆盖负数、大数、0 与 -1（二进制补码按位语义）。
        let source = concat!(
            "use std.assert\n",
            "band: (a: Int, b: Int) -> Int = (a, b) => a & b\n",
            "bor: (a: Int, b: Int) -> Int = (a, b) => a | b\n",
            "bxor: (a: Int, b: Int) -> Int = (a, b) => a ^ b\n",
            "main: () -> Void = {\n",
            "    assert.assert(band(6, 2) == 2, \"and keeps the shared bits\")\n",
            "    assert.assert(bor(6, 2) == 6, \"or unions the bits\")\n",
            "    assert.assert(bxor(6, 2) == 4, \"xor keeps the differing bits\")\n",
            "    assert.assert(band(-1, 255) == 255, \"and with -1 keeps the low byte\")\n",
            "    assert.assert(bor(0, -1) == -1, \"or with -1 fills every bit\")\n",
            "    assert.assert(bxor(-1, 255) == -256, \"xor with -1 complements\")\n",
            "    assert.assert(band(-8, -4) == -8, \"and of two negatives\")\n",
            "    assert.assert(bor(-8, 7) == -1, \"or of two negatives fills every bit\")\n",
            "    assert.assert(bxor(0, 0) == 0, \"xor of zeros is zero\")\n",
            "    assert.assert(band(4611686018427387904, 4611686018427387904) == 4611686018427387904, \"and of a large power of two\")\n",
            "    assert.assert(bxor(4611686018427387904, 1) == 4611686018427387905, \"xor keeps the large bit\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "int_bitwise");

        // Assert
        // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
    }

    #[test]
    fn test_native_shift_left_matches_vm() {
        // Arrange：左移覆盖 0/1/63 位移量与负数 lhs；值溢出不是错误（位被移出）。
        let source = concat!(
            "use std.assert\n",
            "shl: (a: Int, n: Int) -> Int = (a, n) => a << n\n",
            "shr: (a: Int, n: Int) -> Int = (a, n) => a >> n\n",
            "main: () -> Void = {\n",
            "    assert.assert(shl(1, 0) == 1, \"shift by zero keeps the value\")\n",
            "    assert.assert(shl(1, 1) == 2, \"shift by one doubles\")\n",
            "    assert.assert(shl(1, 63) < 0, \"the top bit becomes the sign bit\")\n",
            "    assert.assert(shr(shl(1, 63), 63) == -1, \"arithmetic shift sees the sign bit\")\n",
            "    assert.assert(shl(-1, 1) == -2, \"negative lhs shifts its bits\")\n",
            "    assert.assert(shl(-5, 2) == -20, \"negative lhs by two\")\n",
            "    assert.assert(shl(12344, 63) == 0, \"an even lhs loses every bit at 63\")\n",
            "    assert.assert(shl(0, 63) == 0, \"zero stays zero\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "shift_left");

        // Assert
        // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
    }

    #[test]
    fn test_native_shift_right_matches_vm() {
        // Arrange：右移覆盖 0/1/63 位移量与负数 lhs。`>>` 是有符号算术右移：
        // 前端降到 `Sar`，AOT 发 `ashr`，负数的符号位保持。
        let source = concat!(
            "use std.assert\n",
            "shr: (a: Int, n: Int) -> Int = (a, n) => a >> n\n",
            "min_value: () -> Int = () => 0 - 9223372036854775807 - 1\n",
            "main: () -> Void = {\n",
            "    assert.assert(shr(1024, 0) == 1024, \"shift by zero keeps the value\")\n",
            "    assert.assert(shr(1024, 1) == 512, \"positive lhs halves\")\n",
            "    assert.assert(shr(1024, 63) == 0, \"every set bit leaves at 63\")\n",
            "    assert.assert(shr(-8, 1) == -4, \"negative lhs keeps the sign bit\")\n",
            "    assert.assert(shr(-1, 63) == -1, \"negative one stays negative one\")\n",
            "    assert.assert(shr(min_value(), 63) == -1, \"the sign bit reaches every position\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "shift_right");

        // Assert
        // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
    }

    #[test]
    fn test_native_shift_out_of_range_matches_vm_diagnostic() {
        // Arrange：位移量 64 与 -1 越界；VM 报 E6007 并带移位语句的源码位置，
        // AOT 必须同码同位置失败，而不是静默 wrap。
        for (amount, stem) in [("64", "shift_64"), ("-1", "shift_neg1")] {
            let dir = TempDir::new().expect("shift out of range tempdir");
            let source_path = dir.path().join(format!("{stem}.yx"));
            let o0_path = dir.path().join(format!("{stem}_o0"));
            let o2_path = dir.path().join(format!("{stem}_o2"));
            let source = concat!(
                "use std.assert\n",
                "shl: (a: Int, n: Int) -> Int = (a, n) => a << n\n",
                "main: () -> Void = {\n",
                "    assert.assert(shl(1, AMOUNT) == 0)\n",
                "}\n",
                "main()\n",
            )
            .replace("AMOUNT", amount);
            std::fs::write(&source_path, source).expect("write shift out of range fixture");

            // Act
            build_native_with_options(&source_path, &o0_path, false, false)
                .unwrap_or_else(|e| panic!("build {stem} O0: {e:#}"));
            build_native_with_options(&source_path, &o2_path, false, true)
                .unwrap_or_else(|e| panic!("build {stem} O2: {e:#}"));
            let vm = Command::new(test_yx_bin())
                .arg("run")
                .arg(&source_path)
                .output()
                .expect("run VM shift out of range fixture");

            // Assert
            assert_eq!(
                vm.status.code(),
                Some(1),
                "VM {stem} exit: {}",
                String::from_utf8_lossy(&vm.stderr)
            );
            assert_diagnostic(&vm.stderr, "E6007", &source_path, 3);
            let vm_line = diagnostic_line(&vm.stderr, &source_path)
                .unwrap_or_else(|| panic!("VM {stem} diagnostic must carry a line"));
            for (optimize, path) in [("O0", &o0_path), ("O2", &o2_path)] {
                let native = run_native(path);
                assert_eq!(
                    native.status.code(),
                    Some(1),
                    "native {optimize} {stem} exit: {}",
                    String::from_utf8_lossy(&native.stderr)
                );
                // 位置必须与 VM 逐项一致：诊断位置来自前端 span，不由后端另定。
                assert_diagnostic(&native.stderr, "E6007", &source_path, vm_line);
            }
        }
    }

    #[test]
    fn test_native_shift_amount_truncates_like_vm() {
        // Arrange：VM 以位移量的 u32 截断值判定范围，因此 2^32 等价于 0、
        // 2^32+1 等价于 1。AOT 必须按同一口径发射，不能直接拿 i64 与 64 比较。
        let source = concat!(
            "use std.assert\n",
            "shr: (a: Int, n: Int) -> Int = (a, n) => a >> n\n",
            "main: () -> Void = {\n",
            "    assert.assert(shr(1024, 4294967296) == 1024, \"amount 2^32 behaves like 0\")\n",
            "    assert.assert(shr(1024, 4294967297) == 512, \"amount 2^32+1 behaves like 1\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "shift_amount_truncate");

        // Assert
        // assert_native_matches_vm 已断言 native/VM 的 O0 与 O2 结果一致。
    }

    /// 合成 IR：单条右移指令 + 与 `expected` 的相等断言，不通过就以 E6005 退出。
    /// `arithmetic` 选变体：`true` = `Sar`（`>>` 的 lowering 目标，算术右移），
    /// `false` = `Shr`（逻辑右移，前端今天不产出）。两条变体对同一负数必须给出
    /// 不同结果，这是本判据的区分点。
    fn right_shift_probe_module(
        arithmetic: bool,
        expected: i128,
    ) -> ModuleIR {
        let target = if arithmetic { "sar_probe" } else { "shr_probe" };
        let shift = if arithmetic {
            Instruction::Sar {
                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                lhs: Operand::Const(ConstValue::Int(-8)),
                rhs: Operand::Const(ConstValue::Int(1)),
                span: Span::dummy(),
            }
        } else {
            Instruction::Shr {
                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                lhs: Operand::Const(ConstValue::Int(-8)),
                rhs: Operand::Const(ConstValue::Int(1)),
                span: Span::dummy(),
            }
        };
        let function = FunctionIR {
            name: target.to_string(),
            def: None,
            params: vec![],
            return_type: yaoxiang::frontend::core::sema::MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        shift,
                        Instruction::Eq {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            lhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            rhs: Operand::Const(ConstValue::Int(expected)),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![Operand::Value(yaoxiang::middle::ir::ir::ValueId(1))],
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
            func: Operand::Const(ConstValue::String(target.to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });
        module
    }

    fn sar_module() -> ModuleIR {
        right_shift_probe_module(true, -4)
    }

    fn shr_module() -> ModuleIR {
        right_shift_probe_module(false, 9_223_372_036_854_775_804)
    }

    #[test]
    fn test_native_sar_instruction_uses_arithmetic_shift() {
        // Arrange：合成 IR 固定 Sar 变体；O0 与 O2 都跑，受检移位的守卫在优化下
        // 也不许退化成静默 wrap。
        let module = sar_module();

        // Act & Assert
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "sar_probe", optimize);
            let output = run_native(&executable);
            assert!(
                output.status.success(),
                "Sar must emit the arithmetic right shift (-8 >> 1 == -4) (O{}): {}",
                u8::from(optimize),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn test_native_shr_instruction_uses_logical_shift() {
        // Arrange：合成 IR 固定 Shr 变体（前端不产出），期望逻辑右移的高位补零
        // 结果 0x7FFF_FFFF_FFFF_FFFC；若发射成算术右移会得到 -4 而断言失败。
        let module = shr_module();

        // Act & Assert
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "shr_probe", optimize);
            let output = run_native(&executable);
            assert!(
                output.status.success(),
                "Shr must emit the logical right shift (-8 >>> 1 == 0x7FFF_FFFF_FFFF_FFFC) (O{}): {}",
                u8::from(optimize),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    /// 合成 IR：Void 全局槽位（模块声明）与 Void 局部槽位的读取。Void 没有 LLVM 形态，
    /// 读取按类型物化为 Void——判据是「不依赖缺指针兜底」的那条显式规则。
    fn void_slots_module() -> ModuleIR {
        let mut module = ModuleIR::default();
        module.globals.push(GlobalSlot {
            name: "g".to_string(),
            ty: yaoxiang::frontend::core::sema::MonoType::Void,
            index: 0,
        });
        module.functions.push(FunctionIR {
            name: "void_probe".to_string(),
            def: None,
            params: vec![],
            return_type: yaoxiang::frontend::core::sema::MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Store {
                            dst: Operand::Global(0),
                            src: Operand::Const(ConstValue::Void),
                            span: Span::dummy(),
                        },
                        Instruction::Load {
                            dst: Operand::Local(0),
                            src: Operand::Const(ConstValue::Void),
                            span: Span::dummy(),
                        },
                        // 读 Void 全局槽位（旧实现在这里静默返回 Void，现按类型规则物化）。
                        Instruction::Move {
                            dst: Operand::Local(1),
                            src: Operand::Global(0),
                            span: Span::dummy(),
                        },
                        // 读 Void 局部槽位（旧实现的 load_slot 兜底）。
                        Instruction::Move {
                            dst: Operand::Local(2),
                            src: Operand::Local(0),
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
                locals: vec![
                    LocalSlot::temp(yaoxiang::frontend::core::sema::MonoType::Void),
                    LocalSlot::temp(yaoxiang::frontend::core::sema::MonoType::Void),
                    LocalSlot::temp(yaoxiang::frontend::core::sema::MonoType::Void),
                ],
                values: vec![],
                value_slots: vec![],
            },
        });
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("void_probe".to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });
        module
    }

    /// 合成 IR：已声明 Int 全局槽位的读取（非 Void 槽位必须由 declare_globals 物化）。
    fn int_global_module() -> ModuleIR {
        let mut module = ModuleIR::default();
        module.globals.push(GlobalSlot {
            name: "g".to_string(),
            ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
            index: 0,
        });
        module.functions.push(FunctionIR {
            name: "int_global_probe".to_string(),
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
                            src: Operand::Global(0),
                            span: Span::dummy(),
                        },
                        Instruction::Eq {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            lhs: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            rhs: Operand::Const(ConstValue::Int(7)),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![Operand::Value(yaoxiang::middle::ir::ir::ValueId(1))],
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
                        ty: yaoxiang::frontend::core::sema::MonoType::Bool,
                        debug_name: None,
                        defining_block: 0,
                    },
                ],
                value_slots: vec![],
            },
        });
        module.init.push(Instruction::Store {
            dst: Operand::Global(0),
            src: Operand::Const(ConstValue::Int(7)),
            span: Span::dummy(),
        });
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("int_global_probe".to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });
        module
    }

    /// 合成 IR：模块级 String 全局槽的 `Drop(Global)`（S3.4 的发射消费面）。
    ///
    /// 性质：String 全局槽与局部槽同一形态——Drop 读槽值 → release → 写零。写零
    /// 之后读该槽得到空串（`{null, 0}`），`__yx_rt_str_eq` 对长度为 0 的两侧
    /// 返回相等且不解引用空指针。两条变异各破坏一半：少了 release 时 alloc == 1、
    /// free == 0（live == 1）；少了写零时释放后的缓冲区被 trace 通道毒化，记录
    /// 长度仍是 2，与空串比较失败。
    ///
    /// 为什么是合成 IR：lower 今天没有 `Drop(Global)` 生产者（零站点），生产端
    /// 不在本片；发射层的消费面只能由合成 IR 直接驱动。
    fn string_global_drop_module() -> ModuleIR {
        let mut module = ModuleIR::default();
        module.globals.push(GlobalSlot {
            name: "g".to_string(),
            ty: yaoxiang::frontend::core::sema::MonoType::Generic {
                name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
                    .expect("String is a valid bare type name"),
                args: Vec::new(),
            },
            index: 0,
        });
        module.functions.push(FunctionIR {
            name: "string_global_drop_probe".to_string(),
            def: None,
            params: vec![],
            return_type: yaoxiang::frontend::core::sema::MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Add {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            lhs: Operand::Const(ConstValue::String("a".to_string())),
                            rhs: Operand::Const(ConstValue::String("b".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::Store {
                            dst: Operand::Global(0),
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            span: Span::dummy(),
                        },
                        // 写入点 retain 过一份引用，这里释放源值自己的那一份。
                        Instruction::Drop {
                            src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Global(0),
                            span: Span::dummy(),
                        },
                        Instruction::Eq {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            lhs: Operand::Global(0),
                            rhs: Operand::Const(ConstValue::String(String::new())),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![
                                Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                                Operand::Const(ConstValue::String(
                                    "a dropped String global reads as the empty string".to_string(),
                                )),
                            ],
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
                values: vec![string_value_info(0), bool_value_info(0)],
                value_slots: vec![],
            },
        });
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("string_global_drop_probe".to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });
        module
    }

    /// 合成 IR：标量全局槽的 `Drop(Global)` 是 no-op（S3.4）。
    ///
    /// 性质：`Int`/`Bool` 没有对象头，Drop 既不 release 也不改写槽位——Drop 之后
    /// 读到的仍是原值。`Float` 全局不在全局边界内（分析层按批次 4.5 的边界拒绝），
    /// 与 Int/Bool 同一份类型判定 `owns_heap_object`：标量一律 no-op，不为 Float
    /// 另立一条路径。
    fn scalar_global_drop_module() -> ModuleIR {
        let mut module = ModuleIR::default();
        module.globals.push(GlobalSlot {
            name: "i".to_string(),
            ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
            index: 0,
        });
        module.globals.push(GlobalSlot {
            name: "b".to_string(),
            ty: yaoxiang::frontend::core::sema::MonoType::Bool,
            index: 1,
        });
        module.functions.push(FunctionIR {
            name: "scalar_global_drop_probe".to_string(),
            def: None,
            params: vec![],
            return_type: yaoxiang::frontend::core::sema::MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Drop {
                            src: Operand::Global(0),
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Global(1),
                            span: Span::dummy(),
                        },
                        Instruction::Eq {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            lhs: Operand::Global(0),
                            rhs: Operand::Const(ConstValue::Int(7)),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![
                                Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                                Operand::Const(ConstValue::String(
                                    "an Int global keeps its value across Drop(Global)".to_string(),
                                )),
                            ],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Eq {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                            lhs: Operand::Global(1),
                            rhs: Operand::Const(ConstValue::Bool(true)),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![
                                Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                                Operand::Const(ConstValue::String(
                                    "a Bool global keeps its value across Drop(Global)".to_string(),
                                )),
                            ],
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
                values: vec![bool_value_info(0), bool_value_info(0)],
                value_slots: vec![],
            },
        });
        module.init.push(Instruction::Store {
            dst: Operand::Global(0),
            src: Operand::Const(ConstValue::Int(7)),
            span: Span::dummy(),
        });
        module.init.push(Instruction::Store {
            dst: Operand::Global(1),
            src: Operand::Const(ConstValue::Bool(true)),
            span: Span::dummy(),
        });
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("scalar_global_drop_probe".to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });
        module
    }

    #[test]
    fn test_native_void_slot_reads_are_explicit() {
        // Arrange：Void 全局与 Void 局部各读一次；两处都不再有「缺指针 → Void」兜底。
        let module = void_slots_module();

        // Act & Assert
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "void_slots", optimize);
            let output = run_native(&executable);
            assert!(
                output.status.success(),
                "Void slot reads must build and run (O{}): {}",
                u8::from(optimize),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn test_native_declared_int_global_read_is_materialized() {
        // Arrange：已声明 Int 全局由 declare_globals 物化指针，读取必须拿到值而非 Void。
        let module = int_global_module();

        // Act & Assert
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "int_global", optimize);
            let output = run_native(&executable);
            assert!(
                output.status.success(),
                "a declared Int global must read back its stored value (O{}): {}",
                u8::from(optimize),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn test_native_global_string_drop_is_released_and_zeroed() {
        // Arrange：合成 IR——owned 字符串写进模块级 String 全局槽，Drop(Global)
        // 读槽 → release → 写零；随后读该槽与空串比较（槽被写零的直接观察点）。
        let module = string_global_drop_module();

        // Act
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "string_global_drop", optimize);
            let output = run_native_with_rc_trace(&executable);

            // Assert
            assert!(
                output.status.success(),
                "String global Drop(Global) fixture failed (optimize={optimize}): {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let trace = parse_rc_trace(&output.stderr);
            assert_eq!(
                trace.alloc, 1,
                "the owned string written into the global is the only allocation (optimize={optimize})"
            );
            assert_eq!(
                trace.free, 1,
                "Drop(Global) releases the slot's reference exactly once (optimize={optimize}): alloc={} free={} live={}",
                trace.alloc, trace.free, trace.live
            );
            assert_eq!(
                trace.live, 0,
                "the dropped global must not stay live after the program ends (optimize={optimize})"
            );
        }
    }

    #[test]
    fn test_native_global_scalar_drop_is_no_op() {
        // Arrange：合成 IR——Int 与 Bool 全局槽各一条 Drop(Global)：标量没有对象头，
        // Drop 不改写槽位；Drop 之后读到的仍是 init 写入的原值。
        let module = scalar_global_drop_module();

        // Act
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "scalar_global_drop", optimize);
            let output = run_native(&executable);

            // Assert
            assert!(
                output.status.success(),
                "scalar global Drop(Global) must be a no-op (O{}): {}",
                u8::from(optimize),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn test_native_undeclared_global_read_is_rejected() {
        // Arrange：读一个模块从未声明的全局槽位——内部的 verify_ssa 闸门先按槽位
        // 越界点名拒绝，发射层收不到这条读取，也就不可能静默物化 Void。
        let mut module = ModuleIR::default();
        module.functions.push(FunctionIR {
            name: "bad_read".to_string(),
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
                            src: Operand::Global(3),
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
                values: vec![yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                }],
                value_slots: vec![],
            },
        });
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("bad_read".to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });
        let dir = TempDir::new().expect("undeclared global tempdir");
        let source = dir.path().join("undeclared_global.yx");
        let executable = dir.path().join("undeclared_global");

        // Act
        let error =
            compile_ir_to_executable(&module, &source.display().to_string(), &executable, false)
                .expect_err("a read of an undeclared global slot must be rejected");

        // Assert
        let detail = format!("{error:#}");
        assert!(
            detail.contains("global 槽位 3"),
            "rejection must name the undeclared slot: {detail}"
        );
        assert!(
            !executable.exists(),
            "rejected build must not write a native artifact"
        );
    }

    #[test]
    fn test_native_non_capturing_closure_matches_vm() {
        // Arrange：非捕获闭包的四条路径——作实参、嵌套调用、Int/Bool/String/Void 四种
        // 签名、以及闭包结果参与 stdout。值形状是 `{fnptr, envptr=null}`，调用走间接调用。
        let source = concat!(
            "use std.assert\n",
            "use std.io\n",
            "\n",
            "apply_int: (h_int: (Int) -> Int, value_int: Int) -> Int = (h_int, value_int) => h_int(value_int)\n",
            "apply_bool: (h_bool: (Int, Int) -> Bool, lhs_int: Int, rhs_int: Int) -> Bool = (h_bool, lhs_int, rhs_int) => h_bool(lhs_int, rhs_int)\n",
            "apply_str: (h_str: (String) -> String) -> String = (h_str) => h_str(\"x\")\n",
            "twice: (h_twice: (Int) -> Int, seed_int: Int) -> Int = (h_twice, seed_int) => h_twice(h_twice(seed_int))\n",
            "run_void: (h_void: (Int) -> Void, arg_int: Int) -> Void = (h_void, arg_int) => h_void(arg_int)\n",
            "\n",
            "main: () -> Void = {\n",
            "    assert.assert(apply_int((x) => x - 1, 10) == 9, \"int closure\")\n",
            "    assert.assert(apply_bool((a, b) => a < b, 1, 2), \"bool closure\")\n",
            "    assert.assert(apply_str((s) => s) == \"x\", \"string closure\")\n",
            "    assert.assert(twice((n) => n + 1, 3) == 5, \"nested closure calls\")\n",
            "    run_void((v) => { }, 5)\n",
            "    io.println(apply_int((x) => x * 3, 14))\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "closure_non_capturing");

        // Assert
        // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout（末行 `42`）。
    }

    #[test]
    fn test_native_local_lambda_binding_matches_vm() {
        // Arrange：局部 lambda 绑定后再调用——#599 后 lower 保留 Fn 类型、降 CallDyn，
        // 值先落具名局部槽，再 Load 成函数值调用。
        let source = concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    f = (x: Int) => x + 1\n",
            "    assert.assert(f(2) == 3, \"local lambda binding\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "closure_local_binding");

        // Assert
        // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
    }

    #[test]
    fn test_native_returned_closure_matches_vm() {
        // Arrange：返回闭包——#600 后闭包体最后表达式有确定类型，make() 返回 Fn，
        // 调用链 make()(2) 走 CallDyn。
        let source = concat!(
            "use std.assert\n",
            "make: () -> (Int) -> Int = { (x) => x + 1 }\n",
            "main: () -> Void = {\n",
            "    assert.assert(make()(2) == 3, \"returned closure\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "closure_returned");

        // Assert
        // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
    }

    #[test]
    fn test_native_same_named_fn_params_match_vm() {
        // Arrange：两个函数都用同名 h、签名不同——#601 后 local 类型按绑定身份，
        // CallDyn 各自核对 Fn{[Int],Int} / Fn{[String],[String]}。
        let source = concat!(
            "use std.assert\n",
            "apply_int: (h: (Int) -> Int, n: Int) -> Int = (h, n) => h(n)\n",
            "apply_str: (h: (String) -> String, s: String) -> String = (h, s) => h(s)\n",
            "main: () -> Void = {\n",
            "    assert.assert(apply_int((x) => x + 1, 2) == 3, \"same name int\")\n",
            "    assert.assert(apply_str((s) => s, \"x\") == \"x\", \"same name str\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "closure_same_named_fn_params");

        // Assert
        // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
    }

    #[test]
    fn test_native_float_return_and_closure_same_module_matches_vm() {
        // Arrange：#609 的最小形态——同一模块里既有 Float 返回位函数，又有闭包体。
        // 修复前 L3 值表按同名形参串型（fdiv 的 x 与闭包形参同名），AOT 按
        // ValueId 类型不符带位置拒绝；修复后值表与指令结果一致，可直接编译。
        let source = concat!(
            "use std.assert\n",
            "fdiv: (x: Float) -> Float = { x / 2.0 }\n",
            "main: () -> Void = {\n",
            "    bump: (Int) -> Int = (x) => x + 1\n",
            "    assert.assert(fdiv(4.0) == 2.0, \"float function in same module\")\n",
            "    assert.assert(bump(1) == 2, \"closure in same module\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "float_return_and_closure");

        // Assert
        // assert_native_matches_vm 已比对 VM 与 O0/O2 的退出码与 stdout。
    }

    #[test]
    fn test_native_curry_env_matches_vm() {
        // Arrange：curry 生成的非空 env——包装层把本层形参按值拷贝进堆环境，
        // 闭包层经隐藏 env 指针铺帧前段（env 槽在前、IR 形参在后）并读捕获值。
        // 覆盖 Int/String/Bool/Float 四种 env 字段、三层 curry、部分应用、
        // 两个实例互不串味、curry 值作实参，以及 stdout 逐字节一致。
        let source = concat!(
            "use std.assert\n",
            "use std.io\n",
            "use std.string\n",
            "\n",
            "add: (a: Int) -> (b: Int) -> Int = { a + b }\n",
            "graded: (a: Int) -> (b: Int) -> (c: Int) -> Int = { a * 100 + b * 10 + c }\n",
            "prefix: (p: String) -> (n: Int) -> String = { p }\n",
            "gate: (f: Bool) -> (x: Bool) -> Bool = { f }\n",
            "bump: (h: (Int) -> Int, x: Int) -> Int = (h, x) => h(x)\n",
            "\n",
            "main: () -> Void = {\n",
            "    assert.assert(add(10)(10) == 20, \"curried f(10)(10) == 20\")\n",
            "    add5 = add(5)\n",
            "    add7 = add(7)\n",
            "    assert.assert(add5(1) == 6, \"first curry instance keeps its own env\")\n",
            "    assert.assert(add7(1) == 8, \"second curry instance keeps its own env\")\n",
            "    assert.assert(add5(add7(1)) == 13, \"two instances compose\")\n",
            "    assert.assert(graded(1)(2)(3) == 123, \"three-layer curry\")\n",
            "    partial = graded(1)(2)\n",
            "    assert.assert(partial(9) == 129, \"partial application keeps both captured layers\")\n",
            "    assert.assert(prefix(\"hi\")(0) == \"hi\", \"String env round trip\")\n",
            "    assert.assert(string.len(prefix(\"abc\")(7)) == 3, \"String env keeps its byte length\")\n",
            "    assert.assert(gate(true)(false), \"Bool env true\")\n",
            "    assert.assert(!gate(false)(true), \"Bool env false\")\n",
            "    assert.assert(bump(add(10), 5) == 15, \"curry value passed as an argument\")\n",
            "    io.println(add5(2))\n",
            "    io.println(add7(2))\n",
            "    io.println(graded(9)(8)(7))\n",
            "    io.println(string.len(prefix(\"hello\")(1)))\n",
            "}\n",
            "main()\n",
        );

        // Float 的 env 字段单独一个模块，隔离 env 字段判据；同模块形态由
        // `test_native_float_return_and_closure_same_module_matches_vm` 覆盖（#609）。
        let float_source = concat!(
            "use std.assert\n",
            "use std.string\n",
            "half: (d: Float) -> (x: Float) -> Float = { x / d }\n",
            "main: () -> Void = {\n",
            "    assert.assert(half(2.0)(3.0) == 1.5, \"Float env\")\n",
            "    assert.assert(half(4.0)(10.0) == 2.5, \"Float env second instance\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_matches_vm(source, "curry_env");
        assert_native_matches_vm(float_source, "curry_float_env");

        // Assert
        // 两次比对都已覆盖 VM 与 O0/O2 的退出码与 stdout：第一个模块的末四行是
        // 7 / 9 / 987 / 5（两个 curry 实例各自的环境互不串味），第二个模块无输出。
    }

    #[test]
    fn test_native_curry_env_is_freed_when_closure_dies() {
        // Arrange：直接调用形态——包装层创建 env（refcount = 1）→ Ret 转移 →
        // 调用方 Call 的 dst 收养 → 最后一次使用后的 Drop 释放。VM/O0/O2 的
        // 退出码与 stdout 仍逐项一致，且 alloc == free。
        let source = concat!(
            "use std.assert\n",
            "add: (a: Int) -> (b: Int) -> Int = { a + b }\n",
            "main: () -> Void = {\n",
            "    assert.assert(add(10)(10) == 20, \"direct curried call\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_release(source, "curry_env_release_direct");

        // Assert
        // assert_native_rc_release 已断言 VM/O0/O2 一致与 alloc == free == 1。
    }

    #[test]
    fn test_native_curry_env_without_string_fields_is_not_released_extra() {
        // Arrange：同一程序里既有 Int-only 环境、又有 String 字段环境。前者没有
        // 字段要 release（环境登记 null 析构），后者的析构恰好释放一个字符串。
        // 若 Int 环境也走字段释放，或析构被调用两次，trace 通道会以重复释放 /
        // 释放已释放对象的非零退出码结束。
        let source = concat!(
            "use std.assert\n",
            "add: (a: Int) -> (b: Int) -> Int = { a + b }\n",
            "prefix: (p: String) -> (n: Int) -> String = { p }\n",
            "main: () -> Void = {\n",
            "    assert.assert(add(10)(10) == 20, \"Int-only environment\")\n",
            "    assert.assert(prefix(\"a\" + \"b\")(0) == \"ab\", \"String-field environment\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_balanced(source, "curry_env_without_string_fields");

        // Assert
        // 断言 alloc == free、live == 0：Int 环境的标量字段不参与计数。
    }

    #[test]
    fn test_native_curry_env_passed_as_argument_is_not_freed_by_callee() {
        // Arrange：实参借用——callee 的形参绑定（`Load Local <- Arg`）不 retain，
        // callee 内 Load 一次 retain、Drop 一次 release；caller 在调用后 Drop 自己
        // 的引用，env 恰好回收一次。若形参绑定也 retain，caller 释放后仍留一份引用
        // → 计数不归零、alloc > free。
        let source = concat!(
            "use std.assert\n",
            "add: (a: Int) -> (b: Int) -> Int = { a + b }\n",
            "bump: (h: (Int) -> Int, x: Int) -> Int = (h, x) => h(x)\n",
            "main: () -> Void = {\n",
            "    assert.assert(bump(add(10), 5) == 15, \"curry value passed as an argument\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_rc_release(source, "curry_env_release_argument");

        // Assert
        // assert_native_rc_release 已断言 VM/O0/O2 一致与 alloc == free。
    }

    #[test]
    fn test_native_curry_env_copy_keeps_environment_alive() {
        // Arrange：合成 IR（R2 的拷贝点）——`Move` 之后先 `Drop` 源值，再调用
        // 拷贝：缺少 retain 时拷贝变成悬空句柄（trace 通道报重复释放，或读到已
        // 毒化的环境字段而断言失败）；末尾 `Drop` 拷贝恰好回收一次。
        let module = closure_copy_module();

        // Act
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "closure_copy", optimize);
            let output = run_native_with_rc_trace(&executable);

            // Assert
            assert!(
                output.status.success(),
                "closure copy fixture failed (optimize={optimize}): {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let trace = parse_rc_trace(&output.stderr);
            assert_eq!(
                trace.alloc, 1,
                "exactly one environment is created (optimize={optimize})"
            );
            assert_eq!(
                trace.free, 1,
                "the copy owns the last reference and releases it exactly once (optimize={optimize})"
            );
            assert_eq!(
                trace.live, 0,
                "the environment must not stay live after the program ends (optimize={optimize})"
            );
        }
    }

    #[test]
    fn test_native_closure_env_copy_releases_fields_with_last_reference() {
        // Arrange：合成 IR——字符串字段随环境拷贝转移，源字符串与源闭包先被释放，
        // 拷贝仍能读到捕获值；最后一个环境引用释放时析构回收字段。
        let module = closure_string_env_copy_module();

        // Act
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "closure_string_env_copy", optimize);
            let output = run_native_with_rc_trace(&executable);

            // Assert
            assert!(
                output.status.success(),
                "closure string env copy fixture failed (optimize={optimize}): {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let trace = parse_rc_trace(&output.stderr);
            assert_eq!(
                trace.alloc, 2,
                "one owned string + one environment are created (optimize={optimize})"
            );
            assert_eq!(
                trace.free, 2,
                "the captured field is released with the last environment reference (optimize={optimize}): alloc={} free={} live={}",
                trace.alloc, trace.free, trace.live
            );
            assert_eq!(
                trace.live, 0,
                "the captured field must not stay live after the program ends (optimize={optimize})"
            );
        }
    }

    /// 合成 IR：Closure 型 Phi 的边拷贝（R2）与边 retain 的发射位置。
    ///
    /// 性质：`Phi` 的 incoming 是前驱出口的一次**拷贝**，带对象头的值必须在边上取走
    /// 一个引用；这条 retain 属于前驱块，必须排在**终结指令之前**——LLVM 不允许基本块
    /// 在终结指令之后再出现指令，排在之后会让整个模块 `verify` 失败。合并值与源定义
    /// 是两个独立的持有者，各 `Drop` 一次后计数归零。
    ///
    /// 为什么必须成立：与实现选择无关——基本块形态与「每个持有者恰好 release 一次」
    /// 都由 `Phi` 的边语义直接推出。两个变异各自破坏其中一条：retain 落到终结指令
    /// 之后 → 模块非法；删掉边 retain → 合并值的 `Drop` 释放了源定义仍持有的引用，
    /// 源定义的 `Drop` 变成重复释放（trace 通道报错退出）。
    ///
    /// 为什么这是最便宜的观察点：真实 Driver 不生产 Closure 型 Phi（闭包值要么落
    /// 局部槽、要么作为实参/返回值转移），这条路径只能由合成 IR 制造；合成 IR 直接
    /// 驱动 `compile_ir_to_executable`，把判据钉在 L4 的发射顺序与运行时记账上。
    fn closure_phi_module() -> ModuleIR {
        let closure_type = || yaoxiang::frontend::core::sema::MonoType::Fn {
            params: vec![],
            return_type: Box::new(yaoxiang::frontend::core::sema::MonoType::Int(64)),
        };
        let layer = FunctionIR {
            name: "phi_layer".to_string(),
            def: None,
            params: vec![],
            return_type: yaoxiang::frontend::core::sema::MonoType::Int(64),
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::LoadUpvalue {
                            dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                            upvalue_idx: 0,
                            span: Span::dummy(),
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![],
                }],
                entry: 0,
                locals: vec![LocalSlot::temp(
                    yaoxiang::frontend::core::sema::MonoType::Int(64),
                )],
                values: vec![yaoxiang::middle::ir::ir::ValueInfo {
                    ty: yaoxiang::frontend::core::sema::MonoType::Int(64),
                    debug_name: None,
                    defining_block: 0,
                }],
                value_slots: vec![],
            },
        };
        // 块布局：0 建闭包后按条件分两条边，1/2 只落边，3 汇合并释放。
        // `Jmp`/`JmpIfNot` 的 target 是展平指令下标：块 2 的首条指令是第 3 条，
        // 块 3 的首条指令是第 4 条。
        let function = FunctionIR {
            name: "phi_closure".to_string(),
            def: None,
            params: vec![yaoxiang::frontend::core::sema::MonoType::Bool],
            return_type: yaoxiang::frontend::core::sema::MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![
                    BasicBlock {
                        label: 0,
                        instructions: vec![
                            Instruction::MakeClosure {
                                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
                                func: "phi_layer".to_string(),
                                def: None,
                                env: vec![Operand::Const(ConstValue::Int(7))],
                                span: Span::dummy(),
                            },
                            Instruction::JmpIfNot {
                                cond: Operand::Arg(0),
                                target: 3,
                                span: Span::dummy(),
                            },
                        ],
                        successors: vec![1, 2],
                    },
                    BasicBlock {
                        label: 1,
                        instructions: vec![Instruction::Jmp {
                            target: 4,
                            span: Span::dummy(),
                        }],
                        successors: vec![3],
                    },
                    BasicBlock {
                        label: 2,
                        instructions: vec![Instruction::Jmp {
                            target: 4,
                            span: Span::dummy(),
                        }],
                        successors: vec![3],
                    },
                    BasicBlock {
                        label: 3,
                        instructions: vec![
                            Instruction::Phi {
                                dst: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                                incoming: vec![
                                    (1, Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
                                    (2, Operand::Value(yaoxiang::middle::ir::ir::ValueId(0))),
                                ],
                                span: Span::dummy(),
                            },
                            Instruction::Drop {
                                src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(1)),
                                span: Span::dummy(),
                            },
                            Instruction::Drop {
                                src: Operand::Value(yaoxiang::middle::ir::ir::ValueId(0)),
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
                values: vec![
                    yaoxiang::middle::ir::ir::ValueInfo {
                        ty: closure_type(),
                        debug_name: None,
                        defining_block: 0,
                    },
                    yaoxiang::middle::ir::ir::ValueInfo {
                        ty: closure_type(),
                        debug_name: None,
                        defining_block: 3,
                    },
                ],
                value_slots: vec![],
            },
        };
        let mut module = ModuleIR::default();
        module.functions.push(function);
        module.functions.push(layer);
        // 两条 incoming 各走一次：一次走块 1 的边，一次走块 2 的边。
        for arm in [true, false] {
            module.init.push(Instruction::Call {
                dst: None,
                func: Operand::Const(ConstValue::String("phi_closure".to_string())),
                args: vec![Operand::Const(ConstValue::Bool(arm))],
                def: None,
                span: Span::dummy(),
            });
        }
        module
    }

    #[test]
    fn test_native_closure_phi_edge_retain_is_released_exactly_once() {
        // Arrange：每次调用分配一个环境；边 retain 让合并值持有第二份引用，
        // 合并值与源定义各 Drop 一次，两次调用合计 alloc = free = 2、live = 0。
        let module = closure_phi_module();

        // Act
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "closure_phi", optimize);
            let output = run_native_with_rc_trace(&executable);

            // Assert
            let stage = if optimize { "O2" } else { "O0" };
            assert!(
                output.status.success(),
                "closure Phi fixture must run ({stage}); a missing edge retain turns the \
                 source definition's Drop into a double release: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let trace = parse_rc_trace(&output.stderr);
            assert_eq!(
                trace.alloc, 2,
                "each call allocates exactly one closure environment ({stage}): \
                 alloc={} free={} live={}",
                trace.alloc, trace.free, trace.live
            );
            assert_eq!(
                trace.free, 2,
                "the edge copy and the source definition release the environment exactly \
                 once each ({stage}): alloc={} free={} live={}",
                trace.alloc, trace.free, trace.live
            );
            assert_eq!(
                trace.live, 0,
                "no closure environment may stay live after the program ends ({stage}): \
                 alloc={} free={} live={}",
                trace.alloc, trace.free, trace.live
            );
        }
    }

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

    // ===================== S4.1 容器（Vec）=========================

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

    // ===================== S4.2 容器（Dict）=========================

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

    // ── S4.2 合成 IR 判据：源码面不可达的键类型/空字典/键所有权 ──

    /// 合成 IR 的 Dict 值表项。键只收 Int/Bool/String、值收四个标量——与
    /// 分析层的支持集同一份约束（不合法处由分析层带位置拒绝）。
    fn dict_ir_value_info(
        key: MonoType,
        value: MonoType,
        block: usize,
    ) -> ValueInfo {
        ValueInfo {
            ty: MonoType::make_dict(key, value),
            debug_name: None,
            defining_block: block,
        }
    }

    fn ir_int_value_info(block: usize) -> ValueInfo {
        ValueInfo {
            ty: MonoType::Int(64),
            debug_name: None,
            defining_block: block,
        }
    }

    fn ir_bool_value_info(block: usize) -> ValueInfo {
        ValueInfo {
            ty: MonoType::Bool,
            debug_name: None,
            defining_block: block,
        }
    }

    fn ir_string_value_info(block: usize) -> ValueInfo {
        ValueInfo {
            ty: MonoType::make_string(),
            debug_name: None,
            defining_block: block,
        }
    }

    fn module_with_entry(function: FunctionIR) -> ModuleIR {
        ModuleIR {
            entry_function: Some(function.name.clone()),
            functions: vec![function],
            ..ModuleIR::default()
        }
    }

    /// 跑一份合成 IR 的 O0/O2：两个产物都必须成功，且运行时计数 alloc == free、
    /// live == 0（`YX_RC_TRACE` 测试通道；判据仍看退出码）。
    fn assert_synthetic_module_releases(
        module: &ModuleIR,
        stem: &str,
        expected_alloc: u64,
    ) {
        for (index, optimize) in [false, true].into_iter().enumerate() {
            let (_dir, executable) = build_synthetic(module, stem, optimize);
            let output = run_native_with_rc_trace(&executable);
            let stage = ["O0", "O2"][index];
            assert!(
                output.status.success(),
                "synthetic Dict fixture {stem} failed ({stage}): {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let trace = parse_rc_trace(&output.stderr);
            assert_eq!(
                trace.alloc, expected_alloc,
                "fixture {stem} must allocate {expected_alloc} heap object(s) ({stage}): alloc={} free={} live={}",
                trace.alloc, trace.free, trace.live
            );
            assert_eq!(
                trace.free, trace.alloc,
                "every Dict heap object must be released exactly once ({stage}): alloc={} free={} live={}",
                trace.alloc, trace.free, trace.live
            );
            assert_eq!(
                trace.live, 0,
                "no Dict heap object may stay live after the program ends ({stage})"
            );
        }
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
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![value(7)],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![value(8)],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![value(9)],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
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
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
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

    #[test]
    fn test_native_dict_empty_literal_ir_module_length_and_membership() {
        // Arrange：空字典（源码面不可构造——`{}` 是空块）由合成 IR 钉住：
        // NewDict 无键值 + `.length` 为 0 + contains 未命中为 false。
        let value = |id: u32| Operand::Value(ValueId(id));
        let function = FunctionIR {
            name: "dict_empty".to_string(),
            def: None,
            params: vec![],
            return_type: MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::NewDict {
                            dst: value(0),
                            keys: vec![],
                            values: vec![],
                            span: Span::dummy(),
                        },
                        Instruction::StringLength {
                            dst: value(1),
                            src: value(0),
                            span: Span::dummy(),
                        },
                        Instruction::Eq {
                            dst: value(2),
                            lhs: value(1),
                            rhs: Operand::Const(ConstValue::Int(0)),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![value(2)],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Contains {
                            dst: value(3),
                            elem: Operand::Const(ConstValue::String("x".to_string())),
                            container: value(0),
                            span: Span::dummy(),
                        },
                        Instruction::Not {
                            dst: value(4),
                            src: value(3),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![value(4)],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: value(0),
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
                    dict_ir_value_info(MonoType::make_string(), MonoType::Int(64), 0),
                    ir_int_value_info(0),
                    ir_bool_value_info(0),
                    ir_bool_value_info(0),
                    ir_bool_value_info(0),
                ],
                value_slots: vec![],
            },
        };
        let module = module_with_entry(function);

        // Act
        assert_synthetic_module_releases(&module, "dict_empty_literal", 1);

        // Assert
        // alloc == free == 1（空字典对象本身）；`.length` 与 contains 的断言经
        // `std.assert.assert` 落在退出码上。
    }

    #[test]
    fn test_native_dict_empty_literal_missing_key_reports_e6008() {
        // Arrange：空字典上读一个不存在的键——缺键检查发生在运行时入口，
        // 空字典不是「静默返回空值」的例外。
        let value = |id: u32| Operand::Value(ValueId(id));
        let function = FunctionIR {
            name: "dict_empty_missing".to_string(),
            def: None,
            params: vec![],
            return_type: MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::NewDict {
                            dst: value(0),
                            keys: vec![],
                            values: vec![],
                            span: Span::dummy(),
                        },
                        Instruction::LoadIndex {
                            dst: value(1),
                            src: value(0),
                            index: Operand::Const(ConstValue::String("k".to_string())),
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
                    dict_ir_value_info(MonoType::make_string(), MonoType::Int(64), 0),
                    ir_int_value_info(0),
                ],
                value_slots: vec![],
            },
        };
        let module = module_with_entry(function);

        // Act
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "dict_empty_missing", optimize);
            let output = run_native(&executable);
            let stage = if optimize { "O2" } else { "O0" };

            // Assert
            assert_eq!(
                output.status.code(),
                Some(1),
                "missing key on an empty Dict must exit 1 ({stage}): {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let text = String::from_utf8_lossy(&output.stderr);
            assert!(
                text.contains("E6008") && text.contains("key not found: k"),
                "missing key must report E6008 with the key ({stage}): {text:?}"
            );
        }
    }

    #[test]
    fn test_native_dict_owned_string_key_is_released_exactly_once() {
        // Arrange：String 键的所有权只有合成 IR 可达（源码面的键是字面量，
        // immortal）——owned 字符串作键：插入 retain、字典析构 release 一次。
        let value = |id: u32| Operand::Value(ValueId(id));
        let function = FunctionIR {
            name: "dict_owned_key".to_string(),
            def: None,
            params: vec![],
            return_type: MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Add {
                            dst: value(0),
                            lhs: Operand::Const(ConstValue::String("a".to_string())),
                            rhs: Operand::Const(ConstValue::String("b".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::Load {
                            dst: value(1),
                            src: Operand::Const(ConstValue::Int(1)),
                            span: Span::dummy(),
                        },
                        Instruction::NewDict {
                            dst: value(2),
                            keys: vec![value(0)],
                            values: vec![value(1)],
                            span: Span::dummy(),
                        },
                        // lower 对键/值临时值发出 Drop(Value)；字典持有自己的引用。
                        Instruction::Drop {
                            src: value(0),
                            span: Span::dummy(),
                        },
                        Instruction::LoadIndex {
                            dst: value(3),
                            src: value(2),
                            index: Operand::Const(ConstValue::String("ab".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::Eq {
                            dst: value(4),
                            lhs: value(3),
                            rhs: Operand::Const(ConstValue::Int(1)),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![value(4)],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: value(2),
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
                    ir_string_value_info(0),
                    ir_int_value_info(0),
                    dict_ir_value_info(MonoType::make_string(), MonoType::Int(64), 0),
                    ir_int_value_info(0),
                    ir_bool_value_info(0),
                ],
                value_slots: vec![],
            },
        };
        let module = module_with_entry(function);

        // Act
        assert_synthetic_module_releases(&module, "dict_owned_key", 2);

        // Assert
        // alloc == free == 2（owned 键字符串 + 字典）：键的引用由字典析构释放。
    }

    #[test]
    fn test_native_struct_construction_and_field_write_match_vm() {
        // Arrange: 1–4 个标量字段的 Struct 构造、字段读与原地字段写。
        let source = concat!(
            "use std.assert\n",
            "Point: Type = { x: Int, y: Int }\n",
            "Mixed: Type = { enabled: Bool, ratio: Float }\n",
            "main: () -> Void = {\n",
            "    p = Point(1, 2)\n",
            "    assert.assert(p.x == 1, \"x\")\n",
            "    assert.assert(p.y == 2, \"y\")\n",
            "    p.x = 5\n",
            "    assert.assert(p.x == 5, \"x written\")\n",
            "    assert.assert(p.y == 2, \"y after write\")\n",
            "    m = Mixed(true, 1.5)\n",
            "    assert.assert(m.enabled == true, \"bool field\")\n",
            "    assert.assert(m.ratio == 1.5, \"float field\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "struct_fields");
    }

    #[test]
    fn test_native_struct_parameter_return_and_phi_match_vm() {
        // Arrange: Struct 作形参/返回、if 两臂的 Phi 汇合，以及字段读。
        let source = concat!(
            "use std.io\n",
            "use std.assert\n",
            "Point: Type = { x: Int, y: Int }\n",
            "id: (Point) -> Point = (p) => p\n",
            "choose: (c: Bool) -> Point = (c) => if c { Point(1, 2) } else { Point(3, 4) }\n",
            "main: () -> Void = {\n",
            "    p = Point(5, 6)\n",
            "    q = id(p)\n",
            "    io.println(q.x)\n",
            "    io.println(q.y)\n",
            "    r = choose(true)\n",
            "    io.println(r.y)\n",
            "    s = choose(false)\n",
            "    io.println(s.x)\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "struct_param_return_phi");
    }

    #[test]
    fn test_native_struct_alias_releases_with_last_reference() {
        // Arrange: 只读 Struct（模块内无 StoreField 写入）走栈扁平值布局，
        // 零堆对象分配。
        let source = concat!(
            "use std.assert\n",
            "Point: Type = { x: Int, y: Int }\n",
            "main: () -> Void = {\n",
            "    p = Point(1, 2)\n",
            "    q = p\n",
            "    assert.assert(q.x == 1, \"alias x\")\n",
            "    assert.assert(q.y == 2, \"alias y\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_owned_rc_counts(source, "struct_alias", 0);
    }

    #[test]
    fn test_native_mutable_struct_alias_write_and_release_matches_vm() {
        // Arrange: 模块内被 StoreField 修改的 Struct 保留堆句柄以维护别名写回语义，
        // 堆对象分配一次并在最后引用离开作用域时释放一次。
        let source = concat!(
            "use std.assert\n",
            "Point: Type = { x: Int, y: Int }\n",
            "main: () -> Void = {\n",
            "    p = Point(1, 2)\n",
            "    q = p\n",
            "    q.x = 9\n",
            "    assert.assert(p.x == 9, \"mutable struct alias write-back\")\n",
            "    assert.assert(p.y == 2, \"mutable struct untouched field\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "mutable_struct_alias");
        assert_native_owned_rc_counts(source, "mutable_struct_alias_rc", 1);
    }

    #[test]
    fn test_native_struct_string_field_matches_vm() {
        // Arrange: String 字段的构造、读、原地写与内容比较。
        let source = concat!(
            "use std.io\n",
            "use std.assert\n",
            "Named: Type = { name: String, id: Int }\n",
            "main: () -> Void = {\n",
            "    mut n = Named(\"alice\", 7)\n",
            "    io.println(n.name)\n",
            "    io.println(n.id)\n",
            "    n.name = \"bob\"\n",
            "    io.println(n.name)\n",
            "    assert.assert(n.name == \"bob\", \"string field after write\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "struct_string_field");
    }

    #[test]
    fn test_native_struct_string_field_releases_exactly_once() {
        // Arrange: 结构体持有 String 字段的一份引用；结构体回收时字段 release。
        let source = concat!(
            "use std.io\n",
            "Named: Type = { name: String, id: Int }\n",
            "main: () -> Void = {\n",
            "    n = Named(\"alice\", 7)\n",
            "    io.println(n.name)\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_owned_rc_counts(source, "struct_string_rc", 1);
    }

    #[test]
    fn test_native_struct_global_matches_vm() {
        // Arrange：Phase 2 A4 的只读 Struct 是扁平 SSA 值，全局存储即值自身、无堆根。
        // 函数内读字段与 VM 同结果；不按堆对象计数。
        let source = concat!(
            "use std.io\n",
            "Point: Type = { x: Int, y: Int }\n",
            "g: Point = Point(1, 2)\n",
            "main: () -> Void = {\n",
            "    io.println(g.x)\n",
            "    io.println(g.y)\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "struct_global");
    }

    #[test]
    fn test_native_struct_equality_matches_vm() {
        // Arrange: 同形状 Struct 的 Eq/Ne；String 字段按内容比较，Float 按
        // VM 容器 deep_eq 的位模式比较。
        let source = concat!(
            "use std.assert\n",
            "Point: Type = { x: Int, y: Int }\n",
            "Named: Type = { name: String, id: Int }\n",
            "main: () -> Void = {\n",
            "    assert.assert(Point(1, 2) == Point(1, 2), \"same ints\")\n",
            "    assert.assert(Point(1, 2) != Point(1, 3), \"differing ints\")\n",
            "    assert.assert(Named(\"a\", 1) == Named(\"a\", 1), \"same string content\")\n",
            "    assert.assert(Named(\"a\", 1) != Named(\"b\", 1), \"differing string content\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "struct_equality");
    }

    #[test]
    fn test_native_struct_nested_field_matches_vm() {
        // Arrange: Struct 字段可以是另一个 Struct；嵌套读、写、判等都按
        // 递归形状发射。
        let source = concat!(
            "use std.assert\n",
            "use std.io\n",
            "Point: Type = { x: Int, y: Int }\n",
            "Line: Type = { a: Point, b: Point }\n",
            "main: () -> Void = {\n",
            "    mut l = Line(Point(1, 2), Point(3, 4))\n",
            "    io.println(l.a.x)\n",
            "    io.println(l.b.y)\n",
            "    l.a.x = 9\n",
            "    io.println(l.a.x)\n",
            "    assert.assert(l.a == Point(9, 2), \"nested field eq\")\n",
            "    assert.assert(Line(Point(1, 2), Point(3, 4)) == Line(Point(1, 2), Point(3, 4)), \"nested eq\")\n",
            "    assert.assert(Line(Point(1, 2), Point(3, 4)) != Line(Point(1, 2), Point(3, 5)), \"nested ne\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "struct_nested");
    }

    #[test]
    fn test_native_struct_many_fields_matches_vm() {
        // Arrange: 数据字段数不受 1–4 限制；字段类型混合四个标量。
        let source = concat!(
            "use std.assert\n",
            "use std.io\n",
            "Wide: Type = { a: Int, b: Bool, c: Float, d: String, e: Int, f: Bool }\n",
            "main: () -> Void = {\n",
            "    w = Wide(1, true, 2.5, \"x\", 3, false)\n",
            "    io.println(w.a)\n",
            "    io.println(w.b)\n",
            "    assert.assert(w.c == 2.5, \"float field\")\n",
            "    io.println(w.d)\n",
            "    io.println(w.e)\n",
            "    io.println(w.f)\n",
            "    assert.assert(w == Wide(1, true, 2.5, \"x\", 3, false), \"wide eq\")\n",
            "    assert.assert(w != Wide(1, true, 2.5, \"x\", 3, true), \"wide ne\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "struct_many_fields");
    }

    #[test]
    fn test_native_struct_generic_instance_matches_vm() {
        // Arrange: 泛型类型声明不做 mono 特化；AOT 按调用点实参类型合成
        // 实例形状，字段类型随实例变化，嵌套实例递归。
        let source = concat!(
            "use std.assert\n",
            "use std.io\n",
            "Box: (T: Type) -> Type = { v: T }\n",
            "main: () -> Void = {\n",
            "    b: Box(Int) = Box(7)\n",
            "    io.println(b.v)\n",
            "    s: Box(String) = Box(\"hi\")\n",
            "    io.println(s.v)\n",
            "    assert.assert(b.v == 7, \"int instance\")\n",
            "    assert.assert(s.v == \"hi\", \"string instance\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "struct_generic");
    }

    #[test]
    fn test_native_empty_struct_matches_vm() {
        // Arrange: Phase 2 A4 的 0 字段 Struct 是扁平 SSA 值，构造不分配堆对象；
        // 构造、判等（若使用）与丢弃都走同一扁平形状。
        let source = concat!(
            "Empty: Type = { }\n",
            "main: () -> Void = {\n",
            "    a = Empty()\n",
            "    b = Empty()\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_owned_rc_counts(source, "empty_struct", 0);
    }

    #[test]
    fn test_native_struct_method_scalar_return_and_mutation_matches_vm() {
        // Arrange: 方法体把 self 当借用接收者：标量字段读、&mut 字段写与
        // 标量返回值；调用方只丢弃自己的临时引用。
        let source = concat!(
            "use std.assert\n",
            "Point: Type = { x: Int, y: Int }\n",
            "Point.sum: (self: &Point) -> Int = { return self.x + self.y }\n",
            "Point.shift: (self: &mut Point, dx: Int, dy: Int) -> Void = {\n",
            "    self.x = self.x + dx\n",
            "    self.y = self.y + dy\n",
            "}\n",
            "main: () -> Void = {\n",
            "    p = Point(1, 2)\n",
            "    p.shift(10, 20)\n",
            "    assert.assert(p.x == 11 and p.y == 22, \"mut receiver\")\n",
            "    assert.assert(p.sum() == 33, \"scalar method return\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_rc_balanced(source, "struct_method_scalar");
    }

    #[test]
    fn test_native_struct_method_temporary_receiver_matches_vm() {
        // Arrange: 自动借用允许在临时构造值上直接调用方法；只读 Point 是
        // 扁平 SSA 值，调用方丢弃临时值时不产生堆分配。
        let source = concat!(
            "use std.assert\n",
            "Point: Type = { x: Int, y: Int }\n",
            "Point.sum: (self: &Point) -> Int = { return self.x + self.y }\n",
            "main: () -> Void = {\n",
            "    assert.assert(Point(1, 2).sum() == 3, \"temporary receiver\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_owned_rc_counts(source, "struct_method_temporary", 0);
    }

    #[test]
    fn test_native_struct_method_returns_struct_matches_vm() {
        // Arrange: 只读 Point 是扁平 SSA 值；方法返回新值按值复制，零堆分配。
        let source = concat!(
            "use std.assert\n",
            "Point: Type = { x: Int, y: Int }\n",
            "Point.clone: (self: &Point) -> Point = { return Point(self.x, self.y) }\n",
            "main: () -> Void = {\n",
            "    p = Point(1, 2)\n",
            "    q = p.clone()\n",
            "    assert.assert(q.x == 1 and q.y == 2, \"struct method return\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_owned_rc_counts(source, "struct_method_clone", 0);
    }

    #[test]
    fn test_native_struct_method_returns_owned_string_matches_vm() {
        // Arrange: 方法返回 String 字段；字段读按转移位置 retain，调用方
        // 的局部槽释放自己的那份，源 Struct 析构仍释放字段原引用。
        let source = concat!(
            "use std.assert\n",
            "Named: Type = { text: String, id: Int }\n",
            "Named.read: (self: &Named) -> String = { return self.text }\n",
            "main: () -> Void = {\n",
            "    n = Named(\"a\" + \"b\", 1)\n",
            "    s = n.read()\n",
            "    assert.assert(s == \"ab\", \"string method return\")\n",
            "    assert.assert(n.text == \"ab\", \"source field intact\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_rc_balanced(source, "struct_method_string");
    }

    #[test]
    fn test_native_struct_nested_string_releases_exactly_once() {
        // Arrange: 嵌套 Struct 的 String 字段按父子两条析构各释放一次。
        let source = concat!(
            "use std.io\n",
            "Named: Type = { name: String, id: Int }\n",
            "Holder: Type = { inner: Named, tag: String }\n",
            "main: () -> Void = {\n",
            "    h = Holder(Named(\"alice\", 7), \"tag\")\n",
            "    io.println(h.inner.name)\n",
            "    io.println(h.tag)\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_owned_rc_counts(source, "struct_nested_rc", 2);
    }

    #[test]
    fn test_native_struct_as_vec_element_is_rejected_with_location() {
        // Arrange: Vec 元素只收标量/String，Struct 元素在构造点拒绝。
        let dir = TempDir::new().expect("struct vec element tempdir");
        let source = dir.path().join("struct_vec_element.yx");
        let executable = dir.path().join("struct_vec_element");
        std::fs::write(
            &source,
            concat!(
                "Point: Type = { x: Int, y: Int }\n",
                "main: () -> Void = { xs = [Point(1, 2)] }\n",
                "main()\n",
            ),
        )
        .expect("write struct vec element fixture");

        // Act
        let error = build_native_with_options(&source, &executable, false, false)
            .expect_err("Struct Vec elements must stay outside the S4.5 slice");

        // Assert
        let detail = format!("{error:#}");
        assert!(
            detail.contains("container slot type must be Int, Bool, Float or String"),
            "rejection must name the Vec element boundary: {detail}"
        );
        assert!(
            detail.contains(&format!("{}:2:", source.display())),
            "rejection must carry the construction position: {detail}"
        );
        assert!(
            !executable.exists(),
            "rejected build must not write an artifact"
        );
    }

    #[test]
    fn test_native_struct_closure_env_matches_vm() {
        // Arrange：闭包环境捕获 Struct 句柄；环境析构 release 结构体，结构体
        // 析构再 release 自己的拥有字段。
        let source = concat!(
            "use std.assert\n",
            "Point: Type = { x: Int, y: Int }\n",
            "make: (p: Point) -> (() -> Int) = (p) => () => p.x\n",
            "main: () -> Void = {\n",
            "    f = make(Point(1, 2))\n",
            "    assert.assert(f() == 1, \"captured struct\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_rc_balanced(source, "struct_env");
    }

    #[test]
    fn test_native_tuple_arities_and_alias_match_vm() {
        // Arrange: 1–4 个字段的元组、别名保活与 Int/Bool/String 字段读取。
        let source = concat!(
            "use std.io\n",
            "main: () -> Void = {\n",
            "    a = (7,)\n",
            "    b = (1, 2.5)\n",
            "    c = (true, \"x\" + \"y\", 3)\n",
            "    d = (1, 2, 3, 4)\n",
            "    u = c\n",
            "    io.println(a[0])\n",
            "    io.println(b[0])\n",
            "    io.println(u[1])\n",
            "    io.println(u[2])\n",
            "    io.println(d[3])\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert: 原生 O0/O2 与 VM 的退出码、stdout 逐字节一致。
        assert_native_matches_vm(source, "tuple_arities");
    }

    #[test]
    fn test_native_tuple_string_fields_are_released_exactly_once() {
        // Arrange: Tuple 走栈扁平值布局（零堆对象头），仅两个动态 String 字段
        // 为堆对象（2 个）；别名读取不增加计数，结束前两个 String 各释放一次。
        let source = concat!(
            "use std.io\n",
            "main: () -> Void = {\n",
            "    t = (\"a\" + \"b\", \"c\" + \"d\")\n",
            "    u = t\n",
            "    io.println(u[0])\n",
            "    io.println(u[1])\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_owned_rc_counts(source, "tuple_owned", 2);
    }

    #[test]
    fn test_native_tuple_parameter_and_return_match_vm() {
        // Arrange: 元组作为形参与返回值，走 R2 拷贝与 R3 返回记账。
        let source = concat!(
            "use std.io\n",
            "id: ((Int, String)) -> (Int, String) = (t) => t\n",
            "main: () -> Void = {\n",
            "    a = (1, \"x\")\n",
            "    b = id(a)\n",
            "    io.println(b[0])\n",
            "    io.println(b[1])\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "tuple_param_return");
    }

    #[test]
    fn test_native_tuple_nested_field_is_rejected_with_location() {
        // Arrange: 嵌套 Tuple 字段不在支持集，必须在分析层带位置拒绝。
        let dir = TempDir::new().expect("nested tuple tempdir");
        let source = dir.path().join("nested_tuple.yx");
        let executable = dir.path().join("nested_tuple");
        std::fs::write(
            &source,
            concat!(
                "main: () -> Void = {\n",
                "    t = ((1, 2), 3)\n",
                "}\n",
                "main()\n",
            ),
        )
        .expect("write nested tuple fixture");

        // Act
        let error = build_native_with_options(&source, &executable, false, false)
            .expect_err("nested tuple fields must stay outside the support set");

        // Assert
        let detail = format!("{error:#}");
        assert!(
            detail.contains("NewTuple field 0 is Tuple"),
            "rejection must name the nested tuple field boundary: {detail}"
        );
        assert!(
            detail.contains(&format!("{}:2:5", source.display())),
            "rejection must carry the tuple literal position: {detail}"
        );
        assert!(
            !executable.exists(),
            "rejected build must not write a native artifact"
        );
    }

    #[test]
    fn test_native_tuple_global_matches_vm() {
        // Arrange：Phase 2 A3 的 Tuple 是扁平 SSA 值，全局存储即值自身、无堆根。
        // 函数内读索引与 VM 同结果；不按堆对象计数。
        let source = concat!(
            "use std.io\n",
            "g: (Int, Int) = (1, 2)\n",
            "main: () -> Void = {\n",
            "    io.println(g[0])\n",
            "    io.println(g[1])\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "tuple_global");
    }

    #[test]
    fn test_native_vec_equality_matches_vm() {
        // Arrange：Int/Bool/Float/String 四种元素的同型 Vec 判等；别名与不同
        // 长度也必须与 VM 同结果。
        let source = concat!(
            "use std.assert\n",
            "nan: () -> Float = () => 0.0 / 0.0\n",
            "main: () -> Void = {\n",
            "    a = [1, 2]\n",
            "    b = [1, 2]\n",
            "    c = [1, 3]\n",
            "    d = [1, 2, 3]\n",
            "    assert.assert(a == b, \"vec int equal\")\n",
            "    assert.assert(a != c, \"vec int not equal\")\n",
            "    assert.assert(a != d, \"vec length mismatch is not equal\")\n",
            "    assert.assert(a == a, \"vec alias equal\")\n",
            "    bs = [true, false]\n",
            "    assert.assert(bs == [true, false], \"vec bool equal\")\n",
            "    assert.assert(bs != [true, true], \"vec bool not equal\")\n",
            "    fs = [1.5, 2.5]\n",
            "    assert.assert(fs == [1.5, 2.5], \"vec float equal\")\n",
            "    ss = [\"a\" + \"b\", \"c\" + \"d\"]\n",
            "    ts = [\"ab\", \"cd\"]\n",
            "    assert.assert(ss == ts, \"vec string content equal\")\n",
            "    assert.assert(ss != [\"ab\", \"ce\"], \"vec string not equal\")\n",
            "    vn = [nan()]\n",
            "    assert.assert(vn == vn, \"vec with NaN is reflexively equal to itself\")\n",
            "    vn2 = [nan()]\n",
            "    assert.assert(vn == vn2, \"separate vecs with NaN compare equal under bitwise deep equality\")\n",
            "    z = [0.0]\n",
            "    nz = [-0.0]\n",
            "    assert.assert(z != nz, \"vec 0.0 and -0.0 differ under bitwise deep equality\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "vec_equality");
    }

    #[test]
    fn test_native_vec_equality_string_elements_are_released_exactly_once() {
        // Arrange：两个 Vec(String)（各自持有两个 owned 字符串）= 4 个堆对象；
        // 判等只读元素，结束后两个容器析构各释放自己的元素与状态块。
        let source = concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    a = [\"a\" + \"b\", \"c\" + \"d\"]\n",
            "    b = [\"ab\", \"cd\"]\n",
            "    assert.assert(a == b, \"vec string equal\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_owned_rc_counts(source, "vec_equality_owned", 4);
    }

    #[test]
    fn test_native_tuple_equality_matches_vm() {
        // Arrange：同形状元组的字段相等 / 不等；同句柄与混合字段也纳入。
        let source = concat!(
            "use std.assert\n",
            "nan: () -> Float = () => 0.0 / 0.0\n",
            "main: () -> Void = {\n",
            "    t1 = (1, \"x\")\n",
            "    t2 = (1, \"x\")\n",
            "    t3 = (1, \"y\")\n",
            "    assert.assert(t1 == t2, \"tuple equal\")\n",
            "    assert.assert(t1 != t3, \"tuple not equal\")\n",
            "    assert.assert(t1 == t1, \"tuple alias equal\")\n",
            "    assert.assert((true, 1.5) == (true, 1.5), \"tuple mixed fields equal\")\n",
            "    tn = (nan(), 1)\n",
            "    assert.assert(tn == tn, \"tuple with NaN is reflexively equal to itself\")\n",
            "    tn2 = (nan(), 1)\n",
            "    assert.assert(tn == tn2, \"separate tuples with NaN compare equal under bitwise deep equality\")\n",
            "    tz = (0.0, 1)\n",
            "    tnz = (-0.0, 1)\n",
            "    assert.assert(tz != tnz, \"tuple 0.0 and -0.0 differ under bitwise deep equality\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "tuple_equality");
    }

    #[test]
    fn test_native_tuple_equality_string_fields_are_released_exactly_once() {
        // Arrange：Tuple 走栈扁平值布局，仅两个动态拼接 String（"ab"/"cd" 为永生常量）
        // 为堆对象 = 2 个；判等只读字段，结束后两个动态字符串各释放一次。
        let source = concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    a = (\"a\" + \"b\", \"c\" + \"d\")\n",
            "    b = (\"ab\", \"cd\")\n",
            "    assert.assert(a == b, \"tuple string equal\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_owned_rc_counts(source, "tuple_equality_owned", 2);
    }

    #[test]
    fn test_native_dict_equality_is_rejected_with_location() {
        // Arrange：VM 对同型 Dict==Dict 在运行期报 E6007（类型不匹配），AOT 不把
        // 它当作成功语义，在分析层带位置拒绝。
        let dir = TempDir::new().expect("dict equality tempdir");
        let source = dir.path().join("dict_equality.yx");
        let executable = dir.path().join("dict_equality");
        std::fs::write(
            &source,
            concat!(
                "use std.assert\n",
                "main: () -> Void = {\n",
                "    a = {\"k\": 1}\n",
                "    b = {\"k\": 1}\n",
                "    assert.assert(a == b, \"dict equal\")\n",
                "}\n",
                "main()\n",
            ),
        )
        .expect("write dict equality fixture");

        // Act
        let error = build_native_with_options(&source, &executable, false, false)
            .expect_err("Dict equality must stay outside the AOT container slices");
        let vm = Command::new(test_yx_bin())
            .arg("run")
            .arg(&source)
            .output()
            .expect("run VM dict equality fixture");

        // Assert
        let detail = format!("{error:#}");
        assert!(
            detail.contains("dictionary equality stays outside"),
            "AOT rejection must name the Dict equality boundary: {detail}"
        );
        assert!(
            detail.contains(&format!("{}:5:", source.display())),
            "AOT rejection must carry the equality position: {detail}"
        );
        assert!(
            !executable.exists(),
            "rejected build must not write a native artifact"
        );
        assert_eq!(
            vm.status.code(),
            Some(1),
            "VM Dict equality must fail at runtime with exit 1"
        );
        assert!(
            String::from_utf8_lossy(&vm.stderr).contains("E6007"),
            "VM Dict equality must report E6007: {:?}",
            String::from_utf8_lossy(&vm.stderr)
        );
    }

    #[test]
    fn test_native_dict_float_key_ir_is_rejected_with_location() {
        // Arrange：Float 键在分析层带位置拒绝；源码面构造不出该类型，用合成
        // IR 的 Dict(Float, Int) 值表类型驱动同一条判定。
        let value = |id: u32| Operand::Value(ValueId(id));
        let function = FunctionIR {
            name: "dict_float_key".to_string(),
            def: None,
            params: vec![],
            return_type: MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::NewDict {
                            dst: value(0),
                            keys: vec![],
                            values: vec![],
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
                values: vec![dict_ir_value_info(
                    MonoType::Float(64),
                    MonoType::Int(64),
                    0,
                )],
                value_slots: vec![],
            },
        };
        let module = module_with_entry(function);

        // Act
        let detail = compile_error(&module);

        // Assert
        assert!(
            detail.contains("Float keys are outside the S4.2 slice"),
            "rejection must name the Float-key boundary: {detail}"
        );
        assert!(
            detail.contains(":0:0"),
            "rejection must carry a source position: {detail}"
        );
    }

    #[test]
    fn test_native_enum_unit_and_equality_match_vm() {
        // Arrange: 纯单位和类型走 `{ i32 }` 栈扁平表示，零堆分配、零 RC。
        let source = concat!(
            "use std.assert\n",
            "Color: Type = {\n",
            "    red: () -> Color,\n",
            "    green: () -> Color,\n",
            "    blue: () -> Color,\n",
            "}\n",
            "score: (c: Color) -> Int = (c) => match c {\n",
            "    Color.red -> 1,\n",
            "    Color.green -> 2,\n",
            "    Color.blue -> 3,\n",
            "}\n",
            "main: () -> Void = {\n",
            "    assert.assert(Color.green() == Color.green(), \"same unit variant equal\")\n",
            "    assert.assert(Color.green() != Color.blue(), \"different unit variants not equal\")\n",
            "    assert.assert(score(Color.green()) == 2, \"match unit enum param\")\n",
            "    assert.assert(score(Color.blue()) == 3, \"match unit enum blue\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "enum_unit_eq");
        assert_native_owned_rc_counts(source, "enum_unit_rc", 0);
    }

    #[test]
    fn test_native_enum_scalar_and_tuple_payloads_match_vm() {
        // Arrange: 含标量与多字段 Tuple 载荷的和类型走扁平栈联合体 `{ i32, [N x i64] }`，零堆分配。
        let source = concat!(
            "use std.assert\n",
            "Shape: Type = {\n",
            "    circle: (Int) -> Shape,\n",
            "    rect: (Int, Int) -> Shape,\n",
            "    empty: () -> Shape,\n",
            "}\n",
            "area: (s: Shape) -> Int = (s) => match s {\n",
            "    Shape.circle(r) -> r * r * 3,\n",
            "    Shape.rect(w, h) -> w * h,\n",
            "    Shape.empty -> 0,\n",
            "}\n",
            "main: () -> Void = {\n",
            "    assert.assert(area(Shape.circle(4)) == 48, \"circle area\")\n",
            "    assert.assert(area(Shape.rect(5, 6)) == 30, \"rect area\")\n",
            "    assert.assert(area(Shape.empty()) == 0, \"empty area\")\n",
            "    assert.assert(Shape.circle(4) == Shape.circle(4), \"payload eq true\")\n",
            "    assert.assert(Shape.rect(5, 6) != Shape.rect(5, 7), \"payload ne true\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "enum_payload_match");
        assert_native_owned_rc_counts(source, "enum_payload_rc", 0);
    }

    #[test]
    fn test_native_enum_option_and_result_string_rc_matches_vm() {
        // Arrange: Option(String) 与 Result(Int, String) 的和类型本体走栈扁平布局，
        // 仅内部两个动态拼接 String 为堆对象（alloc == 2, free == 2, live == 0）。
        let source = concat!(
            "use std.assert\n",
            "use std.io\n",
            "use std.option\n",
            "use std.result\n",
            "unwrap_or_zero: (r: Result(Int, String)) -> Int = (r) => match r {\n",
            "    Result.ok(v) -> v,\n",
            "    Result.err(_) -> 0,\n",
            "}\n",
            "main: () -> Void = {\n",
            "    o1 = Option(String).some(\"he\" + \"llo\")\n",
            "    o2 = Option(String).none()\n",
            "    msg = match o1 {\n",
            "        Option.some(s) -> s,\n",
            "        Option.none -> \"fallback\",\n",
            "    }\n",
            "    io.println(msg)\n",
            "    assert.assert(o2 == Option(String).none(), \"option none equal\")\n",
            "    r1 = Result(Int, String).ok(42)\n",
            "    r2 = Result(Int, String).err(\"bad\" + \"!\")\n",
            "    assert.assert(unwrap_or_zero(r1) == 42, \"result ok match\")\n",
            "    assert.assert(unwrap_or_zero(r2) == 0, \"result err wildcard match\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "enum_option_result_string");
        assert_native_owned_rc_counts(source, "enum_option_result_string_rc", 2);
    }

    #[test]
    fn test_native_fbip_string_concat_chain_reuses_buffer_with_single_alloc() {
        // Arrange: 链式拼接 `(("a" + "b") + "c") + "d"` 通过 Perceus 转移 + FBIP
        // `__yx_rt_str_concat_reuse` 原地 realloc 复用同一块堆缓冲：全程仅 1 次 alloc / 1 次 free。
        let source = concat!(
            "use std.assert\n",
            "main: () -> Void = {\n",
            "    s = ((\"a\" + \"b\") + \"c\") + \"d\"\n",
            "    assert.assert(s == \"abcd\", \"chained fbip concat\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "fbip_str_chain");
        assert_native_owned_rc_counts(source, "fbip_str_chain_rc", 1);
    }

    #[test]
    fn test_native_fbip_loop_string_concat_reuses_buffer_with_single_alloc() {
        // Arrange: 回归测试 — `while` 循环体内 `s = s + "Hello World!"` 以 `Add { dst: Local }`
        // 直接写回槽位，Perceus 局部槽窃取必须覆盖 `Add` 写槽，使 200 次拼接全程仅 1 次 alloc/free。
        let source = concat!(
            "use std.assert\n",
            "use std.string\n",
            "main: () -> Void = {\n",
            "    mut s = \"\"\n",
            "    mut i = 0\n",
            "    while i < 200 {\n",
            "        s = s + \"Hello World!\"\n",
            "        i = i + 1\n",
            "    }\n",
            "    assert.assert(string.len(s) == 2400, \"loop fbip concat len\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "fbip_str_loop");
        assert_native_owned_rc_counts(source, "fbip_str_loop_rc", 1);
    }

    #[test]
    fn test_native_loop_overwrite_mut_owned_locals_releases_previous_values() {
        // Arrange: 回归测试 — 循环内不读旧值直接覆写 `mut` String / Vec / Dict 局部槽、
        // 自赋值 `s = s`、共享别名拼接 COW、自拼接 `s = s + s` 及循环内 `match` 动态字符串，
        // 均必须保持结果正确、别名不被原地篡改且 RC 零泄漏。
        let source = concat!(
            "use std.assert\n",
            "use std.string\n",
            "Choice: Type = {\n",
            "    tag_a: (Int) -> Choice,\n",
            "    tag_b: () -> Choice,\n",
            "}\n",
            "main: () -> Void = {\n",
            "    mut s = \"init\" + \"!\"\n",
            "    mut xs = [1, 2]\n",
            "    mut d = {\"k\": 1}\n",
            "    mut m_str = \"seed\" + \"0\"\n",
            "    mut i = 0\n",
            "    while i < 20 {\n",
            "        s = \"a\" + \"b\"\n",
            "        s = s\n",
            "        xs = [i, i + 1]\n",
            "        d = {\"k\": i}\n",
            "        c = if i % 2 == 0 { Choice.tag_a(i) } else { Choice.tag_b() }\n",
            "        m_str = match c {\n",
            "            Choice.tag_a(_) -> \"even\" + \"_v\",\n",
            "            Choice.tag_b() -> \"odd\" + \"_v\",\n",
            "        }\n",
            "        i = i + 1\n",
            "    }\n",
            "    mut base = \"x\" + \"y\"\n",
            "    alias = base\n",
            "    base = base + \"z\"\n",
            "    assert.assert(alias == \"xy\", \"shared alias must stay intact after COW concat\")\n",
            "    assert.assert(base == \"xyz\", \"COW concat result\")\n",
            "    mut dup = \"a\" + \"b\"\n",
            "    dup = dup + dup\n",
            "    assert.assert(dup == \"abab\", \"self concat s = s + s\")\n",
            "    assert.assert(string.len(s) == 2, \"overwritten string len\")\n",
            "    assert.assert(m_str == \"odd_v\", \"loop match overwritten string\")\n",
            "    assert.assert(xs[0] == 19, \"overwritten vec elem\")\n",
            "    assert.assert(d[\"k\"] == 19, \"overwritten dict val\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_rc_balanced(source, "loop_overwrite_owned_locals");
    }

    #[test]
    fn test_native_fbip_std_list_loop_reuses_vec_in_place_matches_vm() {
        // Arrange: 循环中对独占 `Vec(Int)` 反复执行 `list.append` / `list.set` / `list.pop`，
        // Perceus 局部槽窃取保证每次调用 `refcount == 1`，全程仅 1 个 Vec 堆对象（零拷贝复用）。
        let source = concat!(
            "use std.assert\n",
            "use std.list\n",
            "main: () -> Void = {\n",
            "    mut xs = [10]\n",
            "    mut i = 0\n",
            "    while i < 8 {\n",
            "        xs = list.append(xs, i)\n",
            "        i = i + 1\n",
            "    }\n",
            "    xs = list.set(xs, 0, 99)\n",
            "    xs = list.pop(xs)\n",
            "    assert.assert(list.len(xs) == 8, \"fbip list len\")\n",
            "    assert.assert(list.get(xs, 0) == 99, \"fbip list set 0\")\n",
            "    assert.assert(list.get(xs, 7) == 6, \"fbip list pop last\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "fbip_list_loop");
        assert_native_owned_rc_counts(source, "fbip_list_loop_rc", 1);
    }

    #[test]
    fn test_native_fbip_std_list_string_and_shared_cow_match_vm() {
        // Arrange: `Vec(String)` 走 `list.append` / `list.set` / `list.pop` 并在函数借用参数
        // 共享（`refcount > 1`）时自动触发写时拷贝，不篡改调用方原容器且零泄漏。
        let source = concat!(
            "use std.assert\n",
            "use std.list\n",
            "extend_copy: (xs: Vec(String)) -> Vec(String) = (xs) => {\n",
            "    ys = list.append(xs, \"c\" + \"d\")\n",
            "    return ys\n",
            "}\n",
            "main: () -> Void = {\n",
            "    base = [\"a\" + \"b\"]\n",
            "    out = extend_copy(base)\n",
            "    assert.assert(list.len(out) == 2, \"extended len\")\n",
            "    assert.assert(list.get(out, 0) == \"ab\", \"extended elem 0\")\n",
            "    assert.assert(list.get(out, 1) == \"cd\", \"extended elem 1\")\n",
            "    shrunk = list.pop(out)\n",
            "    assert.assert(list.len(shrunk) == 1, \"popped len\")\n",
            "    assert.assert(list.get(shrunk, 0) == \"ab\", \"popped elem 0\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "fbip_list_string_cow");
        assert_native_rc_release(source, "fbip_list_string_cow_rc");
    }

    /// 合成 IR：直接/间接调用返回 owned String 或 Vec(String)，但调用没有目的地。
    /// 两种 ABI 都必须立即释放返回值；Vec 情形还须递归释放元素引用。
    fn discarded_call_without_destination_module(
        dynamic: bool,
        vec_string: bool,
    ) -> ModuleIR {
        let (return_type, callee_values, mut callee_instructions, result) = if vec_string {
            let vec_type = MonoType::make_vec(MonoType::make_string());
            (
                vec_type.clone(),
                vec![
                    string_value_info(0),
                    ValueInfo {
                        ty: vec_type,
                        debug_name: None,
                        defining_block: 0,
                    },
                ],
                vec![
                    Instruction::Add {
                        dst: Operand::Value(ValueId(0)),
                        lhs: Operand::Const(ConstValue::String("a".to_string())),
                        rhs: Operand::Const(ConstValue::String("b".to_string())),
                        span: Span::dummy(),
                    },
                    Instruction::AllocArray {
                        dst: Operand::Value(ValueId(1)),
                        size: Operand::Const(ConstValue::Int(1)),
                        elem_size: Operand::Const(ConstValue::Int(8)),
                        span: Span::dummy(),
                    },
                    Instruction::StoreIndex {
                        dst: Operand::Value(ValueId(1)),
                        index: Operand::Const(ConstValue::Int(0)),
                        src: Operand::Value(ValueId(0)),
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(0)),
                        span: Span::dummy(),
                    },
                ],
                ValueId(1),
            )
        } else {
            (
                MonoType::make_string(),
                vec![string_value_info(0)],
                vec![Instruction::Add {
                    dst: Operand::Value(ValueId(0)),
                    lhs: Operand::Const(ConstValue::String("a".to_string())),
                    rhs: Operand::Const(ConstValue::String("b".to_string())),
                    span: Span::dummy(),
                }],
                ValueId(0),
            )
        };
        callee_instructions.push(Instruction::Ret {
            value: Some(Operand::Value(result)),
            span: Span::dummy(),
        });
        let callee = FunctionIR {
            name: "make_owned".to_string(),
            def: None,
            params: vec![],
            return_type: return_type.clone(),
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: callee_instructions,
                    successors: vec![],
                }],
                entry: 0,
                locals: vec![],
                values: callee_values,
                value_slots: vec![],
            },
        };
        let (values, mut instructions) = if dynamic {
            (
                vec![ValueInfo {
                    ty: MonoType::Fn {
                        params: vec![],
                        return_type: Box::new(return_type),
                    },
                    debug_name: None,
                    defining_block: 0,
                }],
                vec![
                    Instruction::MakeClosure {
                        dst: Operand::Value(ValueId(0)),
                        func: "make_owned".to_string(),
                        def: None,
                        env: vec![],
                        span: Span::dummy(),
                    },
                    Instruction::CallDyn {
                        dst: None,
                        func: Operand::Value(ValueId(0)),
                        args: vec![],
                        span: Span::dummy(),
                    },
                    Instruction::Drop {
                        src: Operand::Value(ValueId(0)),
                        span: Span::dummy(),
                    },
                ],
            )
        } else {
            (
                vec![],
                vec![Instruction::Call {
                    dst: None,
                    func: Operand::Const(ConstValue::String("make_owned".to_string())),
                    args: vec![],
                    def: None,
                    span: Span::dummy(),
                }],
            )
        };
        instructions.push(Instruction::Ret {
            value: None,
            span: Span::dummy(),
        });
        let main = FunctionIR {
            name: "main".to_string(),
            def: None,
            params: vec![],
            return_type: MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions,
                    successors: vec![],
                }],
                entry: 0,
                locals: vec![],
                values,
                value_slots: vec![],
            },
        };
        ModuleIR {
            entry_function: Some("main".to_string()),
            functions: vec![main, callee],
            ..ModuleIR::default()
        }
    }

    fn assert_synthetic_owned_allocation_count(
        module: &ModuleIR,
        stem: &str,
        expected_alloc: u64,
    ) {
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(module, stem, optimize);
            let output = run_native_with_rc_trace(&executable);
            assert!(
                output.status.success(),
                "single-allocation fixture {stem} must run (optimize={optimize}): {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let trace = parse_rc_trace(&output.stderr);
            assert_eq!(
                (trace.alloc, trace.free, trace.live),
                (expected_alloc, expected_alloc, 0),
                "discarded owned result must recursively release every allocation (fixture={stem}, optimize={optimize})"
            );
        }
    }

    fn assert_synthetic_single_owned_allocation(
        module: &ModuleIR,
        stem: &str,
    ) {
        assert_synthetic_owned_allocation_count(module, stem, 1);
    }

    /// 一条真实 owning incoming 与一条显式未知 incoming 合成死 Phi。
    /// 未知边在发射层会成为 undef，因此不能把整个 Phi 当作 owning 值释放。
    fn owned_dead_unknown_phi_module(
        owned_type: MonoType,
        owned_definition: impl FnOnce(ValueId) -> Instruction,
    ) -> ModuleIR {
        let function = FunctionIR {
            name: "owned_dead_unknown_phi".to_string(),
            def: None,
            params: vec![MonoType::Bool],
            return_type: MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![
                    BasicBlock {
                        label: 0,
                        instructions: vec![
                            Instruction::Load {
                                dst: Operand::Value(ValueId(0)),
                                src: Operand::Const(ConstValue::Void),
                                span: Span::dummy(),
                            },
                            Instruction::JmpIfNot {
                                cond: Operand::Arg(0),
                                target: 4,
                                span: Span::dummy(),
                            },
                        ],
                        successors: vec![1, 2],
                    },
                    BasicBlock {
                        label: 1,
                        instructions: vec![
                            owned_definition(ValueId(1)),
                            Instruction::Jmp {
                                target: 5,
                                span: Span::dummy(),
                            },
                        ],
                        successors: vec![3],
                    },
                    BasicBlock {
                        label: 2,
                        instructions: vec![Instruction::Jmp {
                            target: 5,
                            span: Span::dummy(),
                        }],
                        successors: vec![3],
                    },
                    BasicBlock {
                        label: 3,
                        instructions: vec![
                            Instruction::Phi {
                                dst: Operand::Value(ValueId(2)),
                                incoming: vec![
                                    (1, Operand::Value(ValueId(1))),
                                    (2, Operand::Value(ValueId(0))),
                                ],
                                span: Span::new(Position::new(6, 9), Position::new(6, 9)),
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
                values: vec![
                    ValueInfo {
                        ty: MonoType::TypeRef(
                            yaoxiang::frontend::core::types::identity::Nominal::flat("?")
                                .expect("'?' is a valid bare type name"),
                        ),
                        debug_name: None,
                        defining_block: 0,
                    },
                    ValueInfo {
                        ty: owned_type.clone(),
                        debug_name: None,
                        defining_block: 1,
                    },
                    ValueInfo {
                        ty: owned_type,
                        debug_name: None,
                        defining_block: 3,
                    },
                ],
                value_slots: vec![],
            },
        };
        let mut module = ModuleIR::default();
        module.functions.push(function);
        for arm in [true, false] {
            module.init.push(Instruction::Call {
                dst: None,
                func: Operand::Const(ConstValue::String("owned_dead_unknown_phi".to_string())),
                args: vec![Operand::Const(ConstValue::Bool(arm))],
                def: None,
                span: Span::dummy(),
            });
        }
        module
    }

    fn assert_owned_dead_unknown_phi_rejected(
        module: &ModuleIR,
        stem: &str,
    ) {
        let mut failures = Vec::new();
        for optimize in [false, true] {
            let dir = TempDir::new().expect("owned unknown Phi rejection tempdir");
            let source = dir.path().join(format!("{stem}.yx"));
            let output = dir.path().join(stem);
            let stage = if optimize { "O2" } else { "O0" };
            match compile_ir_to_executable(module, &source.display().to_string(), &output, optimize)
            {
                Ok(()) => failures.push(format!("{stage}: accepted")),
                Err(error) => {
                    let detail = error.to_string();
                    if !(detail.contains("ValueId(2)")
                        && detail.contains("explicitly unknown")
                        && detail.contains("dead owning result")
                        && detail.contains(":6:9"))
                    {
                        failures.push(format!("{stage}: wrong diagnostic: {detail}"));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "owned dead Phi with unknown incoming must be rejected with its hazard and position at both optimization levels: {failures:?}"
        );
    }

    #[test]
    fn test_native_dead_string_phi_with_unknown_incoming_is_rejected() {
        // Arrange: String Add 提供真实 owning 边，另一边是物化 undef 的显式未知。
        let module =
            owned_dead_unknown_phi_module(MonoType::make_string(), |dst| Instruction::Add {
                dst: Operand::Value(dst),
                lhs: Operand::Const(ConstValue::String("a".to_string())),
                rhs: Operand::Const(ConstValue::String("b".to_string())),
                span: Span::dummy(),
            });

        // Act
        assert_owned_dead_unknown_phi_rejected(&module, "dead_string_unknown_phi");

        // Assert: helper 已在 O0/O2 断言带位置拒绝，不接受释放 undef 的模块。
    }

    #[test]
    fn test_native_dead_vec_phi_with_unknown_incoming_is_rejected() {
        // Arrange: Vec 分配提供真实 owning 边，未知边同样不能按 Vec 句柄释放。
        let module = owned_dead_unknown_phi_module(MonoType::make_vec(MonoType::Int(64)), |dst| {
            Instruction::AllocArray {
                dst: Operand::Value(dst),
                size: Operand::Const(ConstValue::Int(0)),
                elem_size: Operand::Const(ConstValue::Int(8)),
                span: Span::dummy(),
            }
        });

        // Act
        assert_owned_dead_unknown_phi_rejected(&module, "dead_vec_unknown_phi");

        // Assert: helper 已在 O0/O2 断言带位置拒绝，不接受释放 undef 的模块。
    }

    fn string_with_two_discarding_returns_module(arm: bool) -> ModuleIR {
        let function = FunctionIR {
            name: "string_discarding_returns".to_string(),
            def: None,
            params: vec![MonoType::Bool],
            return_type: MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![
                    BasicBlock {
                        label: 0,
                        instructions: vec![
                            Instruction::Add {
                                dst: Operand::Value(ValueId(0)),
                                lhs: Operand::Const(ConstValue::String("a".to_string())),
                                rhs: Operand::Const(ConstValue::String("b".to_string())),
                                span: Span::dummy(),
                            },
                            Instruction::JmpIfNot {
                                cond: Operand::Arg(0),
                                target: 3,
                                span: Span::dummy(),
                            },
                        ],
                        successors: vec![1, 2],
                    },
                    BasicBlock {
                        label: 1,
                        instructions: vec![Instruction::Ret {
                            value: Some(Operand::Value(ValueId(0))),
                            span: Span::dummy(),
                        }],
                        successors: vec![],
                    },
                    BasicBlock {
                        label: 2,
                        instructions: vec![Instruction::Ret {
                            value: Some(Operand::Value(ValueId(0))),
                            span: Span::dummy(),
                        }],
                        successors: vec![],
                    },
                ],
                entry: 0,
                locals: vec![],
                values: vec![string_value_info(0)],
                value_slots: vec![],
            },
        };
        let mut module = ModuleIR::default();
        module.functions.push(function);
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("string_discarding_returns".to_string())),
            args: vec![Operand::Const(ConstValue::Bool(arm))],
            def: None,
            span: Span::dummy(),
        });
        module
    }

    #[test]
    fn test_native_string_with_two_discarding_returns_is_released_once_per_path() {
        // Arrange: 同一个 owned String 被两个互斥 Void Ret 使用，定义点不能决定释放路径。
        for arm in [false, true] {
            let module = string_with_two_discarding_returns_module(arm);

            // Act
            assert_synthetic_single_owned_allocation(
                &module,
                &format!("string_discarding_returns_{arm}"),
            );

            // Assert: helper 已在 O0/O2 断言当前路径 (alloc, free, live) == (1, 1, 0)。
        }
    }

    fn cross_block_mutated_vec_with_discarding_return_module() -> ModuleIR {
        let function = FunctionIR {
            name: "cross_block_mutated_vec".to_string(),
            def: None,
            params: vec![],
            return_type: MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![
                    BasicBlock {
                        label: 0,
                        instructions: vec![
                            Instruction::AllocArray {
                                dst: Operand::Value(ValueId(0)),
                                size: Operand::Const(ConstValue::Int(1)),
                                elem_size: Operand::Const(ConstValue::Int(8)),
                                span: Span::dummy(),
                            },
                            Instruction::Jmp {
                                target: 2,
                                span: Span::dummy(),
                            },
                        ],
                        successors: vec![1],
                    },
                    BasicBlock {
                        label: 1,
                        instructions: vec![
                            Instruction::StoreIndex {
                                dst: Operand::Value(ValueId(0)),
                                index: Operand::Const(ConstValue::Int(0)),
                                src: Operand::Const(ConstValue::Int(7)),
                                span: Span::dummy(),
                            },
                            Instruction::Ret {
                                value: Some(Operand::Value(ValueId(0))),
                                span: Span::dummy(),
                            },
                        ],
                        successors: vec![],
                    },
                ],
                entry: 0,
                locals: vec![],
                values: vec![ValueInfo {
                    ty: MonoType::make_vec(MonoType::Int(64)),
                    debug_name: None,
                    defining_block: 0,
                }],
                value_slots: vec![],
            },
        };
        let mut module = ModuleIR::default();
        module.functions.push(function);
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("cross_block_mutated_vec".to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });
        module
    }

    #[test]
    fn test_native_cross_block_mutated_vec_with_discarding_return_is_released() {
        // Arrange: 分配与 StoreIndex 跨块，Void Ret 必须在使用全部完成后结算 Vec。
        let module = cross_block_mutated_vec_with_discarding_return_module();

        // Act
        assert_synthetic_single_owned_allocation(&module, "cross_block_mutated_vec_ret");

        // Assert: helper 已在 O0/O2 断言 (alloc, free, live) == (1, 1, 0)。
    }

    #[test]
    fn test_native_discarded_direct_call_string_is_released() {
        // Arrange: lower 为表达式语句生成无使用、无 Drop 的 direct Call 结果。
        let source = concat!(
            "make_owned: () -> String = () => \"a\" + \"b\"\n",
            "main: () -> Void = {\n",
            "    make_owned()\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_owned_rc_counts(source, "discarded_direct_call_string", 1);

        // Assert: helper 已比对 VM/O0/O2，并断言 alloc == free == 1、live == 0。
    }

    #[test]
    fn test_native_direct_call_without_destination_releases_string() {
        // Arrange: 合成 IR 强制 direct Call.dst=None，不能依赖死 SSA 登记。
        let module = discarded_call_without_destination_module(false, false);

        // Act
        assert_synthetic_single_owned_allocation(&module, "direct_call_without_destination");

        // Assert: helper 已在 O0/O2 断言 (alloc, free, live) == (1, 1, 0)。
    }

    #[test]
    fn test_native_direct_call_without_destination_releases_vec_string_elements() {
        // Arrange: 无目的地 direct Call 返回 Vec(String)，容器与唯一元素各分配一次。
        let module = discarded_call_without_destination_module(false, true);

        // Act
        assert_synthetic_owned_allocation_count(&module, "direct_call_vec_string", 2);

        // Assert: helper 已在 O0/O2 断言 (alloc, free, live) == (2, 2, 0)。
    }

    #[test]
    fn test_native_discarded_calldyn_string_is_released() {
        // Arrange: 局部 lambda 调用走 CallDyn，表达式语句留下 owned 死 SSA。
        let source = concat!(
            "main: () -> Void = {\n",
            "    f: () -> String = () => \"a\" + \"b\"\n",
            "    f()\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_owned_rc_counts(source, "discarded_calldyn_string", 1);

        // Assert: helper 已比对 VM/O0/O2，并断言唯一字符串恰好回收。
    }

    #[test]
    fn test_native_calldyn_without_destination_releases_string() {
        // Arrange: 返回类型必须来自 callee 的 Fn 类型，而非把 dst=None 当作 Void。
        let module = discarded_call_without_destination_module(true, false);

        // Act
        assert_synthetic_single_owned_allocation(&module, "calldyn_without_destination");

        // Assert: helper 已在 O0/O2 断言 (alloc, free, live) == (1, 1, 0)。
    }

    #[test]
    fn test_native_calldyn_without_destination_releases_vec_string_elements() {
        // Arrange: 无目的地 CallDyn 返回 Vec(String)，必须递归释放容器与元素。
        let module = discarded_call_without_destination_module(true, true);

        // Act
        assert_synthetic_owned_allocation_count(&module, "calldyn_vec_string", 2);

        // Assert: helper 已在 O0/O2 断言 (alloc, free, live) == (2, 2, 0)。
    }

    #[test]
    fn test_native_discarded_string_add_is_released() {
        // Arrange: 后续独立语句使 String Add 成为真正的 0-use 定义，而非 Void Ret 丢弃。
        let source = concat!(
            "main: () -> Void = {\n",
            "    \"a\" + \"b\"\n",
            "    0\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_owned_rc_counts(source, "discarded_string_add", 1);

        // Assert: helper 已比对 VM/O0/O2，并断言唯一拼接结果恰好回收。
    }

    #[test]
    fn test_native_discarded_alloc_array_is_released() {
        // Arrange: AllocArray 的 Vec 是唯一分配，死结果必须释放容器句柄。
        let source = concat!("main: () -> Void = {\n", "    [1, 2]\n", "}\n", "main()\n",);

        // Act
        assert_native_owned_rc_counts(source, "discarded_alloc_array", 1);

        // Assert: helper 已比对 VM/O0/O2，并断言唯一 Vec 恰好回收。
    }

    #[test]
    fn test_native_discarded_make_closure_is_released() {
        // Arrange: 捕获参数的 lambda 只分配一个环境；死闭包释放它拥有的环境。
        let source = concat!(
            "discard_closure: (n: Int) -> Void = {\n",
            "    (x: Int) => n + x\n",
            "}\n",
            "main: () -> Void = {\n",
            "    discard_closure(7)\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_owned_rc_counts(source, "discarded_make_closure", 1);

        // Assert: helper 已比对 VM/O0/O2，并断言唯一环境恰好回收。
    }

    #[test]
    fn test_native_discarded_new_tuple_releases_owned_fields() {
        // Arrange: Tuple 本体是扁平值；唯一分配是其 owned String 字段。
        let source = concat!(
            "main: () -> Void = {\n",
            "    (\"a\" + \"b\",)\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_owned_rc_counts(source, "discarded_new_tuple", 1);

        // Assert: helper 已比对 VM/O0/O2，并断言字段引用恰好回收。
    }

    #[test]
    fn test_native_discarded_create_variant_releases_owned_payload() {
        // Arrange: Enum 本体是扁平值；唯一分配是其 owned String 载荷。
        let source = concat!(
            "use std.option\n",
            "main: () -> Void = {\n",
            "    Option(String).some(\"a\" + \"b\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        assert_native_owned_rc_counts(source, "discarded_create_variant", 1);

        // Assert: helper 已比对 VM/O0/O2，并断言载荷引用恰好回收。
    }

    #[test]
    fn test_native_discarded_list_get_string_is_released() {
        // Arrange: list.get(String) 为调用方 retain 一份新引用，表达式语句丢弃它也须释放。
        let source = concat!(
            "use std.assert\n",
            "use std.list\n",
            "main: () -> Void = {\n",
            "    xs = [\"a\" + \"b\"]\n",
            "    list.get(xs, 0)\n",
            "    assert.assert(list.get(xs, 0) == \"ab\", \"source vec stays borrowed\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_rc_balanced(source, "discarded_list_get_string");
    }

    #[test]
    fn test_native_discarded_list_vec_results_are_released() {
        // Arrange: set/pop 的消费型 Vec 死结果没有 Drop 时，返回引用仍须恰好释放一次。
        let source = concat!(
            "use std.list\n",
            "main: () -> Void = {\n",
            "    list.set([\"a\" + \"b\"], 0, \"c\" + \"d\")\n",
            "    list.pop([\"e\" + \"f\"])\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert: 两种表达式语句都生成无使用、无 Drop 的 owned Value。
        assert_native_rc_balanced(source, "discarded_list_vec_results");
    }

    #[test]
    fn test_native_discarded_list_append_vec_result_is_released() {
        // Arrange: 合成 IR 绕过 lower 的 append→StoreIndex 特化，直驱 StdListOp::Append 的 dst=None。
        let vec_int = MonoType::make_vec(MonoType::Int(64));
        let mut module = ModuleIR::default();
        module.functions.push(FunctionIR {
            name: "main".to_string(),
            def: None,
            params: vec![],
            return_type: MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::AllocArray {
                            dst: Operand::Value(ValueId(0)),
                            size: Operand::Const(ConstValue::Int(0)),
                            elem_size: Operand::Const(ConstValue::Int(8)),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String("std.list.append".to_string())),
                            args: vec![
                                Operand::Value(ValueId(0)),
                                Operand::Const(ConstValue::Int(1)),
                            ],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(ValueId(0)),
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
                values: vec![ValueInfo {
                    ty: vec_int,
                    debug_name: None,
                    defining_block: 0,
                }],
                value_slots: vec![],
            },
        });
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("main".to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });

        // Act / Assert: FBIP 转移输入后，被丢弃的返回句柄负责释放唯一 Vec。
        for optimize in [false, true] {
            let (_dir, executable) = build_synthetic(&module, "discarded_list_append", optimize);
            let output = run_native_with_rc_trace(&executable);
            assert!(
                output.status.success(),
                "discarded append failed (optimize={optimize}): {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let trace = parse_rc_trace(&output.stderr);
            assert_eq!(
                (trace.alloc, trace.free, trace.live),
                (1, 1, 0),
                "discarded append must release its returned Vec (optimize={optimize})"
            );
        }
    }

    #[test]
    fn test_native_fbip_std_list_shared_caller_vec_stays_unchanged_after_cow() {
        // Arrange: 合成 IR——在保留原容器局部槽 `base`（refcount >= 2）的前提下，
        // 依次对 `base` 执行 `std.list.append` / `std.list.set` / `std.list.pop`，
        // 随后再次通过 `std.list.len(base)` 与 `std.list.get(base, 0)` 直接观察原容器：
        // 确认原容器长度与元素内容完全未被篡改，三个 CoW 结果各自正确，且所有动态 String
        // 与 Vec 句柄零泄漏（alloc == free && live == 0）。
        use yaoxiang::frontend::core::sema::MonoType;
        use yaoxiang::middle::ir::ir::{ValueId, ValueInfo};

        let string_ty = || MonoType::Generic {
            name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
                .expect("String is a valid bare type name"),
            args: Vec::new(),
        };
        let vec_str = || MonoType::make_vec(string_ty());
        let mut values = Vec::new();
        let mut push_val = |ty: MonoType| -> ValueId {
            let id = ValueId(values.len() as u32);
            values.push(ValueInfo {
                ty,
                debug_name: None,
                defining_block: 0,
            });
            id
        };

        let v_ab = push_val(string_ty());
        let v_base_init = push_val(vec_str());
        let v_base_1 = push_val(vec_str());
        let v_cd = push_val(string_ty());
        let v_appended = push_val(vec_str());
        let v_base_2 = push_val(vec_str());
        let v_xy = push_val(string_ty());
        let v_updated = push_val(vec_str());
        let v_base_3 = push_val(vec_str());
        let v_popped = push_val(vec_str());
        let v_base_len_arg = push_val(vec_str());
        let v_base_len = push_val(MonoType::Int(64));
        let v_base_len_ok = push_val(MonoType::Bool);
        let v_base_get_arg = push_val(vec_str());
        let v_base_elem = push_val(string_ty());
        let v_base_elem_ok = push_val(MonoType::Bool);
        let v_app_len_arg = push_val(vec_str());
        let v_app_len = push_val(MonoType::Int(64));
        let v_app_len_ok = push_val(MonoType::Bool);
        let v_app_get_arg = push_val(vec_str());
        let v_app_elem = push_val(string_ty());
        let v_app_elem_ok = push_val(MonoType::Bool);
        let v_upd_get_arg = push_val(vec_str());
        let v_upd_elem = push_val(string_ty());
        let v_upd_elem_ok = push_val(MonoType::Bool);
        let v_pop_len_arg = push_val(vec_str());
        let v_pop_len = push_val(MonoType::Int(64));
        let v_pop_len_ok = push_val(MonoType::Bool);

        let instrs = vec![
            // base = ["a" + "b"]
            Instruction::Add {
                dst: Operand::Value(v_ab),
                lhs: Operand::Const(ConstValue::String("a".to_string())),
                rhs: Operand::Const(ConstValue::String("b".to_string())),
                span: Span::dummy(),
            },
            Instruction::AllocArray {
                dst: Operand::Value(v_base_init),
                size: Operand::Const(ConstValue::Int(1)),
                elem_size: Operand::Const(ConstValue::Int(1)),
                span: Span::dummy(),
            },
            Instruction::StoreIndex {
                dst: Operand::Value(v_base_init),
                index: Operand::Const(ConstValue::Int(0)),
                src: Operand::Value(v_ab),
                span: Span::dummy(),
            },
            Instruction::Store {
                dst: Operand::Local(0),
                src: Operand::Value(v_base_init),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_base_init),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_ab),
                span: Span::dummy(),
            },
            // appended = std.list.append(base, "c" + "d")
            Instruction::Load {
                dst: Operand::Value(v_base_1),
                src: Operand::Local(0),
                span: Span::dummy(),
            },
            Instruction::Add {
                dst: Operand::Value(v_cd),
                lhs: Operand::Const(ConstValue::String("c".to_string())),
                rhs: Operand::Const(ConstValue::String("d".to_string())),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: Some(Operand::Value(v_appended)),
                func: Operand::Const(ConstValue::String("std.list.append".to_string())),
                args: vec![Operand::Value(v_base_1), Operand::Value(v_cd)],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Store {
                dst: Operand::Local(1),
                src: Operand::Value(v_appended),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_appended),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_base_1),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_cd),
                span: Span::dummy(),
            },
            // updated = std.list.set(base, 0, "x" + "y")
            Instruction::Load {
                dst: Operand::Value(v_base_2),
                src: Operand::Local(0),
                span: Span::dummy(),
            },
            Instruction::Add {
                dst: Operand::Value(v_xy),
                lhs: Operand::Const(ConstValue::String("x".to_string())),
                rhs: Operand::Const(ConstValue::String("y".to_string())),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: Some(Operand::Value(v_updated)),
                func: Operand::Const(ConstValue::String("std.list.set".to_string())),
                args: vec![
                    Operand::Value(v_base_2),
                    Operand::Const(ConstValue::Int(0)),
                    Operand::Value(v_xy),
                ],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Store {
                dst: Operand::Local(2),
                src: Operand::Value(v_updated),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_updated),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_base_2),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_xy),
                span: Span::dummy(),
            },
            // popped = std.list.pop(base)
            Instruction::Load {
                dst: Operand::Value(v_base_3),
                src: Operand::Local(0),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: Some(Operand::Value(v_popped)),
                func: Operand::Const(ConstValue::String("std.list.pop".to_string())),
                args: vec![Operand::Value(v_base_3)],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Store {
                dst: Operand::Local(3),
                src: Operand::Value(v_popped),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_popped),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_base_3),
                span: Span::dummy(),
            },
            // 观察原容器 base：长度必须仍为 1，元素 0 必须仍为 "ab"
            Instruction::Load {
                dst: Operand::Value(v_base_len_arg),
                src: Operand::Local(0),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: Some(Operand::Value(v_base_len)),
                func: Operand::Const(ConstValue::String("std.list.len".to_string())),
                args: vec![Operand::Value(v_base_len_arg)],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_base_len_arg),
                span: Span::dummy(),
            },
            Instruction::Eq {
                dst: Operand::Value(v_base_len_ok),
                lhs: Operand::Value(v_base_len),
                rhs: Operand::Const(ConstValue::Int(1)),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: None,
                func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                args: vec![
                    Operand::Value(v_base_len_ok),
                    Operand::Const(ConstValue::String("base len unchanged".to_string())),
                ],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Load {
                dst: Operand::Value(v_base_get_arg),
                src: Operand::Local(0),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: Some(Operand::Value(v_base_elem)),
                func: Operand::Const(ConstValue::String("std.list.get".to_string())),
                args: vec![
                    Operand::Value(v_base_get_arg),
                    Operand::Const(ConstValue::Int(0)),
                ],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_base_get_arg),
                span: Span::dummy(),
            },
            Instruction::Eq {
                dst: Operand::Value(v_base_elem_ok),
                lhs: Operand::Value(v_base_elem),
                rhs: Operand::Const(ConstValue::String("ab".to_string())),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: None,
                func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                args: vec![
                    Operand::Value(v_base_elem_ok),
                    Operand::Const(ConstValue::String("base elem 0 unchanged".to_string())),
                ],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_base_elem),
                span: Span::dummy(),
            },
            // 验证 appended == ["ab", "cd"]
            Instruction::Load {
                dst: Operand::Value(v_app_len_arg),
                src: Operand::Local(1),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: Some(Operand::Value(v_app_len)),
                func: Operand::Const(ConstValue::String("std.list.len".to_string())),
                args: vec![Operand::Value(v_app_len_arg)],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_app_len_arg),
                span: Span::dummy(),
            },
            Instruction::Eq {
                dst: Operand::Value(v_app_len_ok),
                lhs: Operand::Value(v_app_len),
                rhs: Operand::Const(ConstValue::Int(2)),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: None,
                func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                args: vec![
                    Operand::Value(v_app_len_ok),
                    Operand::Const(ConstValue::String("appended len".to_string())),
                ],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Load {
                dst: Operand::Value(v_app_get_arg),
                src: Operand::Local(1),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: Some(Operand::Value(v_app_elem)),
                func: Operand::Const(ConstValue::String("std.list.get".to_string())),
                args: vec![
                    Operand::Value(v_app_get_arg),
                    Operand::Const(ConstValue::Int(1)),
                ],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_app_get_arg),
                span: Span::dummy(),
            },
            Instruction::Eq {
                dst: Operand::Value(v_app_elem_ok),
                lhs: Operand::Value(v_app_elem),
                rhs: Operand::Const(ConstValue::String("cd".to_string())),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: None,
                func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                args: vec![
                    Operand::Value(v_app_elem_ok),
                    Operand::Const(ConstValue::String("appended elem 1".to_string())),
                ],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_app_elem),
                span: Span::dummy(),
            },
            // 验证 updated == ["xy"]
            Instruction::Load {
                dst: Operand::Value(v_upd_get_arg),
                src: Operand::Local(2),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: Some(Operand::Value(v_upd_elem)),
                func: Operand::Const(ConstValue::String("std.list.get".to_string())),
                args: vec![
                    Operand::Value(v_upd_get_arg),
                    Operand::Const(ConstValue::Int(0)),
                ],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_upd_get_arg),
                span: Span::dummy(),
            },
            Instruction::Eq {
                dst: Operand::Value(v_upd_elem_ok),
                lhs: Operand::Value(v_upd_elem),
                rhs: Operand::Const(ConstValue::String("xy".to_string())),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: None,
                func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                args: vec![
                    Operand::Value(v_upd_elem_ok),
                    Operand::Const(ConstValue::String("updated elem 0".to_string())),
                ],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_upd_elem),
                span: Span::dummy(),
            },
            // 验证 popped == []
            Instruction::Load {
                dst: Operand::Value(v_pop_len_arg),
                src: Operand::Local(3),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: Some(Operand::Value(v_pop_len)),
                func: Operand::Const(ConstValue::String("std.list.len".to_string())),
                args: vec![Operand::Value(v_pop_len_arg)],
                def: None,
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Value(v_pop_len_arg),
                span: Span::dummy(),
            },
            Instruction::Eq {
                dst: Operand::Value(v_pop_len_ok),
                lhs: Operand::Value(v_pop_len),
                rhs: Operand::Const(ConstValue::Int(0)),
                span: Span::dummy(),
            },
            Instruction::Call {
                dst: None,
                func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
                args: vec![
                    Operand::Value(v_pop_len_ok),
                    Operand::Const(ConstValue::String("popped len".to_string())),
                ],
                def: None,
                span: Span::dummy(),
            },
            // 释放全部 4 个 Vec 槽
            Instruction::Drop {
                src: Operand::Local(3),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Local(2),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Local(1),
                span: Span::dummy(),
            },
            Instruction::Drop {
                src: Operand::Local(0),
                span: Span::dummy(),
            },
            Instruction::Ret {
                value: None,
                span: Span::dummy(),
            },
        ];

        let mut module = ModuleIR::default();
        module.functions.push(FunctionIR {
            name: "main".to_string(),
            def: None,
            params: vec![],
            return_type: MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: instrs,
                    successors: vec![],
                }],
                entry: 0,
                locals: vec![
                    LocalSlot::temp(vec_str()),
                    LocalSlot::temp(vec_str()),
                    LocalSlot::temp(vec_str()),
                    LocalSlot::temp(vec_str()),
                ],
                values,
                value_slots: vec![],
            },
        });
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("main".to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });

        // Act / Assert
        for optimize in [false, true] {
            let (_dir, executable) =
                build_synthetic(&module, "fbip_list_shared_preserve", optimize);
            let output = run_native_with_rc_trace(&executable);
            assert!(
                output.status.success(),
                "shared Vec CoW preserve fixture failed (O{}): {}",
                u8::from(optimize),
                String::from_utf8_lossy(&output.stderr)
            );
            let trace = parse_rc_trace(&output.stderr);
            assert!(
                trace.alloc >= 7,
                "expected base + 3 CoW Vec copies + 3 dynamic strings (alloc >= 7), got alloc={} free={} live={} (O{})",
                trace.alloc,
                trace.free,
                trace.live,
                u8::from(optimize)
            );
            assert_eq!(
                trace.alloc,
                trace.free,
                "all dynamic strings and CoW Vec copies must balance (O{}): alloc={} free={} live={}",
                u8::from(optimize),
                trace.alloc,
                trace.free,
                trace.live
            );
            assert_eq!(
                trace.live,
                0,
                "zero heap objects may remain live after shared CoW preserve test (O{}): alloc={} free={} live={}",
                u8::from(optimize),
                trace.alloc,
                trace.free,
                trace.live
            );
        }
    }

    #[test]
    fn test_native_tuple_load_field_string_survives_tuple_drop_and_return() {
        // Arrange: 合成 IR 复现 Tuple LoadField 读取动态 String 字段后立即 Drop 原 Tuple
        // 再经 Ret 返回该 String 的路径——LoadField 必须为非借用 String 字段获取独立引用，
        // 避免 Drop(Tuple) 提前释放并毒化字符串（UAF），且调用方释放后 alloc == free == 1、live == 0。
        use yaoxiang::frontend::core::sema::MonoType;
        use yaoxiang::middle::ir::ir::{ValueId, ValueInfo};

        let string_ty = || MonoType::Generic {
            name: yaoxiang::frontend::core::types::identity::Nominal::flat("String")
                .expect("String is a valid bare type name"),
            args: Vec::new(),
        };
        let tuple_ty = || MonoType::make_tuple(vec![string_ty(), MonoType::Int(64)]);

        let extract_fn = FunctionIR {
            name: "extract_str".to_string(),
            def: None,
            params: vec![],
            return_type: string_ty(),
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Add {
                            dst: Operand::Value(ValueId(0)),
                            lhs: Operand::Const(ConstValue::String("hel".to_string())),
                            rhs: Operand::Const(ConstValue::String("lo".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::NewTuple {
                            dst: Operand::Value(ValueId(1)),
                            items: vec![
                                Operand::Value(ValueId(0)),
                                Operand::Const(ConstValue::Int(42)),
                            ],
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(ValueId(0)),
                            span: Span::dummy(),
                        },
                        Instruction::LoadField {
                            dst: Operand::Value(ValueId(2)),
                            src: Operand::Value(ValueId(1)),
                            field: 0,
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(ValueId(1)),
                            span: Span::dummy(),
                        },
                        Instruction::Ret {
                            value: Some(Operand::Value(ValueId(2))),
                            span: Span::dummy(),
                        },
                    ],
                    successors: vec![],
                }],
                entry: 0,
                locals: vec![],
                values: vec![
                    ValueInfo {
                        ty: string_ty(),
                        debug_name: None,
                        defining_block: 0,
                    },
                    ValueInfo {
                        ty: tuple_ty(),
                        debug_name: None,
                        defining_block: 0,
                    },
                    ValueInfo {
                        ty: string_ty(),
                        debug_name: None,
                        defining_block: 0,
                    },
                ],
                value_slots: vec![],
            },
        };

        let main_fn = FunctionIR {
            name: "main".to_string(),
            def: None,
            params: vec![],
            return_type: MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![
                        Instruction::Call {
                            dst: Some(Operand::Value(ValueId(0))),
                            func: Operand::Const(ConstValue::String("extract_str".to_string())),
                            args: vec![],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Eq {
                            dst: Operand::Value(ValueId(1)),
                            lhs: Operand::Value(ValueId(0)),
                            rhs: Operand::Const(ConstValue::String("hello".to_string())),
                            span: Span::dummy(),
                        },
                        Instruction::Call {
                            dst: None,
                            func: Operand::Const(ConstValue::String(
                                "std.assert.assert".to_string(),
                            )),
                            args: vec![
                                Operand::Value(ValueId(1)),
                                Operand::Const(ConstValue::String(
                                    "extracted string survives tuple drop".to_string(),
                                )),
                            ],
                            def: None,
                            span: Span::dummy(),
                        },
                        Instruction::Drop {
                            src: Operand::Value(ValueId(0)),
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
                    ValueInfo {
                        ty: string_ty(),
                        debug_name: None,
                        defining_block: 0,
                    },
                    ValueInfo {
                        ty: MonoType::Bool,
                        debug_name: None,
                        defining_block: 0,
                    },
                ],
                value_slots: vec![],
            },
        };

        let mut module = ModuleIR::default();
        module.functions.push(extract_fn);
        module.functions.push(main_fn);
        module.init.push(Instruction::Call {
            dst: None,
            func: Operand::Const(ConstValue::String("main".to_string())),
            args: vec![],
            def: None,
            span: Span::dummy(),
        });

        // Act / Assert
        for optimize in [false, true] {
            let (_dir, executable) =
                build_synthetic(&module, "tuple_load_field_string_survives_drop", optimize);
            let output = run_native_with_rc_trace(&executable);
            assert!(
                output.status.success(),
                "Tuple LoadField String after Drop(Tuple) failed (O{}): {}",
                u8::from(optimize),
                String::from_utf8_lossy(&output.stderr)
            );
            let trace = parse_rc_trace(&output.stderr);
            assert_eq!(
                (trace.alloc, trace.free, trace.live),
                (1, 1, 0),
                "dynamic string extracted via LoadField must be allocated and freed exactly once (O{})",
                u8::from(optimize)
            );
        }
    }

    #[test]
    fn test_native_pgo_refined_division_and_loop_vec_sum_match_vm() {
        // Arrange: 覆盖 Phase 3 Slice 3.2 端到端 PGO 路径——精化正整数除数（免除零/溢出检查）、
        // 常量上界归纳循环（免递增溢出检查）与 `while i < xs.length` 遍历（免 Vec 越界检查），
        // O0/O2 输出必须与 VM 逐字等价且零堆泄漏。
        let source = concat!(
            "use std.assert\n",
            "use std.list\n",
            "Positive: (x: Int) -> Type = { x > 0 }\n",
            "div_pos: (a: Int, d: Positive(d)) -> Int = (a, d) => a / d\n",
            "sum_loop: (xs: Vec(Int)) -> Int = (xs) => {\n",
            "    mut i = 0\n",
            "    mut acc = 0\n",
            "    while i < xs.length {\n",
            "        acc = acc + xs[i]\n",
            "        i = i + 1\n",
            "    }\n",
            "    return acc\n",
            "}\n",
            "main: () -> Void = {\n",
            "    xs = [10, 20, 30, 40]\n",
            "    total = sum_loop(xs)\n",
            "    assert.assert(total == 100, \"loop sum\")\n",
            "    assert.assert(div_pos(total, 4) == 25, \"refined positive div\")\n",
            "    mut k = 0\n",
            "    mut s = 0\n",
            "    while k < 100 {\n",
            "        s = s + (k * 2 + 1)\n",
            "        k = k + 1\n",
            "    }\n",
            "    assert.assert(s == 10000, \"bounded loop arith\")\n",
            "}\n",
            "main()\n",
        );

        // Act / Assert
        assert_native_matches_vm(source, "pgo_refined_and_loop");
        assert_native_rc_balanced(source, "pgo_refined_and_loop_rc");
    }

    #[test]
    fn test_native_pgo_renamed_cross_param_and_nested_loop_still_trap() {
        // Arrange: 端到端验证 B2 与 B3 负向场景在 O0/O2 下均与 VM 一致触发 trap（绝不误消检查）。
        let cross_param_source = concat!(
            "Positive: (x: Int) -> Type = { x > 0 }\n",
            "f: (a: Int, b: Positive(a)) -> Int = (x, a) => x / a\n",
            "main: () -> Int = {\n",
            "    return f(1, 0)\n",
            "}\n",
            "main()\n",
        );
        let nested_overflow_source = concat!(
            "main: () -> Int = {\n",
            "    mut i = 0\n",
            "    while i < 1 {\n",
            "        mut j = 0\n",
            "        while j < 2 {\n",
            "            i = i + 1\n",
            "            j = j + 1\n",
            "        }\n",
            "    }\n",
            "    return i + 9223372036854775806\n",
            "}\n",
            "main()\n",
        );

        // Act & Assert: 精确断言正常退出码 1 与预期运行时诊断码（排除 SIGFPE 等异常信号终止误判）
        for (stem, source, expected_code, expected_msg) in [
            (
                "pgo_cross_param_trap",
                cross_param_source,
                "E6001",
                "division by zero",
            ),
            (
                "pgo_nested_loop_overflow",
                nested_overflow_source,
                "E6007",
                "overflow",
            ),
        ] {
            let (_vm_dir, vm_src, _) = build(source, &format!("{stem}_vm"), false);
            let vm = Command::new(test_yx_bin())
                .arg("run")
                .arg(&vm_src)
                .output()
                .expect("run VM trap fixture");
            let vm_stderr = String::from_utf8_lossy(&vm.stderr);
            assert!(!vm.status.success(), "VM must trap on {stem}, got success");
            assert!(
                vm_stderr.contains(expected_code)
                    || vm_stderr.to_lowercase().contains(expected_msg),
                "VM stderr for {stem} must report {expected_code}/{expected_msg}, got: {vm_stderr}"
            );
            for optimize in [false, true] {
                let (_dir, _src, exe) = build(source, stem, optimize);
                let native = run_native(&exe);
                let native_stderr = String::from_utf8_lossy(&native.stderr);
                assert_eq!(
                    native.status.code(),
                    Some(1),
                    "native AOT must exit cleanly via runtime trap (code=1, not signal) on {stem} (optimize={optimize}), stderr={native_stderr}"
                );
                assert!(
                    native_stderr.contains(expected_code)
                        && native_stderr.to_lowercase().contains(expected_msg),
                    "native AOT stderr for {stem} (optimize={optimize}) must report {expected_code} + {expected_msg}, got: {native_stderr}"
                );
            }
        }
    }

    // Unix 静态库 FFI 端到端：直接调用 cc/ar 并嵌入宿主绝对路径；Windows
    // 的静态库链接切片不在 Windows AOT 测试作业的支持范围。
    #[test]
    #[cfg(not(windows))]
    fn test_native_extern_c_non_optional_null_returns_fail() {
        // Arrange: RFC-026 §4.5——非可选不透明句柄与 String 收到 C NULL 时都必须失败。
        let dir = TempDir::new().expect("create null opaque return tempdir");
        let c_path = dir.path().join("null_handle.c");
        let obj_path = dir.path().join("null_handle.o");
        let archive_path = dir.path().join("libnull_handle.a");
        std::fs::write(
            &c_path,
            concat!(
                "#include <stddef.h>\n",
                "typedef struct null_handle null_handle;\n",
                "null_handle *always_null(void) { return NULL; }\n",
                "const char *always_null_c_string(void) { return NULL; }\n",
                "const char *empty_c_string(void) { return \"\"; }\n",
            ),
        )
        .expect("write null_handle.c");
        let cc = std::env::var_os("YAOXIANG_CC").unwrap_or_else(|| std::ffi::OsString::from("cc"));
        let cc_out = Command::new(&cc)
            .args(["-std=c11", "-O2", "-fPIC", "-c"])
            .arg(&c_path)
            .arg("-o")
            .arg(&obj_path)
            .output()
            .expect("compile null_handle.c");
        assert!(
            cc_out.status.success(),
            "compiling null_handle.c failed: {}",
            String::from_utf8_lossy(&cc_out.stderr)
        );
        let ar_out = Command::new("ar")
            .arg("rcs")
            .arg(&archive_path)
            .arg(&obj_path)
            .output()
            .expect("archive libnull_handle.a");
        assert!(
            ar_out.status.success(),
            "archiving libnull_handle.a failed: {}",
            String::from_utf8_lossy(&ar_out.stderr)
        );
        let source = dir.path().join("null_handle.yx");
        let source_text = format!(
            concat!(
                "null_lib = Native.c(\"{}\")\n",
                "NullHandle: Type = null_lib(\"null_handle\")\n",
                "always_null: () -> NullHandle = null_lib(\"always_null\")\n",
                "main: () -> Void = {{\n",
                "    always_null()\n",
                "}}\n",
                "main()\n",
            ),
            archive_path.display()
        );
        std::fs::write(&source, &source_text).expect("write null_handle.yx");

        // Act / Assert: O0/O2 均正常 exit 1，不把 NULL 当成功句柄继续执行。
        for optimize in [false, true] {
            let executable = dir
                .path()
                .join(if optimize { "null_o2" } else { "null_o0" });
            build_native_with_options(&source, &executable, false, optimize).unwrap_or_else(|e| {
                panic!("build null opaque return (optimize={optimize}): {e:#}")
            });
            let native = run_native(&executable);
            let stderr = String::from_utf8_lossy(&native.stderr);
            assert_eq!(
                native.status.code(),
                Some(1),
                "NULL opaque return must fail cleanly (optimize={optimize}): {stderr}"
            );
            assert_diagnostic(&native.stderr, "E6005", &source, 5);
            assert!(
                stderr.contains("always_null") && stderr.contains("returned null"),
                "NULL diagnostic must name the symbol and cause (optimize={optimize}): {stderr}"
            );
        }

        let empty_source = dir.path().join("empty_c_string.yx");
        let empty_source_text = format!(
            concat!(
                "use std.assert\n",
                "null_lib = Native.c(\"{}\")\n",
                "empty_c_string: () -> String = null_lib(\"empty_c_string\")\n",
                "main: () -> Void = {{\n",
                "    assert.assert(empty_c_string() == \"\", \"empty C string\")\n",
                "}}\n",
                "main()\n",
            ),
            archive_path.display()
        );
        std::fs::write(&empty_source, &empty_source_text).expect("write empty_c_string.yx");
        let null_source = dir.path().join("null_c_string.yx");
        let null_source_text = format!(
            concat!(
                "null_lib = Native.c(\"{}\")\n",
                "always_null_c_string: () -> String = null_lib(\"always_null_c_string\")\n",
                "main: () -> Void = {{\n",
                "    always_null_c_string()\n",
                "}}\n",
                "main()\n",
            ),
            archive_path.display()
        );
        std::fs::write(&null_source, &null_source_text).expect("write null_c_string.yx");

        // Act / Assert: 空串是正常非 NULL 对照；真正的 NULL 在 O0/O2 下都明确 exit 1。
        for optimize in [false, true] {
            let empty_exe = dir
                .path()
                .join(if optimize { "empty_o2" } else { "empty_o0" });
            build_native_with_options(&empty_source, &empty_exe, false, optimize)
                .unwrap_or_else(|e| panic!("build empty C string (optimize={optimize}): {e:#}"));
            let empty = run_native_with_rc_trace(&empty_exe);
            assert!(
                empty.status.success(),
                "empty C string must remain valid (optimize={optimize}): {}",
                String::from_utf8_lossy(&empty.stderr)
            );
            let empty_trace = parse_rc_trace(&empty.stderr);
            assert_eq!(
                (empty_trace.alloc, empty_trace.free, empty_trace.live),
                (1, 1, 0),
                "empty C string copy must be released (optimize={optimize})"
            );

            let null_exe = dir.path().join(if optimize {
                "null_str_o2"
            } else {
                "null_str_o0"
            });
            build_native_with_options(&null_source, &null_exe, false, optimize)
                .unwrap_or_else(|e| panic!("build NULL C string (optimize={optimize}): {e:#}"));
            let null = run_native(&null_exe);
            let stderr = String::from_utf8_lossy(&null.stderr);
            assert_eq!(
                null.status.code(),
                Some(1),
                "NULL C string must fail cleanly (optimize={optimize}): {stderr}"
            );
            assert!(
                stderr.contains("FFI C string return is NULL for a non-nullable String"),
                "NULL C string diagnostic must be explicit (optimize={optimize}): {stderr}"
            );
        }
    }

    // Unix 静态库 FFI 端到端：直接调用 cc/ar 并嵌入宿主绝对路径；Windows
    // 的静态库链接切片不在 Windows AOT 测试作业的支持范围。
    #[test]
    #[cfg(not(windows))]
    fn test_native_static_c_archive_with_yx_bindgen_end_to_end() {
        // Arrange: Phase 4 端到端闭环——
        // 1) 编译真实 C 源码为静态库 `libdemo.a`（含不透明句柄、透明纯标量结构体、String 隔离编组、浮点与 32/64 位整数）；
        // 2) 调用 `yx-bindgen` 从 `demo.h` 机械生成 `.yx` 绑定；
        // 3) YaoXiang 原生 AOT (O0/O2) 直接静态链接 `libdemo.a`，运行并验证结果精确且 YX_RC_TRACE 零堆泄漏。
        let dir = TempDir::new().expect("create static C FFI tempdir");
        let header_path = dir.path().join("demo.h");
        let c_path = dir.path().join("demo.c");
        let obj_path = dir.path().join("demo.o");
        let archive_path = dir.path().join("libdemo.a");
        let bindings_path = dir.path().join("demo_bindings.yx");

        let header_src = concat!(
            "#pragma once\n",
            "#include <stdint.h>\n",
            "typedef struct demo_counter demo_counter;\n",
            "typedef struct demo_point {\n",
            "    int64_t x;\n",
            "    int64_t y;\n",
            "} demo_point;\n",
            "demo_counter *demo_counter_new(int64_t init);\n",
            "int64_t demo_counter_add(demo_counter *c, int64_t delta);\n",
            "void demo_counter_free(demo_counter *c);\n",
            "demo_point demo_point_make(int64_t x, int64_t y);\n",
            "int64_t demo_point_manhattan(demo_point p);\n",
            "int32_t demo_str_bytes(const char *s);\n",
            "const char *demo_static_greeting(const char *name);\n",
            "const char *demo_identity(const char *s);\n",
            "const char *demo_tail(const char *s);\n",
            "int8_t demo_neg_i8(void);\n",
            "int64_t demo_widen_i8(int8_t a);\n",
            "int16_t demo_neg_i16(void);\n",
            "int64_t demo_widen_i16(int16_t a);\n",
            "double demo_hypot_sq(double a, double b);\n",
        );
        let c_src = concat!(
            "#include <stdlib.h>\n",
            "#include <string.h>\n",
            "#include \"demo.h\"\n",
            "struct demo_counter { int64_t value; };\n",
            "demo_counter *demo_counter_new(int64_t init) {\n",
            "    demo_counter *c = (demo_counter *)malloc(sizeof(demo_counter));\n",
            "    if (c != NULL) c->value = init;\n",
            "    return c;\n",
            "}\n",
            "int64_t demo_counter_add(demo_counter *c, int64_t delta) {\n",
            "    c->value += delta;\n",
            "    return c->value;\n",
            "}\n",
            "void demo_counter_free(demo_counter *c) { free(c); }\n",
            "demo_point demo_point_make(int64_t x, int64_t y) {\n",
            "    demo_point p = { x, y };\n",
            "    return p;\n",
            "}\n",
            "int64_t demo_point_manhattan(demo_point p) {\n",
            "    int64_t ax = p.x < 0 ? -p.x : p.x;\n",
            "    int64_t ay = p.y < 0 ? -p.y : p.y;\n",
            "    return ax + ay;\n",
            "}\n",
            "int32_t demo_str_bytes(const char *s) { return (int32_t)strlen(s); }\n",
            "const char *demo_static_greeting(const char *name) {\n",
            "    return strcmp(name, \"YaoXiang\") == 0 ? \"hello_yx\" : \"other\";\n",
            "}\n",
            "const char *demo_identity(const char *s) { return s; }\n",
            "const char *demo_tail(const char *s) { return s[0] != '\\0' ? s + 1 : s; }\n",
            "int8_t demo_neg_i8(void) { return (int8_t)-1; }\n",
            "int64_t demo_widen_i8(int8_t a) { return (int64_t)a; }\n",
            "int16_t demo_neg_i16(void) { return (int16_t)-321; }\n",
            "int64_t demo_widen_i16(int16_t a) { return (int64_t)a; }\n",
            "double demo_hypot_sq(double a, double b) { return a * a + b * b; }\n",
        );
        std::fs::write(&header_path, header_src).expect("write demo.h");
        std::fs::write(&c_path, c_src).expect("write demo.c");

        let cc = std::env::var_os("YAOXIANG_CC").unwrap_or_else(|| std::ffi::OsString::from("cc"));
        let cc_out = Command::new(&cc)
            .args(["-std=c11", "-O2", "-fPIC", "-c"])
            .arg(&c_path)
            .arg("-o")
            .arg(&obj_path)
            .output()
            .expect("compile demo.c");
        assert!(
            cc_out.status.success(),
            "compiling demo.c failed: {}",
            String::from_utf8_lossy(&cc_out.stderr)
        );
        let ar_out = Command::new("ar")
            .arg("rcs")
            .arg(&archive_path)
            .arg(&obj_path)
            .output()
            .expect("archive libdemo.a");
        assert!(
            ar_out.status.success(),
            "archiving libdemo.a failed: {}",
            String::from_utf8_lossy(&ar_out.stderr)
        );

        let bindgen_cfg = yaoxiang::bindgen::BindgenConfig {
            header: header_path.clone(),
            lib: archive_path.display().to_string(),
            output: Some(bindings_path.clone()),
            target: yaoxiang::bindgen::TargetAbi::host(),
            lib_var: Some("demo".to_string()),
            preprocess: false,
            include_dirs: vec![],
        };
        let generated = yaoxiang::bindgen::generate_bindings(&bindgen_cfg)
            .expect("yx-bindgen must generate bindings for demo.h");
        assert_eq!(generated.opaque_count, 1, "expected 1 opaque handle");
        assert_eq!(generated.struct_count, 1, "expected 1 transparent struct");
        assert_eq!(generated.function_count, 14, "expected 14 C functions");

        let main_yx = dir.path().join("main.yx");
        let full_source = format!(
            concat!(
                "use std.assert\n",
                "use std.io\n",
                "{}\n",
                "main: () -> Void = {{\n",
                "    c = demo_counter_new(10)\n",
                "    v1 = demo_counter_add(c, 32)\n",
                "    assert.assert(v1 == 42, \"opaque handle counter add\")\n",
                "    demo_counter_free(c)\n",
                "    p = demo_point_make(-12, 30)\n",
                "    assert.assert(p.x == -12, \"transparent struct field x\")\n",
                "    assert.assert(p.y == 30, \"transparent struct field y\")\n",
                "    m = demo_point_manhattan(p)\n",
                "    assert.assert(m == 42, \"transparent struct pass to C\")\n",
                "    n = demo_str_bytes(\"hello\")\n",
                "    n_empty = demo_str_bytes(\"\")\n",
                "    assert.assert(n != n_empty, \"i32 C call non-empty vs empty\")\n",
                "    assert.assert(n == demo_str_bytes(\"world\"), \"i32 C call equal length\")\n",
                "    g = demo_static_greeting(\"YaoXiang\")\n",
                "    assert.assert(g == \"hello_yx\", \"cstr return copy\")\n",
                "    demo_static_greeting(\"discarded\")\n",
                "    echoed = demo_identity(\"echo_me\")\n",
                "    assert.assert(echoed == \"echo_me\", \"cstr returning input ptr must not UAF\")\n",
                "    tailed = demo_tail(\"abc\")\n",
                "    assert.assert(tailed == \"bc\", \"cstr returning offset into input ptr must not UAF\")\n",
                "    w8 = demo_widen_i8(demo_neg_i8())\n",
                "    assert.assert(w8 == -1, \"signed int8_t -1 must sign-extend across C ABI\")\n",
                "    w16 = demo_widen_i16(demo_neg_i16())\n",
                "    assert.assert(w16 == -321, \"signed int16_t -321 must sign-extend across C ABI\")\n",
                "    h2 = demo_hypot_sq(3.0, 4.0)\n",
                "    assert.assert(h2 == 25.0, \"f64 C call\")\n",
                "    io.println(g)\n",
                "}}\n",
                "main()\n",
            ),
            generated.code
        );
        std::fs::write(&main_yx, &full_source).expect("write main.yx");

        // Act & Assert: O0 与 O2 静态链接运行且 RC 零泄漏
        for optimize in [false, true] {
            let exe = dir
                .path()
                .join(if optimize { "demo_o2" } else { "demo_o0" });
            build_native_with_options(&main_yx, &exe, false, optimize).unwrap_or_else(|e| {
                panic!("native static C build failed (optimize={optimize}): {e:#}\nsource:\n{full_source}")
            });
            let out = Command::new(&exe)
                .env("YX_RC_TRACE", "1")
                .output()
                .expect("run static C FFI executable");
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                out.status.success(),
                "static C FFI binary failed (optimize={optimize}): stderr={stderr}"
            );
            assert_eq!(
                stdout.trim(),
                "hello_yx",
                "unexpected stdout from static C FFI binary (optimize={optimize})"
            );
            let trace = parse_rc_trace(&out.stderr);
            assert_eq!(
                trace.alloc, trace.free,
                "static C FFI string marshalling must leak zero heap objects (optimize={optimize}): stderr={stderr}"
            );
            assert!(
                trace.alloc >= 1,
                "returned C string must be allocated into YaoXiang managed heap (optimize={optimize}): stderr={stderr}"
            );
        }
    }

    // Unix 静态库 FFI 端到端：直接调用 cc/ar 并嵌入宿主绝对路径；Windows
    // 的静态库链接切片不在 Windows AOT 测试作业的支持范围。
    #[test]
    #[cfg(not(windows))]
    fn test_native_static_rust_staticlib_end_to_end() {
        // Arrange: 用宿主 rustc 编译真实 Rust `staticlib` (`librust_math.a`)，
        // 通过 `Native.c(".../librust_math.a")` 零开销静态链接进 YaoXiang 原生可执行文件。
        let dir = TempDir::new().expect("create Rust staticlib tempdir");
        let rs_path = dir.path().join("rust_math.rs");
        let archive_path = dir.path().join("librust_math.a");
        let yx_path = dir.path().join("call_rust.yx");

        let rust_src = concat!(
            "#[no_mangle]\n",
            "pub extern \"C\" fn rust_fma_i64(a: i64, b: i64, c: i64) -> i64 {\n",
            "    a.wrapping_mul(b).wrapping_add(c)\n",
            "}\n",
            "#[no_mangle]\n",
            "pub extern \"C\" fn rust_scale_f64(x: f64, k: f64) -> f64 {\n",
            "    x * k + 1.5\n",
            "}\n",
        );
        std::fs::write(&rs_path, rust_src).expect("write rust_math.rs");

        let rustc = Command::new("rustc")
            .args(["--crate-type=staticlib", "--edition=2021", "-O"])
            .arg(&rs_path)
            .arg("-o")
            .arg(&archive_path)
            .output()
            .expect("invoke rustc to build staticlib");
        assert!(
            rustc.status.success(),
            "rustc staticlib failed: {}",
            String::from_utf8_lossy(&rustc.stderr)
        );

        let yx_src = format!(
            concat!(
                "use std.assert\n",
                "use std.io\n",
                "rlib = Native.c(\"{}\")\n",
                "rust_fma_i64: (a: Int64, b: Int64, c: Int64) -> Int64 = rlib(\"rust_fma_i64\")\n",
                "rust_scale_f64: (x: Float64, k: Float64) -> Float64 = rlib(\"rust_scale_f64\")\n",
                "main: () -> Void = {{\n",
                "    v = rust_fma_i64(6, 7, 100)\n",
                "    assert.assert(v == 142, \"Rust staticlib i64 FMA\")\n",
                "    f = rust_scale_f64(4.0, 2.5)\n",
                "    assert.assert(f == 11.5, \"Rust staticlib f64 scale\")\n",
                "    io.println(v)\n",
                "}}\n",
                "main()\n",
            ),
            archive_path.display()
        );
        std::fs::write(&yx_path, &yx_src).expect("write call_rust.yx");

        // Act & Assert
        for optimize in [false, true] {
            let exe = dir
                .path()
                .join(if optimize { "rust_o2" } else { "rust_o0" });
            build_native_with_options(&yx_path, &exe, false, optimize).unwrap_or_else(|e| {
                panic!("native build linking Rust staticlib failed (optimize={optimize}): {e:#}")
            });
            let out = run_native(&exe);
            assert!(
                out.status.success(),
                "Rust staticlib executable failed (optimize={optimize}): {}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&out.stdout).trim(),
                "142",
                "unexpected output from Rust staticlib binary (optimize={optimize})"
            );
        }
    }

    // ===================== C1 跨后端边界（VM 支持 / AOT 等价或带位置拒绝） =====================

    #[test]
    fn test_native_ordinary_direct_call_values_match_vm() {
        // Arrange：普通直接 Call 的标量返回值与 String 返回值都走普通 AOT 调用与作用域释放。
        let source = concat!(
            "use std.io\n",
            "add: (a: Int, b: Int) -> Int = (a, b) => a + b\n",
            "label: (total: Int) -> String = (total) => {\n",
            "    return \"sum=\" + \"ok\"\n",
            "}\n",
            "main: () -> Void = {\n",
            "    total = add(20, 22)\n",
            "    text = label(total)\n",
            "    io.println(total)\n",
            "    io.println(text)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let traces = native_owned_rc_traces(source, "ordinary_direct_call_values");

        // Assert
        for (index, (alloc, free, live)) in traces.into_iter().enumerate() {
            let optimize = ["O0", "O2"][index];
            assert!(
                alloc > 0,
                "ordinary direct call returning String must allocate a heap object ({optimize})"
            );
            assert_eq!(
                free, alloc,
                "owned String returned by ordinary direct call must be released exactly once ({optimize}): alloc={alloc} free={free} live={live}"
            );
            assert_eq!(
                live, 0,
                "ordinary direct call must not leave an owned String live after the program ends ({optimize})"
            );
        }
    }

    #[test]
    fn test_native_user_drop_temporary_matches_vm() {
        // Arrange：Box(5) 临时值作为普通构造 Call 的结果，在作用域出口执行用户 Drop 打印 5。
        let source = concat!(
            "use std.io\n",
            "Box: Type = {\n",
            "    value: Int,\n",
            "    Drop(Box),\n",
            "    drop = drop_box,\n",
            "}\n",
            "drop_box: (self: Box) -> Void = (self) => {\n",
            "    io.println(self.value)\n",
            "}\n",
            "main: () -> Void = {\n",
            "    Box(5)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(source, "user_drop_temporary", "5\n");

        // Assert
        assert!(
            failures.is_empty(),
            "user Drop temporary must print once in VM and match at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_user_drop_local_binding_matches_vm() {
        // Arrange：具名局部绑定在作用域出口由 typed Drop 原地消费，Print 5 后不再把 Void 写回槽。
        let source = concat!(
            "use std.io\n",
            "Box: Type = {\n",
            "    value: Int,\n",
            "    Drop(Box),\n",
            "    drop = drop_box,\n",
            "}\n",
            "drop_box: (self: Box) -> Void = (self) => {\n",
            "    io.println(self.value)\n",
            "}\n",
            "main: () -> Void = {\n",
            "    b = Box(5)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(source, "user_drop_local_binding", "5\n");

        // Assert
        assert!(
            failures.is_empty(),
            "user Drop local binding must print once in VM and match at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_trailing_return_matches_vm() {
        // Arrange：末尾显式 return 不得在死后继块生成未赋值 Ret Some(TypeRef("?"))。
        let source = concat!(
            "use std.io\n",
            "main: () -> Void = {\n",
            "    io.println(1)\n",
            "    return\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(source, "trailing_return", "1\n");

        // Assert
        assert!(
            failures.is_empty(),
            "explicit trailing return must keep VM equal O0/O2 output without a dead unknown Ret: {failures:?}"
        );
    }

    #[test]
    fn test_native_user_drop_trailing_return_matches_vm() {
        // Arrange：用户 Drop 临时值后接末尾显式 return；VM 与 AOT 都应在作用域出口打印 5。
        let source = concat!(
            "use std.io\n",
            "Box: Type = {\n",
            "    value: Int,\n",
            "    Drop(Box),\n",
            "    drop = drop_box,\n",
            "}\n",
            "drop_box: (self: Box) -> Void = (self) => {\n",
            "    io.println(self.value)\n",
            "}\n",
            "main: () -> Void = {\n",
            "    Box(5)\n",
            "    return\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures =
            native_stdout_matches_vm_failures(source, "user_drop_trailing_return", "5\n");

        // Assert
        assert!(
            failures.is_empty(),
            "user Drop followed by explicit trailing return must match VM at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_tail_returns_in_lambdas_match_vm() {
        // Arrange：lambda/函数绑定体中的末尾 return 各自走尾语句关闭路径，不得互相生成死 Ret。
        let source = concat!(
            "use std.io\n",
            "answer: () -> Int = () => {\n",
            "    return 42\n",
            "}\n",
            "show: (x: Int) -> Void = (x) => {\n",
            "    io.println(x)\n",
            "    return\n",
            "}\n",
            "main: () -> Void = {\n",
            "    show(answer())\n",
            "    return\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(source, "tail_returns_in_lambdas", "42\n");

        // Assert
        assert!(
            failures.is_empty(),
            "tail returns in non-void/void lambdas must preserve VM semantics at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_user_drop_owned_string_field_releases_once() {
        // Arrange：自定义 Drop 不读取 String 字段；字段仍须随类型析构恰好释放一次。
        let source = concat!(
            "use std.io\n",
            "Ticket: Type = {\n",
            "    label: String,\n",
            "    Drop(Ticket),\n",
            "    drop = drop_ticket,\n",
            "}\n",
            "drop_ticket: (self: Ticket) -> Void = (self) => {\n",
            "    io.println(\"ticket-dropped\")\n",
            "}\n",
            "main: () -> Void = {\n",
            "    t = Ticket(\"beta\")\n",
            "    io.println(\"before\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "user_drop_owned_string_field",
            "before\nticket-dropped\n",
        );
        let traces = native_owned_rc_traces(source, "user_drop_owned_string_field_rc");

        // Assert
        assert!(
            failures.is_empty(),
            "user Drop with an owned String field must match VM output at O0/O2: {failures:?}"
        );
        assert_eq!(
            traces,
            [(1, 1, 0), (1, 1, 0)],
            "owned String field must be released exactly once per O0/O2 exit (alloc,free,live): {traces:?}"
        );
    }

    #[test]
    fn test_native_user_drop_conditional_move_paths_match_vm() {
        // Arrange：条件 Move 路径由分支局部持有并提前 Drop；未 Move 路径由外层绑定在出口 Drop。
        let source = concat!(
            "use std.io\n",
            "Box: Type = {\n",
            "    value: Int,\n",
            "    Drop(Box),\n",
            "    drop = drop_box,\n",
            "}\n",
            "drop_box: (self: Box) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "run: (flag: Bool) -> Void = (flag) => {\n",
            "    b = Box(5)\n",
            "    if flag {\n",
            "        c = b\n",
            "        io.println(\"moved-branch\")\n",
            "    } else {\n",
            "        io.println(\"kept-branch\")\n",
            "    }\n",
            "    io.println(\"join\")\n",
            "}\n",
            "main: () -> Void = {\n",
            "    run(true)\n",
            "    io.println(\"---\")\n",
            "    run(false)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "user_drop_conditional_move_paths",
            "moved-branch\ndrop:\n5\njoin\n---\nkept-branch\njoin\ndrop:\n5\n",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "conditional Move and kept paths must execute user Drop once on the owning path at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_user_drop_loop_iterations_match_vm() {
        // Arrange：while 每轮在体块内创建并退出该块，用户 Drop 必须逐轮执行。
        let source = concat!(
            "use std.io\n",
            "Box: Type = {\n",
            "    value: Int,\n",
            "    Drop(Box),\n",
            "    drop = drop_box,\n",
            "}\n",
            "drop_box: (self: Box) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "main: () -> Void = {\n",
            "    mut i = 0\n",
            "    while i < 3 {\n",
            "        i = i + 1\n",
            "        b = Box(i)\n",
            "        io.println(\"body:\")\n",
            "        io.println(b.value)\n",
            "    }\n",
            "    io.println(\"end\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "user_drop_loop_iterations",
            "body:\n1\ndrop:\n1\nbody:\n2\ndrop:\n2\nbody:\n3\ndrop:\n3\nend\n",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "per-iteration user Drop must preserve VM order and count at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_user_drop_while_value_guard_matches_vm() {
        // Arrange：while 值绑定在每次覆写和出口都经 owning 标志守卫 Drop；零初值不得触发 Drop。
        let source = concat!(
            "use std.io\n",
            "Box: Type = {\n",
            "    value: Int,\n",
            "    Drop(Box),\n",
            "    drop = drop_box,\n",
            "}\n",
            "drop_box: (self: Box) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "main: () -> Void = {\n",
            "    mut i = 0\n",
            "    last = while i < 2 {\n",
            "        i = i + 1\n",
            "        Box(i)\n",
            "    }\n",
            "    io.println(\"after:\")\n",
            "    io.println(last.value)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "user_drop_while_value_guard",
            "drop:\n1\nafter:\n2\ndrop:\n2\n",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "guarded while-value Drop must skip the Void sentinel and match VM at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_user_drop_discarded_owned_string_temp_releases_once() {
        // Arrange：被丢弃的临时 Ticket 含 owned String 字段；用户 Drop 打印后仍须释放该字段句柄。
        let source = concat!(
            "use std.io\n",
            "Ticket: Type = {\n",
            "    label: String,\n",
            "    Drop(Ticket),\n",
            "    drop = drop_ticket,\n",
            "}\n",
            "drop_ticket: (self: Ticket) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.label)\n",
            "}\n",
            "main: () -> Void = {\n",
            "    Ticket(\"tmp\")\n",
            "    io.println(\"after\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "user_drop_discarded_owned_string_temp",
            "drop:\ntmp\nafter\n",
        );
        let traces = native_owned_rc_traces(source, "user_drop_discarded_owned_string_temp_rc");

        // Assert
        assert!(
            failures.is_empty(),
            "discarded user Drop temporary must match VM output at O0/O2: {failures:?}"
        );
        assert_eq!(
            traces,
            [(1, 1, 0), (1, 1, 0)],
            "discarded Ticket must release its owned String once per backend at O0/O2 (alloc,free,live): {traces:?}"
        );
    }

    #[test]
    fn test_native_user_drop_nested_custom_field_matches_vm() {
        // Arrange：不同形参名（原回归夹具）下 Outer 与 Inner 用户 Drop 都须各执行一次。
        let source = concat!(
            "use std.io\n",
            "Inner: Type = {\n",
            "    value: Int,\n",
            "    Drop(Inner),\n",
            "    drop = drop_inner,\n",
            "}\n",
            "Outer: Type = {\n",
            "    inner: Inner,\n",
            "    label: String,\n",
            "    Drop(Outer),\n",
            "    drop = drop_outer,\n",
            "}\n",
            "drop_inner: (inner_self: Inner) -> Void = (inner_self) => {\n",
            "    io.println(\"inner-drop:\")\n",
            "    io.println(inner_self.value)\n",
            "}\n",
            "drop_outer: (outer_self: Outer) -> Void = (outer_self) => {\n",
            "    io.println(\"outer-drop:\")\n",
            "    io.println(outer_self.label)\n",
            "}\n",
            "main: () -> Void = {\n",
            "    o = Outer(Inner(9), \"tag\")\n",
            "    io.println(\"main\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "user_drop_nested_custom_field",
            "main\nouter-drop:\ntag\ninner-drop:\n9\n",
        );
        let traces = native_owned_rc_traces(source, "user_drop_nested_custom_field_rc");

        // Assert
        assert!(
            failures.is_empty(),
            "distinct receiver names keep explicit then recursive field Drop at O0/O2: {failures:?}"
        );
        assert_eq!(
            traces,
            [(1, 1, 0), (1, 1, 0)],
            "distinct receiver names release owned String once per backend: {traces:?}"
        );
    }

    #[test]
    fn test_native_user_drop_nested_custom_field_same_named_receivers_matches_vm() {
        // Arrange：Outer 显式 Drop 打印 String 后，嵌套 Inner 的用户 Drop 仍须递归执行一次。
        let source = concat!(
            "use std.io\n",
            "Inner: Type = {\n",
            "    value: Int,\n",
            "    Drop(Inner),\n",
            "    drop = drop_inner,\n",
            "}\n",
            "Outer: Type = {\n",
            "    inner: Inner,\n",
            "    label: String,\n",
            "    Drop(Outer),\n",
            "    drop = drop_outer,\n",
            "}\n",
            "drop_inner: (self: Inner) -> Void = (self) => {\n",
            "    io.println(\"inner-drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "drop_outer: (self: Outer) -> Void = (self) => {\n",
            "    io.println(\"outer-drop:\")\n",
            "    io.println(self.label)\n",
            "}\n",
            "main: () -> Void = {\n",
            "    o = Outer(Inner(9), \"tag\")\n",
            "    io.println(\"main\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "user_drop_nested_custom_field",
            "main\nouter-drop:\ntag\ninner-drop:\n9\n",
        );
        let traces = native_owned_rc_traces(source, "user_drop_nested_custom_field_rc");

        // Assert
        assert!(
            failures.is_empty(),
            "explicit user Drop must run before recursively dropping its owned Inner field at O0/O2: {failures:?}"
        );
        assert_eq!(
            traces,
            [(1, 1, 0), (1, 1, 0)],
            "nested resource-field user Drop must release the owned String once per backend (alloc,free,live): {traces:?}"
        );
    }

    #[test]
    fn test_native_generic_record_wrap_linear_handle_drops_once_matches_vm() {
        // Arrange：泛型 wrap<T>(x)->Box(T) 经一字段构造器返回；T=LinearHandle，holder 退出须递归执行用户 Drop 一次。
        let source = concat!(
            "use std.io\n",
            "LinearHandle: Type = {\n",
            "    value: Int,\n",
            "    Drop(LinearHandle),\n",
            "    drop = drop_handle,\n",
            "}\n",
            "drop_handle: (self: LinearHandle) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "Box: (T: Type) -> Type = {\n",
            "    value: T,\n",
            "}\n",
            "wrap: (T: Type) -> (x: T) -> Box(T) = (x) => Box(T)(x)\n",
            "main: () -> Void = {\n",
            "    handle = LinearHandle(7)\n",
            "    box = wrap(handle)\n",
            "    io.println(\"main\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "generic_record_wrap_linear_handle",
            "main\ndrop:\n7\n",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "generic record wrap with LinearHandle must Drop its field once in VM/O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_generic_record_wrap_owned_string_releases_once() {
        // Arrange：泛型 wrap<T>(x)->Box(T) 返回记录的 T=owned String；holder 退出须恰好释放该堆字段一次。
        let source = concat!(
            "use std.io\n",
            "Box: (T: Type) -> Type = {\n",
            "    value: T,\n",
            "}\n",
            "wrap: (T: Type) -> (x: T) -> Box(T) = (x) => Box(T)(x)\n",
            "main: () -> Void = {\n",
            "    text = \"owned\"\n",
            "    box = wrap(text)\n",
            "    io.println(\"main\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        let traces = native_owned_rc_traces(source, "generic_record_wrap_owned_string");

        // Assert
        assert_eq!(
            traces,
            [(1, 1, 0), (1, 1, 0)],
            "owned String inside generic record must be released exactly once per O0/O2 backend (alloc,free,live): {traces:?}"
        );
    }

    #[test]
    fn test_native_record_local_field_linear_handle_drops_once_matches_vm() {
        // Arrange：普通 BoxLocal{handle: LinearHandle} 具名局部退出须递归执行字段用户 Drop 一次。
        let source = concat!(
            "use std.io\n",
            "LinearHandle: Type = {\n",
            "    value: Int,\n",
            "    Drop(LinearHandle),\n",
            "    drop = drop_handle,\n",
            "}\n",
            "drop_handle: (self: LinearHandle) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "BoxLocal: Type = {\n",
            "    handle: LinearHandle,\n",
            "}\n",
            "main: () -> Void = {\n",
            "    box = BoxLocal(LinearHandle(3))\n",
            "    io.println(\"main\")\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "record_local_field_linear_handle",
            "main\ndrop:\n3\n",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "ordinary record holder must Drop its LinearHandle field once in VM/O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_generic_record_projection_local_linear_handle_drops_once_matches_vm() {
        // Arrange：按值形参 Box(T) 的字段投影返回 T；local wrap→unwrap，LinearHandle 须恰 Drop 一次。
        let source = concat!(
            "use std.io\n",
            "LinearHandle: Type = {\n",
            "    value: Int,\n",
            "    Drop(LinearHandle),\n",
            "    drop = drop_handle,\n",
            "}\n",
            "drop_handle: (self: LinearHandle) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "Box: (T: Type) -> Type = {\n",
            "    value: T,\n",
            "}\n",
            "wrap: (T: Type) -> (x: T) -> Box(T) = (x) => Box(T)(x)\n",
            "unwrap: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.value }\n",
            "main: () -> Void = {\n",
            "    resource = LinearHandle(7)\n",
            "    box = wrap(resource)\n",
            "    extracted = unwrap(box)\n",
            "    io.println(extracted.value)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "generic_record_projection_local_linear_handle",
            "7\ndrop:\n7\n",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "local generic record field projection must match VM and Drop LinearHandle once at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_generic_record_projection_temporary_linear_handle_drops_once_matches_vm() {
        // Arrange：临时 wrap→unwrap 的字段投影返回 T；LinearHandle 只随返回值释放一次。
        let source = concat!(
            "use std.io\n",
            "LinearHandle: Type = {\n",
            "    value: Int,\n",
            "    Drop(LinearHandle),\n",
            "    drop = drop_handle,\n",
            "}\n",
            "drop_handle: (self: LinearHandle) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "Box: (T: Type) -> Type = {\n",
            "    value: T,\n",
            "}\n",
            "wrap: (T: Type) -> (x: T) -> Box(T) = (x) => Box(T)(x)\n",
            "unwrap: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.value }\n",
            "main: () -> Void = {\n",
            "    io.println(\"before\")\n",
            "    extracted = unwrap(wrap(LinearHandle(11)))\n",
            "    io.println(extracted.value)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "generic_record_projection_temporary_linear_handle",
            "before\n11\ndrop:\n11\n",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "temporary generic record field projection must match VM and Drop LinearHandle once at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_generic_record_projection_owned_string_releases_once() {
        // Arrange：generic wrap/unwrap 的 T=owned String 返回字段；O0/O2 RC 须 alloc=free=1、live=0。
        let source = concat!(
            "use std.io\n",
            "Box: (T: Type) -> Type = {\n",
            "    value: T,\n",
            "}\n",
            "wrap: (T: Type) -> (x: T) -> Box(T) = (x) => Box(T)(x)\n",
            "unwrap: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.value }\n",
            "main: () -> Void = {\n",
            "    text = \"owned-projection\"\n",
            "    box = wrap(text)\n",
            "    extracted = unwrap(box)\n",
            "    io.println(extracted)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "generic_record_projection_owned_string",
            "owned-projection\n",
        );
        let traces = native_owned_rc_traces(source, "generic_record_projection_owned_string_rc");

        // Assert
        assert!(
            failures.is_empty(),
            "generic record String projection must match VM output at O0/O2: {failures:?}"
        );
        assert_eq!(
            traces,
            [(1, 1, 0), (1, 1, 0)],
            "projected owned String must release exactly once per O0/O2 backend (alloc,free,live): {traces:?}"
        );
    }

    #[test]
    fn test_native_generic_multifield_projection_local_linear_handle_drops_once_matches_vm() {
        // Arrange：多字段 Box(Int,T) 的泛型投影；local wrap→unwrap_v 返回 T，LinearHandle 须恰 Drop 一次。
        let source = concat!(
            "use std.io\n",
            "LinearHandle: Type = {\n",
            "    value: Int,\n",
            "    Drop(LinearHandle),\n",
            "    drop = drop_handle,\n",
            "}\n",
            "drop_handle: (self: LinearHandle) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "Box: (T: Type) -> Type = {\n",
            "    x: Int,\n",
            "    v: T,\n",
            "}\n",
            "wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box(0, v)\n",
            "unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }\n",
            "main: () -> Void = {\n",
            "    resource = LinearHandle(21)\n",
            "    box = wrap(resource)\n",
            "    extracted = unwrap_v(box)\n",
            "    io.println(extracted.value)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "generic_multifield_projection_local_linear_handle",
            "21\ndrop:\n21\n",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "local multi-field generic projection must match VM and Drop LinearHandle once at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_generic_multifield_projection_temporary_linear_handle_drops_once_matches_vm() {
        // Arrange：多字段 Box(Int,T) 的临时 wrap→unwrap_v 投影返回 T；LinearHandle 只随返回值释放一次。
        let source = concat!(
            "use std.io\n",
            "LinearHandle: Type = {\n",
            "    value: Int,\n",
            "    Drop(LinearHandle),\n",
            "    drop = drop_handle,\n",
            "}\n",
            "drop_handle: (self: LinearHandle) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "Box: (T: Type) -> Type = {\n",
            "    x: Int,\n",
            "    v: T,\n",
            "}\n",
            "wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box(0, v)\n",
            "unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }\n",
            "main: () -> Void = {\n",
            "    io.println(\"before\")\n",
            "    extracted = unwrap_v(wrap(LinearHandle(23)))\n",
            "    io.println(extracted.value)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "generic_multifield_projection_temporary_linear_handle",
            "before\n23\ndrop:\n23\n",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "temporary multi-field generic projection must match VM and Drop LinearHandle once at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_generic_multifield_projection_owned_string_releases_once() {
        // Arrange：多字段 Box(Int,T) 的 T=owned String 投影；O0/O2 RC 须 alloc=free=1、live=0。
        let source = concat!(
            "use std.io\n",
            "Box: (T: Type) -> Type = {\n",
            "    x: Int,\n",
            "    v: T,\n",
            "}\n",
            "wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box(0, v)\n",
            "unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }\n",
            "main: () -> Void = {\n",
            "    text = \"owned-multifield\"\n",
            "    box = wrap(text)\n",
            "    extracted = unwrap_v(box)\n",
            "    io.println(extracted)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "generic_multifield_projection_owned_string",
            "owned-multifield\n",
        );
        let traces =
            native_owned_rc_traces(source, "generic_multifield_projection_owned_string_rc");

        // Assert
        assert!(
            failures.is_empty(),
            "multi-field generic String projection must match VM output at O0/O2: {failures:?}"
        );
        assert_eq!(
            traces,
            [(1, 1, 0), (1, 1, 0)],
            "projected owned String from multi-field Box must release exactly once per O0/O2 backend: {traces:?}"
        );
    }

    #[test]
    fn test_native_generic_multifield_string_prefix_local_linear_handle_drops_once_matches_vm() {
        // Arrange：Box(prefix:String,v:T) 的局部投影；LinearHandle v 须 Drop 一次，String prefix 与它同生命周期。
        let source = concat!(
            "use std.io\n",
            "LinearHandle: Type = {\n",
            "    value: Int,\n",
            "    Drop(LinearHandle),\n",
            "    drop = drop_handle,\n",
            "}\n",
            "drop_handle: (self: LinearHandle) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "Box: (T: Type) -> Type = {\n",
            "    prefix: String,\n",
            "    v: T,\n",
            "}\n",
            "wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box(\"heap-prefix\", v)\n",
            "unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }\n",
            "main: () -> Void = {\n",
            "    resource = LinearHandle(31)\n",
            "    box = wrap(resource)\n",
            "    extracted = unwrap_v(box)\n",
            "    io.println(extracted.value)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "generic_multifield_string_prefix_local_linear_handle",
            "31\ndrop:\n31\n",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "local String-prefix generic projection must match VM and Drop LinearHandle once at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_generic_multifield_string_prefix_temporary_linear_handle_drops_once_matches_vm()
    {
        // Arrange：Box(prefix:String,v:T) 的临时 wrap→unwrap_v；LinearHandle v 只随返回值释放一次。
        let source = concat!(
            "use std.io\n",
            "LinearHandle: Type = {\n",
            "    value: Int,\n",
            "    Drop(LinearHandle),\n",
            "    drop = drop_handle,\n",
            "}\n",
            "drop_handle: (self: LinearHandle) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "Box: (T: Type) -> Type = {\n",
            "    prefix: String,\n",
            "    v: T,\n",
            "}\n",
            "wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box(\"heap-prefix\", v)\n",
            "unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }\n",
            "main: () -> Void = {\n",
            "    io.println(\"before\")\n",
            "    extracted = unwrap_v(wrap(LinearHandle(33)))\n",
            "    io.println(extracted.value)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "generic_multifield_string_prefix_temporary_linear_handle",
            "before\n33\ndrop:\n33\n",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "temporary String-prefix generic projection must match VM and Drop LinearHandle once at O0/O2: {failures:?}"
        );
    }

    #[test]
    fn test_native_generic_multifield_owned_string_prefix_local_linear_handle_releases_once() {
        // Arrange：wrap 在 Box(prefix:String,v:T) 的 prefix 位放入运行时拥有的 String（concat），投影 v 后 sibling prefix 须释放一次。
        let source = concat!(
            "use std.io\n",
            "LinearHandle: Type = {\n",
            "    value: Int,\n",
            "    Drop(LinearHandle),\n",
            "    drop = drop_handle,\n",
            "}\n",
            "drop_handle: (self: LinearHandle) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "Box: (T: Type) -> Type = {\n",
            "    prefix: String,\n",
            "    v: T,\n",
            "}\n",
            "wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box(\"heap-\" + \"prefix\", v)\n",
            "unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }\n",
            "main: () -> Void = {\n",
            "    resource = LinearHandle(35)\n",
            "    box = wrap(resource)\n",
            "    extracted = unwrap_v(box)\n",
            "    io.println(extracted.value)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "generic_multifield_owned_prefix_local_linear_handle",
            "35\ndrop:\n35\n",
        );
        let traces = native_owned_rc_traces(
            source,
            "generic_multifield_owned_prefix_local_linear_handle_rc",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "local owned String-prefix projection must match VM and Drop LinearHandle once at O0/O2: {failures:?}"
        );
        assert_eq!(
            traces,
            [(2, 2, 0), (2, 2, 0)],
            "owned String prefix sibling and Box must each be released once per O0/O2 backend (alloc=Box+String, free, live): {traces:?}"
        );
    }

    #[test]
    fn test_native_generic_multifield_owned_string_prefix_temporary_linear_handle_releases_once() {
        // Arrange：临时 wrap(LinearHandle)→Box(prefix:String,v:T)→unwrap_v；Box shell 与 owned prefix 各释放一次，v 随返回值释放一次。
        let source = concat!(
            "use std.io\n",
            "LinearHandle: Type = {\n",
            "    value: Int,\n",
            "    Drop(LinearHandle),\n",
            "    drop = drop_handle,\n",
            "}\n",
            "drop_handle: (self: LinearHandle) -> Void = (self) => {\n",
            "    io.println(\"drop:\")\n",
            "    io.println(self.value)\n",
            "}\n",
            "Box: (T: Type) -> Type = {\n",
            "    prefix: String,\n",
            "    v: T,\n",
            "}\n",
            "wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box(\"heap-\" + \"prefix\", v)\n",
            "unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }\n",
            "main: () -> Void = {\n",
            "    extracted = unwrap_v(wrap(LinearHandle(37)))\n",
            "    io.println(extracted.value)\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_stdout_matches_vm_failures(
            source,
            "generic_multifield_owned_prefix_temporary_linear_handle",
            "37\ndrop:\n37\n",
        );
        let traces = native_owned_rc_traces(
            source,
            "generic_multifield_owned_prefix_temporary_linear_handle_rc",
        );

        // Assert
        assert!(
            failures.is_empty(),
            "temporary owned String-prefix projection must match VM and Drop LinearHandle once at O0/O2: {failures:?}"
        );
        assert_eq!(
            traces,
            [(2, 2, 0), (2, 2, 0)],
            "temporary owned String prefix projection must release Box and prefix once per O0/O2 backend (alloc,free,live): {traces:?}"
        );
    }

    #[test]
    fn test_native_std_ownership_local_shared_is_rejected_with_location() {
        // Arrange：VM 可执行 LocalShared 构造；AOT 支持集未纳入该原生共享导出。
        let source = concat!(
            "use std.ownership\n",
            "main: () -> Void = {\n",
            "    shared = ownership.LocalShared.new(1)\n",
            "    return\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_aot_rejection_failures(
            source,
            "std_ownership_local_shared_aot_boundary",
            "3:39",
            &[
                "std.ownership.LocalShared.new",
                "has no specialized AOT signature",
            ],
        );

        // Assert
        assert!(
            failures.is_empty(),
            "LocalShared must be accepted by VM and rejected with a located AOT diagnostic at O0/O2 without an artifact: {failures:?}"
        );
    }

    #[test]
    fn test_native_std_ownership_atomic_shared_is_rejected_with_location() {
        // Arrange：VM 可执行 AtomicShared 构造；AOT 支持集未纳入该原生原子共享导出。
        let source = concat!(
            "use std.ownership\n",
            "main: () -> Void = {\n",
            "    shared = ownership.AtomicShared.new(7)\n",
            "    return\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_aot_rejection_failures(
            source,
            "std_ownership_atomic_shared_aot_boundary",
            "3:40",
            &[
                "std.ownership.AtomicShared.new",
                "has no specialized AOT signature",
            ],
        );

        // Assert
        assert!(
            failures.is_empty(),
            "AtomicShared must be accepted by VM and rejected with a located AOT diagnostic at O0/O2 without an artifact: {failures:?}"
        );
    }

    #[test]
    fn test_native_spawn_is_rejected_with_location() {
        // Arrange：VM 可执行 spawn 块；AOT 仍不在直线支持集内，禁止静默回退或 ICE。
        let source = concat!(
            "main: () -> Void = {\n",
            "    r = spawn { return 3 + 4 }\n",
            "    return\n",
            "}\n",
            "main()\n",
        );

        // Act
        let failures = native_aot_rejection_failures(
            source,
            "spawn_aot_boundary",
            "2:5",
            &[
                "instruction outside the straight-line AOT-1 subset",
                "Spawn",
            ],
        );

        // Assert
        assert!(
            failures.is_empty(),
            "spawn must be accepted by VM and rejected with a located AOT diagnostic at O0/O2 without an artifact: {failures:?}"
        );
    }
}

#[cfg(not(all(
    feature = "llvm",
    any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
)))]
mod unavailable {
    use tempfile::TempDir;
    use yaoxiang::build_native_with_options;

    #[test]
    fn test_native_build_without_llvm_never_falls_back() {
        // Arrange
        let dir = TempDir::new().expect("native test tempdir");
        let source_path = dir.path().join("demo.yx");
        let output_path = dir.path().join("demo");
        std::fs::write(&source_path, "use std.assert\nassert.assert(true)\n")
            .expect("write no-LLVM fixture");

        // Act
        let error = build_native_with_options(&source_path, &output_path, false, false)
            .expect_err("engine without LLVM must reject native output");

        // Assert
        assert!(
            error.to_string().contains("--features llvm"),
            "error should explain the required build feature: {error:#}"
        );
        assert!(
            !output_path.exists(),
            "no native or bytecode fallback artifact may be written"
        );
    }
}
