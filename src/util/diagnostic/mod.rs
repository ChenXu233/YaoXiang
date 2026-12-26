//! 统一诊断系统
//!
//! 提供错误处理、诊断渲染和源码位置跟踪
//!
//! # 模块结构
//!
//! - diagnostic - 诊断数据结构 (Diagnostic, Severity)
//! - codes - 错误码注册表
//! - emitter - 诊断输出渲染器
//! - suggest - 智能建议引擎
//! - collect - 错误收集器
//! - result - 统一 Result 类型
//!
//! # 示例
//!
//! ```ignore
//! use yaoxiang::util::diagnostic::{Diagnostic, TextEmitter};
//!
//! let emitter = TextEmitter::new();
//! let output = emitter.render(&diagnostic, &source_file);
//! println!("{}", output);
//! ```

pub mod codes;
pub mod collect;
pub mod command;
pub mod emitter;
pub mod error;
#[macro_use]
pub mod error_macro;
pub mod result;
pub mod suggest;

// 重新导出
pub use codes::builder::{current_span, push_current_span, SpanGuard};
pub use codes::{DiagnosticBuilder, ErrorCategory, ErrorCodeDefinition, ErrorInfo, I18nRegistry};
pub use collect::ErrorCollector;
pub use command::render_explain_output;
#[cfg(feature = "cli")]
pub use command::run_check_command_once;
pub use emitter::{EmitterConfig, JsonEmitter, TextEmitter};
pub use error::{Counterexample, Diagnostic, Severity};
pub use result::Result;
pub use suggest::SuggestionEngine;

// 渲染器
use crate::util::span::{DebugSpan, SourceFile, SourceMap};
use std::collections::HashMap;

/// 单个检查诊断（包含所属文件）
#[derive(Debug, Clone)]
pub struct CheckDiagnostic {
    pub file: String,
    pub diagnostic: Diagnostic,
}

/// `yaoxiang check` 的聚合结果
#[derive(Debug, Default)]
pub struct CheckResult {
    pub diagnostics: Vec<CheckDiagnostic>,
    pub source_files: HashMap<String, SourceFile>,
    pub error_count: usize,
    pub warning_count: usize,
}

impl CheckResult {
    /// 按码抑制诊断（issue #499 `--allow`，用户 2026-10-24 裁决 A）。
    ///
    /// 抑制语义 = 对用户**完全不可见**：诊断从结果中移除，且与
    /// `push_diagnostic` 的记账规则**对称递减**对应计数（同一桶位 +1 的逆
    /// 操作，不复制第二份 severity→计数映射）。消费方因此一致地看不到被抑制
    /// 的码：文本/JSON 输出、`--deny-warnings` 与 `--deny-shadowing` 的升级
    /// 判定、返回给调用方的计数。
    ///
    /// Error 级诊断不可抑制：`--allow` 是 W 码抑制机制，错误不可被 CLI 旗标
    /// 静音。W 族码可被发射点显式升为 Error（唯一组合 W1090，见
    /// `codes/w1xxx.rs` 的码族与发射级别解耦注释），此处按**发射级别**判定。
    ///
    /// `codes` 为空 = 无操作（不带 `--allow` 的调用零行为变化）。
    pub fn suppress_codes(
        &mut self,
        codes: &[String],
    ) {
        if codes.is_empty() {
            return;
        }
        let mut kept = Vec::with_capacity(self.diagnostics.len());
        for entry in self.diagnostics.drain(..) {
            let suppressed = entry.diagnostic.severity != Severity::Error
                && codes.iter().any(|code| code == &entry.diagnostic.code);
            if suppressed {
                // guard 已排除 Error 级 ⇒ 恒为 warning_count 桶（push_diagnostic
                // 记账规则的对称面）
                self.warning_count -= 1;
            } else {
                kept.push(entry);
            }
        }
        self.diagnostics = kept;
    }
}

/// 渲染编译错误
///
/// 从错误消息解析并渲染为 Rust 风格的诊断输出
pub fn render_compile_error(
    error: &str,
    source_file: &SourceFile,
    diagnostic: Option<&Diagnostic>,
) -> String {
    let emitter = TextEmitter::new();

    // 如果有诊断信息，使用它；否则从消息解析
    let diagnostic = match diagnostic {
        Some(d) => d.clone(),
        None => parse_compile_error(error),
    };

    emitter.render_with_source(&diagnostic, Some(source_file))
}

/// 解析编译错误为诊断信息（通过注册表路径）
pub fn parse_compile_error(error: &str) -> Diagnostic {
    ErrorCodeDefinition::internal_error(error).build()
}

