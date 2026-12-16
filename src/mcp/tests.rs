//! RFC-035 MCP Server 与结构化反例诊断闭环测试（Phase 3 Slice 3.3）。

use std::io::Cursor;

use serde_json::{json, Value};
use tempfile::TempDir;

use crate::mcp::tools::collect_workspace_yx_files;
use crate::mcp::{McpServer, ProjectRoot, ProjectRootSource, MCP_PROTOCOL_VERSION};
use crate::util::diagnostic::{ErrorCodeDefinition, JsonEmitter};
use crate::util::span::{Position, Span};

#[test]
fn test_mcp_project_root_rejects_path_traversal() {
    // Arrange
    let dir = TempDir::new().expect("创建临时项目目录失败");
    let inside = dir.path().join("main.yx");
    std::fs::write(&inside, "x = 1\n").expect("写入项目内文件失败");
    let root = ProjectRoot::detect(Some(dir.path().to_path_buf())).expect("探测项目根失败");

    // Act
    let ok = root.resolve("main.yx");
    let escaped = root.resolve("../outside.yx");

    // Assert
    assert_eq!(
        root.source,
        ProjectRootSource::CliFlag,
        "显式目录应标记为 CliFlag"
    );
    assert!(ok.is_ok(), "项目根内合法路径必须解析成功，实际: {ok:?}");
    let err = escaped.expect_err("越界相对路径必须被防穿越护栏拒绝");
    assert_eq!(
        err.code, "MCP-PATH-OUTSIDE-PROJECT",
        "越界路径必须返回 MCP-PATH-OUTSIDE-PROJECT 错误码"
    );
}

#[test]
fn test_mcp_initialize_and_tools_list_expose_seven_tools() {
    // Arrange
    let dir = TempDir::new().expect("创建临时项目目录失败");
    let mut server = McpServer::new(Some(dir.path().to_path_buf())).expect("创建 MCP 服务失败");
    let input = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2024-11-05\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n"
    );
    let mut output = Vec::new();

    // Act
    server
        .serve(Cursor::new(input.as_bytes()), &mut output)
        .expect("MCP stdio 协议处理不应失败");
    let lines: Vec<Value> = String::from_utf8(output)
        .expect("MCP 输出必须是合法 UTF-8")
        .lines()
        .map(|l| serde_json::from_str(l).expect("每行响应必须是合法 JSON"))
        .collect();

    // Assert
    assert_eq!(
        lines.len(),
        2,
        "notification 不得回包，2 条请求应恰好产出 2 条响应"
    );
    assert_eq!(
        lines[0]["result"]["serverInfo"]["name"], "yaoxiang-mcp",
        "initialize 必须返回服务器标识 yaoxiang-mcp"
    );
    assert_eq!(
        lines[0]["result"]["protocolVersion"], MCP_PROTOCOL_VERSION,
        "客户端请求受支持版本时必须回显该版本"
    );
    let tools = lines[1]["result"]["tools"]
        .as_array()
        .expect("tools/list 必须返回工具数组");
    assert_eq!(tools.len(), 7, "MCP 应暴露 7 个核心工具");
}

