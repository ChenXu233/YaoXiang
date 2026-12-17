//! YaoXiang Programming Language
//!
//! A high-performance programming language with "everything is type" philosophy.
//!
//! # Example
//!
//! ```yaoxiang
//! fn main() {
//!     print("Hello, YaoXiang!")
//! }
//! ```
//!
//! # Crate Features
//!
//! - `cli`: CLI-only dependencies (REPL, LSP, hot-reload)

#![doc(html_root_url = "https://docs.rs/yaoxiang")]
// rustdoc 门禁：intra-doc 链接必须可解析、公开文档不得链到私有项。
// pre-commit 的 `cargo doc --no-deps` 与 CI 的 Check 步共用这一口径；
// 等效于 `RUSTDOCFLAGS="-D rustdoc::broken_intra_doc_links -D rustdoc::private_intra_doc_links"`。
#![deny(rustdoc::broken_intra_doc_links)]
#![deny(rustdoc::private_intra_doc_links)]
#![warn(rust_2018_idioms)]
// ponytail: RuntimeValue 含 Arc<Mutex> 但作为 dict key 是有意设计（按值 Hash/Eq），
// clippy 的 mutable_key_type 对本 crate 全是误报。
#![allow(clippy::mutable_key_type)]

// Public modules
// 目录分层（6.7.1a）：AST 是与 parser 平级的顶层数据域，被前端/语义/IR/格式化各层共享。
pub mod ast;
pub mod backends;
#[cfg(not(target_arch = "wasm32"))]
pub mod bindgen;
pub mod driver;
pub mod formatter;
pub mod frontend;
#[cfg(not(target_arch = "wasm32"))]
pub mod lsp;
#[cfg(not(target_arch = "wasm32"))]
pub mod mcp;
pub mod middle;
#[cfg(not(target_arch = "wasm32"))]
pub mod package;
#[cfg(not(target_arch = "wasm32"))]
pub mod repl;
pub mod std;

pub mod util;

// Re-exports
pub use anyhow::{Context, Result};
pub use thiserror::Error;

// Backend re-exports
pub use backends::common::{Handle, Heap, RuntimeValue};
pub use backends::interpreter::Interpreter;
pub use backends::{DebuggableExecutor, Executor, ExecutorConfig, ExecutorError, ExecutorResult};
#[cfg(not(target_arch = "wasm32"))]
pub use repl::Repl;

// Logging
use crate::util::i18n::{t_cur, t_cur_simple, MSG};
use tracing::debug;

/// Language version
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Language name
///
/// 语言的正式名称（含中文名）。**不要**直接把它交给 clap 的 `about`：
/// `about` 是编译期常量、无法按 `-L` 本地化，会让任意语言下的
/// `--help` 首行都混进中文。CLI 简介请用 `ABOUT`。
pub const NAME: &str = "YaoXiang (爻象)";

/// CLI 简介（`--help` 首行 / `about`）
///
/// 与 `NAME` 分开是为了让 `--help` 在任何 `-L` 下都是同一条 ASCII 文案
/// （clap 的 about 不能按语言切换；本地化体检 B2 记录）。
pub const ABOUT: &str =
    "A high-performance programming language with \"everything is type\" philosophy";

/// Run the interpreter on source code
///
/// # Example
///
/// ```no_run
/// use yaoxiang::{run, Result};
///
/// fn main() -> Result<()> {
///     let code = r#"
///         main() -> () = () => {
///             print("Hello, World!")
///         }
///     "#;
///     run(code)?;
///     Ok(())
/// }
/// ```
pub fn run(source: &str) -> Result<()> {
    run_with_source_name("<input>", source)
}

