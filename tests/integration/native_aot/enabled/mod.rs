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
    BasicBlock, ConstValue, FunctionBody, FunctionIR, GlobalSlot, Instruction, LocalSlot, ModuleIR,
    Operand, ValueId, ValueInfo,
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
            trace.alloc,
            trace.free,
            trace.live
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
) -> Vec<u8> {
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
    vm.stdout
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
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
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
                        func: Operand::Const(ConstValue::String("std.assert.assert".to_string())),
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

fn assert_native_matches_vm(
    source: &str,
    stem: &str,
) -> Vec<u8> {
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
    vm.stdout
}

fn compile_error(module: &ModuleIR) -> String {
    let dir = TempDir::new().expect("synthetic error tempdir");
    let output = dir.path().join("rejected");
    let source = dir.path().join("rejected.yx");
    compile_ir_to_executable(module, &source.display().to_string(), &output, false)
        .expect_err("synthetic IR must be rejected")
        .to_string()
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

mod containers;
mod fbip_discard_and_std;
mod phi_and_values;
mod projects_and_control;
mod scalars_and_closures;
mod strings_and_rc;
mod structs_and_dict_ir;
