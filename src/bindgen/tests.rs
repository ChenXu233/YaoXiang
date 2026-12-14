//! `yx-bindgen` 单元测试：覆盖 C 头文件解析、不透明/透明类型两分、跨平台 LP64/LLP64 布局、
//! 与宿主 `cc` `sizeof`/`offsetof` 逐字节校验，以及生成的 `.yx` 源码零错误通过前端检查。

use std::process::Command;

use tempfile::TempDir;

use super::{generate_from_header_text, TargetAbi};

#[test]
fn test_bindgen_splits_opaque_handles_transparent_structs_and_functions() {
    // Arrange
    let header = r#"
        #pragma once
        #include <stdint.h>

        typedef struct demo_ctx demo_ctx;

        typedef struct demo_point {
            int64_t x;
            int64_t y;
        } demo_point;

        demo_ctx *demo_ctx_new(int64_t initial);
        int64_t demo_ctx_add(demo_ctx *ctx, int64_t delta);
        void demo_ctx_free(demo_ctx *ctx);
        int64_t demo_point_manhattan(demo_point p);
        int32_t demo_str_len(const char *s);
        const char *demo_greeting(const char *name);
        int demo_printf(const char *fmt, ...);
    "#;

    // Act
    let gen = generate_from_header_text(
        header,
        "demo.h",
        "libdemo.a",
        None,
        TargetAbi::Aarch64AppleDarwin,
    )
    .expect("generate bindings from demo.h");

    // Assert
    assert_eq!(gen.opaque_count, 1, "应识别 1 个不透明句柄 demo_ctx");
    assert_eq!(gen.struct_count, 1, "应识别 1 个透明结构体 demo_point");
    assert_eq!(gen.function_count, 6, "应生成 6 个非可变参函数绑定");
    assert!(
        gen.skipped.iter().any(|s| s.name == "demo_printf"),
        "可变参函数 demo_printf 必须安全跳过并记入 skipped，实际: {:?}",
        gen.skipped
    );
    for expected in [
        "demo = Native.c(\"libdemo.a\")",
        "DemoCtx: Type = demo(\"demo_ctx\")",
        "DemoPoint: Type = {",
        "x: Int64,  // offset 0, size 8, align 8",
        "y: Int64  // offset 8, size 8, align 8",
        "demo_ctx_new: (initial: Int64) -> DemoCtx = demo(\"demo_ctx_new\")",
        "demo_ctx_add: (ctx: DemoCtx, delta: Int64) -> Int64 = demo(\"demo_ctx_add\")",
        "demo_ctx_free: (ctx: DemoCtx) -> Void = demo(\"demo_ctx_free\")",
        "demo_point_manhattan: (p: DemoPoint) -> Int64 = demo(\"demo_point_manhattan\")",
        "demo_str_len: (s: String) -> Int32 = demo(\"demo_str_len\")",
        "demo_greeting: (name: String) -> String = demo(\"demo_greeting\")",
        "// DemoCtx.drop = demo_ctx_free[0]",
    ] {
        assert!(
            gen.code.contains(expected),
            "生成的绑定代码应包含 {expected:?}，实际:\n{}",
            gen.code
        );
    }
}

#[test]
fn test_bindgen_target_abi_distinguishes_lp64_and_llp64_long_layout() {
    // Arrange: C `long` 在 Linux/macOS (LP64) 为 8 字节，在 Windows MSVC (LLP64) 为 4 字节。
    let header = r#"
        struct mixed_record {
            int8_t tag;
            long value;
            int16_t flags;
        };
    "#;

    // Act
    let lp64 = generate_from_header_text(
        header,
        "mixed.h",
        "libmixed",
        None,
        TargetAbi::X86_64LinuxGnu,
    )
    .expect("LP64 layout");
    let llp64 = generate_from_header_text(
        header,
        "mixed.h",
        "libmixed",
        None,
        TargetAbi::X86_64WindowsMsvc,
    )
    .expect("LLP64 layout");

    // Assert
    let lp64_layout = &lp64.struct_layouts["mixed_record"];
    assert_eq!(lp64_layout.fields[0].offset, 0, "LP64 tag offset");
    assert_eq!(
        lp64_layout.fields[1].offset, 8,
        "LP64 long offset 应对齐到 8"
    );
    assert_eq!(lp64_layout.fields[1].size, 8, "LP64 long size=8");
    assert_eq!(lp64_layout.fields[1].yx_type, "Int64", "LP64 long -> Int64");
    assert_eq!(lp64_layout.fields[2].offset, 16, "LP64 flags offset=16");
    assert_eq!(lp64_layout.size, 24, "LP64 total size 应向上对齐到 24");
    assert_eq!(lp64_layout.align, 8, "LP64 total align=8");

    let llp64_layout = &llp64.struct_layouts["mixed_record"];
    assert_eq!(llp64_layout.fields[0].offset, 0, "LLP64 tag offset");
    assert_eq!(
        llp64_layout.fields[1].offset, 4,
        "LLP64 long offset 应对齐到 4"
    );
    assert_eq!(llp64_layout.fields[1].size, 4, "LLP64 long size=4");
    assert_eq!(
        llp64_layout.fields[1].yx_type, "Int32",
        "LLP64 long -> Int32"
    );
    assert_eq!(llp64_layout.fields[2].offset, 8, "LLP64 flags offset=8");
    assert_eq!(llp64_layout.size, 12, "LLP64 total size 应向上对齐到 12");
    assert_eq!(llp64_layout.align, 4, "LLP64 total align=4");
}

