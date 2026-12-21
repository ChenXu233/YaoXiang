---
title: 'RFC-035: MCP Server Support (AI Agent Integration)'
status: 'Draft'
author: 'Chen Xu'
created: '2026-07-11'
updated: '2026-07-11'
issue: '#154'
---

# RFC-035: MCP Server Support (AI Agent Integration)

## Summary

Add an MCP (Model Context Protocol) server to YaoXiang, enabling AI agents (Claude Code, Continue,
Cody, Zed, etc.) to directly query the **AST, parse errors, types, symbols, references, and
formatting results** of YaoXiang source code. Reuse the `World` backend delivered in RFC-017 and add
a `yaoxiang mcp` subcommand: one binary, two modes, and an independent `World` for each process.

## Motivation

### Why is this feature needed?

RFC-017 enabled editors to understand YaoXiang (**hover / goto-def / completion**). However, LSP is
a **position-driven** protocol:

- Every request relies heavily on a `textDocument` URI + `Position`
- Editors must first open the file, save it, and maintain a long-lived connection to the LSP server
- The AI agent workflow is **code snippets**: paste a piece of code into a conversation and ask a
  question, **without** saving it first

The LSP clients actually available to AI agents (projects such as `vscode-langservers-extracted` and
`mcp-lsp-bridge`) only **translate L1**: goto-def and hover. What AI wants is:

- **"Does this code parse correctly?"** — requires parse + a complete diagnostic stream
- **"How is this symbol used in the file?"** — requires `lookup_symbol` by name
- **"What does this code look like after formatting?"** — requires `format_source`
- **"Where are all the type errors?"** — requires `typecheck` across the entire workspace

These L1 LSP translation capabilities **cannot do this**, because LSP does not support it by design.

### Current Problems

1. AI agents have a poor experience calling LSP: it requires mock documents, enormous JSON, and
   heavy URI dependencies
2. The YaoXiang project lacks an "AI-First" interface layer: humans use LSP in an IDE, but AI agents
   cannot use LSP
3. Mainstream AI agents such as Claude Code / Continue support MCP by default, leaving a gap in
   YaoXiang's ecosystem

### What is MCP?

MCP (Model Context Protocol) is an AI agent tool-calling protocol released and open-sourced under
the leadership of Anthropic in 2024-2025. It has become the de facto standard (integrated by OpenAI,
Google, Microsoft, Zed, Continue, Cody, etc.). Its characteristics include:

- Based on JSON-RPC 2.0 (the same foundation as LSP)
- Three core primitives: **Tools** (actions), Resources (data), Prompts (templates)
- Transports: `stdio` (child process) / streamable `HTTP` / SSE
- Tool inputs and outputs use strongly typed **JSON Schema** (LLM-friendly)
- The streamable HTTP specification was released in 2025-06+; this RFC also remains compatible with
  legacy SSE

**This RFC uses only the Tools primitive**—aligning with LSP's service-oriented model without
introducing the complexity of the Resources file model.

## Proposal

### Core Design

One binary, two modes:

```text
┌─────────────────────────────────────────────────────────┐
│                    yaoxiang（v0.7.7+）                  │
│  ┌─────────────────┐      ┌──────────────────────────┐  │
│  │ yaoxiang lsp    │      │   yaoxiang mcp           │  │
│  │ (stdio JSON-RPC)│      │   (stdio default         │  │
│  │ RFC-017 已实现  │      │    + HTTP 可选)          │  │
│  └────────┬────────┘      └──────────┬───────────────┘  │
│           │                         │                   │
│           ▼                         ▼                   │
│  ┌──────────────────────────────────────────────────┐  │
│  │  共享 lib crate（`yaoxiang`）                      │  │
│  │  src/lsp/{server,session,world}.rs                │  │
│  │  src/frontend/{lexer,parser,core}/...             │  │
│  │  src/middle/...                                   │  │
│  └──────────────────────────────────────────────────┘  │
│                                                          │
│  ┌──────────────────────────────────────────────────┐  │
│  │            src/mcp/  ← 新增                       │  │
│  │  ├── mod.rs          （模块入口 + 启动函数）       │  │
│  │  ├── transport/      （stdio + HTTP/SSE）         │  │
│  │  ├── server.rs       （JSON-RPC 消息循环）         │  │
│  │  ├── tools/          （6 个 tool handler）        │  │
│  │  ├── schema.rs       （输入输出 JSON Schema）     │  │
│  │  └── project.rs      （项目根识别 + 路径解析）    │  │
│  └──────────────────────────────────────────────────┘  │
└─────────────────────────────────────────────────────────┘
```

