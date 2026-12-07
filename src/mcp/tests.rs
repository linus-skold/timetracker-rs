//! The server's decisions that need no protocol: input rules and result shapes.

use std::path::Path;

use serde_json::json;

use super::params::{MarkParams, default_project};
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
        mark_params(json!({"issue": 1, "phase": phase})).expect(phase);
    }
    let error = mark_params(json!({"issue": 1, "phase": "coding"})).unwrap_err();
    assert!(
        error.to_string().contains("phase must be one of"),
        "{error}"
    );
}

#[test]
fn an_issue_is_a_number_or_the_dash() {
    for issue in [json!(12), json!("-"), json!("12")] {
        mark_params(json!({"issue": issue, "phase": "impl"})).expect("a valid issue");
    }
    for issue in [json!("abc"), json!(-3), json!(1.5), json!({}), json!("")] {
        assert!(
            mark_params(json!({"issue": issue, "phase": "impl"})).is_err(),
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
fn the_project_defaults_to_the_env_then_the_directory_name() {
    let dir = Path::new("/work/timetracker");
    assert_eq!(
        default_project(Some("named".into()), Some(dir)).as_deref(),
        Some("named")
    );
    assert_eq!(
        default_project(None, Some(dir)).as_deref(),
        Some("timetracker")
    );
    assert_eq!(
        default_project(Some(String::new()), Some(dir)).as_deref(),
        Some("timetracker"),
        "an empty $TT_PROJECT is unset"
    );
    assert_eq!(default_project(None, None), None);
}

#[test]
fn a_gap_refusal_is_a_structured_error() {
    let gaps = [(0, 50 * 60), (60 * 60, 90 * 60)];
    let refusal = GapRefusal::new("demo/7 impl".to_string(), &gaps, 100, 20);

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
    let refusal = GapRefusal::new("demo/7 impl".to_string(), &[(0, 3600)], 60, 0);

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