/// 渲染运行时错误（带源码高亮）
pub fn render_runtime_error(
    error: &crate::backends::ExecutorError,
    module: &crate::middle::bytecode::BytecodeModule,
    sources: Option<&SourceMap>,
) -> String {
    let emitter = TextEmitter::new();

    let primary_frame = error.stack_trace().and_then(|stack| stack.first());
    let primary_span = primary_frame
        .and_then(|frame| resolve_runtime_span(module, frame))
        .filter(|span| !span.is_dummy());

    let primary_source = primary_span.and_then(|ds| sources.and_then(|sm| sm.get(ds.file_id)));
    let diagnostic = build_runtime_diagnostic(error, module, primary_frame, primary_span);

    let mut output = emitter.render_with_source(&diagnostic, primary_source);
    let stack_text = format_runtime_stack_trace(error, module, sources);
    if !stack_text.is_empty() {
        output.push('\n');
        output.push_str(&stack_text);
    }

    output
}

/// 反查某帧里某个槽位的源码变量名。
///
/// 名字来自 .42 调试段的 `function_local_names`（v2 起）与
/// `global_names`（v3 起）；更早产物没有对应名字表，返回 None，
/// 渲染层退化为只给数值。
/// 把「索引所在的寄存器号」回溯成源码变量名。
///
/// 为什么需要回溯：`a[idx]` 生成的是
/// `LoadLocal tmp, idx` → `LoadElement dst, a, tmp`，
/// 抛错点看到的寄存器是临时槽 `tmp`，而名字挂在 `idx` 上。
/// 这里沿指令流向前找最后一次写该寄存器的 `LoadLocal`（局部）或
/// `LoadGlobal`（顶层绑定，走全局槽位名表），取它的源槽位；
/// 若该源槽位本身也没有名字（链式临时），就退化为 None。
///
/// 只做一步回溯是有意为之：再多就是在诊断层重写寄存器分配分析，
/// 而一步足以覆盖用户手写变量的常见形态。
fn resolve_index_var_name(
    module: &crate::middle::bytecode::BytecodeModule,
    frame: &crate::backends::StackFrame,
    index_reg: usize,
) -> Option<String> {
    let func = module
        .functions
        .iter()
        .find(|f| f.name == frame.function_name)?;

    // 先看该寄存器自身是否就是具名局部（有些形态直接原地使用）
    if let Some(name) = func.local_names.get(&index_reg) {
        return Some(name.clone());
    }

    // 否则向前找最后一次写它的载入指令，取其源槽位名。
    // 局部与全局共用一段回溯：顶层语句里的索引变量是全局槽位
    // （Script 模式 `i = 5` 编进 `__yx_module_init` 的 StoreGlobal），
    // 只认 LoadLocal 会让顶层形态永远追不到名字（#368）。
    let upto = frame.ip.min(func.instructions.len());
    for instr in func.instructions[..upto].iter().rev() {
        match instr {
            crate::middle::bytecode::BytecodeInstr::LoadLocal { dst, local_idx }
                if dst.0 as usize == index_reg =>
            {
                return func.local_names.get(&(*local_idx as usize)).cloned();
            }
            crate::middle::bytecode::BytecodeInstr::LoadGlobal { dst, global_idx }
                if dst.0 as usize == index_reg =>
            {
                return module.global_names.get(&(*global_idx as usize)).cloned();
            }
            _ => {}
        }
    }
    None
}

fn resolve_runtime_span(
    module: &crate::middle::bytecode::BytecodeModule,
    frame: &crate::backends::StackFrame,
) -> Option<DebugSpan> {
    module
        .functions
        .iter()
        .find(|f| f.name == frame.function_name)
        .and_then(|f| f.debug_map.get(&frame.ip).copied())
}

