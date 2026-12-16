//! YaoXiang Programming Language - CLI

// rustdoc 门禁：与 lib 同口径（bin 的文档也随 `cargo doc --no-deps` 构建）。
#![deny(rustdoc::broken_intra_doc_links)]
#![deny(rustdoc::private_intra_doc_links)]

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use std::io::{IsTerminal, Read};
use std::path::PathBuf;
use tracing::info;
use yaoxiang::formatter::run_format_command;
use yaoxiang::package;
use yaoxiang::repl::Repl;
use yaoxiang::util::diagnostic::{
    render_explain_output, run_check_command_once, run_file_with_diagnostics, ErrorCategory,
    ErrorCodeDefinition, RunOutcome,
};
use yaoxiang::util::i18n::set_lang_from_string;
use yaoxiang::util::logger::LogLevel;
use yaoxiang::{dump_bytecode, ABOUT, VERSION};

/// Log level enum for CLI
#[derive(Debug, Clone, Copy, ValueEnum)]
enum LogLevelArg {
    Debug,
    Info,
    Warn,
    Error,
}

impl From<LogLevelArg> for LogLevel {
    fn from(level: LogLevelArg) -> Self {
        match level {
            LogLevelArg::Debug => LogLevel::Debug,
            LogLevelArg::Info => LogLevel::Info,
            LogLevelArg::Warn => LogLevel::Warn,
            LogLevelArg::Error => LogLevel::Error,
        }
    }
}

/// Language enum for CLI
///
/// 仅列入**随包发布**的语言（`locales/*.json` 编译期嵌入，见
/// `i18n::available_langs`）。`zh-x-miao` 的 clap 名是 `zh-x-miao`，
/// 不接受旧文档里的 `zh-miao` 别名——那是从未存在过的语言。
#[derive(Debug, Clone, Copy, ValueEnum)]
enum LangArg {
    En,
    Zh,
    Ja,
    Ru,
    ZhClassical,
    ZhXMiao,
}

impl From<LangArg> for String {
    fn from(lang: LangArg) -> Self {
        match lang {
            LangArg::En => "en".to_string(),
            LangArg::Zh => "zh".to_string(),
            LangArg::Ja => "ja".to_string(),
            LangArg::Ru => "ru".to_string(),
            LangArg::ZhClassical => "zh-classical".to_string(),
            LangArg::ZhXMiao => "zh-x-miao".to_string(),
        }
    }
}

/// Color output behavior for diagnostics
#[derive(Debug, Clone, Copy, ValueEnum)]
enum ColorChoice {
    Auto,
    Always,
    Never,
}

/// Build artifact selected by `--emit` (RFC-018 附录 B).
#[derive(Debug, Clone, Copy, ValueEnum)]
enum EmitKind {
    Exe,
    Bytecode,
}

/// Native optimization level selected by `--opt-level` (RFC-031 的 O0/O2 子集).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum OptLevelArg {
    #[value(name = "O0")]
    O0,
    #[value(name = "O2")]
    O2,
}

impl OptLevelArg {
    fn is_o2(self) -> bool {
        matches!(self, Self::O2)
    }
}

/// Static verification tier selected by `--verify` (RFC-027 §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum VerifyLevelArg {
    /// Fast check without Z3 (skips refinement/termination/ownership SMT)
    L0,
    /// Lazy refinement + explicit Terminates(m) checks (default)
    L1,
    /// Strict verification including automatic termination proof for refined while loops
    L2,
}

impl From<VerifyLevelArg> for yaoxiang::frontend::config::VerifyLevel {
    fn from(level: VerifyLevelArg) -> Self {
        match level {
            VerifyLevelArg::L0 => Self::L0,
            VerifyLevelArg::L1 => Self::L1,
            VerifyLevelArg::L2 => Self::L2,
        }
    }
}

/// A high-performance programming language with "everything is type" philosophy
#[derive(Parser, Debug)]
#[command(name = "yaoxiang-rs")]
#[command(author = "YaoXiang Team")]
#[command(version = VERSION)]
#[command(about = ABOUT, long_about = None)]
struct Args {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Enable verbose output
    #[arg(short, long)]
    verbose: bool,

    /// Set log level (debug, info, warn, error)
    #[arg(short, long, value_enum)]
    log_level: Option<LogLevelArg>,