**Key decisions**:

- **Same binary**: `yaoxiang` switches modes through a subcommand; the LSP and MCP processes **do
  not coexist** in the same runtime
- **Independent World per process**: Each `yaoxiang mcp` process holds one `World` and is
  independent of the LSP process and other MCP processes (no lock contention, isolated crashes)
- **stdio by default**: avoids port conflicts and requires no network configuration; HTTP is an
  optional fallback
- **Reuse rather than duplicate**: directly calls the lib APIs of `yaoxiang::frontend` /
  `yaoxiang::middle` / `yaoxiang::lsp::handlers`, with **no** LSP-client relay

### Tool Set (8 Tools, Delivered in 3 Phases)

Designed according to the principle of "eliminating special cases + phased delivery": pure-source
tools are stateless and come first, workspace tools share the LSP World, and AST-rewriting tools are
new additions.

| Tool Name            | Input                                                                                           | Output                                                       | Reuse                                                                      | Phase       |
| -------------------- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------ | -------------------------------------------------------------------------- | ----------- |
| `parse_source`       | `source: String`, `tab_size?: u32`                                                              | `{ast: Node, diagnostics: Diagnostic[]}`                     | Directly calls `frontend::parse`                                           | v0.8.x      |
| `format_source`      | `source: String`, `tab_size?: u32`                                                              | `{formatted: String, diff: Hunk[]}`                          | Directly calls `formatter::format`                                         | v0.8.x      |
| `lookup_symbol`      | `query: String`, `workspace_root?: String`, `kind?: SymbolKind[]`                               | `{symbols: Symbol[]}`                                        | Reuses `lsp::handlers::workspace_symbol` (fuzzy match on `query`)          | v0.8.x      |
| `find_references`    | `query: String`, `workspace_root?: String`                                                      | `{locations: Location[]}`                                    | Reuses `lsp::handlers::references` (match by `query` rather than position) | v0.8.x      |
| `typecheck`          | `file_paths: String[]`, `project_root: String`                                                  | `{diagnostics: Diagnostic[], summary: Counts}`               | Reuses `lsp::world::typecheck_full`                                        | v0.8.x      |
| `explain_diagnostic` | `code: String` (e.g., `E0001`), `lang?: String`                                                 | `{code, category, title, description, example, help}`        | **Directly calls** `util::diagnostic::command::render_explain_output`      | **v0.9.x**  |
| `list_imports`       | `file_path: String`, `project_root?: String`                                                    | `{imports: [{module, items, source_file}]}`                  | Reuses `middle::passes::module::ModuleGraph::validate_imports`             | **v0.9.x**  |
| `rename_symbol`      | `source: String`, `old_name: String`, `new_name: String`, `scope?: "module" \| "function:name"` | `{source: String, edits: Edit[], diagnostics: Diagnostic[]}` | **New** `src/middle/rename.rs` (AST rewrite)                               | **v0.10.x** |

**Boundaries of the 8 tools**:

- `parse_source` / `format_source` — **pure-source stateless tools**, not loaded into the World
- `lookup_symbol` / `find_references` — accept `workspace_root` (if omitted, use the startup
  `--project-root`)
- `typecheck` — `file_paths` is **required**, ensuring workspace completeness
- `explain_diagnostic` — **no file dependencies**, a pure string query against the error-code
  registry
- `list_imports` — `file_path` is a physical file; outputs that file's import-resolution results
- `rename_symbol` — **pure-source AST rewrite**, without LSP-style positional lookup (with semantics
  different from the existing `lsp::handlers::rename`)
- ~~`hover` / `completion` / `signature_help`~~ — **all removed**: AI agents do not perform
  "position-sensitive" operations; use `lookup_symbol` by name instead

**World load timing**: At server startup, scan `yaoxiang.toml` and `src/**/*.yx` according to
`--project-root`, then use the `World::load_*` APIs already delivered in LSP-017 to populate
`World.documents` in a single load. **No** new lib API is added.

### Tool Contract

**Input**: Described using JSON Schema, with every field providing a `description` + `examples`
(which LLMs can understand automatically).

**Output**: Structured JSON with a uniform `schemaVersion: "1.0"` field:

```jsonc
// Successful response
{
  "schemaVersion": "1.0",
  "isError": false,
  "content": [
    { "type": "json", "json": { /* Tool-specific data */ } }
  ]
}

// Diagnostics are returned in a structured form (not treated as tool errors)
{
  "schemaVersion": "1.0",
  "isError": false,
  "content": [{ "type": "json", "json": {
    "ast": {...},
    "diagnostics": [
      { "code": "E0001", "severity": "error", "message": "...", "span": [12, 4, 12, 18] }
    ]
  }}]
}

// Tool-level error (e.g., parse_source receives invalid UTF-8)
{
  "schemaVersion": "1.0",
  "isError": true,
  "content": [{ "type": "text", "text": "MCP-INVALID-INPUT: source 不是合法 UTF-8" }],
  "errorCode": "MCP-INVALID-INPUT"
}
```

**Error model**:

- **Diagnostics**: Parse/type errors following RFC-013 (`E0001`, etc.)— **not tool errors**
- **Tool-level errors**: Use the `MCP-` prefix (`MCP-INVALID-INPUT`, `MCP-PROJECT-NOT-FOUND`,
  `MCP-INTERNAL`)— treated as `isError: true`
- **panic/crash**: JSON-RPC `-32603 Internal error`; the server does not exit

**Path resolution rules** (applicable to the `workspace_root` of `lookup_symbol` / `find_references`
and the `file_paths` of `typecheck`):

1. The command-line `--project-root <dir>` has the highest priority (overriding the default)
2. Otherwise: search upward from the cwd for `yaoxiang.toml` until the filesystem root (following
   RFC-015)
3. Otherwise: use the cwd itself
4. `file_paths` must be within the project root (preventing path traversal); out-of-bounds →
   `MCP-PATH-OUTSIDE-PROJECT`

### Transport Layer

**stdio (default)**:

```bash
yaoxiang mcp
# After startup, read JSON-RPC from stdin, write to stdout, and use stderr for logs
```

AI agent configuration (Claude Code `.mcp.json` / Continue `config.json`):

```json
{
  "mcpServers": {
    "yaoxiang": {
      "command": "yaoxiang",
      "args": ["mcp", "--project-root", "${workspaceFolder}"]
    }
  }
}
```

**streamable HTTP (optional)**:

```bash
yaoxiang mcp --http --addr 127.0.0.1:7325  # Single HTTP port; new MCP specification
yaoxiang mcp --http --sse --addr 127.0.0.1:7325  # Compatible with legacy SSE (v0.10)
```

**Security constraints**:

- **Listen only on loopback** (127.0.0.1 / ::1); public bindings are explicitly rejected and cause
  an error exit
- HTTP **has no authentication** (loopback is trusted by default); a future `--require-token <hex>`
  field will be added
- The stdio child-process mode is naturally isolated (the parent process controls permissions)

### Multiple Processes and Concurrency

Each `yaoxiang mcp` process holds one `World`, with no sharing between processes:

```text
┌─────────────┐   ┌─────────────┐   ┌─────────────┐
│ yaoxiang    │   │ yaoxiang    │   │ yaoxiang    │
│   lsp       │   │   mcp       │   │   mcp       │
│ (Editor 1)  │   │ (Claude 1)  │   │ (Claude 2)  │
└──────┬──────┘   └──────┬──────┘   └──────┬──────┘
       │ stdio/stdout    │ stdio          │ stdio
   ┌───┴────┐        ┌───┴────┐        ┌───┴────┐
   │ Editor │        │ Claude │        │ Claude │
   └────────┘        └────────┘        └────────┘
```

**Port conflicts**: AI agent configurations "launch child processes", naturally resulting in zero
port conflicts. In HTTP mode, users must manage port allocation themselves.

**World isolation**: Each process has independent LSP synchronization state, so one MCP process
crashing **does not affect** the LSP or other MCP processes. **Future Sessions**: Multi-workspace
dispatch (multiple `Session` instances within the same process) will only be considered in v2;
**this RFC does not implement it**.

## Detailed Design

### Data Structures

Add `src/mcp/project.rs`:

```rust
pub struct ProjectRoot {
    /// Absolute path
    pub root: PathBuf,
    /// Source of the strategy used to identify the project root during loading
    pub source: ProjectRootSource,
}

pub enum ProjectRootSource {
    CliFlag,           // yaoxiang mcp --project-root
    AutoDetected,      // Search upward for yaoxiang.toml
    FallbackCwd,       // Fall back to cwd
}

pub struct ResolvedPath {
    /// Relative path from the project root (recommended for AI consumption)
    pub relative: String,
    /// Resolved absolute path (used for World operations)
    pub absolute: PathBuf,
}

impl ProjectRoot {
    /// Resolve "file_path" as a safe path—prevent path traversal
    pub fn resolve(&self, file_path: &str) -> Result<ResolvedPath, McpError>;
}
```