/// 编排线程的栈大小（issue #540）。
///
/// 编译走查（parser 递归 / 类型检查 / IR 下降 / 格式化器 / LSP 语义收集）
/// 都是深递归：1MB 主线程栈实测在 ~130-283 层嵌套表达式即栈溢出崩溃
/// （0xC00000FD 零诊断）。CLI 编排把子命令派发放到本大小的栈线程上，
/// 与解析闸 `MAX_PARSE_DEPTH`（1024，见
/// `frontend::core::parser::parser_state`）配合构成两分法：闸内程序
/// 逐字保持既有行为，闸外程序得到 E0019。
///
/// 数值依据：实测最坏 ~7.7KB/层（类型检查·调用嵌套形态），闸内程序
/// 解析峰值 ≤ ~3MB，此处留 8 倍以上余量；同时把闸外残余崩溃面推到
/// ~8500 层（仅理论可达）。
///
/// 深度夹具的测试同样经本常量在测试线程内镜像生产环境（测试线程默认
/// 栈远小于解析闸允许的解析峰值）。
pub const COMPILE_STACK_SIZE: usize = 64 * 1024 * 1024;

/// Evaluate YaoXiang code (eval mode: auto-wrap if no main function)
///
/// Unlike `run()`, this function:
/// - Checks if the code has a top-level `main =` binding
/// - If yes: compiles and executes as-is
/// - If no: wraps the code in `main = { ... }` automatically
pub fn eval_code(source: &str) -> Result<()> {
    let tokens = crate::frontend::core::tokenize(source)
        .map_err(|e| anyhow::anyhow!("Lexer error: {:?}", e))?;
    let parse_result = crate::frontend::core::parser::parse_with_probe(
        &tokens,
        &crate::frontend::core::sema::SemanticProbe,
    );
    let has_main = parse_result.module.items.iter().any(|stmt| {
        matches!(
            &stmt.kind,
            crate::ast::StmtKind::Assign { target, .. }
            if matches!(target.as_ref(), crate::ast::Expr::Var(name, _) if name == "main")
        )
    });
    let compile_source: String = if has_main {
        source.to_string()
    } else {
        format!("main = {{\n{}}}", source)
    };
    run_with_source_name("<eval>", &compile_source)
}