fn build_runtime_diagnostic(
    error: &crate::backends::ExecutorError,
    module: &crate::middle::bytecode::BytecodeModule,
    primary_frame: Option<&crate::backends::StackFrame>,
    primary_span: Option<DebugSpan>,
) -> Diagnostic {
    use crate::backends::ExecutorError;

    let builder = match error {
        ExecutorError::FunctionNotFound(name, _) => {
            ErrorCodeDefinition::runtime_function_not_found(name.as_str())
        }
        ExecutorError::DivisionByZero(expr, _) => {
            // #282：表达式由变体携带（原从 primary_span 提取，失败时 <unknown>）
            let expr = if expr.is_empty() {
                "<unknown>"
            } else {
                expr.as_str()
            };
            ErrorCodeDefinition::division_by_zero(expr)
        }
        ExecutorError::Runtime(message, _) => ErrorCodeDefinition::runtime_error(message.as_str()),
        ExecutorError::Type(message, _) => ErrorCodeDefinition::runtime_error(message.as_str()),
        ExecutorError::Spawn(error, _) => {
            let message = error.to_string();
            ErrorCodeDefinition::runtime_error(message.as_str())
        }
        ExecutorError::Scheduler(error, _) => {
            let message = error.to_string();
            ErrorCodeDefinition::runtime_error(message.as_str())
        }
        ExecutorError::Cancelled { message, .. } => {
            ErrorCodeDefinition::runtime_error(message.as_str())
        }
        // limit 来自错误变体携带的真实上限（单点事实源是
        // `ExecutorConfig::max_stack_depth`），不再恒传 0。
        ExecutorError::StackOverflow { limit, .. } => ErrorCodeDefinition::stack_overflow(*limit),
        // #280：专用变体映射专用码，不再落通用 E6007
        ExecutorError::IndexOutOfBounds {
            max,
            index,
            index_slot,
            ..
        } => {
            let def = ErrorCodeDefinition::runtime_index_out_of_bounds(*max, *index);
            // 索引来自具名变量时补上变量名：`idx` 越界比 `10` 越界更好定位。
            // 临时寄存器（无源码名）与 v1 产物（无名字表）都自然落空 → 不加该子句。
            // 用追加而非模板参数：模板参数在无名字时会留下空的 "（变量）"。
            let name = index_slot
                .and_then(|reg| primary_frame.map(|f| (reg, f)))
                .and_then(|(reg, frame)| resolve_index_var_name(module, frame, reg))
                .unwrap_or_default();
            if name.is_empty() {
                return finish(def, primary_span);
            }
            let mut d = finish(def, primary_span);
            d.message = format!("{} ({name})", d.message);
            return d;
        }
        // #299 §4: 键缺失映射专用码 E6008
        ExecutorError::KeyNotFound { key, .. } => ErrorCodeDefinition::key_not_found(key.as_str()),
        ExecutorError::AssertionFailed(msg, _) => {
            ErrorCodeDefinition::assertion_failed(msg.as_str())
        }
        other => ErrorCodeDefinition::runtime_error(&other.to_string()),
    };

    finish(builder, primary_span)
}

/// 给 builder 挂上位置并构建。
fn finish(
    mut builder: DiagnosticBuilder,
    primary_span: Option<DebugSpan>,
) -> Diagnostic {
    if let Some(span) = primary_span {
        builder = builder.at(span.span);
    }
    builder.build()
}

/// 深栈回显：保留的前导帧数（issue #448）。
const STACK_TRACE_HEAD_FRAMES: usize = 16;
/// 深栈回显：保留的末尾帧数（末尾 = 最靠近触发点之外的收尾链）。
const STACK_TRACE_TAIL_FRAMES: usize = 8;

/// 回显单个栈帧（`#327`：用户面向输出不暴露字节码 ip）。
fn format_stack_frame(
    frame: &crate::backends::StackFrame,
    module: &crate::middle::bytecode::BytecodeModule,
    sources: Option<&SourceMap>,
) -> String {
    if let Some(ds) = resolve_runtime_span(module, frame).filter(|s| !s.is_dummy()) {
        let loc = match sources.and_then(|sm| sm.get(ds.file_id)) {
            Some(sf) => format!(
                "{}:{}:{}",
                sf.name, ds.span.start.line, ds.span.start.column
            ),
            None => format!("{}:{}", ds.span.start.line, ds.span.start.column),
        };
        format!("  at {} ({})\n", frame.function_name, loc)
    } else {
        format!("  at {}\n", frame.function_name)
    }
}

/// 渲染运行时栈回溯。
///
/// **深栈受控回显**（issue #448）：帧数超过「首段 + 末段」阈值时，
/// 只回显首尾两段并用一行计数省略中间——E6004 首次可达后曾把完整 1024 帧
/// 全量打印（stderr 1035 行），既淹没真正的线索也放大了输出。
/// 阈值以内**逐帧回显**：浅栈输出与修复前逐字节相同（既有断言不放宽）。
fn format_runtime_stack_trace(
    error: &crate::backends::ExecutorError,
    module: &crate::middle::bytecode::BytecodeModule,
    sources: Option<&SourceMap>,
) -> String {
    let Some(stack) = error.stack_trace() else {
        return String::new();
    };

    let mut out = String::from("stack trace:\n");
    let total = stack.len();
    let deep = total > STACK_TRACE_HEAD_FRAMES + STACK_TRACE_TAIL_FRAMES;
    let head_len = if deep { STACK_TRACE_HEAD_FRAMES } else { total };
    for frame in &stack[..head_len] {
        out.push_str(&format_stack_frame(frame, module, sources));
    }
    if deep {
        out.push_str(&format!(
            "  … 省略 {} 帧 …\n",
            total - STACK_TRACE_HEAD_FRAMES - STACK_TRACE_TAIL_FRAMES
        ));
        for frame in &stack[total - STACK_TRACE_TAIL_FRAMES..] {
            out.push_str(&format_stack_frame(frame, module, sources));
        }
    }
    out
}