`ProjectRoot` singleton + automatic tool schema generation in `src/mcp/schema.rs`:

```rust
pub struct ProjectRoot {
    /// Absolute path (must include `yaoxiang.toml` or use a backward-compatible fallback)
    pub root: PathBuf,
    pub source: ProjectRootSource,
}

impl ProjectRoot {
    /// Identify it once during CLI startup; cache the result in the `McpServer` context—reused by all tools
    pub fn detect(cli_override: Option<PathBuf>) -> Result<Self, McpError>;
}
```

Tool schemas are automatically generated from the input structs using the `schemars` crate, avoiding
drift from hand-written JSON Schema:

```rust
#[derive(Deserialize, schemars::JsonSchema)]
pub struct ParseSourceInput {
    /// Complete YaoXiang source snippet—**not** saved to disk; purely transient
    pub source: String,
    pub tab_size: Option<u32>,
}
```

**The `parse_source` / `format_source` tool schemas contain no `file_path` field**—these tools
accept only source strings and do not participate in project semantics. `lookup_symbol` /
`find_references` / `typecheck` accept `workspace_root` or `file_paths` (whether they are required
is shown in the tool table).

### Compiler Changes

| Module                                 | Change                                                                                           |
| -------------------------------------- | ------------------------------------------------------------------------------------------------ |
| `src/lsp/world.rs`                     | **No changes**—at MCP startup, call the existing `World::load_*` APIs once to load the workspace |
| `src/lsp/handlers/workspace_symbol.rs` | **No changes**—`mcp/tools/lookup.rs` wraps the conversion of `query` into LSP arguments          |
| `src/lsp/handlers/references.rs`       | **No changes**—same as above                                                                     |
| `src/lsp/handlers/formatter.rs`        | **No changes**—called directly by `format_source`                                                |
| `src/main.rs`                          | Add an `Mcp` subcommand branch                                                                   |
| `Cargo.toml`                           | Add an `mcp-server` feature (or always include it in the main binary)                            |
| `src/util/diagnostic/`                 | **No changes** (delivered in RFC-017)                                                            |

**Key constraint**: `src/mcp/` **must not** depend on private symbols from `src/lsp/` in
reverse—handlers may only be called through the public APIs under `crate::lsp/`.

### Backward Compatibility

- ✅ **Fully backward compatible**: The new `yaoxiang mcp` subcommand does not change the behavior
  of `yaoxiang` or `yaoxiang lsp`
- ✅ **LSP server untouched**: All capabilities, APIs, and internal state implemented by RFC-017
  remain unchanged
- ✅ **lib crate public API untouched**: All `pub` paths remain unchanged; MCP only consumes
  existing APIs—**zero** new `pub` methods

### Integration with the Existing System

| Existing Module                           | MCP Integration Approach                                                                                             |
| ----------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `src/frontend/lexer`                      | `parse_source` calls the lexer directly                                                                              |
| `src/frontend/core/parser`                | `parse_source` calls the parser directly; failures produce `Missing*` nodes (RFC-017)                                |
| `src/frontend/core/typecheck/inference/*` | `typecheck` reuses the `collect_diagnostics` pattern (RFC-017 §Issue 1)                                              |
| `src/middle/`                             | `typecheck` runs all middle passes (dependency analysis, etc.)                                                       |
| `src/lsp/world.rs`                        | Calls the `World::load_*` APIs at startup (already available); the World **does not accept any "virtual documents"** |
| `src/lsp/handlers/workspace_symbol.rs`    | `mcp/tools/lookup.rs` wraps the conversion of `query: String` into LSP arguments (lookup by name)                    |
| `src/lsp/handlers/references.rs`          | `mcp/tools/find_refs.rs` wraps the conversion of `query: String` into LSP arguments                                  |
| `src/lsp/handlers/formatter.rs`           | Called directly (if not yet implemented, add `formatter::format_with_diff`)                                          |
| `src/util/i18n/`                          | Error messages use multilingual resource files (zh-CN/en)                                                            |

### Error Handling