fn run_with_source_name(
    source_name: &str,
    source: &str,
) -> Result<()> {
    debug!("{}", t_cur_simple(MSG::DebugRunCalled));
    let mut compiler = frontend::Compiler::new();
    debug!("{}", t_cur_simple(MSG::CompilationStart));
    let module = compiler.compile_with_source(source_name, source)?;
    // Generate BytecodeModule using the new backend architecture
    let mut ctx = crate::middle::passes::codegen::CodegenContext::new(module);
    // run 是面向用户的执行路径，需要调试元数据：运行时错误靠 debug_map 定位，
    // 变量名靠 local_names 指认（E6003 之类会说清是哪个变量越界）。
    ctx.set_generate_debug_info(true);
    ctx.set_keep_debug_info(true);
    let bytecode_file = ctx
        .generate()
        .map_err(|e| anyhow::anyhow!("Codegen failed: {:?}", e))?;

    // Convert BytecodeFile to BytecodeModule
    let bytecode_module = crate::middle::bytecode::BytecodeModule::from(bytecode_file);

    // Use the new Interpreter backend
    let mut interpreter = backends::interpreter::Interpreter::new();
    debug!("{}", t_cur_simple(MSG::VmStart));
    interpreter.execute_module(&bytecode_module)?;
    debug!("{}", t_cur_simple(MSG::VmComplete));
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
use ::std::fs;
#[cfg(not(target_arch = "wasm32"))]
use ::std::path::Path;

/// Run the interpreter on a file
#[cfg(not(target_arch = "wasm32"))]
pub fn run_file(path: &Path) -> Result<()> {
    let path_str = path.display().to_string();
    debug!("{}", t_cur(MSG::RunFile, Some(&[&path_str])));
    let source = fs::read_to_string(path).map_err(|e| {
        anyhow::anyhow!(
            "Failed to read file {}: {}",
            path.display(),
            crate::util::diagnostic::io_error_reason(&e)
        )
    })?;
    debug!("{}", t_cur(MSG::ReadingFile, Some(&[&path_str])));
    run_with_source_name(&path_str, &source)
}

/// RFC-029: 以项目方式运行（多文件编排）。
///
/// 从入口文件发现同目录所有 `.yx` 文件，构建共享 Registry，逐文件编译并合并 IR 后执行。
/// 入口文件的 `main` 函数为程序入口。
#[cfg(not(target_arch = "wasm32"))]
pub fn run_project(entry: &Path) -> Result<()> {
    // compile_project 同时返回逐文件警告——本入口是库路径，
    // 没有诊断渲染职责（面向用户的渲染唯一在
    // `util::diagnostic::run_file_with_diagnostics`）。库路径无 yaoxiang.toml
    // 读取职责（#471：toml 灌入在 CLI run 链），显式传默认配置。
    let (module, _warnings) = frontend::module::orchestrator::compile_project(
        entry,
        crate::frontend::config::CompileConfig::default(),
    )
    .map_err(|e| anyhow::anyhow!("Project compilation failed: {}", e))?;
    let mut ctx = crate::middle::passes::codegen::CodegenContext::new(module);
    ctx.set_generate_debug_info(true);
    ctx.set_keep_debug_info(true);
    let bytecode_file = ctx
        .generate()
        .map_err(|e| anyhow::anyhow!("Codegen failed: {:?}", e))?;
    let bytecode_module = crate::middle::bytecode::BytecodeModule::from(bytecode_file);
    let mut interpreter = backends::interpreter::Interpreter::new();
    interpreter.execute_module(&bytecode_module)?;
    Ok(())
}

/// 读取并编译一份单文件源码，供两种构建产物共用同一 Driver 管线。
#[cfg(not(target_arch = "wasm32"))]
fn compile_source_file(source_path: &Path) -> Result<(String, String, middle::ModuleIR)> {
    let source_path_str = source_path.display().to_string();
    let source = fs::read_to_string(source_path).map_err(|e| {
        anyhow::anyhow!(
            "Failed to read source {}: {}",
            source_path.display(),
            crate::util::diagnostic::io_error_reason(&e)
        )
    })?;
    debug!("{}", t_cur(MSG::ReadingFile, Some(&[&source_path_str])));
    let mut compiler = frontend::Compiler::new();
    let module = compiler.compile_with_source(&source_path_str, &source)?;
    Ok((source_path_str, source, module))
}

/// Build bytecode file (.42)
#[cfg(not(target_arch = "wasm32"))]
pub fn build_bytecode(
    source_path: &Path,
    output_path: &Path,
) -> Result<()> {
    build_bytecode_with_options(source_path, output_path, false)
}

/// Build bytecode file (.42) with options
#[cfg(not(target_arch = "wasm32"))]
pub fn build_bytecode_with_options(
    source_path: &Path,
    output_path: &Path,
    debug_info: bool,
) -> Result<()> {
    use crate::middle::passes::codegen::CodegenContext;

    let output_path_str = output_path.display().to_string();

    debug!("{}", t_cur_simple(MSG::BuildBytecode));
    let (source_path_str, source, module) = compile_source_file(source_path)?;

    // #368：全局槽位名表在 move 进 codegen 前收集——
    // 顶层绑定的名字只能从 ModuleIR.globals 取。
    let global_names: ::std::collections::HashMap<usize, String> = module
        .globals
        .iter()
        .map(|g| (g.index, g.name.clone()))
        .collect();

    // Generate bytecode
    let mut ctx = CodegenContext::new(module);
    ctx.set_generate_debug_info(debug_info);
    let mut bytecode_file = ctx
        .generate()
        .map_err(|e| anyhow::anyhow!("Codegen failed: {:?}", e))?;

    if debug_info {
        let mut sources = crate::util::span::SourceMap::new();
        sources.add_file(source_path_str.clone(), source.clone());
        bytecode_file.debug_section = Some(
            crate::middle::bytecode::file::DebugSection::with_global_names(
                sources,
                &bytecode_file.code_section.functions,
                global_names,
            ),
        );
    }

    // Write to file
    let mut file = fs::File::create(output_path).map_err(|e| {
        anyhow::anyhow!(
            "Failed to create output {}: {}",
            output_path.display(),
            crate::util::diagnostic::io_error_reason(&e)
        )
    })?;
    debug!("{}", t_cur(MSG::WritingBytecode, Some(&[&output_path_str])));
    bytecode_file.write_to(&mut file).map_err(|e| {
        anyhow::anyhow!(
            "Failed to write bytecode {}: {}",
            output_path.display(),
            crate::util::diagnostic::io_error_reason(&e)
        )
    })?;

    Ok(())
}

/// 从入口文件向上查找最近的 \`yaoxiang.toml\` 所在目录。
///
/// 与 \`orchestrator::find_project_root\` 同口径；库调用方与 CLI 共用，避免
/// 两处各写一遍向上查找。找不到项目根时返回 \`None\`（单文件语义）。
#[cfg(not(target_arch = "wasm32"))]
pub fn find_project_root(entry: &Path) -> Option<::std::path::PathBuf> {
    frontend::module::orchestrator::find_project_root(entry)
}

/// Build a native executable from a multi-file project entry.
///
/// 复用 \`orchestrator::compile_project\` 的发现/合并/初始化次序，再把合并后的
/// \`ModuleIR\` 交给 LLVM 后端；不会在原生路径重新发现或合并文件。\`config\` 由
/// 调用方灌入——CLI 传 \`yaoxiang.toml\` 映射出的编译配置，其他调用方可传
/// \`CompileConfig::default()\`。
///
/// \`optimize = false\` selects O0; \`optimize = true\` selects LLVM O2.
#[cfg(not(target_arch = "wasm32"))]
pub fn build_native_project_with_options(
    entry: &Path,
    output_path: &Path,
    debug_info: bool,
    optimize: bool,
    config: frontend::config::CompileConfig,
) -> Result<()> {
    build_native_project_with_link_options(
        entry,
        output_path,
        debug_info,
        optimize,
        config,
        &[],
        &[],
    )
}

/// Build a multi-file native executable with explicit C/Rust link search paths and libraries.
#[cfg(not(target_arch = "wasm32"))]
pub fn build_native_project_with_link_options(
    entry: &Path,
    output_path: &Path,
    debug_info: bool,
    optimize: bool,
    config: frontend::config::CompileConfig,
    link_search: &[::std::path::PathBuf],
    link_libs: &[String],
) -> Result<()> {
    #[cfg(all(
        feature = "llvm",
        any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "windows", target_arch = "x86_64")
        )
    ))]
    {
        if debug_info {
            anyhow::bail!(
                "native AOT --debug-info is not supported in AOT-1; omit it or use --emit bytecode"
            );
        }
        let (module, _warnings) = frontend::module::orchestrator::compile_project(entry, config)
            .map_err(|e| anyhow::anyhow!("Project compilation failed: {e}"))?;
        let source_name = entry.display().to_string();
        let link_options = backends::llvm::NativeLinkOptions {
            search_paths: link_search.to_vec(),
            link_libs: link_libs.to_vec(),
        };
        backends::llvm::compile_ir_to_executable_with_options(
            &module,
            &source_name,
            output_path,
            optimize,
            &link_options,
        )
    }

    #[cfg(not(all(
        feature = "llvm",
        any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "windows", target_arch = "x86_64")
        )
    )))]
    {
        let _ = (
            entry,
            output_path,
            debug_info,
            optimize,
            config,
            link_search,
            link_libs,
        );
        anyhow::bail!(
            "native executable support requires an x86-64 Linux, arm64 macOS, or x86-64 Windows engine built with --features llvm; no bytecode was written"
        )
    }
}

