#[path = "integration/backends.rs"]
mod backends;
#[path = "integration/check/mod.rs"]
mod check;
#[path = "integration/codegen.rs"]
mod codegen;
#[path = "integration/codegen_extended.rs"]
mod codegen_extended;
#[path = "integration/curry_codegen.rs"]
mod curry_codegen;
#[path = "integration/curry_execution.rs"]
mod curry_execution;
#[path = "integration/curry_regression.rs"]
mod curry_regression;
#[path = "integration/eval.rs"]
mod eval;
#[path = "integration/execution.rs"]
mod execution;
#[path = "integration/feature_flags.rs"]
mod feature_flags;
#[path = "integration/fixture.rs"]
mod fixture;
#[path = "integration/fstring.rs"]
mod fstring;

#[path = "integration/interpreter.rs"]
mod interpreter;
#[path = "integration/pattern_range.rs"]
mod pattern_range;
#[path = "integration/test_command.rs"]
mod test_command;
#[path = "integration/token_system.rs"]
mod token_system;

/// RFC-029 多文件模块编排端到端测试
#[path = "integration/multifile.rs"]
mod multifile;

/// #454：stdlib 原生导出的命名实参（3.16 端到端值级 oracle）
#[path = "integration/named_args_native.rs"]
mod named_args_native;

/// RFC-018 AOT-0/AOT-1：原生构建、诊断与失败原子性
#[path = "integration/native_aot/mod.rs"]
mod native_aot;

/// RFC-039 P2 漏洞专门判据：证明义务静默丢弃（先红后绿）
#[path = "integration/proof_obligations.rs"]
mod proof_obligations;

/// `yaoxiang` CLI 子命令集成测试
#[path = "integration/cli.rs"]
mod cli;

/// `yaoxiang` CLI 子命令端到端测试（子进程级）
#[path = "integration/cli_e2e.rs"]
mod cli_e2e;

/// LSP 分析面深表达式锚（issue #540：didOpen 深表达式修前进程栈溢出）
#[path = "integration/lsp_analysis.rs"]
mod lsp_analysis;

/// #471：yaoxiang.toml `[mono]` 节贯通到单态化深度闸（端到端）
#[path = "integration/mono_config.rs"]
mod mono_config;

/// #520（甲案）：配置存在但不可读 ⇒ 显式报错（run/format 两命令端到端）
#[path = "integration/config_error.rs"]
mod config_error;

/// RFC-039 局部函数类型值按名调用走间接调用（先红后绿）
#[path = "integration/fn_value_call.rs"]
mod fn_value_call;

/// issue #509：诊断文案与 locales 同源——E4018/E1002 迁移面的
/// 渲染级锚（CLI 子进程级，YAOXIANG_LANG 钉语言）
#[path = "integration/diagnostic_i18n.rs"]
mod diagnostic_i18n;

/// C-03：type-leak 红态审计（verification.md §1.2.1–§1.2.4 / §10.0 C-03）
#[path = "integration/type_leak_audit.rs"]
mod type_leak_audit;