| Source                                              | Handling                                                                                        |
| --------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| Parse error                                         | `Diagnostic{code:"E0xxx", severity, message, span}` (**not a tool error**, returned in content) |
| Type error                                          | Same as above                                                                                   |
| `file_paths` outside the project (`typecheck` tool) | Tool-level error `MCP-PATH-OUTSIDE-PROJECT`                                                     |
| Invalid UTF-8 in `source`                           | Tool-level error `MCP-INVALID-INPUT`                                                            |
| Tool panic                                          | JSON-RPC `-32603 Internal error`; the server **does not exit**                                  |
| Client sends non-JSON-RPC                           | Close the stream directly (stdio EOF); restarting begins a new session                          |

Diagnostic severity continues to follow RFC-017's already-delivered
`enum ErrorKind { Error, Warning, Note }`.

### Test Strategy

| Layer           | Test                                                                                                               |
| --------------- | ------------------------------------------------------------------------------------------------------------------ |
| **Unit**        | Path traversal in `src/mcp/project.rs::resolve`; schema validation in `src/mcp/schema.rs`                          |
| **Integration** | Mock stdio: start a server, feed JSON-RPC through stdin, read responses from stdout, and compare against fixtures  |
| **E2E**         | Run an actual `yaoxiang mcp` process through a Claude Code-style tool-call chain: parse → fix → format → typecheck |
| **Fuzz**        | `cargo-fuzz` for MCP JSON-RPC parsing (libFuzzer harness)                                                          |

Every tool must have at least one happy path + one diagnostic scenario + one tool-error scenario as
an integration test.

## Trade-offs

### Advantages

- **Extremely low reuse cost**: `World` / `Session` / `handlers` / diagnostic collection have all
  been delivered in RFC-017; this RFC simply "adds an MCP shell"
- **AI-First interface**: The tool contract is 3-5 times more intuitive than LSP; LLMs can read the
  schema directly
- **Multi-process isolation**: Decoupled from LSP editor sessions and other MCP processes, with
  **zero lock contention**
- **stdio-friendly**: All mainstream AI agents default to child-process mode, enabling
  zero-configuration integration
- **YAGNI satisfied**: This RFC cuts Resources, Sessions, cross-process state, and remote MCP—they
  can be revisited in v2

### Disadvantages

- **Protocol fragmentation**: LSP / MCP / DAP may each evolve independently in the future,
  increasing the cost of maintaining consistency
- **HTTP mode as a second-class citizen**: The loopback restriction positions it as a local tool;
  remote use cases require a v2 redesign
- **Repeated parse overhead**: When AI repeatedly tweaks the source and repeatedly invokes
  `parse_source`, the lexer and parser run again. **Mitigation**: RFC-017's `DocumentCache` can
  still accelerate a second parse of the same source **on disk**; one parse is unavoidable for
  purely transient source
- **Test coverage cost**: 5 tools × 3 scenarios = 15 integration tests to begin with

## Alternatives

| Solution                                                               | Why it was not selected                                                                                                        |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| **In-process coexistence of both protocols** (LSP+MCPlistener coexist) | stdin/stdout can have only one consumer; HTTP would also have to coexist—complexity > benefit                                  |
| **MCP as an LSP-client bridge**                                        | Adds an IPC layer; LSP does not support symbol lookup by name—the capabilities MCP wants are unavailable from LSP              |
| **Use gRPC / a custom protocol**                                       | Deviates from the de facto standard; the community already has MCP SDKs (TypeScript, Python, Rust) with established ecosystems |
| **Reuse all LSP handler capabilities** (L3 tool set)                   | Requires extensive position↔intent adaptation work, with diminishing marginal returns                                          |
| **HTTP only in the first version** (no stdio)                          | Claude Code / Continue and others default to stdio, making the barrier too high                                                |

## Implementation Strategy

### Dependencies