    /// Set language (en, zh, ja, ru, zh-classical, zh-x-miao)
    #[arg(short = 'L', long, value_enum)]
    lang: Option<LangArg>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run a YaoXiang source file
    Run {
        /// Source file to run
        #[arg(value_name = "FILE")]
        file: PathBuf,

        /// Runtime mode (embedded, standard, full)
        #[arg(long, default_value = "embedded")]
        runtime: String,

        /// Number of worker threads (0 = auto)
        #[arg(long, default_value = "0")]
        workers: usize,

        /// Static verification level (l0=no Z3, l1=lazy refinement+explicit measures, l2=strict termination)
        #[arg(long, value_enum)]
        verify: Option<VerifyLevelArg>,
    },

    /// Evaluate YaoXiang code (use '-' to read from stdin)
    Eval {
        /// Code to evaluate
        #[arg(value_name = "CODE")]
        code: String,
    },

    /// Check source file for errors (type checking)
    Check {
        /// Source file(s) or directory path(s) to check
        #[arg(value_name = "PATH", num_args = 0..)]
        paths: Vec<PathBuf>,

        /// Exclude file(s) or directory path(s) from check
        #[arg(long = "exclude", value_name = "PATH", num_args = 1..)]
        exclude: Vec<PathBuf>,

        /// Suppress warnings by code (repeatable, e.g. --allow W1007 --allow W1003, #499)
        #[arg(
            long = "allow",
            value_name = "CODE",
            num_args = 1..,
            value_parser = parse_allow_code
        )]
        allow: Vec<String>,

        /// Output diagnostics in JSON format
        #[arg(long)]
        json: bool,

        /// Control color output (auto, always, never)
        #[arg(long, value_enum, default_value = "auto")]
        color: ColorChoice,

        /// Suppress progress and summary messages
        #[arg(long)]
        no_progress: bool,

        /// Treat warnings as errors (non-zero exit if any warning, #321 M2)
        #[arg(long)]
        deny_warnings: bool,

        /// Fail when a local module shadows a vendored dependency (RFC-014, W1006)
        #[arg(long)]
        deny_shadowing: bool,

        /// Static verification level (l0=no Z3, l1=lazy refinement+explicit measures, l2=strict termination)
        #[arg(long, value_enum)]
        verify: Option<VerifyLevelArg>,
    },

    /// Run project tests (RFC-036)
    Test {
        /// Test file(s) or directory path(s) to run
        /// (default: [tool.test].patterns in yaoxiang.toml, else tests/**/*.yx)
        #[arg(value_name = "PATH", num_args = 0..)]
        paths: Vec<PathBuf>,

        /// Only run test files whose file name contains this substring
        #[arg(long, value_name = "NAME")]
        filter: Option<String>,

        /// Stop after the first failing test file
        #[arg(long)]
        fail_fast: bool,

        /// Show each test file's captured stdout/stderr
        #[arg(short = 'v', long)]
        verbose: bool,

        /// Only list discovered test files, do not run them
        #[arg(long)]
        list: bool,

        /// Suppress progress output (header and PASS lines); failures and the
        /// summary are always shown
        #[arg(long)]
        no_progress: bool,

        /// Output a JSON report (RFC-036 §1) instead of human-readable text
        #[arg(long)]
        json: bool,

        /// Run test files in parallel (one worker per CPU core; RFC-036 Phase 3)
        #[arg(long)]
        parallel: bool,
    },

    /// Format source file
    Format {
        /// Source file or directory to format
        #[arg(value_name = "PATH")]
        file: PathBuf,

        /// Dry-run mode: show formatting diff without writing
        #[arg(short = 'n', long)]
        dry_run: bool,

        /// Write formatted output back to file(s) in place
        #[arg(short = 'w', long)]
        write: bool,

        /// Skip post-format verification (performance optimization)
        #[arg(long)]
        no_verify: bool,

        /// Output to stdout (default when neither --dry-run nor --write)
        #[arg(long)]
        stdout: bool,

        /// Override indent width
        #[arg(long)]
        indent: Option<usize>,

        /// Override max line width
        #[arg(long)]
        line_width: Option<usize>,

        /// Use tab indentation
        #[arg(long)]
        use_tabs: bool,

        /// Use single quotes for strings
        #[arg(long)]
        single_quote: bool,
    },

    /// Dump bytecode for debugging
    Dump {
        /// Source file to dump
        #[arg(value_name = "FILE")]
        file: PathBuf,
    },

    /// Build a bytecode or native executable file
    Build {
        /// Source file to compile
        #[arg(value_name = "FILE")]
        file: PathBuf,

        /// Artifact kind (bytecode keeps the current default; exe requires LLVM)
        #[arg(long, value_enum, default_value = "bytecode")]
        emit: EmitKind,

        /// Output file (defaults to <input>.42 for bytecode, or <input> for exe)
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// Embed debug section into .42 (sources + ip->span mapping)
        #[arg(long)]
        debug_info: bool,

        /// Optimization level for the native executable (O2 requires --emit exe)
        #[arg(long = "opt-level", value_enum, default_value = "O0")]
        opt_level: OptLevelArg,

        /// Additional library search directory for native linking (repeatable; requires --emit exe)
        #[arg(long = "link-search", value_name = "DIR")]
        link_search: Vec<PathBuf>,

        /// Additional static (.a) or shared library to link into the native executable (repeatable)
        #[arg(short = 'l', long = "link-lib", value_name = "LIB")]
        link_lib: Vec<String>,
    },

    /// Explain an error code
    Explain {
        /// Error code to explain (e.g., E1001)
        #[arg(value_name = "CODE")]
        code: String,

        /// Output in JSON format
        #[arg(short, long)]
        json: bool,

        /// Language for explanation (en, zh, ja, ru, zh-classical, zh-x-miao)
        #[arg(short, long, value_enum)]
        lang: Option<LangArg>,
    },

    /// Start REPL (default when no command is provided)
    Repl,

    /// Initialize a new YaoXiang project
    Init {
        /// Project name (optional; uses current directory name if omitted)
        #[arg(value_name = "NAME")]
        name: Option<String>,

        /// Create a library project instead of a binary project
        #[arg(long)]
        lib: bool,
    },

    /// Add a dependency to the current project
    Add {
        /// Dependency name
        #[arg(value_name = "DEP")]
        dep: String,

        /// Version string (e.g. "1.0.0")
        #[arg(short, long)]
        version: Option<String>,

        /// Git repository URL (explicit source; required before registry launch — RFC-014a)
        #[arg(long, conflicts_with = "path")]
        git: Option<String>,

        /// Local path (explicit source)
        #[arg(long)]
        path: Option<String>,

        /// Add as dev-dependency
        #[arg(short = 'D', long)]
        dev: bool,

        /// Trust this package's build.yx (record persisted to user config)
        #[arg(long)]
        trust: bool,
    },

    /// Remove a dependency from the current project
    Rm {
        /// Dependency name to remove
        #[arg(value_name = "DEP")]
        dep: String,

        /// Remove from dev-dependencies
        #[arg(short = 'D', long)]
        dev: bool,
    },

    /// Update all dependencies (or a specific one)
    Update {
        /// Optional: specific package to update
        #[arg(value_name = "PKG")]
        pkg: Option<String>,

        /// Trust build.yx scripts encountered this run (CI override)
        #[arg(long)]
        trust: bool,
    },

    /// Install all dependencies
    Install {
        /// Trust build.yx scripts encountered this run (CI override)
        #[arg(long)]
        trust: bool,
    },

    /// List all dependencies
    List,

    /// Check for outdated dependencies (RFC-014)
    Outdated,

    /// Clean build artifacts and stale vendor packages (RFC-014)
    Clean,

    /// Manage the global package cache (RFC-014)
    Cache {
        #[command(subcommand)]
        command: CacheCommand,
    },

    /// Workspace operations (RFC-014c)
    Workspace {
        #[command(subcommand)]
        command: WorkspaceCommand,
    },

    /// Publish the package (RFC-014a; official registry deferred)
    Publish {
        /// Validate and build the .yxpkg locally, without publishing
        #[arg(long)]
        dry_run: bool,

        /// Publish as a GitHub Release with the .yxpkg as asset
        #[arg(long)]
        github: bool,

        /// Skip the pre-publish test run (RFC-014a publish validation)
        #[arg(long)]
        no_test: bool,
    },

    /// Start the Language Server Protocol (LSP) server
    Lsp {
        /// Enable debug mode (show debug! macro output)
        #[arg(long)]
        debug: bool,
    },

    /// Start the Model Context Protocol (MCP) server over stdio (RFC-035)
    Mcp {
        /// Explicit workspace/project root directory (defaults to auto-detecting yaoxiang.toml or cwd)
        #[arg(long)]
        project_root: Option<PathBuf>,

        /// Enable debug logging on stderr
        #[arg(long)]
        debug: bool,
    },

    /// Generate YaoXiang (.yx) FFI bindings from a C header file (RFC-026b)
    Bindgen {
        /// Input C header file (.h)
        #[arg(long, value_name = "HEADER")]
        header: PathBuf,

        /// Library name or static archive path passed to Native.c(...)
        #[arg(long, value_name = "LIB")]
        lib: String,

        /// Output .yx binding file (prints to stdout if omitted)
        #[arg(short, long, value_name = "OUTPUT")]
        output: Option<PathBuf>,

        /// Target ABI triple (host, x86_64-linux-gnu, aarch64-apple-darwin, x86_64-windows-msvc)
        #[arg(long, default_value = "host", value_name = "TARGET")]
        target: String,

        /// Custom YaoXiang identifier for the Native.c(...) library handle
        #[arg(long = "lib-var", value_name = "IDENT")]
        lib_var: Option<String>,

        /// Preprocess header using the system C compiler (cc -E -P) before parsing
        #[arg(long)]
        preprocess: bool,

        /// Additional include directory for --preprocess (repeatable)
        #[arg(short = 'I', long = "include", value_name = "DIR")]
        include_dirs: Vec<PathBuf>,
    },
}