#[test]
fn test_mcp_check_source_exposes_structured_z3_counterexample() {
    // Arrange: 故意违反 `IsPositive(x) = { x > 0 }` 的源码，随后提供修复后版本验证 AI 自动修复闭环。
    let dir = TempDir::new().expect("创建临时项目目录失败");
    let mut server = McpServer::new(Some(dir.path().to_path_buf())).expect("创建 MCP 服务失败");
    let broken_source = concat!(
        "IsPositive: (x: Int) -> Type = { x > 0 }\n",
        "bad: (n: Int) -> (r: IsPositive(r)) = {\n",
        "    return n\n",
        "}\n",
    );
    let fixed_source = concat!(
        "IsPositive: (x: Int) -> Type = { x > 0 }\n",
        "good: (n: IsPositive(n)) -> (r: IsPositive(r)) = {\n",
        "    return n + 1\n",
        "}\n",
    );

    // Act
    let bad_resp = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "check_source",
                "arguments": { "source": broken_source, "verify": "l1" }
            }
        }))
        .expect("tools/call 必须返回响应");
    let fixed_resp = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "check_source",
                "arguments": { "source": fixed_source, "verify": "l1" }
            }
        }))
        .expect("tools/call 必须返回响应");

    // Assert
    assert_eq!(
        bad_resp["result"]["isError"], false,
        "编译期诊断属于结构化内容，不视作 MCP tool 错误"
    );
    let bad_data = &bad_resp["result"]["structuredContent"];
    assert_eq!(bad_data["ok"], false, "违反精化约束的源码检查必须失败");
    let diags = bad_data["diagnostics"]
        .as_array()
        .expect("diagnostics 必须是数组");
    let e4018 = diags
        .iter()
        .find(|d| d["code"] == "E4018")
        .unwrap_or_else(|| panic!("应返回 E4018 精化违例诊断，实际: {diags:?}"));
    let ce = &e4018["counterexample"];
    assert!(
        ce.is_object(),
        "E4018 必须携带结构化 counterexample 对象供 AI 消费，实际: {e4018:?}"
    );
    let assignments = ce["assignments"]
        .as_array()
        .expect("counterexample.assignments 必须是数组");
    assert!(
        !assignments.is_empty(),
        "Z3 反驳必须返回至少一条具体变量反例赋值，实际: {ce:?}"
    );

    let fixed_data = &fixed_resp["result"]["structuredContent"];
    assert_eq!(
        fixed_data["ok"], true,
        "修复后的源码重新检查必须通过，实际: {fixed_data:?}"
    );
    assert_eq!(fixed_data["errorCount"], 0, "修复后错误数必须为 0");
}

#[test]
fn test_mcp_parse_format_and_explain_tools() {
    // Arrange
    let dir = TempDir::new().expect("创建临时项目目录失败");
    let mut server = McpServer::new(Some(dir.path().to_path_buf())).expect("创建 MCP 服务失败");

    // Act
    let parse_resp = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "parse_source", "arguments": { "source": "add: (a: Int, b: Int) -> Int = a + b\n" } }
        }))
        .expect("parse_source 必须返回响应");
    let fmt_resp = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "format_source", "arguments": { "source": "add: (a: Int, b: Int) -> Int = a + b\n" } }
        }))
        .expect("format_source 必须返回响应");
    let explain_resp = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "explain_diagnostic", "arguments": { "code": "E4018", "lang": "en-US" } }
        }))
        .expect("explain_diagnostic 必须返回响应");

    // Assert
    assert_eq!(
        parse_resp["result"]["structuredContent"]["ok"], true,
        "合法源码 parse_source 必须成功"
    );
    assert_eq!(
        fmt_resp["result"]["structuredContent"]["ok"], true,
        "合法源码 format_source 必须成功"
    );
    assert_eq!(
        explain_resp["result"]["structuredContent"]["code"], "E4018",
        "explain_diagnostic 必须返回对应错误码详情"
    );
}

