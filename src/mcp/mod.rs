//! RFC-035: MCP Server（Model Context Protocol）支持。
//!
//! 为外部 AI Coding Agent（Claude Code / Codex / Cursor / Zed 等）提供基于 stdio
//! JSON-RPC 2.0 的结构化源码解析、格式化、类型与精化证明检查（含 Z3 结构化反例）、
//! 符号检索与错误码解释能力。

pub mod project;
pub mod server;
pub mod tools;

pub use project::{McpError, ProjectRoot, ProjectRootSource, ResolvedPath};
pub use server::{run_mcp_server, McpServer, MCP_PROTOCOL_VERSION, MCP_SCHEMA_VERSION};

#[cfg(test)]
mod tests;