/// `yaoxiang cache` 子命令
#[derive(Subcommand, Debug)]
enum CacheCommand {
    /// Remove all cached packages
    Clean,
}

/// `yaoxiang workspace` 子命令（RFC-014c）
#[derive(Subcommand, Debug)]
enum WorkspaceCommand {
    /// List workspace members
    List,
    /// Register an existing package directory as a member
    Add {
        /// Path to the member package directory
        #[arg(value_name = "PATH")]
        path: String,

        /// Override the member key (defaults to [package].name)
        #[arg(long = "as")]
        as_key: Option<String>,
    },
    /// Remove a member registration (directory is kept)
    Remove {
        /// Member key in [workspace.members]
        #[arg(value_name = "KEY")]
        key: String,
    },
}

/// `--allow` 的码名校验（issue #499，用户 2026-10-24 裁决 A / 2026-11-20 甲案）。
///
/// - 未知码 = 报错：静默忽略会让 typo 后的 flag 毫无效果，用户以为抑制了实则没有；
/// - 非 W 族码（`ErrorCategory != Warning`）= 报错：`--allow` 是 W 码逐条抑制
///   机制，错误码不可被 CLI 旗标静音（错误契约底线——被静音的错误会让失败的
///   check 伪装成通过）。
///
/// 权威源 = `ErrorCodeDefinition::find`（`codes/mod.rs` 的 ERROR_CODES 注册表）。
fn parse_allow_code(code: &str) -> Result<String, String> {
    match ErrorCodeDefinition::find(code) {
        None => Err(format!(
            "unknown diagnostic code '{code}' (--allow accepts W-family warning codes only; \
             see `yaoxiang explain` for the code list)"
        )),
        Some(def) if def.category == ErrorCategory::Warning => Ok(code.to_string()),
        Some(_) => Err(format!(
            "'{code}' is not a W-family warning code (--allow suppresses warnings only; \
             errors cannot be silenced)"
        )),
    }
}