/// RFC-029: 判断文件是否位于一个 yaoxiang 项目内（沿目录向上查找 yaoxiang.toml）。
fn in_yaoxiang_project(file: &std::path::Path) -> bool {
    let mut dir = file.parent();
    while let Some(d) = dir {
        if d.join("yaoxiang.toml").exists() {
            return true;
        }
        dir = d.parent();
    }
    false
}

/// 把 `io::Error` 渲染成**与运行环境语言无关**的固定描述。
///
/// `io::Error` 的 `Display` 由操作系统本地化——中文 Windows 上是
/// 「系统找不到指定的文件。」「拒绝访问。」——它不是 `locales/*.json`
/// 的一部分，直接拼进用户可见消息会让 `-L` / `YAOXIANG_LANG` 选定的
/// 语言在这些错误上失效（本地化体检 B2）。
///
/// 这里按 `ErrorKind` 归一为固定短语，并保留平台错误码用于排查
/// （`os error 2` / `os error 5` 与语言无关）。真正的多语言化需要把每个
/// kind 映射到一个 locale 键，属另一批次。
pub fn io_error_reason(e: &std::io::Error) -> String {
    let reason = match e.kind() {
        std::io::ErrorKind::NotFound => "file not found",
        std::io::ErrorKind::PermissionDenied => "permission denied",
        std::io::ErrorKind::AlreadyExists => "already exists",
        std::io::ErrorKind::InvalidData => "invalid data (not valid UTF-8 text)",
        _ => "I/O error",
    };
    match e.raw_os_error() {
        Some(code) => format!("{reason} (os error {code})"),
        None => reason.to_string(),
    }
}

/// `run_file_with_diagnostics` 的运行结局。
///
/// 「跑完了」与「跑完了但文件绑定的 `main` 一次都没跑」在用户可见行为上不同：
/// 后者在 rootless 形态（文件不在 yaoxiang 项目内）下是 CI 假成功——顶层语句
/// 跑了、`main` 的体从未执行（#476）。既有两行提示仍由本模块打印，退出码归
/// 调用方：CLI 的 `run` 取 1（与「运行期错误 = 1」同族；2 保留给 CLI/配置用法错）。
///
/// 不与 `driver::DriverOutcome`、`backends::runtime::TaskOutcome` 复用：前者
/// 描述 driver 管线进度、后者描述并发任务完成态，都不携带「进程退出码待定」
/// 这一 CLI 层语义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    /// 程序按其语义跑完，无待上报的结局
    Completed,
    /// rootless 形态下定义了 `main` 却未调用（既有两行提示已打印）
    ScriptMainNeverCalled,
}