- **Strong dependency**: RFC-017 LSP implementation (already delivered)
- **Strong dependency**: RFC-013 error-code system (already delivered)
- **Strong dependency**: RFC-014 / RFC-015 project-root detection (partially delivered)
- **New dependencies** (Rust crates):
  - `mcp-rust-sdk` (to be evaluated; reference
    [modelcontextprotocol/rust-sdk](https://github.com/modelcontextprotocol/rust-sdk))
  - `tokio` (**already present**, optional feature)
  - `axum` (HTTP mode) or direct use of `hyper`—to be evaluated
- **No language specification changes**: A toolchain-only incremental change

### Implementation Phases

| Phase                              | Content                                                                                                                                                                                                                                     | Estimated Duration |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------ |
| **v0.8.x (MVP)**                   | `src/mcp/{mod.rs, server.rs, transport/stdio.rs, project.rs, schema.rs}` + `parse_source` + `format_source` + `lookup_symbol` + `find_references` + `typecheck` (**5 tools**) + `yaoxiang mcp` subcommand + load `World::load_*` at startup | **3-4 weeks**      |
| **v0.9.x (YaoXiang Intelligence)** | `+ explain_diagnostic` (**directly calls** `render_explain_output`) + `+ list_imports` (wraps `ModuleGraph::validate_imports`) + unit/integration tests                                                                                     | **1-2 weeks**      |
| **v0.10.x (AST + HTTP)**           | `+ rename_symbol` (**new** `src/middle/rename.rs`, AST rewrite) + streamable HTTP transport + performance tuning (parse_source P99 < 100ms)                                                                                                 | **2-3 weeks**      |

**Why three phases**: The MVP first validates the interface design by running stdio + 5 tools;
v0.9.x adds low-risk, zero-adaptation "YaoXiang-specific" tools to validate integration correctness;
v0.10.x then introduces the high-risk new "AST rewrite" module, allowing more focused review through
an independent PR.

### Risks

1. **`mcp-rust-sdk` maintenance activity**: It was only released in 2025, and its API may change
   drastically. **Mitigation**: If it proves unstable, implement a lightweight JSON-RPC 2.0 + tool
   dispatcher ourselves (< 500 lines)
2. **Repeated parse overhead**: When AI repeatedly tweaks the source and repeatedly invokes
   `parse_source`, the lexer and parser run again. **Mitigation**: RFC-017's `DocumentCache` can
   still accelerate a second parse of the same source **on disk**; one parse is unavoidable for
   purely transient source
3. **AI agent schema compatibility**: Different agents enforce MCP schemas with differing
   strictness. **Mitigation**: Use the `schemars` crate to generate schemas automatically from Rust
   input structs, eliminating hand-written drift
4. **Cross-platform path resolution**: Windows paths are case-insensitive, and there are UNC paths
   and `\\` boundaries. **Mitigation**: Use `camino::Utf8Path` instead of `std::path` for path
   resolution
5. **MCP tool schemas and LSP arguments are not 1:1**: LSP `workspace_symbol` accepts `(query)`;
   passing it into the LSP internals requires wrapping it as a position + URI to allow reuse of the
   existing handler. **Mitigation**: Perform the adaptation in `mcp/tools/lookup.rs`, encapsulating
   the details on the MCP side
6. **`rename_symbol` AST rewriting has different semantics from LSP `rename`**: LSP
   `textDocument/rename` is URI + position + new_name → WorkspaceEdit; MCP `rename_symbol` is
   source + old_name + new_name → a new source. **It cannot be reused directly**. **Mitigation**:
   Separately implement `src/middle/rename.rs`, performing scope-aware reference rewriting
   independently of the LSP handler implementation

## Open Questions

- [ ] `mcp-rust-sdk` selection / self-implementation? (@Chen Xu: evaluate the June version of
      rust-sdk first, then decide)
- [ ] HTTP authentication path? (revisit in the v0.10 RFC)
- [ ] Should `MCP` output `tools/list` at startup for proactive AI discovery? (required by the MCP
      standard, **implemented by default**)
- [ ] Should `typecheck` support `mode: "fast|full"` (fast = only a subset of the current file, full
      = the entire workspace)?
- [ ] Is the parse_source P99 < 100ms performance budget realistic? (needs to benchmark the actual
      overhead of RFC-017's delivered `DocumentCache` in source-string mode)

## References

- [RFC-017: Language Server Protocol (LSP) Support Design](../accepted/017-lsp-support.md)
- [RFC-013: Error Code Specification Design](../accepted/013-error-code-specification.md)
- [RFC-014: Package Management System Design](../accepted/014-package-manager.md)
- [RFC-015: YaoXiang Configuration System Design](../accepted/015-configuration-system.md)
- [MCP Specification](https://modelcontextprotocol.io/)
- [MCP Rust SDK](https://github.com/modelcontextprotocol/rust-sdk)
- [JSON-RPC 2.0](https://www.jsonrpc.org/specification)
- [LSP Specification 3.18](https://github.com/microsoft/language-server-protocol/blob/main/specifications/specification-3-18.md)
- [Rust Analyzer](https://rust-analyzer.github.io/) — M2 / MCP integration reference
- [zed-industries/zed MCP implementation](https://github.com/zed-industries/zed/tree/main/crates/mcp)