/// Build a native executable from one YaoXiang source file.
///
/// `optimize = false` selects O0; `optimize = true` selects LLVM O2. AOT-1
/// rejects `--debug-info` because DWARF emission belongs to a later batch.
///
/// ```no_run
/// use std::path::Path;
/// use yaoxiang::build_native_with_options;
///
/// build_native_with_options(Path::new("demo.yx"), Path::new("demo"), false, false)?;
/// # Ok::<(), anyhow::Error>(())
/// ```
#[cfg(not(target_arch = "wasm32"))]
pub fn build_native_with_options(
    source_path: &Path,
    output_path: &Path,
    debug_info: bool,
    optimize: bool,
) -> Result<()> {
    build_native_with_link_options(source_path, output_path, debug_info, optimize, &[], &[])
}

/// Build a single-file native executable with explicit C/Rust link search paths and libraries.
#[cfg(not(target_arch = "wasm32"))]
pub fn build_native_with_link_options(
    source_path: &Path,
    output_path: &Path,
    debug_info: bool,
    optimize: bool,
    link_search: &[::std::path::PathBuf],
    link_libs: &[String],
) -> Result<()> {
    #[cfg(all(
        feature = "llvm",
        any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "windows", target_arch = "x86_64")
        )
    ))]
    {
        if debug_info {
            anyhow::bail!(
                "native AOT --debug-info is not supported in AOT-1; omit it or use --emit bytecode"
            );
        }
        let (source_path_str, _source, module) = compile_source_file(source_path)?;
        let link_options = backends::llvm::NativeLinkOptions {
            search_paths: link_search.to_vec(),
            link_libs: link_libs.to_vec(),
        };
        backends::llvm::compile_ir_to_executable_with_options(
            &module,
            &source_path_str,
            output_path,
            optimize,
            &link_options,
        )
    }

    #[cfg(not(all(
        feature = "llvm",
        any(
            all(target_os = "linux", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "windows", target_arch = "x86_64")
        )
    )))]
    {
        let _ = (
            source_path,
            output_path,
            debug_info,
            optimize,
            link_search,
            link_libs,
        );
        anyhow::bail!(
            "native executable support requires an x86-64 Linux, arm64 macOS, or x86-64 Windows engine built with --features llvm; no bytecode was written"
        )
    }
}