/// 运行文件并美化错误输出
///
/// # 参数
/// - `file`: 源文件路径
/// - `config`: 编译配置（单态化/死代码闸门）——run 与 check 两条 CLI 链都由
///   调用方从 cwd 的 yaoxiang.toml 读出后传入（#471）；无配置来源的库调用方传
///   `CompileConfig::default()`
///
/// # 返回
/// 成功返回本次运行的结局 [`RunOutcome`]（rootless 形态下「定义了 `main` 却未调用」
/// 的提示已在本函数内打印，调用方只需据此决定退出码，见 #476）；失败返回错误
/// （错误文本已渲染或包装完毕）。
pub fn run_file_with_diagnostics(
    file: &std::path::PathBuf,
    runtime_mode: &str,
    workers: usize,
    config: crate::frontend::config::CompileConfig,
) -> anyhow::Result<RunOutcome> {
    use crate::middle::passes::codegen::CodegenContext;

    // 通过文件头魔数判定字节码 vs 源码
    // 内容即身份：不依赖文件名，cat dist.42 > out.bin 也能执行
    // probe I/O 错误退化为源码路径（read_to_string 产生更好的错误信息）
    if crate::middle::bytecode::file::BytecodeFile::probe(file).unwrap_or(false) {
        let bytecode_file = crate::middle::bytecode::file::BytecodeFile::load(file)
            .map_err(|e| anyhow::anyhow!("Failed to load bytecode file: {}", e))?;
        let bytecode_module = crate::middle::bytecode::BytecodeModule::from(bytecode_file);

        // #327：贯通 debug_section.sources——带 --debug-info 构建的 .42 直跑时
        // 也能渲染栈帧源码上下文；无 DebugSection 时为 None，行为同前
        let debug_sources = bytecode_module.debug_sources.as_ref();
        exec_module(&bytecode_module, runtime_mode, workers, debug_sources)?;
        // .42 直跑没有源码单元，也就没有「rootless 定义 main 未调用」这一形态
        return Ok(RunOutcome::Completed);
    }

    let source = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            return Err(anyhow::anyhow!(
                "Failed to read file {}: {}",
                file.display(),
                io_error_reason(&e)
            ));
        }
    };

    let source_name = file.display().to_string();
    let mut sources = SourceMap::new();
    // 兜底占位：下方按 module.source_files 重建前的初始表（编排产物恒非空时
    // 被整体替换；保留初始项只是防御）
    sources.add_file(source_name, source);

    // RFC-029 + 4.10.3：项目内与 standalone 统一走多文件编排（compile_project）
    // ——standalone（无项目根）的相对 use 沿导入者目录解析，与 check 同源
    //（4.2.5 裁决 A 的 run 半边）；Script 语义（顶层语句即程序主体、不自动调
    // main）由 rootless 驱动：driver 侧 ir_gen 的 script_mode 与 Linking 的
    // entry_function 门控都以无项目根为开关。产物统一为 ModuleIR，复用下方
    // 同一套 codegen + 执行路径（保留 runtime/workers 配置）。
    let script_mode = !in_yaoxiang_project(file);
    let (module, warnings) =
        match crate::frontend::module::orchestrator::compile_project(file, config) {
            Ok(built) => built,
            Err(e) => {
                // 结构化诊断按其来源文件渲染，不再包成 E8001
                render_orchestrator_error(&e);
                return Err(anyhow::anyhow!("Compilation failed"));
            }
        };
    // 编译期警告按定义文件渲染到 stderr（非阻断——退出码仍由
    // 执行结果决定）。与 `yaoxiang check` 同源：同一 `TextEmitter` + 同一
    // 逐文件通道，本函数只做输出，不做任何过滤判决。
    emit_compile_warnings(&warnings);

    let mut outcome = RunOutcome::Completed;

    {
        // #413：Script 模式（项目外单文件）不自动执行 main——T4 决议
        // （codegen find_entry_point）：无 manifest 就没有入口概念，顶层
        // 语句即程序主体，自动执行会与显式 main() 双跑（#356）。但静默
        // 成功有欺骗性：main 定义了却完全惰性（未调用、值型块体也未在
        // 初始化期求值）时给出显式提示；值型块体已求值的不再提示——
        // 无调用它也已经执行，且照提示补 main() 只会编译报错（E1065，
        // Void 不可调用）（#422 UX 对账）。
        // 键控（4.10.3）：统一编排后 ModuleIR 恒带 source_files，原
        // `source_files.is_empty()` 标记随之失效——改由调用点的项目
        // 探针（script_mode）驱动；限定名形态下 main 的函数名是
        // `{entry_key}.main`。
        if script_mode && script_main_never_called(&module, &qualified_main_name(file)) {
            eprintln!(
                    "提示：当前以 script 模式运行（文件不在 yaoxiang 项目内），顶层语句即程序主体，不会自动执行 main。"
                );
            eprintln!(
                    "提示：文件中定义的 main 未被调用——如需运行，请在文件中显式调用 main()，或使用 `yaoxiang init` 建项目后运行。"
                );
            // #476（D 类对外面，取值 1）：只把结局交给调用方定退出码——文案不动、
            // 不新增第二条诊断，进程内已打印的仍是上面两行
            outcome = RunOutcome::ScriptMainNeverCalled;
        }
        // 多文件模式（#252）：按 orchestrator 发现顺序重建 SourceMap，
        // 使索引与 debug span 的 file_id 对齐。读不到文件也要占位，保持索引稳定。
        if !module.source_files.is_empty() {
            let mut multi = SourceMap::new();
            for path in &module.source_files {
                // #327：嵌入 std 虚拟路径（<std/test>）读盘必失败，回填嵌入源文本，
                // 使错误落在 std 模块内时也能渲染真实片段
                let content = match crate::std::yx_sources::embedded_source_by_virtual_path(path) {
                    Some(src) => src.to_string(),
                    None => std::fs::read_to_string(path).unwrap_or_default(),
                };
                multi.add_file(path.clone(), content);
            }
            sources = multi;
        }
        // Generate bytecode
        // #327：debug_map 默认生成——运行时错误默认携带栈帧与源码上下文，
        // 不再有"无位置"的运行时错误形态
        // keep_debug_info 必须一并开启：ip→span 与局部变量名都在调试段里，
        // 只生成不保留等于白做（E6003 只能报数值、报不出是哪个变量越界）。
        let mut ctx = CodegenContext::new(module);
        ctx.set_generate_debug_info(true);
        ctx.set_keep_debug_info(true);
        let bytecode_file = ctx
            .generate()
            .map_err(|e| anyhow::anyhow!("Codegen failed: {:?}", e))?;
        let bytecode_module = crate::middle::bytecode::BytecodeModule::from(bytecode_file);

        // Execute
        exec_module(&bytecode_module, runtime_mode, workers, Some(&sources))?;
    }

    Ok(outcome)
}

