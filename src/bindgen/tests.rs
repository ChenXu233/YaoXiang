//! `yx-bindgen` 单元测试：依据 RFC-026b §3–§4 覆盖 C 头文件解析、不透明/透明类型两分、
//! 跨平台 LP64/LLP64 布局、与宿主 `cc` `sizeof`/`offsetof` 逐字节校验，以及生成的 `.yx`
//! 源码零错误通过前端检查。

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

#[test]
fn test_bindgen_skips_pragma_pack_with_optional_whitespace() {
    // Arrange: `#` 与 `pragma` 之间的合法空白不得绕过布局保护；依赖函数也必须传播跳过。
    let header = r#"
        # pragma pack(push, 1)
        struct packed_wire {
            int8_t tag;
            int32_t value;
        };
        int64_t packed_wire_read(struct packed_wire value);
        int64_t unaffected(int64_t value);
    "#;

    // Act
    let gen = generate_from_header_text(
        header,
        "pragma_whitespace.h",
        "libpragma.a",
        None,
        TargetAbi::X86_64LinuxGnu,
    )
    .expect("generate bindings while rejecting packed layout");

    // Assert
    assert_eq!(gen.struct_count, 0, "# pragma pack 必须禁用透明结构体布局");
    assert_eq!(
        gen.function_count, 1,
        "只有不依赖 packed struct 的函数应生成"
    );
    for skipped_name in ["packed_wire", "packed_wire_read"] {
        assert!(
            gen.skipped.iter().any(|s| s.name == skipped_name),
            "{skipped_name} 必须进入跳过清单，实际: {:?}",
            gen.skipped
        );
    }
}

#[test]
fn test_bindgen_skips_layout_affecting_struct_attributes() {
    // Arrange: GNU packed/aligned 与 MSVC align 都改变自然布局，不能剥离属性后继续发射。
    let declarations = [
        "struct __attribute__((packed)) layout_probe { int8_t tag; int32_t value; };",
        "typedef struct __attribute__((aligned(32))) layout_probe { int64_t x; int64_t y; } layout_probe;",
        "__declspec(align(32)) struct layout_probe { int64_t x; int64_t y; };",
    ];

    for declaration in declarations {
        let header = format!(
            "{declaration}\nint64_t layout_probe_read(struct layout_probe value);\nint64_t unaffected(int64_t value);"
        );

        // Act
        let gen = generate_from_header_text(
            &header,
            "layout_attribute.h",
            "liblayout.a",
            None,
            TargetAbi::X86_64LinuxGnu,
        )
        .expect("generate bindings while rejecting attributed layout");

        // Assert
        assert_eq!(
            gen.struct_count, 0,
            "布局属性必须禁用透明结构体: {declaration}"
        );
        assert_eq!(
            gen.function_count, 1,
            "只有不依赖属性结构体的函数应生成: {declaration}"
        );
        for skipped_name in ["layout_probe", "layout_probe_read"] {
            assert!(
                gen.skipped.iter().any(|s| s.name == skipped_name),
                "{skipped_name} 必须进入跳过清单（{declaration}），实际: {:?}",
                gen.skipped
            );
        }
    }
}

