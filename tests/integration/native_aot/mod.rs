//! LLVM AOT-0/AOT-1 构建与运行判据。
//!
//! 规范来源：RFC-018 §编译流程、附录 B；llvm-aot-execution §1/§2/双后端等价。
//! 所有权契约：RFC-009 §1.1（Move/返回接管）与 §3.2（Drop、release 与递归 destroy）。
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
mod enabled;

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
