use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

fn write_files(root: &Path, files: &[(&str, &str)]) {
    for (relative, contents) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent directories");
        }
        fs::write(path, contents).expect("write file");
    }
}

fn fixture_project() -> TempDir {
    let tempdir = TempDir::new().expect("create tempdir");
    write_files(
        tempdir.path(),
        &[
            (
                "src/lib.rs",
                r#"
pub fn add(a: i32, b: i32) -> i32 {
    let result = a + b;
    result
}

pub fn process(items: &[i32]) -> i32 {
    let mut sum = 0;
    if !items.is_empty() {
        for item in items {
            if *item > 0 {
                sum += item;
            }
        }
    }
    sum
}
"#,
            ),
            (
                "src/prod_a.rs",
                r#"
pub fn duplicate_sum(items: &[i32]) -> i32 {
    let mut sum = 0;
    if !items.is_empty() {
        for item in items {
            if *item > 0 {
                sum += item;
            }
        }
    }
    sum
}
"#,
            ),
            (
                "src/prod_b.rs",
                r#"
pub fn duplicate_sum(items: &[i32]) -> i32 {
    let mut sum = 0;
    if !items.is_empty() {
        for item in items {
            if *item > 0 {
                sum += item;
            }
        }
    }
    sum
}
"#,
            ),
            (
                "web/app.ts",
                r#"
interface Config { enabled: boolean }
class Widget {}
function build(config: Config) { return config.enabled; }
describe("widget", () => {
  test("builds", () => {
    build({ enabled: true });
  });
});
"#,
            ),
            (
                "py/service.py",
                r#"
from unittest import TestCase

class Worker:
    pass

def run():
    return 1

class TestWorker(TestCase):
    pass

def test_basic():
    assert run() == 1
"#,
            ),
        ],
    );
    tempdir
}

// [spec:tokei:def:mcp/test]
#[test]
fn handshake_and_tools_list_include_tokei_tools() {
    let mut client = McpClient::spawn();
    let tools = client.list_tools();
    let names = tools
        .iter()
        .filter_map(|tool| tool.get("name").and_then(Value::as_str))
        .collect::<Vec<_>>();

    assert!(names.contains(&"tokei_languages"));
    assert!(names.contains(&"tokei_analyze"));
    assert!(names.contains(&"tokei_summary"));
    assert!(names.contains(&"tokei_discovery"));
    assert!(names.contains(&"tokei_refactor"));
    assert!(names.contains(&"tokei_porting"));
}