/// 限定名形态下 main 的函数键（`{entry_key}.main`）——4.10.3 统一编排后
/// 函数按单元键限定（与 driver 的入口键同一实现 `entry_module_key`）。
fn qualified_main_name(file: &std::path::Path) -> String {
    format!(
        "{}.main",
        crate::frontend::module::orchestrator::entry_module_key(file)
    )
}

/// #413：Script 模式提示判定——文件绑定了 `main`，且模块初始化序列既没有对它
/// 的直接调用、也没有在初始化期**求值过它的值**。
///
/// 命名形态（4.10.3）：统一编排后顶层绑定按单元键限定——函数形态的
/// main 在 merged IR 里叫 `{entry_key}.main`（顶层调用名同形限定），值
/// 形态的全局槽位同样限定为 `{entry_key}.main`（实测 IR）。裸 `main`
/// 作为防御形态保留（管线产物/历史形状）。
///
/// 顶层 `main()` 调用在 init 中是 `Call { func: Const(String("main")), .. }`
/// （调用目标以名字常量编码，见 ir_gen 的 Call 生成）；定义本身
/// （`main = () => {...}`）不产生对 main 的 Call。经别名中转的间接调用
/// （`f = main; f()`）识别不出——提示是尽力而为的辅导信息，不是诊断。
///
/// 值型 main 的两种形态必须区分（#422 UX 对账）：`main = { 块体 }` 的块体
/// 在初始化期内联求值、末尾 `Store` 写回 main 的全局槽——**无调用也已执行**
/// （实测：块体内的 print 照常输出），提示"未被调用"是误导；且此时 main 槽位
/// 存的是块体的求值结果（Void），照提示补 `main()` 直接编译报错（E1065
/// 「void is not callable」），不是双跑。而 `main = () => {...}` 存的是
/// `MakeClosure` 的新闭包，体仍惰性，提示保留（补 `main()` 恰好跑一次）。
/// 判别：main 槽位的 `Store` 源寄存器若由本 init 段的 `MakeClosure` 写出则
/// 视为惰性，否则视为已在初始化期求值。
fn script_main_never_called(
    module: &crate::middle::ModuleIR,
    qualified_main: &str,
) -> bool {
    use crate::middle::ir::ir::{ConstValue, Instruction, Operand};
    use std::collections::HashSet;

    let defines_main = module
        .functions
        .iter()
        .any(|f| f.name == "main" || f.name == qualified_main)
        || module
            .globals
            .iter()
            .any(|g| g.name == "main" || g.name == qualified_main);
    if !defines_main {
        return false;
    }
    let top_level_call = module.init.iter().any(|inst| match inst {
        Instruction::Call { func, .. } => {
            matches!(
                func,
                Operand::Const(ConstValue::String(name))
                    if name == "main" || name == qualified_main
            )
        }
        _ => false,
    });
    if top_level_call {
        return false;
    }
    // 值型 main 已在初始化期求值 → 不提示（效果已发生，补调用会双跑）
    let Some(main_slot) = module
        .globals
        .iter()
        .find(|g| g.name == "main" || g.name == qualified_main)
        .map(|g| g.index)
    else {
        return true; // main 是函数形态（未调用即死码），提示成立
    };
    let closure_regs: HashSet<usize> = module
        .init
        .iter()
        .filter_map(|inst| match inst {
            Instruction::MakeClosure {
                dst: Operand::Local(reg),
                ..
            } => Some(*reg),
            _ => None,
        })
        .collect();
    let evaluated_at_init = module.init.iter().any(|inst| match inst {
        Instruction::Store {
            dst: Operand::Global(idx),
            src,
            ..
        } => *idx == main_slot && !matches!(src, Operand::Local(reg) if closure_regs.contains(reg)),
        _ => false,
    });
    !evaluated_at_init
}