/// Dump bytecode for debugging
#[cfg(not(target_arch = "wasm32"))]
pub fn dump_bytecode(path: &Path) -> Result<()> {
    use crate::middle::bytecode::file::BytecodeFile;
    use crate::middle::passes::codegen::CodegenContext;

    let path_str = path.display().to_string();
    tracing::info!("{}", t_cur(MSG::BytecodeDumpHeader, Some(&[&path_str])));
    tracing::info!("");

    // 内容即身份：字节码文件直接加载 dump，源码文件编译后 dump（与 run 的分流一致）
    if BytecodeFile::probe(path).unwrap_or(false) {
        let bytecode_file = BytecodeFile::load(path).map_err(|e| {
            anyhow::anyhow!(
                "Failed to load bytecode file {}: {}",
                path.display(),
                crate::util::diagnostic::io_error_reason(&e)
            )
        })?;
        dump_bytecode_file(&bytecode_file);
        return Ok(());
    }

    // Read source file
    let source = fs::read_to_string(path).map_err(|e| {
        anyhow::anyhow!(
            "Failed to read file {}: {}",
            path.display(),
            crate::util::diagnostic::io_error_reason(&e)
        )
    })?;

    // Compile
    let mut compiler = frontend::Compiler::new();
    let module = compiler.compile_with_source(&path_str, &source)?;

    // Generate bytecode
    let mut ctx = CodegenContext::new(module);
    // dump 的卖点就是"字节码 ↔ 源码行"对照，必须建映射并留存调试段
    ctx.set_generate_debug_info(true);
    ctx.set_keep_debug_info(true);
    let bytecode_file: BytecodeFile = ctx
        .generate()
        .map_err(|e| anyhow::anyhow!("Codegen failed: {:?}", e))?;
    dump_bytecode_file(&bytecode_file);

    Ok(())
}

