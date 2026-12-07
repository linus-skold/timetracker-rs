//! `tt mcp` end to end: the built binary, JSON-RPC over stdin and stdout, in a
//! sandbox. Every stdout line must be a protocol frame, and nothing else.

mod common;

use common::Case;
use serde_json::{Value, json};

const PHASES: [&str; 8] = [
    "plan", "impl", "qa", "review", "docs", "spike", "explore", "ops",
];

fn initialize_frames() -> Vec<Value> {
    vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "0"},
        }}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    ]
}

fn call(id: u64, tool: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": {"name": tool, "arguments": arguments}})
}

/// Run the server on `frames` after the handshake; the replies by id.
fn serve(case: &Case, env: &[(&str, &str)], frames: Vec<Value>) -> Vec<Value> {
    let mut input = initialize_frames();
    input.extend(frames);
    let body: String = input.iter().map(|frame| format!("{frame}\n")).collect();

    let run = case.run_with_stdin(&["mcp"], env, &body);

    run.assert_status(0);
    run.stdout
        .lines()
        .map(|line| {
            serde_json::from_str::<Value>(line)
                .unwrap_or_else(|_| panic!("stdout holds a line that is no frame: {line:?}"))
        })
        .collect()
}

fn reply(replies: &[Value], id: u64) -> &Value {
    replies
        .iter()
        .find(|frame| frame["id"] == id)
        .unwrap_or_else(|| panic!("no reply with id {id} in {replies:?}"))
}

#[test]
fn the_tool_list_has_the_seven_tools_and_the_phase_enum() {
    let case = Case::new("mcp-list");
    let replies = serve(
        &case,
        &[],
        vec![json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})],
    );

    let tools = reply(&replies, 2)["result"]["tools"].as_array().unwrap();
    let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort();
    assert_eq!(
        names,
        [
            "agent_begin",
            "agent_cancel",
            "agent_dismiss",
            "agent_end",
            "agent_resolve",
            "agent_touch",
            "open_marks"
        ]
    );
    for name in ["agent_begin", "agent_end", "agent_resolve"] {
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        assert_eq!(
            tool["inputSchema"]["properties"]["phase"]["enum"],
            json!(PHASES),
            "{name}"
        );
    }
}

#[test]
fn begin_then_end_logs_one_entry() {
    let case = Case::new("mcp-roundtrip");
    // One server run for each call: each reply is in before the next call goes out.
    let begun = serve(
        &case,
        &[],
        vec![call(
            2,
            "agent_begin",
            json!({"project": "demo", "issue": 7, "phase": "impl"}),
        )],
    );
    let listed = serve(&case, &[], vec![call(2, "open_marks", json!({}))]);
    let closed = serve(
        &case,
        &[],
        vec![call(
            2,
            "agent_end",
            json!({"project": "demo", "issue": 7, "phase": "impl",
                "summary": "wired the server", "minutes": 5}),
        )],
    );

    assert_eq!(reply(&begun, 2)["result"]["isError"], false);
    let marks = &reply(&listed, 2)["result"]["structuredContent"]["marks"];
    assert_eq!(marks[0]["label"], "demo/7 impl");
    let ended = &reply(&closed, 2)["result"];
    assert_eq!(ended["isError"], false);
    assert_eq!(ended["structuredContent"]["logged"]["minutes"], 5);

    let store = case.store();
    assert_eq!(store.entries.len(), 1);
    assert_eq!(store.entries[0].project.as_deref(), Some("demo"));
    assert!(store.entries[0].tags.iter().any(|tag| tag == "agent"));
    assert_eq!(case.mark_count(), 0, "the close clears the mark");
}

#[test]
fn an_invalid_phase_is_rejected_and_marks_nothing() {
    let case = Case::new("mcp-bad-phase");
    let replies = serve(
        &case,
        &[],
        vec![call(
            2,
            "agent_begin",
            json!({"project": "demo", "issue": 7, "phase": "coding"}),
        )],
    );

    let rejected = reply(&replies, 2);
    assert!(
        rejected.get("error").is_some() || rejected["result"]["isError"] == true,
        "{rejected}"
    );
    assert!(rejected.to_string().contains("phase must be one of"));
    assert_eq!(case.mark_count(), 0);
}

#[test]
fn a_gap_refusal_is_a_structured_tool_error_and_full_then_logs() {
    let case = Case::new("mcp-gap");
    let now = common::now();
    let start = now - 200 * 60;
    // One beat a minute in, the next 149 minutes later: over the 45-minute default.
    case.write_mark("demo.7.impl", start);
    case.beats_at("demo.7.impl", &[start + 60, start + 150 * 60]);
    let end = |id, extra: Value| {
        let mut arguments =
            json!({"project": "demo", "issue": 7, "phase": "impl", "summary": "long job"});
        arguments
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        call(id, "agent_end", arguments)
    };

    // Separate runs: the second call must see the mark the first one left open.
    let first = serve(&case, &[], vec![end(2, json!({}))]);
    let second = serve(&case, &[], vec![end(2, json!({"full": true}))]);

    let refused = &reply(&first, 2)["result"];
    assert_eq!(refused["isError"], true);
    let body = &refused["structuredContent"];
    assert_eq!(body["refused"], "gap");
    assert_eq!(body["gap_minutes"], 149);
    assert_eq!(body["measured_minutes"], 150);
    assert_eq!(body["trimmed_minutes"], 1);
    assert_eq!(body["options"], json!(["full", "trim"]));

    let logged = &reply(&second, 2)["result"];
    assert_eq!(logged["isError"], false);
    assert_eq!(logged["structuredContent"]["logged"]["minutes"], 150);
    assert_eq!(case.store().entries.len(), 1, "only the full close logs");
}

#[test]
fn a_mark_tool_without_a_project_is_rejected() {
    let case = Case::new("mcp-no-project");
    let replies = serve(
        &case,
        &[("TT_PROJECT", "from-env")],
        vec![call(
            2,
            "agent_begin",
            json!({"issue": "-", "phase": "plan"}),
        )],
    );

    let rejected = reply(&replies, 2);
    assert!(rejected.to_string().contains("project"), "{rejected}");
    assert_eq!(
        case.mark_count(),
        0,
        "$TT_PROJECT is not read by the server"
    );
}