#[test]
fn test_mcp_typecheck_and_symbol_tools_work_in_temp_project() {
    // Arrange
    let dir = TempDir::new().expect("创建临时项目目录失败");
    let demo_path = dir.path().join("demo.yx");
    std::fs::write(
        &demo_path,
        "helper_add: (a: Int, b: Int) -> Int = a + b\nmain: () -> Int = helper_add(1, 2)\n",
    )
    .expect("写入临时项目源码失败");
    let mut server = McpServer::new(Some(dir.path().to_path_buf())).expect("创建 MCP 服务失败");

    // Act
    let tc_ok = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "typecheck", "arguments": { "file_paths": ["demo.yx"] } }
        }))
        .expect("typecheck 必须返回响应");
    let tc_escape = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "typecheck", "arguments": { "file_paths": ["../escape.yx"] } }
        }))
        .expect("越界 typecheck 必须返回工具错误响应");
    let lookup = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "lookup_symbol", "arguments": { "query": "helper_add" } }
        }))
        .expect("lookup_symbol 必须返回响应");
    let refs = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "find_references", "arguments": { "query": "helper_add" } }
        }))
        .expect("find_references 必须返回响应");

    // Assert
    assert_eq!(
        tc_ok["result"]["structuredContent"]["ok"], true,
        "合法项目文件 typecheck 必须通过，实际: {tc_ok:?}"
    );
    assert_eq!(
        tc_escape["result"]["isError"], true,
        "越界路径 typecheck 必须标记 isError=true"
    );
    assert_eq!(
        tc_escape["result"]["errorCode"], "MCP-PATH-OUTSIDE-PROJECT",
        "越界路径必须返回 MCP-PATH-OUTSIDE-PROJECT"
    );
    assert!(
        lookup["result"]["structuredContent"]["count"]
            .as_u64()
            .unwrap_or(0)
            >= 1,
        "lookup_symbol 应检索到工作区函数 helper_add，实际: {lookup:?}"
    );
    let symbols = lookup["result"]["structuredContent"]["symbols"]
        .as_array()
        .expect("lookup_symbol.symbols 必须是数组");
    let helper = symbols
        .iter()
        .find(|symbol| symbol["name"] == "helper_add")
        .unwrap_or_else(|| panic!("符号结果必须包含 helper_add，实际: {symbols:?}"));
    assert!(
        helper["uri"]
            .as_str()
            .is_some_and(|uri| uri.starts_with("file:///")),
        "工作区定义位置必须使用规范化 file URI，实际: {helper:?}"
    );
    assert!(
        refs["result"]["structuredContent"]["count"]
            .as_u64()
            .unwrap_or(0)
            >= 1,
        "find_references 应找到 helper_add 的定义/引用位置，实际: {refs:?}"
    );
    let locations = refs["result"]["structuredContent"]["locations"]
        .as_array()
        .expect("find_references.locations 必须是数组");
    assert!(
        locations
            .iter()
            .all(|location| location["file"] == "demo.yx"),
        "file URI 入库后 find_references 仍须显示项目相对路径，实际: {locations:?}"
    );
}

#[test]
fn test_mcp_workspace_scan_includes_file_beyond_128_limit() {
    // Arrange
    let dir = TempDir::new().expect("创建临时项目目录失败");
    for index in 0..129 {
        let name = format!("f{index:03}");
        std::fs::write(
            dir.path().join(format!("{name}.yx")),
            format!("{name}: () -> Int = {index}\n"),
        )
        .expect("写入边界扫描源码失败");
    }
    let project = ProjectRoot::detect(Some(dir.path().to_path_buf())).expect("探测项目根失败");

    // Act
    let mut files = Vec::new();
    collect_workspace_yx_files(&project, &project.root, &mut files);

    // Assert
    assert_eq!(files.len(), 129, "工作区扫描不得在第 128 个文件截断");
    assert!(
        files
            .iter()
            .any(|path| path.file_name().and_then(|name| name.to_str()) == Some("f128.yx")),
        "第 129 个源码文件必须进入索引输入，实际: {files:?}"
    );
}

#[test]
fn test_mcp_parse_source_uses_stable_statement_kind_names() {
    // Arrange
    let dir = TempDir::new().expect("创建临时项目目录失败");
    let mut server = McpServer::new(Some(dir.path().to_path_buf())).expect("创建 MCP 服务失败");
    let source = "use std.math\nAnswer: Type = Int\nanswer = 42\n";

    // Act
    let response = server.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "parse_source", "arguments": { "source": source } }
    }));

    // Assert
    let items = response.expect("parse_source 必须返回响应")["result"]["structuredContent"]
        ["items"]
        .as_array()
        .expect("parse_source.items 必须是数组")
        .clone();
    let kinds: Vec<&str> = items
        .iter()
        .map(|item| item["kind"].as_str().expect("items.kind 必须是字符串"))
        .collect();
    assert_eq!(
        kinds,
        ["Use", "TypeDefinition", "Assign"],
        "parse_source 必须返回稳定语句名而非 Debug discriminant，实际: {items:?}"
    );
}