/// 打印 BytecodeFile 的完整结构（header / type table / constants / functions）
fn dump_bytecode_file(bytecode_file: &crate::middle::bytecode::file::BytecodeFile) {
    tracing::info!(
        "{}",
        t_cur(
            MSG::BytecodeMagic,
            Some(&[&format!("{:08x}", bytecode_file.header.magic)])
        )
    );
    tracing::info!(
        "{}",
        t_cur(MSG::BytecodeVersion, Some(&[&bytecode_file.header.version]))
    );
    tracing::info!(
        "{}",
        t_cur(
            MSG::BytecodeFlags,
            Some(&[&format!("{:08x}", bytecode_file.header.flags)])
        )
    );
    tracing::info!(
        "{}",
        t_cur(
            MSG::BytecodeEntryPoint,
            Some(&[&bytecode_file.header.entry_point])
        )
    );
    tracing::info!(
        "{}",
        t_cur(
            MSG::BytecodeSectionCount,
            Some(&[&bytecode_file.header.section_count])
        )
    );
    tracing::info!(
        "{}",
        t_cur(
            MSG::BytecodeFileSize,
            Some(&[&bytecode_file.header.file_size])
        )
    );
    tracing::info!("");

    // Dump type table
    if !bytecode_file.type_table.is_empty() {
        tracing::info!(
            "{}",
            t_cur(
                MSG::BytecodeDumpTypeTable,
                Some(&[&bytecode_file.type_table.len()])
            )
        );
        for (idx, ty) in bytecode_file.type_table.iter().enumerate() {
            tracing::info!("[{:04}] {}", idx, dump_type_detail(ty));
        }
        tracing::info!("");
    }

    // Dump constants
    if !bytecode_file.const_pool.is_empty() {
        tracing::info!(
            "{}",
            t_cur(
                MSG::BytecodeDumpConstants,
                Some(&[&bytecode_file.const_pool.len()])
            )
        );
        for (idx, constant) in bytecode_file.const_pool.iter().enumerate() {
            tracing::info!(
                "[{:04}] {} = {:?}",
                idx,
                dump_const_detail(constant),
                constant
            );
        }
        tracing::info!("");
    }

    // Dump functions
    tracing::info!(
        "{}",
        t_cur(
            MSG::BytecodeDumpFunctions,
            Some(&[&bytecode_file.code_section.functions.len()])
        )
    );
    for (func_idx, func) in bytecode_file.code_section.functions.iter().enumerate() {
        tracing::info!("");
        tracing::info!("Function #{}: {}", func_idx, func.name);
        tracing::info!(
            "{}",
            t_cur(
                MSG::BytecodeFuncParams,
                Some(&[&dump_params_detail(&func.params)])
            )
        );
        tracing::info!(
            "{}",
            t_cur(
                MSG::BytecodeFuncReturnType,
                Some(&[&dump_type_detail(&func.return_type)])
            )
        );
        tracing::info!(
            "{}",
            t_cur(MSG::BytecodeFuncLocalCount, Some(&[&func.local_count]))
        );
        // 局部变量名：只列具名者，按槽位下标排序保证输出稳定
        if !func.local_names.is_empty() {
            let mut named: Vec<(usize, &String)> =
                func.local_names.iter().map(|(k, v)| (*k, v)).collect();
            named.sort_by_key(|(idx, _)| *idx);
            let list = named
                .iter()
                .map(|(idx, name)| format!("{name}@{idx}"))
                .collect::<Vec<_>>()
                .join(", ");
            tracing::info!("{}", t_cur(MSG::BytecodeFuncLocalNames, Some(&[&list])));
        }
        tracing::info!(
            "{}",
            t_cur(
                MSG::BytecodeFuncInstrCount,
                Some(&[&func.instructions.len()])
            )
        );

        // Dump instructions in a more readable format
        if !func.instructions.is_empty() {
            tracing::info!("{}", t_cur_simple(MSG::BytecodeFuncCode));
            // ip→span 映射与函数表平行索引；.42 从 debug_section 回填，源码路径现场生成
            let debug_map = bytecode_file
                .debug_section
                .as_ref()
                .and_then(|d| d.function_debug_maps.get(func_idx));
            dump_instructions(
                &func.instructions,
                debug_map,
                bytecode_file.debug_section.as_ref(),
            );
        }
    }
}