// [spec:tokei:def:mcp.state+1/test]
// [spec:tokei:req:mcp.analyze.execution/test]
// [spec:tokei:req:mcp.analyze.output+1/test]
// [spec:tokei:req:mcp.summary+1/test]
#[test]
fn analyze_returns_cached_analysis_and_summary_rollups() {
    let tempdir = fixture_project();
    let mut client = McpClient::spawn();

    let analysis = client.call_tool(
        "tokei_analyze",
        json!({
            "cwd": tempdir.path(),
            "paths": ["src"],
            "detail": "full",
            "entities": true,
            "complexity": true,
            "duplicates": true,
            "duplicateThreshold": 0.8
        }),
    );

    let analysis_id = analysis["analysisId"].as_str().expect("analysis id");
    assert!(analysis["analysis"]["Rust"].is_object());
    assert!(analysis["analysis"]["Complexity"]["Rust"]["functions"].is_array());
    assert!(analysis["analysis"]["Entities"]["Total"]["normalized"].is_object());
    assert!(analysis["analysis"]["Duplication"]["Rust"]["groups"].is_array());
    assert_eq!(
        analysis["availableSections"]["complexity"]["present"].as_bool(),
        Some(true)
    );
    assert_eq!(
        analysis["availableSections"]["entities"]["present"].as_bool(),
        Some(true)
    );
    assert_eq!(
        analysis["availableSections"]["duplication"]["present"].as_bool(),
        Some(true)
    );
    assert_eq!(
        analysis["errors"]["warnings"].as_array().map(Vec::len),
        Some(0)
    );
    assert_eq!(analysis["options"]["detail"].as_str(), Some("full"));
    assert_eq!(
        analysis["options"]["cwd"].as_str(),
        Some(tempdir.path().to_string_lossy().as_ref())
    );
    assert!(
        analysis["analysis"]["Rust"]["reports"]
            .as_array()
            .is_some_and(|reports| reports
                .iter()
                .any(|report| report["name"].as_str() == Some("src/lib.rs")))
    );
    assert_eq!(
        analysis["analysis"]["Complexity"]["Rust"]["functions"][0]["path"]
            .as_str()
            .unwrap_or_default()
            .starts_with("src/"),
        true
    );

    let summary = client.call_tool(
        "tokei_summary",
        json!({
            "analysisId": analysis_id,
            "sortBy": "code",
            "limit": 3
        }),
    );

    assert_eq!(summary["analysisId"].as_str(), Some(analysis_id));
    assert!(
        summary["topLanguages"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert!(
        summary["topFiles"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert!(
        summary["entitySummary"]["normalized"]["functions"]
            .as_u64()
            .is_some_and(|count| count > 0)
    );
    assert!(
        summary["topComplexityFunctions"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert!(
        summary["topDuplicateGroups"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert_eq!(
        summary["availableSections"]["complexity"]["present"].as_bool(),
        Some(true)
    );
    assert_eq!(
        summary["availableSections"]["entities"]["present"].as_bool(),
        Some(true)
    );
    assert_eq!(
        summary["errors"]["warnings"].as_array().map(Vec::len),
        Some(0)
    );
    assert_eq!(
        summary["topFiles"][0]["path"]
            .as_str()
            .unwrap_or_default()
            .starts_with("src/"),
        true
    );
    assert_eq!(
        summary["topDuplicateGroups"][0]["members"][0]["path"]
            .as_str()
            .unwrap_or_default()
            .starts_with("src/"),
        true
    );
}

// [spec:tokei:req:mcp.error/test]
// [spec:tokei:req:mcp.summary+1/test]
#[test]
fn summary_rejects_unknown_analysis_id() {
    let mut client = McpClient::spawn();
    let error = client.call_tool_error(
        "tokei_summary",
        json!({
            "analysisId": "analysis-999"
        }),
    );
    assert!(
        error["message"]
            .as_str()
            .unwrap_or_default()
            .contains("unknown analysisId"),
        "expected missing analysis error: {error:#}"
    );
}

// [spec:tokei:req:mcp.analyze.execution/test]
#[test]
fn analyze_rejects_missing_requested_path() {
    let tempdir = fixture_project();
    let mut client = McpClient::spawn();
    let error = client.call_tool_error(
        "tokei_analyze",
        json!({
            "cwd": tempdir.path(),
            "paths": ["missing-dir"]
        }),
    );
    assert!(
        error["message"]
            .as_str()
            .unwrap_or_default()
            .contains("input path not found: missing-dir"),
        "expected missing path error: {error:#}"
    );
}

// [spec:tokei:req:mcp.analyze.output+1/test]
// [spec:tokei:req:mcp.summary+1/test]
#[test]
fn summary_includes_fidelity_summary_and_missing_sections() {
    let tempdir = fixture_project();
    let mut client = McpClient::spawn();
    let analysis = client.call_tool(
        "tokei_analyze",
        json!({
            "cwd": tempdir.path(),
            "paths": ["src"],
            "detail": "full",
            "fidelity": "semantic",
            "fidelityDepth": "file",
            "entities": true
        }),
    );
    let analysis_id = analysis["analysisId"].as_str().expect("analysis id");
    assert_eq!(
        analysis["availableSections"]["fidelity"]["present"].as_bool(),
        Some(true)
    );
    assert_eq!(analysis["analysis"]["Fidelity"]["Total"]["scopes"]["prod"]["kinds"]["declarations"]["children"].get("src").is_some(), true);

    let summary = client.call_tool(
        "tokei_summary",
        json!({
            "analysisId": analysis_id
        }),
    );
    assert_eq!(
        summary["availableSections"]["fidelity"]["present"].as_bool(),
        Some(true)
    );
    assert_eq!(
        summary["availableSections"]["complexity"]["present"].as_bool(),
        Some(false)
    );
    assert_eq!(
        summary["availableSections"]["entities"]["present"].as_bool(),
        Some(true)
    );
    assert_eq!(
        summary["availableSections"]["duplication"]["present"].as_bool(),
        Some(false)
    );
    assert!(
        summary["missingSections"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item.as_str() == Some("complexity")))
    );
    assert!(summary["missingSections"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item.as_str() == Some("duplication"))
    }));
    assert_eq!(
        summary["fidelitySummary"]["mode"].as_str(),
        Some("semantic")
    );
    assert_eq!(
        summary["fidelitySummary"]["scopes"]["prod"]["kinds"]["declarations"]["paths"]["children"]
            .get("src")
            .is_some(),
        true
    );
}

// [spec:tokei:sem:mcp.quick/test]
#[test]
fn quick_returns_summary_without_intermediate_analysis_id() {
    let tempdir = fixture_project();
    let mut client = McpClient::spawn();
    let quick = client.call_tool(
        "tokei_quick",
        json!({
            "cwd": tempdir.path(),
            "paths": ["src"],
            "limit": 5
        }),
    );
    // Returns the summary shape directly.
    assert!(quick["analysisId"].as_str().is_some());
    assert!(quick["topLanguages"].as_array().is_some());
    assert!(quick["topFiles"].as_array().is_some());
    // Defaults inject fidelity=tests and entities=true, so fidelity summary and entity totals should be present.
    assert!(quick["fidelitySummary"].is_object());
    assert!(quick["entitySummary"].is_object());
    assert_eq!(
        quick["availableSections"]["fidelity"]["requested"].as_bool(),
        Some(true)
    );
    assert_eq!(
        quick["availableSections"]["entities"]["requested"].as_bool(),
        Some(true)
    );
}

// [spec:tokei:req:mcp.analyze.validation+1/test]
#[test]
fn analyze_rejects_missing_cwd() {
    let mut client = McpClient::spawn();
    let error = client.call_tool_error(
        "tokei_analyze",
        json!({
            "paths": ["src"]
        }),
    );
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|msg| msg.contains("cwd is required")),
        "expected 'cwd is required' error, got: {error}"
    );
}

// [spec:tokei:req:mcp.analyze.output+1/test]
// [spec:tokei:def:mcp.discovery+1/test]
// [spec:tokei:sem:mcp.refactor+1/test]
// [spec:tokei:def:mcp.porting/test]
#[test]
fn scenario_tools_return_compact_agent_views() {
    let tempdir = fixture_project();
    let mut client = McpClient::spawn();
    let analysis = client.call_tool(
        "tokei_analyze",
        json!({
            "cwd": tempdir.path(),
            "paths": ["src", "web", "py"],
            "entities": true,
            "complexity": true,
            "duplicates": true,
            "fidelity": "semantic",
            "fidelityDepth": "file"
        }),
    );
    let analysis_id = analysis["analysisId"].as_str().expect("analysis id");
    assert!(analysis.get("analysis").is_none());
    assert_eq!(analysis["options"]["detail"].as_str(), Some("compact"));
    assert_eq!(
        analysis["errors"]["warnings"].as_array().map(Vec::len),
        Some(0)
    );

    let discovery = client.call_tool(
        "tokei_discovery",
        json!({
            "analysisId": analysis_id,
            "maxDepth": 2,
            "limit": 5
        }),
    );
    assert!(
        discovery["languages"]
            .as_array()
            .is_some_and(|items| items.len() >= 3)
    );
    assert!(discovery["directories"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["path"].as_str() == Some("src"))
    }));
    assert!(
        discovery["entityTotals"]["normalized"]["functions"]
            .as_u64()
            .is_some_and(|count| count > 0)
    );
    assert_eq!(
        discovery["errors"]["warnings"].as_array().map(Vec::len),
        Some(0)
    );

    let refactor = client.call_tool(
        "tokei_refactor",
        json!({
            "analysisId": analysis_id,
            "limit": 5
        }),
    );
    assert!(
        refactor["complexityHotspots"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert!(
        refactor["duplicateHotspots"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert!(
        refactor["testFootprintByDirectory"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert_eq!(
        refactor["errors"]["warnings"].as_array().map(Vec::len),
        Some(0)
    );

    let porting = client.call_tool(
        "tokei_porting",
        json!({
            "analysisId": analysis_id,
            "maxDepth": 2,
            "limit": 5
        }),
    );
    assert!(
        porting["snapshot"]["languages"]
            .as_array()
            .is_some_and(|items| items.len() >= 3)
    );
    assert!(
        porting["snapshot"]["largestFiles"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );
    assert!(
        porting["snapshot"]["entityTotals"]["normalized"]["types"]
            .as_u64()
            .is_some_and(|count| count > 0)
    );
    assert_eq!(
        porting["errors"]["warnings"].as_array().map(Vec::len),
        Some(0)
    );
}

// [spec:tokei:req:mcp.analyze.validation+1/test]
// [spec:tokei:req:mcp.analyze.output+1/test]
#[test]
fn analyze_compact_sections_and_full_mode_validation_work() {
    let tempdir = fixture_project();
    let mut client = McpClient::spawn();

    let compact = client.call_tool(
        "tokei_analyze",
        json!({
            "cwd": tempdir.path(),
            "paths": ["src"],
            "detail": "compact",
            "sections": ["languages", "complexity"],
            "entities": true,
            "complexity": true
        }),
    );

    assert!(compact["analysis"]["Total"].is_object());
    assert!(compact["analysis"]["Rust"].is_object());
    assert!(compact["analysis"]["Complexity"]["Rust"]["functions"].is_array());
    assert!(compact["analysis"].get("Entities").is_none());
    assert_eq!(
        compact["errors"]["warnings"].as_array().map(Vec::len),
        Some(0)
    );

    let error = client.call_tool_error(
        "tokei_analyze",
        json!({
            "cwd": tempdir.path(),
            "paths": ["src"],
            "detail": "full",
            "sections": ["languages"]
        }),
    );
    assert!(
        error["message"]
            .as_str()
            .unwrap_or_default()
            .contains("sections can only be used with detail=\"compact\""),
        "expected detail/sections validation error: {error:#}"
    );
}

// [spec:tokei:def:mcp.languages/test]
#[test]
fn languages_tool_lists_catalog_ignoring_args() {
    let mut client = McpClient::spawn();
    let result = client.call_tool("tokei_languages", json!({ "ignored": 123 }));
    let languages = result["languages"].as_array().expect("languages array");
    let count = result["count"].as_u64().expect("count") as usize;
    assert_eq!(count, languages.len());
    assert!(count > 100);
    assert!(languages.iter().any(|entry| {
        entry["language"] == "Rust"
            && entry["extensions"]
                .as_array()
                .is_some_and(|exts| exts.iter().any(|ext| ext == "rs"))
    }));
    assert!(languages.iter().any(|entry| {
        entry["language"] == "Styx"
            && entry["extensions"]
                .as_array()
                .is_some_and(|exts| exts.iter().any(|ext| ext == "styx"))
    }));
}

// [spec:tokei:req:mcp.analyze.validation+1/test]
#[test]
fn mcp_validation_rejects_invalid_analyze_parameters() {
    let tempdir = fixture_project();
    let mut client = McpClient::spawn();
    let cwd = tempdir.path().to_string_lossy().into_owned();

    let invalid_cases = [
        (json!({ "cwd": "relative/path" }), "absolute path"),
        (
            json!({ "cwd": &cwd, "fidelity": "bogus" }),
            "unsupported fidelity",
        ),
        (
            json!({ "cwd": &cwd, "fidelityDepth": -1 }),
            "non-negative integer",
        ),
        (
            json!({ "cwd": &cwd, "fidelityDepth": "bad" }),
            "unsupported fidelityDepth",
        ),
        (json!({ "cwd": &cwd, "detail": 42 }), "detail must be"),
        (
            json!({ "cwd": &cwd, "detail": "verbose" }),
            "unsupported detail",
        ),
        (
            json!({ "cwd": &cwd, "sections": "languages" }),
            "sections must be an array",
        ),
        (
            json!({ "cwd": &cwd, "sections": ["bogus"] }),
            "unsupported section",
        ),
        (
            json!({ "cwd": &cwd, "duplicateThreshold": "0.5" }),
            "duplicateThreshold must be a number",
        ),
        (
            json!({ "cwd": &cwd, "duplicateThreshold": 1.5 }),
            "between 0.0 and 1.0",
        ),
        (
            json!({ "cwd": &cwd, "types": [123] }),
            "types entries must be strings",
        ),
        (
            json!({ "cwd": &cwd, "types": ["NotALang"] }),
            "Language not found",
        ),
        (
            json!({ "cwd": &cwd, "complexity": "yes" }),
            "complexity must be a boolean",
        ),
    ];

    for (args, expected) in invalid_cases {
        let error = client.call_tool_error("tokei_analyze", args.clone());
        let msg = error["message"].as_str().unwrap_or_default();
        assert!(
            msg.contains(expected),
            "args={args} expected={expected:?} got={msg:?}"
        );
    }

    let ok = client.call_tool("tokei_analyze", json!({ "cwd": &cwd, "paths": ["src"] }));
    let analysis_id = ok["analysisId"].as_str().unwrap();
    let bad_sort = client.call_tool_error(
        "tokei_summary",
        json!({ "analysisId": analysis_id, "sortBy": 99 }),
    );
    assert!(
        bad_sort["message"]
            .as_str()
            .unwrap_or_default()
            .contains("sortBy must be")
    );
}

// [spec:tokei:req:mcp.error/test]
#[test]
fn mcp_unknown_tool_keeps_session_alive() {
    let mut client = McpClient::spawn();
    let error = client.call_tool_error("tokei_does_not_exist", json!({}));
    assert!(
        error["message"]
            .as_str()
            .unwrap_or_default()
            .contains("unknown tool: tokei_does_not_exist")
    );

    let result = client.call_tool("tokei_languages", json!({}));
    assert!(result["count"].as_u64().is_some_and(|count| count > 0));
}

// [spec:tokei:req:mcp.analyze.output+1/test]
// [spec:tokei:req:mcp.summary+1/test]
// [spec:tokei:def:mcp.discovery+1/test]
#[test]
fn analyze_depth_truncation_paths_and_languages_section() {
    let tempdir = fixture_project();
    let mut client = McpClient::spawn();

    let result = client.call_tool(
        "tokei_analyze",
        json!({
            "cwd": tempdir.path(),
            "detail": "compact",
            "sections": ["languages", "fidelity"],
            "fidelity": "semantic",
            "fidelityDepth": 1,
            "complexity": true,
            "duplicates": true
        }),
    );

    assert_eq!(result["options"]["paths"], json!(["."]));
    assert!(result["analysis"]["Total"].is_object());
    assert!(result["analysis"]["Rust"].is_object());
    assert!(result["analysis"].get("Categories").is_none());
    assert!(result["analysis"].get("Complexity").is_none());
    assert!(result["analysis"].get("Entities").is_none());

    let decl_children = &result["analysis"]["Fidelity"]["Total"]["scopes"]["prod"]["kinds"]["declarations"]
        ["children"];
    assert!(
        decl_children.get("src").is_some(),
        "expected repo-relative 'src' child at fidelityDepth=1: {decl_children:#}"
    );
    assert!(
        decl_children["src"].get("children").is_none(),
        "expected fidelityDepth=1 to stop at top-level directory: {decl_children:#}"
    );

    let analysis_id = result["analysisId"].as_str().unwrap();
    let summary = client.call_tool(
        "tokei_summary",
        json!({ "analysisId": analysis_id, "limit": 0 }),
    );
    let missing = summary["missingSections"].as_array().unwrap();
    assert!(!missing.iter().any(|item| item == "complexity"));
    assert!(!missing.iter().any(|item| item == "duplication"));
    assert!(missing.iter().any(|item| item == "entities"));
}

struct McpClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl McpClient {
    fn spawn() -> Self {
        let binary = env!("CARGO_BIN_EXE_tokei-mcp");
        let mut child = Command::new(binary)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn tokei-mcp");

        let stdin = child.stdin.take().expect("child stdin");
        let stdout = child.stdout.take().expect("child stdout");
        let mut client = Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 1,
        };

        let init = client.request_ok(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {
                    "name": "test-client",
                    "version": "0.1.0"
                }
            }),
        );
        assert!(init["protocolVersion"].as_str().is_some());
        client.notify("notifications/initialized", json!({}));
        client
    }

    fn notify(&mut self, method: &str, params: Value) {
        let message = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        self.write_message(&message);
    }

    fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.request_ok(
            "tools/call",
            json!({
                "name": name,
                "arguments": arguments,
            }),
        );
        result["structuredContent"].clone()
    }

    fn call_tool_error(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.request_ok(
            "tools/call",
            json!({
                "name": name,
                "arguments": arguments,
            }),
        );
        assert_eq!(result["isError"].as_bool(), Some(true));
        let message = result["content"]
            .as_array()
            .and_then(|content| content.first())
            .and_then(|item| item["text"].as_str())
            .unwrap_or("")
            .to_owned();
        json!({ "message": message })
    }

    fn list_tools(&mut self) -> Vec<Value> {
        self.request_ok("tools/list", json!({}))["tools"]
            .as_array()
            .cloned()
            .expect("tools list")
    }

    fn request_ok(&mut self, method: &str, params: Value) -> Value {
        let response = self.request(method, params);
        if let Some(error) = response.get("error") {
            panic!("unexpected rpc error for {method}: {error:#}");
        }
        response["result"].clone()
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let message = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        self.write_message(&message);

        let response = self.read_message();
        assert_eq!(response["id"].as_u64(), Some(id));
        response
    }

    fn write_message(&mut self, value: &Value) {
        let payload = serde_json::to_string(value).expect("serialize request");
        writeln!(self.stdin, "{payload}").expect("write message");
        self.stdin.flush().expect("flush request");
    }

    fn read_message(&mut self) -> Value {
        let mut line = String::new();
        self.stdout.read_line(&mut line).expect("read response");
        serde_json::from_str(&line).expect("parse response")
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