/// 解析运行时模式字符串（"full" 历史别名等价 Standard，work-stealing 从未实现）
fn parse_runtime_mode(mode: &str) -> crate::backends::runtime::RuntimeMode {
    match mode {
        "standard" | "full" => crate::backends::runtime::RuntimeMode::Standard,
        _ => crate::backends::runtime::RuntimeMode::Embedded,
    }
}

/// workers=0 时自动检测 CPU 核心数
fn effective_workers(workers: usize) -> usize {
    if workers > 0 {
        workers
    } else {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
    }
}

/// 执行字节码模块（配置运行时 + 渲染运行时错误）
fn exec_module(
    module: &crate::middle::bytecode::BytecodeModule,
    runtime_mode: &str,
    workers: usize,
    sources: Option<&SourceMap>,
) -> anyhow::Result<()> {
    let mut interp = crate::backends::interpreter::Interpreter::new();
    interp.set_runtime_config(crate::backends::runtime::RuntimeConfig {
        mode: parse_runtime_mode(runtime_mode),
        workers: effective_workers(workers),
    });
    let mut executor: Box<dyn crate::backends::Executor> = Box::new(interp);
    if let Err(e) = executor.execute_module(module) {
        eprintln!();
        let output = render_runtime_error(&e, module, sources);
        eprintln!("{}", output);
        return Err(anyhow::anyhow!("Runtime error"));
    }
    Ok(())
}

/// 渲染编排器错误：TypeCheck/Compile 携带结构化诊断（span 相对其来源文件），
/// 按该文件内容渲染带源码高亮的错误；其余变体（Parse/Io/Collision）直接 Display。
fn render_orchestrator_error(e: &crate::frontend::module::orchestrator::OrchestratorError) {
    use crate::frontend::module::orchestrator::OrchestratorError;

    let (path, diagnostics) = match e {
        OrchestratorError::TypeCheck {
            path, diagnostics, ..
        }
        | OrchestratorError::Compile {
            path, diagnostics, ..
        } => (path, diagnostics),
        other => {
            eprintln!();
            eprintln!("{}", other);
            return;
        }
    };

    eprintln!();
    match std::fs::read_to_string(path) {
        Ok(content) => {
            let mut sources = SourceMap::new();
            let fid = sources.add_file(path.clone(), content);
            match sources.get(fid) {
                Some(source_file) => {
                    for d in diagnostics {
                        let output = render_compile_error(&d.message, source_file, Some(d));
                        eprintln!("{}", output);
                    }
                }
                None => {
                    for d in diagnostics {
                        eprintln!("{}", d);
                    }
                }
            }
        }
        // 源文件读不到（极端情况）：退化纯文本，至少诊断不丢
        Err(_) => {
            for d in diagnostics {
                eprintln!("{}", d);
            }
        }
    }
}

/// 只进行类型检查，不执行代码
///
/// # 参数
/// - `file`: 源文件路径
///
/// # 返回
/// 检查成功返回 `()`，失败返回错误
#[cfg(feature = "cli")]
pub fn check_file_with_diagnostics(file: &std::path::PathBuf) -> anyhow::Result<()> {
    // 便捷包装没有配置来源（不做 cwd 的 yaoxiang.toml 发现）——用默认闸门；
    // 需要 [mono] 口径的调用方走 run_check_command_once。
    let result = check_files_with_diagnostics(
        std::slice::from_ref(file),
        crate::frontend::config::CompileConfig::default(),
    )?;
    if result.error_count > 0 {
        return Err(anyhow::anyhow!("Type check failed"));
    }

    println!("Type check passed for {}", file.display());
    Ok(())
}