#[test]
fn test_bindgen_skips_unsigned_long_double_and_packed_structs() {
    // Arrange: 无符号整数、无符号/有符号字节缓冲指针、可写 char*、`long double`（及依赖它的结构体/函数）
    // 以及 `#pragma pack` 结构体均不能安全按当前 C ABI 映射。
    let header = r#"
        #include <stddef.h>
        #include <stdint.h>

        uint32_t get_flags(size_t count);
        const unsigned char *get_bytes(void);
        const signed char *get_sbytes(void);
        char *fill_buf(char *out);
        long double get_precise(long double x);
        const char *safe_str(const char *s);
        int64_t safe_add(int64_t a, int64_t b);

        struct ld_box {
            long double v;
        };
        double use_ld_box(struct ld_box b);

        #pragma pack(push, 1)
        struct packed_hdr {
            int8_t tag;
            int64_t value;
        };
        #pragma pack(pop)
    "#;

    // Act
    let gen = generate_from_header_text(
        header,
        "unsafe_abi.h",
        "libunsafe.a",
        None,
        TargetAbi::Aarch64AppleDarwin,
    )
    .expect("generate bindings while skipping unsupported ABI items");

    // Assert
    assert_eq!(gen.function_count, 2, "仅 safe_str 与 safe_add 应生成绑定");
    assert_eq!(
        gen.struct_count, 0,
        "含 #pragma pack / long double 时透明结构体必须跳过"
    );
    for skipped_name in [
        "get_flags",
        "get_bytes",
        "get_sbytes",
        "fill_buf",
        "get_precise",
        "use_ld_box",
        "ld_box",
        "packed_hdr",
    ] {
        assert!(
            gen.skipped.iter().any(|s| s.name == skipped_name),
            "不安全或依赖跳过类型的声明 {skipped_name:?} 必须跳过，实际: {:?}",
            gen.skipped
        );
    }
    assert!(
        gen.code
            .contains("safe_str: (s: String) -> String = unsafe_(\"safe_str\")"),
        "精确 const char * 仍应映射为 String:\n{}",
        gen.code
    );

    // 独立验证无 #pragma pack 时，含 long double 字段的结构体因布局不支持被跳过且向函数传播。
    let ld_header = r#"
        struct ld_box { long double v; };
        double use_ld_box(struct ld_box b);
        int64_t ok_fn(int64_t x);
    "#;
    let ld_gen = generate_from_header_text(
        ld_header,
        "ld_only.h",
        "libld.a",
        None,
        TargetAbi::X86_64LinuxGnu,
    )
    .expect("generate bindings for long double struct dependency test");
    assert_eq!(ld_gen.struct_count, 0, "含 long double 字段的结构体应跳过");
    assert_eq!(ld_gen.function_count, 1, "仅 ok_fn 应生成绑定");
    assert!(
        ld_gen
            .skipped
            .iter()
            .any(|s| s.name == "ld_box" && s.reason.contains("long double")),
        "ld_box 应因 long double 跳过，实际: {:?}",
        ld_gen.skipped
    );
    assert!(
        ld_gen.skipped.iter().any(|s| s.name == "use_ld_box"),
        "引用被跳过结构体 ld_box 的函数 use_ld_box 必须同步跳过，实际: {:?}",
        ld_gen.skipped
    );
}

#[test]
fn test_bindgen_refuses_to_overwrite_input_header_file() {
    // Arrange: 同时测试相对路径别名与 Unix 硬链接（同 inode 不同路径）。
    let dir = TempDir::new().expect("create tempdir");
    let header_path = dir.path().join("api.h");
    let original = "int64_t api_ping(void);\n";
    std::fs::write(&header_path, original).expect("write api.h");
    let cfg_alias = super::BindgenConfig {
        header: header_path.clone(),
        lib: "libapi.a".to_string(),
        output: Some(dir.path().join(".").join("api.h")),
        target: TargetAbi::host(),
        lib_var: None,
        preprocess: false,
        include_dirs: vec![],
    };

    let hardlink_out = dir.path().join("bindings.yx");
    std::fs::hard_link(&header_path, &hardlink_out).expect("create hard link to api.h");
    let cfg_hardlink = super::BindgenConfig {
        header: header_path.clone(),
        lib: "libapi.a".to_string(),
        output: Some(hardlink_out),
        target: TargetAbi::host(),
        lib_var: None,
        preprocess: false,
        include_dirs: vec![],
    };

    // Act
    let err_alias = super::generate_bindings(&cfg_alias)
        .expect_err("bindgen must refuse to overwrite the input header via path alias");
    let err_hardlink = super::generate_bindings(&cfg_hardlink)
        .expect_err("bindgen must refuse to overwrite the input header via hard link");

    // Assert
    assert!(
        err_alias.to_string().contains("overwrite input header"),
        "alias error must explain refusal to overwrite input header, got: {err_alias:#}"
    );
    assert!(
        err_hardlink.to_string().contains("overwrite input header"),
        "hardlink error must explain refusal to overwrite input header, got: {err_hardlink:#}"
    );
    assert_eq!(
        std::fs::read_to_string(&header_path).expect("read api.h after errors"),
        original,
        "input header contents must remain untouched"
    );
}

#[test]
fn test_bindgen_handles_utf8_chinese_literals_without_panic() {
    // Arrange: 含中文字符串字面量、中文注释和 extern "C" 的合法 UTF-8 C 头文件。
    let header = r#"
        // 中文注释：测试非 ASCII UTF-8 头文件解析不触发字符边界 panic
        extern "C" {
            static const char *message = "中文消息";
            int64_t api_ping(void);
        }
    "#;

    // Act
    let gen = generate_from_header_text(header, "utf8_api.h", "libutf8.a", None, TargetAbi::host())
        .expect("UTF-8 C header with non-ASCII literals must parse without panic");

    // Assert
    assert_eq!(gen.function_count, 1, "应成功解析 api_ping");
    assert!(
        gen.code
            .contains("api_ping: () -> Int64 = utf8(\"api_ping\")"),
        "生成结果应包含 api_ping 绑定:\n{}",
        gen.code
    );
}