#[test]
fn test_bindgen_generated_yx_passes_yaoxiang_frontend_typecheck() {
    // Arrange
    let header = r#"
        typedef struct counter counter;
        typedef struct vec2 {
            double x;
            double y;
        } vec2;
        counter *counter_new(int64_t type);
        int64_t counter_inc(counter *c, int64_t step);
        double vec2_dot(vec2 a, vec2 b);
    "#;
    let gen = generate_from_header_text(header, "math.h", "libmath.a", None, TargetAbi::host())
        .expect("generate bindings");
    let full_source = format!(
        "{}\nmain: () -> Int = {{\n    c = counter_new(10)\n    return counter_inc(c, 5)\n}}\n",
        gen.code
    );

    // Act: 通过单一分析入口验证生成的绑定可直接编译且零错误。
    let dir = TempDir::new().expect("create tempdir");
    let src_path = dir.path().join("bindgen_check.yx");
    std::fs::write(&src_path, &full_source).expect("write generated yx");
    let analysis = crate::frontend::module::orchestrator::analyze_source_in_project(
        &src_path,
        &full_source,
        crate::frontend::config::CompileConfig::default(),
    )
    .expect("生成的 .yx 绑定必须可通过统一前端分析入口");
    let errors: Vec<_> = analysis
        .diagnostics
        .iter()
        .filter(|d| d.severity.is_error())
        .collect();

    // Assert
    assert!(
        errors.is_empty(),
        "生成的 .yx 绑定必须零类型错误，实际: {errors:?}\n源码:\n{full_source}"
    );
    assert!(
        gen.code.contains("type_: Int64"),
        "C 参数名 `type` 必须自动转义为 `type_`，避免与 YaoXiang 关键字冲突"
    );
}

#[test]
fn test_bindgen_struct_layout_matches_host_c_compiler_sizeof_and_offsetof() {
    // Arrange: 用宿主 C 编译器实测 sizeof/offsetof，交叉核验 yx-bindgen 布局担保的逐字节精确性。
    let header = r#"
        struct abi_probe {
            int8_t a;
            int32_t b;
            int8_t c;
            long d;
            int16_t e;
        };
    "#;
    let gen = generate_from_header_text(header, "probe.h", "libprobe", None, TargetAbi::host())
        .expect("compute host ABI layout");
    let layout = &gen.struct_layouts["abi_probe"];

    let dir = TempDir::new().expect("create tempdir");
    let c_path = dir.path().join("probe.c");
    let exe_path = dir.path().join("probe_bin");
    let c_src = r#"
        #include <stdalign.h>
        #include <stddef.h>
        #include <stdint.h>
        #include <stdio.h>
        struct abi_probe {
            int8_t a;
            int32_t b;
            int8_t c;
            long d;
            int16_t e;
        };
        int main(void) {
            printf("%zu,%zu,%zu,%zu,%zu,%zu,%zu\n",
                offsetof(struct abi_probe, a),
                offsetof(struct abi_probe, b),
                offsetof(struct abi_probe, c),
                offsetof(struct abi_probe, d),
                offsetof(struct abi_probe, e),
                sizeof(struct abi_probe),
                alignof(struct abi_probe));
            return 0;
        }
    "#;
    std::fs::write(&c_path, c_src).expect("write probe.c");

    // Act
    let cc = std::env::var_os("YAOXIANG_CC").unwrap_or_else(|| std::ffi::OsString::from("cc"));
    let compile = Command::new(&cc)
        .arg("-std=c11")
        .arg(&c_path)
        .arg("-o")
        .arg(&exe_path)
        .output()
        .expect("run host C compiler");
    assert!(
        compile.status.success(),
        "host C compiler failed: {}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&exe_path).output().expect("run ABI probe");
    assert!(run.status.success(), "ABI probe exited non-zero");
    let nums: Vec<usize> = String::from_utf8_lossy(&run.stdout)
        .trim()
        .split(',')
        .map(|s| s.parse::<usize>().expect("parse probe number"))
        .collect();

    // Assert
    assert_eq!(nums.len(), 7, "探针应输出 5 个 offset + size + align");
    for (idx, field) in layout.fields.iter().enumerate() {
        assert_eq!(
            field.offset, nums[idx],
            "字段 {} 的计算偏移应与宿主 cc offsetof 逐字节一致",
            field.name
        );
    }
    assert_eq!(
        layout.size, nums[5],
        "结构体总大小必须与宿主 cc sizeof 一致"
    );
    assert_eq!(
        layout.align, nums[6],
        "结构体总对齐必须与宿主 cc alignof 一致"
    );
}
