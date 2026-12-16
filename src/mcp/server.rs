//! MCP stdio JSON-RPC 2.0 服务端主循环（RFC-035）。
//!
//! 传输协议：每行一条 JSON-RPC 2.0 消息（换行分隔），日志走 stderr，stdout 专供协议帧。

use std::io::{self, BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;

use serde_json::{json, Value};

use crate::lsp::world::World;
use crate::mcp::project::{McpError, ProjectRoot};
use crate::mcp::tools::{dispatch_tool, tool_definitions};

/// MCP 协议版本（向后兼容 2024-11-05 / 2025-03-26 主流客户端）。
pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

/// 工具载荷契约版本（RFC-035）。
pub const MCP_SCHEMA_VERSION: &str = "1.0";

/// 单进程独立 MCP 服务器状态（持有独立 `World` 与项目根，零跨进程锁竞争）。
pub struct McpServer {
    project: ProjectRoot,
    world: World,
    workspace_loaded: bool,
}

impl McpServer {
    /// 创建绑定到指定项目根（或自动探测）的 MCP 服务器实例。
    pub fn new(project_root: Option<PathBuf>) -> Result<Self, McpError> {
        let project = ProjectRoot::detect(project_root)?;
        Ok(Self {
            project,
            world: World::new(),
            workspace_loaded: false,
        })
    }

    /// 返回当前绑定的项目根。
    pub fn project_root(&self) -> &ProjectRoot {
        &self.project
    }

    /// 处理单条 JSON-RPC 2.0 请求，返回 `Some(response)`；对合法 notification 返回 `None`。
    pub fn handle_message(
        &mut self,
        request: &Value,
    ) -> Option<Value> {
        let Some(obj) = request.as_object() else {
            return Some(jsonrpc_error(
                Value::Null,
                -32600,
                "Invalid Request: expected JSON object",
            ));
        };
        let raw_id = obj.get("id").cloned();
        let valid_id = match &raw_id {
            None => None,
            Some(Value::Null | Value::Number(_) | Value::String(_)) => raw_id.clone(),
            Some(_) => {
                return Some(jsonrpc_error(
                    Value::Null,
                    -32600,
                    "Invalid Request: 'id' must be a string, number, or null",
                ));
            }
        };
        if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Some(jsonrpc_error(
                valid_id.unwrap_or(Value::Null),
                -32600,
                "Invalid Request: 'jsonrpc' must be \"2.0\"",
            ));
        }
        let method = match obj.get("method").and_then(Value::as_str) {
            Some(m) => m,
            None => {
                return Some(jsonrpc_error(
                    valid_id.unwrap_or(Value::Null),
                    -32600,
                    "Invalid Request: missing 'method'",
                ));
            }
        };

        // 合法 JSON-RPC 2.0 notification（jsonrpc=="2.0" + 字符串 method + 无 id）不回包
        let req_id = valid_id?;
        let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

        match method {
            "initialize" => Some(jsonrpc_ok(
                req_id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {}
                    },
                    "serverInfo": {
                        "name": "yaoxiang-mcp",
                        "version": crate::VERSION
                    }
                }),
            )),
            "ping" => Some(jsonrpc_ok(req_id, json!({}))),
            "tools/list" => Some(jsonrpc_ok(
                req_id,
                json!({
                    "tools": tool_definitions()
                }),
            )),
            "tools/call" => {
                let Some(tool_name) = params.get("name").and_then(Value::as_str) else {
                    return Some(jsonrpc_error(
                        req_id,
                        -32602,
                        "Invalid params: missing tool 'name'",
                    ));
                };
                let known_tool = tool_definitions().as_array().is_some_and(|tools| {
                    tools
                        .iter()
                        .any(|tool| tool.get("name").and_then(Value::as_str) == Some(tool_name))
                });
                if !known_tool {
                    return Some(jsonrpc_error(
                        req_id,
                        -32602,
                        &format!("Unknown tool: '{tool_name}'"),
                    ));
                }
                let tool_args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));

                // 捕获工具内部 panic 返回 JSON-RPC -32603，保持服务进程不退出（RFC-035）
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    dispatch_tool(
                        tool_name,
                        &tool_args,
                        &self.project,
                        &mut self.world,
                        &mut self.workspace_loaded,
                    )
                }));

                match outcome {
                    Ok(Ok(data)) => {
                        let text = serde_json::to_string_pretty(&data)
                            .unwrap_or_else(|_| data.to_string());
                        Some(jsonrpc_ok(
                            req_id,
                            json!({
                                "schemaVersion": MCP_SCHEMA_VERSION,
                                "isError": false,
                                "content": [
                                    { "type": "text", "text": text }
                                ],
                                "structuredContent": data
                            }),
                        ))
                    }
                    Ok(Err(err)) => Some(jsonrpc_ok(
                        req_id,
                        json!({
                            "schemaVersion": MCP_SCHEMA_VERSION,
                            "isError": true,
                            "errorCode": err.code,
                            "content": [
                                { "type": "text", "text": err.to_string() }
                            ]
                        }),
                    )),
                    Err(_) => Some(jsonrpc_error(
                        req_id,
                        -32603,
                        "Internal error: tool handler panicked",
                    )),
                }
            }
            other => Some(jsonrpc_error(
                req_id,
                -32601,
                &format!("Method not found: '{other}'"),
            )),
        }
    }

    /// 驱动任意 `BufRead` / `Write` 流运行 JSON-RPC 2.0 主循环（EOF 正常退出）。
    pub fn serve<R: BufRead, W: Write>(
        &mut self,
        reader: R,
        mut writer: W,
    ) -> io::Result<()> {
        for line in reader.lines() {
            let line = line?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let response = match serde_json::from_str::<Value>(trimmed) {
                Ok(req) => self.handle_message(&req),
                Err(err) => Some(jsonrpc_error(
                    Value::Null,
                    -32700,
                    &format!("Parse error: {err}"),
                )),
            };
            if let Some(resp) = response {
                let encoded = serde_json::to_string(&resp)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                writeln!(writer, "{encoded}")?;
                writer.flush()?;
            }
        }
        Ok(())
    }
}

/// 启动 stdio MCP 服务器（`yaoxiang mcp` 入口）。
pub fn run_mcp_server(project_root: Option<PathBuf>) -> anyhow::Result<()> {
    let mut server = McpServer::new(project_root).map_err(|e| anyhow::anyhow!("{e}"))?;
    let stdin = io::stdin();
    let stdout = io::stdout();
    server.serve(stdin.lock(), stdout.lock())?;
    Ok(())
}

fn jsonrpc_ok(
    id: Value,
    result: Value,
) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(
    id: Value,
    code: i64,
    message: &str,
) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}
