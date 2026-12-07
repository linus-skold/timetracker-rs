//! The server's decisions that need no protocol: input rules and result shapes.

use serde_json::json;

use super::params::MarkParams;
use super::results::respond;
use super::*;
use crate::agent::PHASES;
use crate::agent::outcome::GapRefusal;

fn mark_params(value: serde_json::Value) -> Result<MarkParams, serde_json::Error> {
    serde_json::from_value(value)
}

#[test]
fn a_phase_outside_the_vocabulary_is_rejected() {
    for phase in PHASES {
        mark_params(json!({"project": "demo", "issue": 1, "phase": phase})).expect(phase);
    }
    let error = mark_params(json!({"project": "demo", "issue": 1, "phase": "coding"})).unwrap_err();
    assert!(
        error.to_string().contains("phase must be one of"),
        "{error}"
    );
}

#[test]
fn an_issue_is_a_number_or_the_dash() {
    for issue in [json!(12), json!("-"), json!("12"), json!("007")] {
        mark_params(json!({"project": "demo", "issue": issue, "phase": "impl"}))
            .expect("a valid issue");
    }
    for issue in [json!("abc"), json!(-3), json!(1.5), json!({}), json!("")] {
        assert!(
            mark_params(json!({"project": "demo", "issue": issue, "phase": "impl"})).is_err(),
            "{issue}"
        );
    }
}

#[test]
fn the_phase_schema_lists_the_phase_vocabulary() {
    let router = TtServer::new().tool_router;
    let begin = router
        .list_all()
        .into_iter()
        .find(|tool| tool.name == "agent_begin")
        .expect("agent_begin");
    assert_eq!(
        begin.input_schema["properties"]["phase"]["enum"],
        json!(PHASES)
    );
}

#[test]
fn a_gap_refusal_is_a_structured_error() {
    let gaps = [(0, 50 * 60), (60 * 60, 90 * 60)];
    let refusal = GapRefusal::new("demo/7 impl".to_string(), &gaps, 100, 20, true);

    let result = respond(Err(Stop::Refused(refusal)));

    assert_eq!(result.is_error, Some(true));
    let body = result.structured_content.expect("structured content");
    assert_eq!(body["refused"], "gap");
    assert_eq!(body["gap_minutes"], 50);
    assert_eq!(body["measured_minutes"], 100);
    assert_eq!(body["trimmed_minutes"], 20);
    assert_eq!(body["options"], json!(["full", "trim"]));
}

#[test]
fn a_trim_that_would_log_nothing_is_not_offered() {
    let refusal = GapRefusal::new("demo/7 impl".to_string(), &[(0, 3600)], 60, 0, false);

    let body = respond(Err(Stop::Refused(refusal)))
        .structured_content
        .unwrap();

    assert_eq!(body["options"], json!(["full"]));
}

#[test]
fn another_stop_is_a_tool_error_with_its_message() {
    let result = respond(Err(Stop::bad_request("tt: no mark".to_string())));
    assert_eq!(result.is_error, Some(true));
    let body = result.structured_content.unwrap();
    assert_eq!(body["error"], "tt: no mark");
    assert_eq!(body["code"], 64);

    let failed = respond(Err(Stop::Failed(anyhow::anyhow!("disk full"))));
    assert_eq!(failed.structured_content.unwrap()["error"], "disk full");
}

#[test]
fn an_issue_is_kept_as_given_so_the_mark_key_matches_the_cli() {
    let text = mark_params(json!({"project": "demo", "issue": "007", "phase": "impl"})).unwrap();
    let number = mark_params(json!({"project": "demo", "issue": 7, "phase": "impl"})).unwrap();
    assert_eq!(text.issue.as_str(), "007");
    assert_eq!(number.issue.as_str(), "7");
}
#[test]
fn an_uncleared_mark_is_a_success_that_says_not_to_retry() {
    let recorded = crate::commands::Recorded {
        description: "x".to_string(),
        project: Some("demo".to_string()),
        tags: Vec::new(),
        duration: chrono::Duration::minutes(5),
    };
    let ended = crate::agent::outcome::Ended {
        recorded,
        warnings: Vec::new(),
        clear_error: Some("access denied".to_string()),
    };

    let result = respond(Ok(super::results::ended_json(&ended)));

    assert_eq!(result.is_error, Some(false));
    let body = result.structured_content.unwrap();
    assert_eq!(body["mark_cleared"], false);
    assert_eq!(body["logged"]["minutes"], 5);
    let next = body["next"].as_str().unwrap();
    assert!(next.contains("Do not retry") && next.contains("agent_cancel"));
}

#[test]
fn the_issue_schema_accepts_digit_text_as_the_parser_does() {
    let router = TtServer::new().tool_router;
    let begin = router
        .list_all()
        .into_iter()
        .find(|tool| tool.name == "agent_begin")
        .expect("agent_begin");
    let forms = &begin.input_schema["properties"]["issue"]["oneOf"];
    assert_eq!(forms[0]["type"], "integer");
    assert_eq!(forms[1]["type"], "string");
    assert_eq!(forms[1]["pattern"], "^([0-9]+|-)$");
}

#[test]
fn the_project_is_required_on_the_mark_tools_and_optional_on_open_marks() {
    assert!(mark_params(json!({"issue": 1, "phase": "impl"})).is_err());
    assert!(super::params::named_project("").is_err());
    let router = TtServer::new().tool_router;
    for tool in router.list_all() {
        let schema = &tool.input_schema;
        let required = schema
            .get("required")
            .and_then(|names| names.as_array())
            .is_some_and(|names| names.iter().any(|name| name == "project"));
        let takes_project = schema["properties"].get("project").is_some();
        assert_eq!(
            takes_project && tool.name != "open_marks",
            required,
            "{}",
            tool.name
        );
    }
}
