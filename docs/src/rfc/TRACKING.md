# RFC 追踪表

| 编号 | 标题 | 状态 | 实现状态 | 文件 | Issue | 实现 Issues | 实现 PRs | 文档 PRs |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 004-curry-multi-position-binding.md | RFC-004: 柯里化方法的多位置联合绑定设计 | 已接受 | -- | accepted/004-curry-multi-position-binding.md | #132 | -- | -- | -- |
| 006-documentation-site-optimization.md | RFC-006: 文档站点建设 | 已接受 | -- | accepted/006-documentation-site-optimization.md | #130 | -- | -- | -- |
| 007-function-syntax-unification.md | RFC-007: 函数定义语法统一方案 | 已接受 | -- | accepted/007-function-syntax-unification.md | #131 | -- | -- | -- |
| 008-runtime-concurrency-model.md | RFC-008：Runtime 并发模型与调度器脱耦设计 | 已接受 | -- | accepted/008-runtime-concurrency-model.md | #89 | #50, #89 | #7 | #7 |
| 009-ownership-model.md | RFC-009: 所有权模型设计 | 已接受 | 进行中 | accepted/009-ownership-model.md | #126, #640 | #645 | -- | -- |
| 009a-borrow-proof-pipeline.md | RFC-009a: 令牌生命期分析——基于霍尔证明管道 | 已接受 | 部分完成 | accepted/009a-borrow-proof-pipeline.md | #129, #640 | #645, #647 | -- | -- |
| 010-unified-type-syntax.md | RFC-010: 统一类型语法 - name: type = value 模型 | 已接受 | -- | accepted/010-unified-type-syntax.md | #127 | -- | -- | -- |
| 010a-tail-expression-and-return.md | RFC-010a: 尾表达式求值与 return 语义 | 已接受 | -- | accepted/010a-tail-expression-and-return.md | #342 | -- | -- | -- |
| 010b-pattern-matching-completeness.md | RFC-010b: 模式匹配完备化（变体解构与穷尽性） | 已接受 | -- | accepted/010b-pattern-matching-completeness.md | #330 | #330, #389 | -- | -- |
| 011-generic-type-system.md | RFC-011: 泛型系统设计 - 零成本抽象与宏替代 | 已接受 | -- | accepted/011-generic-type-system.md | #128, #640 | #45, #46, #73, #90, #96, #40, #151, #645 | #122 | -- |
| 011a-interface-implementation.md | RFC-011a: 接口实现与动态分发 | 已接受 | -- | accepted/011a-interface-implementation.md | #96, #307 | -- | -- | -- |
| 011b-operator-overloading.md | RFC-011b: 运算符重载与接口驱动运算符 | 已接受 | -- | accepted/011b-operator-overloading.md | #341 | -- | -- | -- |
| 012-f-string-template-strings.md | RFC 012: F-String 模板字符串 | 已接受 | -- | accepted/012-f-string-template-strings.md | #124 | -- | -- | -- |
| 013-error-code-specification.md | RFC 013: 错误代码规范 | 已接受 | -- | accepted/013-error-code-specification.md | #125 | #125 | #7, #9, #29, #66 | #7, #9, #29, #66 |
| 014-package-manager.md | RFC-014: 包管理系统设计 | 已接受 | 已完成 | accepted/014-package-manager.md | #88 | -- | -- | -- |
| 014a-registry-protocol.md | RFC-014a: Registry 协议规范 | 已接受 | -- | accepted/014a-registry-protocol.md | #91, #113 | -- | -- | -- |
| 014b-build-system.md | RFC-014b: 构建系统与二进制分发 | 已接受 | 已完成 | accepted/014b-build-system.md | #113 | -- | -- | -- |
| 014c-workspace.md | RFC-014c: 工作空间支持 | 已接受 | -- | accepted/014c-workspace.md | #113 | -- | -- | -- |
| 015-configuration-system.md | RFC-015: YaoXiang 配置系统设计 | 已接受 | -- | accepted/015-configuration-system.md | #133 | -- | -- | -- |
| 017-lsp-support.md | RFC-017: 语言服务器协议（LSP）支持设计 | 已接受 | 已完成 | accepted/017-lsp-support.md | #11 | -- | -- | -- |
| 018-llvm-aot-compiler.md | RFC-018：LLVM AOT 编译器设计 | 已接受 | -- | accepted/018-llvm-aot-compiler.md | #14 | -- | -- | -- |
| 024-concurrency-model.md | RFC-024：基于 spawn 的结构化并行语义 | 已接受 | 未开始 | accepted/024-concurrency-model.md | #89, #640 | #647 | -- | -- |
| 026-ffi-core-mechanism.md | RFC-026：FFI 核心机制 | 已接受 | -- | accepted/026-ffi-core-mechanism.md | #93 | -- | -- | -- |
| 027-compile-time-evaluation-types.md | RFC-027：编译期谓词与统一静态验证 | 已接受 | 进行中 | accepted/027-compile-time-evaluation-types.md | #90 | -- | -- | -- |
| 027a-termination-explicit-measure.md | RFC-027a: 终止检查的显式测度 | 已接受 | 部分完成 | accepted/027a-termination-explicit-measure.md | #318 | -- | -- | -- |
| 029-module-semantics.md | RFC-029: 模块语义系统 | 已接受 | -- | accepted/029-module-semantics.md | #232 | -- | -- | -- |
| 029f-target-semantics.md | RFC-029f: 编译目标角色与导入面语义 | 已接受 | -- | accepted/029f-target-semantics.md | #334 | -- | -- | -- |
| 029g-remove-pub-and-auto-bind.md | RFC-029g: 移除 pub 关键字与自动绑定 | 已接受 | -- | accepted/029g-remove-pub-and-auto-bind.md | #399 | -- | -- | -- |
| 030-assert-mechanism.md | RFC-030: assert 断言机制 | 已接受 | -- | accepted/030-assert-mechanism.md | #97 | #155, #157, #158, #159, #160, #161, #162, #169 | -- | -- |
| 036-test-framework.md | RFC-036: std.test 测试框架与 yaoxiang test 命令 | 已接受 | -- | accepted/036-test-framework.md | #94, #95, #221, #319 | -- | -- | -- |
| 037-industrial-packaging.md | RFC-037: 工业化分发方案 — 基于 cargo-dist 的编译器/工具链打包 | 已接受 | -- | accepted/037-industrial-packaging.md | #230 | -- | -- | -- |
| 038-statement-termination.md | RFC-038: 语句终止与换行规则（Statement Termination & Newline Rules） | 已接受 | -- | accepted/038-statement-termination.md | #258 | #258 | -- | -- |
| 039-compiler-architecture.md | RFC-039: 编译器架构 | 已接受 | -- | accepted/039-compiler-architecture.md | #430 | -- | -- | -- |
| 001-concurrent-model-error-handling.md | RFC-001：并作模型与错误处理系统 | 已废弃 | -- | deprecated/001-concurrent-model-error-handling.md | -- | -- | -- | -- |
| 019-typed-homoiconicity.md | RFC-019: 类型级同像性 (Typed Homoiconicity) - 语法即类型 | 已废弃 | -- | deprecated/019-typed-homoiconicity.md | -- | -- | -- | -- |
| 020-dynamic-modules-ffi.md | RFC-020：动态模块与 FFI 集成 | 已废弃 | -- | deprecated/020-dynamic-modules-ffi.md | -- | -- | -- | -- |
| 021-library-driven-ffi-extension.md | RFC-021: 库驱动 FFI 扩展与跨语言调用支持 | 已废弃 | -- | deprecated/021-library-driven-ffi-extension.md | -- | -- | -- | -- |
| 022-hoare-logic-static-verification.md | RFC 022: 霍尔逻辑静态验证支持（规约注释与规约类型） | 已废弃 | -- | deprecated/022-hoare-logic-static-verification.md | -- | -- | -- | -- |
| 023-closure-capture-model.md | RFC-023: 闭包捕获模型 | 已废弃 | -- | deprecated/023-closure-capture-model.md | -- | -- | -- | -- |
| 002-cross-platform-io-libuv.md | RFC-002：基于 libuv 的资源类型 IO 实现层 | 草案 | -- | draft/002-cross-platform-io-libuv.md | #102 | -- | -- | -- |
| 011c-dependently-typed-core.md | RFC-011c: 完整 Π/Σ 核心（依赖类型、归纳族与证明项） | 草案 | 部分完成 | draft/011c-dependently-typed-core.md | #603 | -- | -- | -- |
| 026b-yx-bindgen.md | RFC-026b: yx-bindgen 工具链 | 草案 | -- | draft/026b-yx-bindgen.md | -- | -- | -- | -- |
| 027b-certificate-exchange-kernel-check.md | RFC-027b: 证书与逻辑签名的可交换格式与 Kernel::check 验证面 | 草案 | 未开始 | draft/027b-certificate-exchange-kernel-check.md | #15 | -- | -- | -- |
| 027c-relation-specs.md | RFC-027c: L2 关系规格（程序等价、细化与翻译验证） | 草案 | 未开始 | draft/027c-relation-specs.md | #603 | -- | -- | -- |
| 029a-module-cache-incremental.md | RFC-029a: 模块缓存与增量重编译 | 草案 | -- | draft/029a-module-cache-incremental.md | #293 | -- | -- | -- |
| 031-optimization-levels.md | RFC-031：优化级别与 Pass 管理器 | 草案 | -- | draft/031-optimization-levels.md | #99 | -- | -- | -- |
| 033-reflection-operator.md | RFC-033: `^^` 反射运算符 | 草案 | -- | draft/033-reflection-operator.md | #136 | -- | -- | -- |
| 034-debug-toolchain.md | RFC-034: 统一调试工具链 | 草案 | -- | draft/034-debug-toolchain.md | #164 | -- | -- | -- |
| 035-mcp-server.md | RFC-035: MCP Server 支持（AI Agent 集成） | 草案 | -- | draft/035-mcp-server.md | #154 | -- | -- | -- |
| 003-version-planning.md | RFC-003：版本规划 | 已拒绝 | -- | rejected/003-version-planning.md | -- | -- | -- | -- |
| 005-automated-cve-scanning.md | RFC-005: 自动化CVE安全检查系统 | 已拒绝 | -- | rejected/005-automated-cve-scanning.md | -- | -- | -- | -- |
| 016-quantum-native-support.md | RFC 016: 量子原生支持与多重后端集成 | 已拒绝 | -- | rejected/016-quantum-native-support.md | -- | -- | -- | -- |
| 025-primitive-extension.md | RFC-025: 可扩展原语类型机制 | 已拒绝 | -- | rejected/025-primitive-extension.md | -- | -- | -- | -- |
| 028-jit-compiler.md | RFC-028：JIT 编译器 — VM 内多级执行引擎 | 已拒绝 | -- | rejected/028-jit-compiler.md | #101 | -- | -- | -- |
| 026a-extensible-ffi-system.md | RFC-026a: 可扩展 FFI 机制体系 | 审核中 | -- | review/026a-extensible-ffi-system.md | #135 | -- | -- | -- |
| 032-spawn-unified-expression.md | RFC-032: spawn 统一表达式修饰 — 消除 spawn for 特殊情况 | 审核中 | -- | review/032-spawn-unified-expression.md | #98 | -- | -- | -- |

> 此文件由 check_tracking.py 自动生成，请勿手动修改。
