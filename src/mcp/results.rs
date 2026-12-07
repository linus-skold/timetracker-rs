//! How an operation's typed result becomes a tool result. Every result is a JSON
//! object in `structuredContent`, also as text. A stop is a tool error, never a
//! protocol error: the client must show it to the model.

use chrono::Local;
use rmcp::model::CallToolResult;
use serde_json::{Value, json};

use crate::agent::outcome::{BeginOutcome, Ended, GapRefusal, Stop};
use crate::audit;
use crate::commands::Recorded;
use crate::marks::Lease;

/// The tool result for one operation.
pub fn respond(result: Result<Value, Stop>) -> CallToolResult {
    match result {
        Ok(value) => CallToolResult::structured(value),
        Err(stop) => CallToolResult::structured_error(stop_json(&stop)),
    }
}

fn stop_json(stop: &Stop) -> Value {
    match stop {
        Stop::Refused(refusal) => refusal_json(refusal),
        Stop::Rejected { code, .. } => json!({ "error": stop.message(), "code": code }),
        Stop::Failed(_) => json!({ "error": stop.message() }),
    }
}

/// The gap refusal, with what the caller may do about it.
fn refusal_json(refusal: &GapRefusal) -> Value {
    // The close's own rule: `trim` is offered only when it would log time.
    let options = match refusal.trim_offered {
        true => vec!["full", "trim"],
        false => vec!["full"],
    };
    json!({
        "refused": "gap",
        "phase": refusal.phase,
        "gap_minutes": refusal.gap_minutes,
        "gap_from": refusal.gap_from,
        "gap_to": refusal.gap_to,
        "measured_minutes": refusal.measured_minutes,
        "trimmed_minutes": refusal.trimmed_minutes,
        "options": options,
        "message": Stop::Refused(refusal.clone()).message(),
    })
}

pub fn begin_json(phase: &str, outcome: BeginOutcome) -> Value {
    match outcome {
        BeginOutcome::Created { start } => {
            json!({ "status": "created", "phase": phase, "started_at": start.to_rfc3339() })
        }
        BeginOutcome::AlreadyOpen { since } => json!({
            "status": "already_open",
            "phase": phase,
            "started_at": since.map(|start| start.to_rfc3339()),
        }),
    }
}

pub fn recorded_json(recorded: &Recorded) -> Value {
    json!({
        "description": recorded.description,
        "project": recorded.project,
        "tags": recorded.tags,
        "minutes": recorded.duration.num_minutes(),
    })
}

pub fn ended_json(ended: &Ended) -> Value {
    let mut result = json!({
        "logged": recorded_json(&ended.recorded),
        "mark_cleared": ended.clear_error.is_none(),
        "clear_error": ended.clear_error,
        "warnings": ended.warnings,
    });
    // Not an error: the entry is recorded, and a retry would log it twice.
    if ended.clear_error.is_some() {
        result["next"] =
            json!("Do not retry the close. Call agent_cancel once the mark directory is writable.");
    }
    result
}

/// The data `tt agent list` prints, one object for each open mark.
pub fn marks_json(leases: &[Lease]) -> Value {
    let now = Local::now();
    let thresholds = audit::thresholds();
    let marks: Vec<Value> = leases
        .iter()
        .map(|lease| {
            json!({
                "label": lease.mark.label(),
                "project": lease.mark.project,
                "issue": lease.mark.issue,
                "phase": lease.mark.phase,
                "agent": lease.mark.agent,
                "started_at": lease.mark.start.to_rfc3339(),
                "last_seen_at": lease.last_seen.map(|seen| seen.to_rfc3339()),
                "vouched": lease.vouched,
                "stale": lease.is_expired_at(now, thresholds),
            })
        })
        .collect();
    json!({ "marks": marks })
}