/// 命令行信任决策（RFC-014b 5e）：`--trust` 标志 + 交互性检测
fn build_trust_decision(flag: bool) -> yaoxiang::package::build::TrustDecision {
    use std::io::IsTerminal;
    yaoxiang::package::build::TrustDecision {
        flag,
        interactive: std::io::stdin().is_terminal(),
        store: None,
    }
}

fn main() -> Result<()> {
    let args = Args::parse();

    // Set language first (before logger init)
    //
    // 环境变量的合法性以 `available_langs()` 为唯一真相源（编译期嵌入的
    // locale 文件集）。此前这里硬编码 `["en","zh","zh-x-miao","zh-miao"]`，
    // 导致 ja/ru/zh-classical 被静默丢弃后回落 en——译文就在 locales/ 里，
    // 用户却永远看到英文。
    let lang = args
        .lang
        .map(Into::<String>::into)
        .or_else(|| {
            std::env::var("YAOXIANG_LANG")
                .ok()
                .filter(|s| yaoxiang::util::i18n::available_langs().contains(&s.as_str()))
        })
        .unwrap_or_else(|| "en".to_string());
    set_lang_from_string(lang);

    // 如果没有提供子命令，启动 TUI REPL
    let command = args.command.unwrap_or(Commands::Repl);

    // Initialize logger
    // LSP 模式必须写 stderr，避免污染 stdout 的 JSON-RPC 通道
    match &command {
        Commands::Lsp { debug } | Commands::Mcp { debug, .. } => {
            if *debug {
                // LSP / MCP 模式下必须使用 stderr，debug 仅提升日志级别。
                yaoxiang::util::logger::init_lsp_with_level(LogLevel::Debug);
            } else {
                yaoxiang::util::logger::init_lsp();
            }
        }
        _ => match args.log_level {
            Some(level) => yaoxiang::util::logger::init_with_level(level.into()),
            None => yaoxiang::util::logger::init_cli(),
        },
    }

    if args.verbose {
        info!("YaoXiang version: {}", VERSION);
        info!("Host: {}", std::env::consts::OS);
    }

    // issue #540：编译走查（parser 递归 / 类型检查 / IR 下降 / 格式化器 /
    // LSP 语义收集）都是深递归，主线程默认栈（Windows 1MB）在 ~130-283 层
    // 嵌套表达式即栈溢出崩溃（0xC00000FD 零诊断）。整个子命令派发放进
    // 大栈线程执行——主线程仅等待；栈常量与登记依据见
    // yaoxiang::COMPILE_STACK_SIZE。REPL/LSP 的长驻循环也在本线程上跑：
    // stdin/stdout 交互与线程归属无关，退出码经 join 透传（进程内
    // process::exit 不受影响）。
    let child = std::thread::Builder::new()
        .name("yaoxiang-main".to_string())
        .stack_size(yaoxiang::COMPILE_STACK_SIZE)
        .spawn(move || dispatch_command(command))
        .map_err(|e| anyhow::anyhow!("Failed to spawn compile thread: {e}"))?;
    match child.join() {
        Ok(result) => result,
        Err(payload) => {
            // 线程 panic：与主线程 panic 同面呈现（Rust 默认 abort/panic 消息
            // 已在线程侧打印），这里只补退出语义。
            let msg = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "compile thread panicked".to_string());
            Err(anyhow::anyhow!("{msg}"))
        }
    }
}