#[test]
fn test_mcp_initialize_falls_back_for_unsupported_protocol_version() {
    // Arrange
    let dir = TempDir::new().expect("创建临时项目目录失败");
    let mut server = McpServer::new(Some(dir.path().to_path_buf())).expect("创建 MCP 服务失败");

    // Act
    let response = server.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": "2099-01-01" }
    }));

    // Assert
    assert_eq!(
        response.expect("initialize 必须返回响应")["result"]["protocolVersion"],
        MCP_PROTOCOL_VERSION,
        "不支持客户端版本时必须返回服务器实际支持的 {MCP_PROTOCOL_VERSION}"
    );
}

#[test]
fn test_mcp_unknown_tool_is_protocol_error() {
    // Arrange
    let dir = TempDir::new().expect("创建临时项目目录失败");
    let mut server = McpServer::new(Some(dir.path().to_path_buf())).expect("创建 MCP 服务失败");

    // Act
    let unknown = server.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "not_a_tool", "arguments": {} }
    }));
    // Assert
    let unknown = unknown.expect("未知工具必须返回协议错误响应");
    assert_eq!(unknown["error"]["code"], -32602, "未知工具必须返回 -32602");
    assert!(
        unknown["result"].is_null(),
        "未知工具不得伪装成工具执行结果: {unknown:?}"
    );
}

#[test]
fn test_mcp_known_tool_invalid_input_is_tool_result_error() {
    // Arrange
    let dir = TempDir::new().expect("创建临时项目目录失败");
    let mut server = McpServer::new(Some(dir.path().to_path_buf())).expect("创建 MCP 服务失败");

    // Act
    let invalid_input = server.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "parse_source", "arguments": {} }
    }));

    // Assert
    let invalid_input = invalid_input.expect("已知工具必须返回工具错误响应");
    assert_eq!(
        invalid_input["result"]["isError"], true,
        "已知工具的无效输入仍属于工具执行错误，实际: {invalid_input:?}"
    );
    assert_eq!(
        invalid_input["result"]["errorCode"], "MCP-INVALID-INPUT",
        "已知工具错误码不得受未知工具协议分支影响"
    );
}

#[cfg(windows)]
#[test]
fn test_mcp_raw_windows_drive_path_produces_symbol_file_uri() {
    // Arrange: TempDir 在 Windows 上返回原始盘符路径，直接覆盖 MCP 的 SemanticDB 摄入边界。
    let dir = TempDir::new().expect("创建临时项目目录失败");
    std::fs::write(
        dir.path().join("drive.yx"),
        "raw_drive_symbol: () -> Int = 42\n",
    )
    .expect("写入盘符路径源码失败");
    let mut server = McpServer::new(Some(dir.path().to_path_buf())).expect("创建 MCP 服务失败");

    // Act
    let response = server.handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "lookup_symbol", "arguments": { "query": "raw_drive_symbol" } }
    }));

    // Assert
    let symbols = response.expect("lookup_symbol 必须返回响应")["result"]["structuredContent"]
        ["symbols"]
        .as_array()
        .expect("symbols 必须是数组")
        .clone();
    let symbol = symbols
        .iter()
        .find(|symbol| symbol["name"] == "raw_drive_symbol")
        .unwrap_or_else(|| panic!("原始盘符路径中的符号必须可检索，实际: {symbols:?}"));
    assert!(
        symbol["uri"]
            .as_str()
            .is_some_and(|uri| uri.starts_with("file:///") && uri.ends_with("/drive.yx")),
        "原始 Windows 盘符路径必须转换成 file URI，实际: {symbol:?}"
    );
}