/// 把编译期警告按**定义文件**渲染到 stderr。
///
/// 与 `yaoxiang check` 的渲染同源：同一 `TextEmitter`、同一
/// `render_with_source` 调用、同一逐文件条目类型
///（[`FileDiagnostics`]——与 `check_project` 的返回是同一个别名）。
/// 本函数**不做过滤判决**——哪些警告该报由产生端（`driver` 的
/// `dead_code_analysis_check`）单点决定，这里只负责输出。
///
/// 非阻断：警告不影响退出码（与 `check` 的 `--deny-warnings` 无关——那是
/// check 子命令的选项，run 路径没有等价开关）。
fn emit_compile_warnings(warnings: &crate::frontend::module::orchestrator::FileDiagnostics) {
    let emitter = TextEmitter::with_config(EmitterConfig {
        // 与 check 同口径：stderr 是终端才上色
        use_colors: std::io::IsTerminal::is_terminal(&std::io::stderr()),
        ..Default::default()
    });
    for (path, diagnostics) in warnings {
        if diagnostics.is_empty() {
            continue;
        }
        // 读不到源码（竞态删除/权限）时不伪造空 SourceFile——渲染端对
        // 缺源文件本就按无片段处理（与 check 的 collect 同款防御）
        let source = std::fs::read_to_string(path)
            .ok()
            .map(|content| SourceFile::new(path.display().to_string(), content));
        for diagnostic in diagnostics {
            let output = emitter.render_with_source(diagnostic, source.as_ref());
            eprintln!("\n{}", output);
        }
    }
}

/// 按严重级别记账并收录诊断。
#[cfg(feature = "cli")]
fn push_diagnostic(
    result: &mut CheckResult,
    file: String,
    diagnostic: Diagnostic,
) {
    match diagnostic.severity {
        Severity::Error => result.error_count += 1,
        _ => result.warning_count += 1,
    }
    result
        .diagnostics
        .push(CheckDiagnostic { file, diagnostic });
}

/// 对多个文件进行静态检查并聚合诊断信息。
///
/// 项目内文件（向上能找到 `yaoxiang.toml`）走 orchestrator——与 `yaoxiang run`
/// 同一条多文件编译路径；非项目文件保持单文件检查。
///
/// `config` 与 `run` 链同源（#471）：CLI 的 check 命令从 cwd 的 yaoxiang.toml
/// 读出 `[mono]` 闸门后传入，两条路径对同一项目读同一份闸门；无配置来源的
/// 库调用方传 `CompileConfig::default()`。
#[cfg(feature = "cli")]
pub fn check_files_with_diagnostics(
    files: &[std::path::PathBuf],
    config: crate::frontend::config::CompileConfig,
) -> anyhow::Result<CheckResult> {
    use crate::frontend::module::orchestrator;
    use std::collections::HashSet;

    let mut result = CheckResult::default();

    // 按项目根分组（分组只影响发现起点选择的注释价值）；standalone
    //（无项目根）与项目内文件统一走 `check_project`（Program{Check}）——
    // `check_single_file` 已删除。4.2.5 裁决 A：standalone
    // 的相对 `use` 沿导入者目录解析（与 rustc 单文件 mod 解析对齐），
    // 邻旁文件随之进入发现集。
    let mut project_groups: Vec<(std::path::PathBuf, Vec<std::path::PathBuf>)> = Vec::new();
    let mut standalone: Vec<&std::path::PathBuf> = Vec::new();
    for file in files {
        match orchestrator::find_project_root(file) {
            Some(root) => match project_groups.iter_mut().find(|(r, _)| *r == root) {
                Some((_, group)) => group.push(file.clone()),
                None => project_groups.push((root, vec![file.clone()])),
            },
            None => standalone.push(file),
        }
    }

    // 一个共享 seen 去重：已被前序入口可达集覆盖的文件不重复收录（check
    // 收集全项目文件时共享依赖会被多入口同时覆盖；standalone 邻旁文件同理）
    let mut seen: HashSet<std::path::PathBuf> = HashSet::new();
    let entries = project_groups
        .iter()
        .flat_map(|(_, group)| group.iter())
        .chain(standalone);
    for entry in entries {
        if seen.contains(entry) {
            continue;
        }
        // #471：run 与 check 共用调用方传入的同一份编译闸门——同一份
        // yaoxiang.toml 在两条路径上必须得到同一个 [mono] 上限。
        let per_file = orchestrator::check_project(entry, config.clone())
            .map_err(|e| anyhow::anyhow!("{}", e))?;
        for (path, diagnostics) in per_file {
            if !seen.insert(path.clone()) {
                continue;
            }
            // 读不回源码（竞态删除/权限/虚拟路径）时不伪造空 SourceFile——
            // 渲染端对缺源文件本就按无片段处理
            if let Ok(source) = std::fs::read_to_string(&path) {
                result.source_files.insert(
                    path.display().to_string(),
                    SourceFile::new(path.display().to_string(), source),
                );
            }
            for diagnostic in diagnostics {
                push_diagnostic(&mut result, path.display().to_string(), diagnostic);
            }
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests;