/// 子命令派发本体（原 `main` 的 `match command` 逐字迁入，issue #540：
/// 迁移动机见 main 的大栈线程注释）。
fn dispatch_command(command: Commands) -> Result<()> {
    match command {
        Commands::Run {
            file,
            runtime,
            workers,
            verify,
        } => {
            // Load project config for runtime settings
            // #520（RFC-015 §向后兼容性「配置解析失败时显示友好错误，提示具体
            // 行号和错误原因」）：yaoxiang.toml **存在但不可读**（非法 TOML /
            // 字段类型错）= 显式报错退出（anyhow 链带文件路径 + toml 行号），
            // 不再静默回退 ProjectConfig::default()；不存在 = 合法默认不动
            let project_config = yaoxiang::util::config::load_project_config_from(
                std::path::Path::new("yaoxiang.toml"),
            )
            .with_context(|| "读取项目配置 yaoxiang.toml 失败")?;

            // CLI args override project config
            let runtime_mode = if runtime != "embedded" {
                runtime.clone()
            } else {
                project_config.runtime.mode.clone()
            };
            let workers = if workers > 0 {
                workers
            } else if project_config.runtime.workers > 0 {
                project_config.runtime.workers
            } else {
                0 // 0 = auto-detect
            };

            // #471：[mono] 节贯通到编译配置——run 链把 toml 读到的单态化闸门
            //（max_depth 等）传入编排。映射本体在 ProjectConfig::compile_config，
            // check 链共用同一份：同一份 yaoxiang.toml ⇒ 同一个上限
            let mut compile_config = project_config.compile_config();
            if let Some(level) = verify {
                compile_config.verify = level.into();
            }

            match run_file_with_diagnostics(&file, &runtime_mode, workers, compile_config) {
                Ok(RunOutcome::Completed) => {}
                // #476（D 类对外面，取值 1）：rootless 形态下定义了 main 却未调用——
                // 顶层语句已跑、main 的体从未运行。既有两行提示已由
                // run_file_with_diagnostics 打印到 stderr，此处只定退出码
                // （与「运行期错误 = 1」同族），不再打印任何错误——同一事实不得有
                // 第二条输出。
                Ok(RunOutcome::ScriptMainNeverCalled) => ::std::process::exit(1),
                Err(e) => {
                    // 多数错误已被 run_file_with_diagnostics 渲染；anyhow 包装的路径
                    // （文件读取失败、codegen 失败）在此兜底，不再静默退出
                    eprintln!("{e}");
                    ::std::process::exit(1);
                }
            }
        }
        Commands::Test {
            paths,
            filter,
            fail_fast,
            verbose,
            list,
            no_progress,
            json,
            parallel,
        } => {
            let options = yaoxiang::util::test_runner::TestOptions {
                paths,
                filter,
                fail_fast,
                verbose,
                list,
                no_progress,
                json,
                parallel,
            };
            match yaoxiang::util::test_runner::run_test_command(&options) {
                Ok(0) => {}
                Ok(_) => ::std::process::exit(1),
                Err(e) => {
                    eprintln!("{e}");
                    ::std::process::exit(1);
                }
            }
        }
        Commands::Eval { code } => {
            let source = if code == "-" {
                let mut buf = String::new();
                std::io::stdin()
                    .read_to_string(&mut buf)
                    .context("Failed to read from stdin")?;
                buf
            } else {
                code
            };
            yaoxiang::eval_code(&source).context("Failed to evaluate code")?;
        }
        Commands::Check {
            paths,
            exclude,
            allow,
            json,
            color,
            no_progress,
            deny_warnings,
            deny_shadowing,
            verify,
        } => {
            let use_colors = match color {
                ColorChoice::Always => true,
                ColorChoice::Never => false,
                ColorChoice::Auto => std::io::stderr().is_terminal(),
            };

            match run_check_command_once(
                &paths,
                &exclude,
                &allow,
                json,
                use_colors,
                no_progress,
                deny_shadowing,
                verify.map(Into::into),
            ) {
                Ok((error_count, warning_count)) => {
                    if error_count > 0 || (deny_warnings && warning_count > 0) {
                        ::std::process::exit(1);
                    }
                }
                Err(e) => {
                    eprintln!("{}", e);
                    if e.to_string().contains("No .yx files found") {
                        ::std::process::exit(2);
                    }
                    return Err(e);
                }
            }
        }
        Commands::Format {
            file,
            dry_run,
            write,
            no_verify,
            stdout: _,
            indent,
            line_width,
            use_tabs,
            single_quote,
        } => {
            // 1. Load user config
            // #520：用户配置存在但不可读 = 显式报错退出（消息带配置文件路径 +
            // toml 行号），不再 unwrap_or_default() 静默回退；无配置文件路径
            // （XDG_CONFIG_HOME / HOME / APPDATA 均不可定位）= 合法默认，
            // 与 load_user_config 同口径
            let user_config = match yaoxiang::util::config::user_config_path() {
                Some(path) => yaoxiang::util::config::load_user_config_from(&path)
                    .with_context(|| format!("读取用户配置 {} 失败", path.display()))?,
                None => yaoxiang::util::config::UserConfig::default(),
            };

            // 2. Load project config (current directory)
            // #520：与 Run 臂同款——存在但不可读 = 显式报错，不存在 = 默认
            let project_config = yaoxiang::util::config::load_project_config_from(
                std::path::Path::new("yaoxiang.toml"),
            )
            .with_context(|| "读取项目配置 yaoxiang.toml 失败")?
            .fmt;

            // 3. Start with user config as base
            let mut options = yaoxiang::formatter::FormatOptions::from(&user_config.fmt);

            // 4. Override with project config (only non-None values)
            if let Some(lw) = project_config.line_width {
                options.line_width = lw;
            }
            if let Some(w) = project_config.indent_width {
                options.indent_width = w;
            }
            if let Some(ut) = project_config.use_tabs {
                options.use_tabs = ut;
            }
            if let Some(sq) = project_config.single_quote {
                options.single_quote = sq;
            }
            if let Some(si) = project_config.sort_imports {
                options.sort_imports = si;
            }

            // 5. Override with CLI args (highest priority)
            if let Some(w) = indent {
                options.indent_width = w;
            }
            if let Some(lw) = line_width {
                options.line_width = lw;
            }
            if use_tabs {
                options.use_tabs = true;
            }
            if single_quote {
                options.single_quote = true;
            }

            // 6. Apply CLI overrides
            if no_verify {
                options.verify = false;
            }

            let result = match run_format_command(&file, &options, dry_run, write) {
                Ok(result) => result,
                Err(e) => {
                    eprintln!("{}", e);
                    if e.to_string().contains("No .yx files found") {
                        ::std::process::exit(2);
                    }
                    return Err(e);
                }
            };
            if dry_run && result.needs_formatting {
                ::std::process::exit(2);
            }
        }
        Commands::Dump { file } => {
            dump_bytecode(&file).with_context(|| format!("Failed to dump: {}", file.display()))?;
        }
        Commands::Build {
            file,
            emit,
            output,
            debug_info,
            opt_level,
            link_search,
            link_lib,
        } => match emit {
            EmitKind::Bytecode => {
                if opt_level.is_o2() {
                    anyhow::bail!(
                        "--opt-level O2 requires --emit exe; bytecode has no optimization level"
                    );
                }
                if !link_search.is_empty() || !link_lib.is_empty() {
                    anyhow::bail!(
                        "--link-search and --link-lib require --emit exe; bytecode builds do not invoke a native linker"
                    );
                }
                let output_path = output.unwrap_or_else(|| {
                    let mut path = file.clone();
                    path.set_extension("42");
                    path
                });
                yaoxiang::build_bytecode_with_options(&file, &output_path, debug_info)
                    .with_context(|| format!("Failed to build bytecode: {}", file.display()))?;
            }
            EmitKind::Exe => {
                let optimize = opt_level.is_o2();
                let output_path = output.unwrap_or_else(|| {
                    let mut path = file.clone();
                    path.set_extension("");
                    path
                });
                if output_path == file {
                    anyhow::bail!("native output would overwrite the source; pass -o FILE");
                }
                let project_root = yaoxiang::find_project_root(&file);
                if let Some(root) = project_root {
                    // #471：项目 native 路径与 run/check 一样灌入 yaoxiang.toml
                    // 的编译配置；项目根由入口向上查找（B-i）。
                    let project_config = yaoxiang::util::config::load_project_config_from(
                        &root.join("yaoxiang.toml"),
                    )
                    .with_context(|| "读取项目配置 yaoxiang.toml 失败")?;
                    yaoxiang::build_native_project_with_link_options(
                        &file,
                        &output_path,
                        debug_info,
                        optimize,
                        project_config.compile_config(),
                        &link_search,
                        &link_lib,
                    )
                    .with_context(|| {
                        format!("Failed to build native executable: {}", file.display())
                    })?;
                } else {
                    yaoxiang::build_native_with_link_options(
                        &file,
                        &output_path,
                        debug_info,
                        optimize,
                        &link_search,
                        &link_lib,
                    )
                    .with_context(|| {
                        format!("Failed to build native executable: {}", file.display())
                    })?;
                }
            }
        },
        Commands::Explain { code, json, lang } => {
            // 语言优先级：explain 自己的 --lang > 顶层 -L/--lang > YAOXIANG_LANG
            // > 默认。顶层 -L 已在 main 开头写进 YAOXIANG_LANG，故子命令未显式
            // 给 --lang 时传 None，交由 render_explain_output 走 error_lang()。
            let lang_code = lang.map(Into::<String>::into);
            if let Some(output) = render_explain_output(&code, json, lang_code.as_deref())? {
                println!("{}", output);
            } else {
                eprintln!("Unknown error code: {}", code);
                std::process::exit(1);
            }
        }
        Commands::Repl => {
            let mut repl = Repl::new().context("Failed to initialize REPL")?;
            repl.run().context("REPL exited with error")?;
        }
        Commands::Init { name, lib } => {
            let options = package::commands::init::InitOptions { lib };
            match name {
                Some(name) => {
                    package::commands::init::exec(&options, &name)
                        .context("Failed to initialize project")?;
                }
                None => {
                    package::commands::init::exec_here(&options)
                        .context("Failed to initialize project")?;
                }
            }
        }
        Commands::Add {
            dep,
            version,
            git,
            path,
            dev,
            trust,
        } => {
            package::commands::add::exec(
                &dep,
                version.as_deref(),
                git.as_deref(),
                path.as_deref(),
                dev,
                trust,
            )
            .context("Failed to add dependency")?;
        }
        Commands::Rm { dep, dev } => {
            package::commands::rm::exec(&dep, dev).context("Failed to remove dependency")?;
        }
        Commands::Update { pkg, trust } => {
            let trust = build_trust_decision(trust);
            if let Some(name) = pkg {
                package::commands::update::exec_single_in(
                    &std::env::current_dir().context("Failed to get current directory")?,
                    &name,
                    &trust,
                )
                .context("Failed to update dependency")?;
            } else {
                package::commands::update::exec(&trust).context("Failed to update dependencies")?;
            }
        }
        Commands::Install { trust } => {
            let trust = build_trust_decision(trust);
            package::commands::install::exec(&trust).context("Failed to install dependencies")?;
        }
        Commands::List => {
            package::commands::list::exec().context("Failed to list dependencies")?;
        }
        Commands::Outdated => {
            package::commands::outdated::exec().context("Failed to check outdated dependencies")?;
        }
        Commands::Clean => {
            package::commands::clean::exec().context("Failed to clean project")?;
        }
        Commands::Cache {
            command: CacheCommand::Clean,
        } => {
            package::commands::cache::clean().context("Failed to clean package cache")?;
        }
        Commands::Workspace {
            command: WorkspaceCommand::List,
        } => {
            package::commands::workspace::list().context("Failed to list workspace")?;
        }
        Commands::Workspace {
            command: WorkspaceCommand::Add { path, as_key },
        } => {
            package::commands::workspace::add(&path, as_key.as_deref())
                .context("Failed to add workspace member")?;
        }
        Commands::Workspace {
            command: WorkspaceCommand::Remove { key },
        } => {
            package::commands::workspace::remove(&key)
                .context("Failed to remove workspace member")?;
        }
        Commands::Publish {
            dry_run,
            github,
            no_test,
        } => {
            package::commands::publish::exec(package::commands::publish::PublishArgs {
                dry_run,
                github,
                no_test,
            })
            .context("Failed to publish package")?;
        }
        Commands::Lsp { .. } => {
            // LSP 服务器使用 stderr 记录日志（stdout 用于 JSON-RPC 通信）
            yaoxiang::lsp::run_lsp_server().context("LSP server error")?;
        }
        Commands::Mcp { project_root, .. } => {
            // MCP 服务器使用 stderr 记录日志（stdout 专供 stdio JSON-RPC 2.0 通信）
            yaoxiang::mcp::run_mcp_server(project_root).context("MCP server error")?;
        }
        Commands::Bindgen {
            header,
            lib,
            output,
            target,
            lib_var,
            preprocess,
            include_dirs,
        } => {
            let target_abi = yaoxiang::bindgen::TargetAbi::parse(&target)?;
            let config = yaoxiang::bindgen::BindgenConfig {
                header,
                lib,
                output: output.clone(),
                target: target_abi,
                lib_var,
                preprocess,
                include_dirs,
            };
            let generated = yaoxiang::bindgen::generate_bindings(&config)
                .context("Failed to generate C FFI bindings")?;
            if let Some(out_path) = output {
                eprintln!(
                    "Generated {} (target={}, opaques={}, structs={}, functions={}, skipped={})",
                    out_path.display(),
                    generated.target.triple(),
                    generated.opaque_count,
                    generated.struct_count,
                    generated.function_count,
                    generated.skipped.len()
                );
            } else {
                print!("{}", generated.code);
            }
        }
    }

    Ok(())
}