#[test]
fn test_json_emitter_preserves_help_related_and_counterexample() {
    // Arrange
    let span = Span::new(
        Position::with_offset(3, 5, 20),
        Position::with_offset(3, 12, 27),
    );
    let rel_span = Span::new(
        Position::with_offset(1, 1, 0),
        Position::with_offset(1, 8, 7),
    );
    let related_diag = crate::util::diagnostic::Diagnostic::info(
        "N0001".to_string(),
        "predicate Positive(x) defined here".to_string(),
        String::new(),
        Some(rel_span),
    );
    let diag = ErrorCodeDefinition::refinement_violated_with_counterexample(
        "x > 0",
        &[("x".to_string(), "0".to_string())],
    )
    .at(span)
    .with_help("ensure x is strictly positive before the call")
    .with_related(vec![related_diag])
    .build();

    // Act
    let rendered = JsonEmitter::render(&diag);
    let parsed: Value = serde_json::from_str(&rendered).expect("JsonEmitter 输出必须是合法 JSON");

    // Assert
    assert_eq!(parsed["code"], "E4018", "错误码应为 E4018");
    assert_eq!(
        parsed["help"], "ensure x is strictly positive before the call",
        "JSON 诊断必须保留 help 字段"
    );
    assert_eq!(
        parsed["relatedInformation"][0]["message"], "predicate Positive(x) defined here",
        "JSON 诊断必须保留 relatedInformation 数组"
    );
    assert_eq!(
        parsed["counterexample"]["constraint"], "x > 0",
        "JSON 诊断必须保留结构化 counterexample.constraint"
    );
    assert_eq!(
        parsed["counterexample"]["assignments"][0],
        json!(["x", "0"]),
        "JSON 诊断必须保留结构化反例变量赋值"
    );
}

#[test]
fn test_mcp_rejects_malformed_jsonrpc_requests_even_without_id() {
    // Arrange
    let mut server = McpServer::new(None).expect("创建 MCP 服务失败");

    // Act
    let missing_method = server.handle_message(&json!({ "jsonrpc": "2.0" }));
    let wrong_version =
        server.handle_message(&json!({ "jsonrpc": "1.0", "id": 1, "method": "ping" }));
    let invalid_id =
        server.handle_message(&json!({ "jsonrpc": "2.0", "id": [1, 2], "method": "ping" }));
    let valid_notif =
        server.handle_message(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    // Assert
    assert_eq!(
        missing_method.expect("缺 method 必须返回 -32600")["error"]["code"],
        -32600,
        "缺失 method 的请求即使无 id 也必须返回 -32600"
    );
    assert_eq!(
        wrong_version.expect("错误 jsonrpc 版本必须返回 -32600")["error"]["code"],
        -32600,
        "jsonrpc != 2.0 必须返回 -32600"
    );
    assert_eq!(
        invalid_id.expect("非法 id 类型必须返回 -32600")["error"]["code"],
        -32600,
        "数组型 id 必须返回 -32600"
    );
    assert!(
        valid_notif.is_none(),
        "合法 JSON-RPC 2.0 notification 必须静默不回包"
    );
}

#[cfg(unix)]
#[test]
fn test_mcp_blocks_symlink_escape_via_missing_parent_and_workspace_scan() {
    // Arrange: B4 回归——外部目录挂到项目内符号链接 `external`，同时构造：
    // 1) `missing/../external/secret.yx`（缺失前段触发词法规约后再逃逸符号链接）；
    // 2) `lookup_symbol` 工作区扫描不得跨入符号链接目录泄露外部符号 `outside_secret_fn`。
    use std::os::unix::fs::symlink;

    let project_dir = TempDir::new().expect("创建项目根目录失败");
    let outside_dir = TempDir::new().expect("创建外部目录失败");
    let secret_file = outside_dir.path().join("secret.yx");
    std::fs::write(&secret_file, "outside_secret_fn: () -> Int = 42\n").expect("写入外部文件失败");
    std::fs::write(
        project_dir.path().join("local.yx"),
        "inside_ok_fn: () -> Int = 1\n",
    )
    .expect("写入项目内文件失败");
    symlink(outside_dir.path(), project_dir.path().join("external")).expect("创建目录符号链接失败");

    let mut server =
        McpServer::new(Some(project_dir.path().to_path_buf())).expect("创建 MCP 服务失败");

    // Act
    let escape_resp = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "typecheck",
                "arguments": { "file_paths": ["missing/../external/secret.yx"] }
            }
        }))
        .expect("越界符号链接 typecheck 必须返回工具错误响应");
    let lookup_secret = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "lookup_symbol", "arguments": { "query": "outside_secret_fn" } }
        }))
        .expect("lookup_symbol 必须返回响应");
    let lookup_inside = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "lookup_symbol", "arguments": { "query": "inside_ok_fn" } }
        }))
        .expect("lookup_symbol 必须返回响应");

    // Assert
    assert_eq!(
        escape_resp["result"]["isError"], true,
        "经 missing/../external 逃逸的符号链接必须拒绝，实际: {escape_resp:?}"
    );
    assert_eq!(
        escape_resp["result"]["errorCode"], "MCP-PATH-OUTSIDE-PROJECT",
        "经符号链接逃逸必须返回 MCP-PATH-OUTSIDE-PROJECT，实际: {escape_resp:?}"
    );
    assert_eq!(
        lookup_secret["result"]["structuredContent"]["count"], 0,
        "工作区索引绝不能跟进符号链接目录并泄露 outside_secret_fn，实际: {lookup_secret:?}"
    );
    assert!(
        lookup_inside["result"]["structuredContent"]["count"]
            .as_u64()
            .unwrap_or(0)
            >= 1,
        "项目内真实文件 inside_ok_fn 仍应正常被索引，实际: {lookup_inside:?}"
    );
}