/// Dump type information in detail
fn dump_type_detail(ty: &crate::frontend::core::sema::MonoType) -> String {
    match ty {
        crate::frontend::core::sema::MonoType::Void => "void".to_string(),
        crate::frontend::core::sema::MonoType::Never => "never".to_string(),
        crate::frontend::core::sema::MonoType::Bool => "bool".to_string(),
        crate::frontend::core::sema::MonoType::Int(n) => format!("i{}", n),
        crate::frontend::core::sema::MonoType::Float(n) => format!("f{}", n),
        crate::frontend::core::sema::MonoType::Char => "char".to_string(),
        crate::frontend::core::sema::MonoType::Struct(struct_type) => {
            format!("struct {:?}", struct_type)
        }
        crate::frontend::core::sema::MonoType::Enum(enum_type) => {
            format!("enum {:?}", enum_type)
        }
        crate::frontend::core::sema::MonoType::Fn {
            params,
            return_type,
        } => {
            let params_str = params
                .iter()
                .map(dump_type_detail)
                .collect::<Vec<_>>()
                .join(", ");
            let ret_str = dump_type_detail(return_type);
            format!("fn({}) -> {}", params_str, ret_str)
        }
        crate::frontend::core::sema::MonoType::TypeRef(name) => name.bare().to_string(),
        crate::frontend::core::sema::MonoType::TypeVar(var) => format!("T{:?}", var),
        crate::frontend::core::sema::MonoType::Union(types) => {
            let inner = types
                .iter()
                .map(dump_type_detail)
                .collect::<Vec<_>>()
                .join(" | ");
            format!("({})", inner)
        }
        crate::frontend::core::sema::MonoType::Intersection(types) => {
            let inner = types
                .iter()
                .map(dump_type_detail)
                .collect::<Vec<_>>()
                .join(" & ");
            format!("({})", inner)
        }
        crate::frontend::core::sema::MonoType::Ref { mutable, inner } => {
            if *mutable {
                format!("&mut {}", dump_type_detail(inner))
            } else {
                format!("&{}", dump_type_detail(inner))
            }
        }
        crate::frontend::core::sema::MonoType::AssocType {
            host_type,
            assoc_name,
            assoc_args,
        } => {
            let args_str = if assoc_args.is_empty() {
                String::new()
            } else {
                format!(
                    "({})",
                    assoc_args
                        .iter()
                        .map(dump_type_detail)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            format!(
                "{}::{}{}",
                dump_type_detail(host_type),
                assoc_name,
                args_str
            )
        }
        crate::frontend::core::sema::MonoType::Literal {
            name: _,
            base_type,
            value,
        } => {
            format!("{}::{}", dump_type_detail(base_type), value)
        }
        crate::frontend::core::sema::MonoType::MetaType {
            universe_level,
            type_params,
        } => {
            if type_params.is_empty() {
                format!("Type{}", universe_level)
            } else {
                let params_str: Vec<String> = type_params.iter().map(|p| p.type_name()).collect();
                format!("Type{}({})", universe_level, params_str.join(", "))
            }
        }
        // #299：容器/复合类型统一走 Generic（保持旧变体输出格式）
        crate::frontend::core::sema::MonoType::Generic { name, args } => match name.as_str() {
            "String" => "String".to_string(),
            "Bytes" => "bytes".to_string(),
            "Tuple" => format!(
                "({})",
                args.iter()
                    .map(dump_type_detail)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            "List" => format!("List({})", dump_type_detail(&args[0])),
            "Vec" => format!("Vec({})", dump_type_detail(&args[0])),
            "Dict" => format!(
                "Dict({}, {})",
                dump_type_detail(&args[0]),
                dump_type_detail(&args[1])
            ),
            "Set" => format!("{{{}}}", dump_type_detail(&args[0])),
            "Option" => format!("Option({})", dump_type_detail(&args[0])),
            "Result" => format!(
                "Result({}, {})",
                dump_type_detail(&args[0]),
                dump_type_detail(&args[1])
            ),
            "Range" => format!("{}..", dump_type_detail(&args[0])),
            "Arc" => format!("Arc({})", dump_type_detail(&args[0])),
            "Weak" => format!("Weak({})", dump_type_detail(&args[0])),
            other => format!(
                "{}({})",
                other,
                args.iter()
                    .map(dump_type_detail)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        },
        crate::frontend::core::sema::MonoType::Refined { base, constraint } => {
            format!("{} {{{}}}", dump_type_detail(base), constraint)
        }
        crate::frontend::core::sema::MonoType::DepFn {
            params,
            return_type,
        } => {
            let params_str: Vec<String> = params
                .iter()
                .map(|p| format!("{}: {}", p.name, dump_type_detail(&p.ty)))
                .collect();
            format!(
                "({}) -> {}",
                params_str.join(", "),
                dump_type_detail(return_type)
            )
        }
        // FFI 描述类型没有运行期表示，但 dump 是给人看的诊断面：
        // 打印其编译期身份而不是 panic（同 Display 实现的形状）。
        crate::frontend::core::sema::MonoType::LibraryRef { mechanism, lib } => {
            format!("LibraryRef({mechanism}, \"{lib}\")")
        }
        crate::frontend::core::sema::MonoType::ExternRef {
            mechanism,
            lib,
            symbol,
        } => {
            format!("ExternRef({mechanism}, \"{lib}\", \"{symbol}\")")
        }
    }
}

fn dump_const_detail(constant: &crate::middle::ir::ir::ConstValue) -> &'static str {
    match constant {
        crate::middle::ir::ir::ConstValue::Void => "void",
        crate::middle::ir::ir::ConstValue::Bool(_) => "bool",
        crate::middle::ir::ir::ConstValue::Int(_) => "int",
        crate::middle::ir::ir::ConstValue::Float(_) => "float",
        crate::middle::ir::ir::ConstValue::Char(_) => "char",
        crate::middle::ir::ir::ConstValue::String(_) => "String",
        crate::middle::ir::ir::ConstValue::Bytes(_) => "bytes",
        crate::middle::ir::ir::ConstValue::NativeFn(_) => "nativefn",
        crate::middle::ir::ir::ConstValue::LibraryRef { .. } => "libraryref",
        crate::middle::ir::ir::ConstValue::ExternRef { .. } => "externref",
    }
}

/// Dump function parameters in detail
fn dump_params_detail(params: &[crate::frontend::core::sema::MonoType]) -> String {
    if params.is_empty() {
        "()".to_string()
    } else {
        let param_strs = params.iter().map(dump_type_detail).collect::<Vec<_>>();
        format!("({})", param_strs.join(", "))
    }
}

/// Format operands as hex string for display
fn format_operands(operands: &[u8]) -> String {
    if operands.is_empty() {
        String::new()
    } else {
        operands
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Dump instructions in a readable format with opcode names
fn dump_instructions(
    instructions: &[crate::middle::bytecode::file::BytecodeInstruction],
    debug_map: Option<&::std::collections::HashMap<usize, crate::util::span::DebugSpan>>,
    debug_section: Option<&crate::middle::bytecode::file::DebugSection>,
) {
    for (instr_idx, instr) in instructions.iter().enumerate() {
        // Try to decode the opcode
        let ops_str = format_operands(&instr.operands);
        let name = crate::middle::bytecode::opcode::opcode_name(instr.opcode);
        let loc = dump_instr_location(instr_idx, debug_map, debug_section);
        if name != "Unknown" {
            tracing::info!(
                "{}",
                t_cur(
                    MSG::BytecodeInstrIndex,
                    Some(&[
                        &format!("{:04}", instr_idx),
                        &format!("{:<14}", name),
                        &ops_str
                    ])
                ) + &loc
            );
        } else {
            tracing::info!(
                "{}",
                t_cur(
                    MSG::BytecodeUnknownOpcode,
                    Some(&[
                        &format!("{:04}", instr_idx),
                        &format!("{:02x}", instr.opcode),
                        &ops_str
                    ])
                ) + &loc
            );
        }
    }
}

/// 取指令对应源码位置（ip → DebugSpan → `file:line:col`）。
///
/// #327 起运行时错误默认携带位置，dump 沿用同一份映射，避免两套查找逻辑。
/// 无映射（未开调试信息 / 合成指令）时返回空串，保持原有输出形态。
fn dump_instr_location(
    instr_idx: usize,
    debug_map: Option<&::std::collections::HashMap<usize, crate::util::span::DebugSpan>>,
    debug_section: Option<&crate::middle::bytecode::file::DebugSection>,
) -> String {
    let Some(ds) = debug_map.and_then(|m| m.get(&instr_idx)) else {
        return String::new();
    };
    // 单文件模式 module.source_files 为空，translator 固定 file_id 0，名称退化为 <src>
    let file = debug_section
        .and_then(|d| d.sources.get(ds.file_id))
        .map(|f| f.name.clone())
        .unwrap_or_else(|| "<src>".to_string());
    t_cur(
        MSG::BytecodeInstrSpan,
        Some(&[&file, &ds.span.start.line, &ds.span.start.column]),
    )
}

// FFI End-to-End Tests

#[cfg(test)]
mod tests;
// stages 显式化探针
