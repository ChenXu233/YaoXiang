//! `yx-bindgen` 独立可执行入口（RFC-026b §1）。
//!
//! 用法示例：
//! `yx-bindgen --header /path/to/demo.h --lib libdemo.a --output demo_bindings.yx`

use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;
use yaoxiang::bindgen::{generate_bindings, BindgenConfig, TargetAbi};

#[derive(Parser, Debug)]
#[command(name = "yx-bindgen")]
#[command(version = yaoxiang::VERSION)]
#[command(about = "Generate YaoXiang (.yx) FFI bindings from a C header file (RFC-026b)")]
struct Cli {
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
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let target = TargetAbi::parse(&cli.target)?;
    let config = BindgenConfig {
        header: cli.header,
        lib: cli.lib,
        output: cli.output.clone(),
        target,
        lib_var: cli.lib_var,
        preprocess: cli.preprocess,
        include_dirs: cli.include_dirs,
    };
    let generated = generate_bindings(&config)?;
    if let Some(output) = cli.output {
        eprintln!(
            "Generated {} (target={}, opaques={}, structs={}, functions={}, skipped={})",
            output.display(),
            generated.target.triple(),
            generated.opaque_count,
            generated.struct_count,
            generated.function_count,
            generated.skipped.len()
        );
    } else {
        print!("{}", generated.code);
    }
    Ok(())
}