#[cfg(unix)]
#[test]
fn test_mcp_blocks_indirect_use_symlink_escape_in_typecheck_and_workspace_index() {
    // Arrange: B4 间接导入回归——项目内普通文件 `main.yx` 写 `use external.secret`，
    // `external` 是指向项目根外目录的符号链接；模块发现必须在读取 `secret.yx` 之前拦截，
    // 覆盖 `typecheck` 与 `lookup_symbol`（工作区索引）两条调用链。
    use std::os::unix::fs::symlink;

    let project_dir = TempDir::new().expect("创建项目根目录失败");
    let outside_dir = TempDir::new().expect("创建外部目录失败");
    std::fs::write(
        outside_dir.path().join("secret.yx"),
        "indirect_outside_secret: () -> Int = 99\n",
    )
    .expect("写入外部模块失败");
    symlink(outside_dir.path(), project_dir.path().join("external"))
        .expect("创建外部目录符号链接失败");
    std::fs::write(
        project_dir.path().join("main.yx"),
        "use external.secret\nmain: () -> Int = 1\n",
    )
    .expect("写入主文件失败");

    let mut server =
        McpServer::new(Some(project_dir.path().to_path_buf())).expect("创建 MCP 服务失败");

    // Act
    let tc_resp = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "typecheck", "arguments": { "file_paths": ["main.yx"] } }
        }))
        .expect("间接导入越界的 typecheck 必须返回工具错误响应");
    let lookup_resp = server
        .handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "lookup_symbol", "arguments": { "query": "indirect_outside_secret" } }
        }))
        .expect("lookup_symbol 必须返回响应");

    // Assert
    assert_eq!(
        tc_resp["result"]["isError"], true,
        "间接 use 越界符号链接模块必须被拒绝，实际: {tc_resp:?}"
    );
    assert_eq!(
        tc_resp["result"]["errorCode"], "MCP-PATH-OUTSIDE-PROJECT",
        "间接 use 越界必须返回 MCP-PATH-OUTSIDE-PROJECT，实际: {tc_resp:?}"
    );
    assert_eq!(
        lookup_resp["result"]["structuredContent"]["count"], 0,
        "工作区索引经由 main.yx 发现依赖时绝不能读取并索引外部 indirect_outside_secret，实际: {lookup_resp:?}"
    );
}
