//! The typed inputs of the MCP tools. A value that does not fit is rejected while
//! the arguments are read, so no tool body ever sees a bad phase or issue.

use std::borrow::Cow;
use std::path::Path;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, de};

use crate::agent::PHASES;
use crate::agent::outcome::Stop;
use crate::marks::MarkRef;
use crate::tracker::IdleInterval;

/// One of [`PHASES`]. That list stays the one source of the vocabulary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phase(String);

impl Phase {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Phase {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        if PHASES.contains(&raw.as_str()) {
            return Ok(Phase(raw));
        }
        Err(de::Error::custom(format!(
            "phase must be one of {}, got '{raw}'",
            PHASES.join(", ")
        )))
    }
}

impl JsonSchema for Phase {
    fn schema_name() -> Cow<'static, str> {
        "Phase".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "The kind of work.",
            "type": "string",
            "enum": PHASES,
        })
    }
}

/// An issue number, or `-` for work with no issue. Held as the text the marks use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue(String);

impl Issue {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawIssue {
    Number(u64),
    Text(String),
}

impl<'de> Deserialize<'de> for Issue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match RawIssue::deserialize(deserializer) {
            Ok(RawIssue::Number(number)) => Ok(Issue(number.to_string())),
            // A client may send the number as text.
            Ok(RawIssue::Text(text)) if text == "-" || is_number(&text) => Ok(Issue(text)),
            _ => Err(de::Error::custom(
                "issue must be an issue number, or \"-\" for work with no issue",
            )),
        }
    }
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

impl JsonSchema for Issue {
    fn schema_name() -> Cow<'static, str> {
        "Issue".into()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Issue number, or \"-\" for work with no issue.",
            "oneOf": [
                { "type": "integer", "minimum": 0 },
                { "type": "string", "const": "-" },
            ],
        })
    }
}

/// The project every tool defaults to: `$TT_PROJECT`, else the directory name of
/// the server's working directory. The skill states the same rule for the CLI.
pub fn default_project(env: Option<String>, working_dir: Option<&Path>) -> Option<String> {
    let from_env = env.filter(|project| !project.is_empty());
    from_env.or_else(|| {
        working_dir?
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
    })
}

/// `project` as given, or the default.
pub fn project_or_default(project: Option<&str>) -> Result<String, Stop> {
    if let Some(project) = project.filter(|project| !project.is_empty()) {
        return Ok(project.to_string());
    }
    let working_dir = std::env::current_dir().ok();
    default_project(std::env::var("TT_PROJECT").ok(), working_dir.as_deref()).ok_or_else(|| {
        Stop::bad_request(
            "tt: no project given, $TT_PROJECT is unset and the working directory has no name"
                .to_string(),
        )
    })
}

/// The mark a tool addresses.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct MarkParams {
    /// Project name. Default: $TT_PROJECT, else the server's working directory name.
    pub project: Option<String>,
    pub issue: Issue,
    pub phase: Phase,
    /// One subagent's label on this phase. It addresses a mark of its own, so parallel
    /// subagents each measure their own span.
    pub agent: Option<String>,
}

impl MarkParams {
    /// Run `operation` on the mark these params address.
    pub fn with_mark<T>(
        &self,
        operation: impl FnOnce(MarkRef) -> Result<T, Stop>,
    ) -> Result<T, Stop> {
        let project = project_or_default(self.project.as_deref())?;
        operation(MarkRef {
            project: &project,
            issue: &self.issue.0,
            phase: &self.phase.0,
            agent: self.agent.as_deref(),
        })
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EndParams {
    #[serde(flatten)]
    pub mark: MarkParams,
    /// 3-6 words of plain prose, with no issue number in them.
    pub summary: String,
    /// Whole minutes. They override the mark's own timestamps and both flags below.
    pub minutes: Option<u64>,
    /// After a gap refusal: log the whole measured span.
    #[serde(default)]
    pub full: bool,
    /// After a gap refusal: log the measured span minus every flagged gap.
    #[serde(default)]
    pub trim: bool,
    /// This session's id, from the per-prompt card. With it, the span this close leaves
    /// uncovered is dismissed for that session.
    pub session: Option<String>,
    /// Custom data for the entry, as a JSON object.
    pub data: Option<serde_json::Map<String, serde_json::Value>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ResolveParams {
    /// The row's session: this session's id, or a row's `session` from the audit.
    pub session: String,
    /// The row's `start`, in epoch seconds.
    pub start: i64,
    pub issue: Issue,
    pub phase: Phase,
    /// 3-6 words of plain prose, with no issue number in them.
    pub summary: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DismissParams {
    /// The activity session the stretch belongs to.
    pub session: String,
    /// Project name. Default: $TT_PROJECT, else the server's working directory name.
    pub project: Option<String>,
    /// Start of the stretch, in epoch seconds.
    pub start: i64,
    /// End of the stretch, in epoch seconds. It must come after the start.
    pub end: i64,
    /// Why it was not work, recorded as given.
    pub reason: Option<String>,
}

impl DismissParams {
    /// The stretch, from its epoch seconds.
    pub fn span(&self) -> Result<IdleInterval, Stop> {
        let instant = |epoch: i64| {
            crate::time::instant(epoch)
                .ok_or_else(|| Stop::bad_request(format!("tt: {epoch} is not a valid timestamp")))
        };
        Ok(IdleInterval::new(instant(self.start)?, instant(self.end)?))
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct OpenMarksParams {
    /// Only the marks of this project. Default: the marks of every project.
    pub project: Option<String>,
}
