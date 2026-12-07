//! What an agent operation returns instead of printing or exiting. The CLI turns
//! these into the text and exit codes it always had; the MCP server serializes them.

use chrono::{DateTime, Local};

use crate::commands::Recorded;

use super::{article, clock};

/// Why an operation stopped before it finished.
pub enum Stop {
    /// A flagged silence nothing was said about. The CLI exits 65.
    Refused(GapRefusal),
    /// A request the state of the marks or the arguments rule out.
    Rejected { code: i32, lines: Vec<String> },
    /// Anything else: an I/O or store failure.
    Failed(anyhow::Error),
}

impl<E: Into<anyhow::Error>> From<E> for Stop {
    fn from(error: E) -> Self {
        Stop::Failed(error.into())
    }
}

impl Stop {
    /// Exit 64: the arguments are wrong, or there is nothing to act on.
    pub fn bad_request(line: String) -> Self {
        Stop::Rejected {
            code: 64,
            lines: vec![line],
        }
    }

    /// The message an MCP client reads: every line, as the CLI prints them.
    pub fn message(&self) -> String {
        match self {
            Stop::Refused(refusal) => refusal.lines().join(
                "
",
            ),
            Stop::Rejected { lines, .. } => lines.join(
                "
",
            ),
            Stop::Failed(error) => format!("{error:#}"),
        }
    }

    /// Print as the CLI always did and exit with its code. Only a failure returns,
    /// for `main` to report.
    pub fn finish_cli(self) -> anyhow::Error {
        let (code, lines) = match self {
            Stop::Refused(refusal) => (65, refusal.lines()),
            Stop::Rejected { code, lines } => (code, lines),
            Stop::Failed(error) => return error,
        };
        for line in lines {
            eprintln!("{line}");
        }
        std::process::exit(code);
    }
}

/// What `begin` did.
pub enum BeginOutcome {
    Created {
        start: DateTime<Local>,
    },
    /// The original start wins. `None` when the mark does not hold a timestamp.
    AlreadyOpen {
        since: Option<DateTime<Local>>,
    },
}

/// What a close that logged an entry leaves to report.
pub struct Ended {
    pub recorded: Recorded,
    /// Notes on the span the entry does not cover. The close itself is done.
    pub warnings: Vec<String>,
    /// Set when the entry is recorded but the mark file could not be removed.
    pub clear_error: Option<String>,
}

/// The close was refused for a flagged silence with nothing said about it.
/// Both totals are measured minutes, before any `agent.round_minutes` step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GapRefusal {
    /// The phase as the messages name it.
    pub phase: String,
    pub gap_minutes: i64,
    pub gap_from: i64,
    pub gap_to: i64,
    pub measured_minutes: i64,
    pub trimmed_minutes: i64,
    /// Whether `trim` would record time inside the mark. One rule with the close's own guard.
    pub trim_offered: bool,
}

impl GapRefusal {
    /// The worst of `gaps`; the **first** of two equal holes.
    pub fn new(
        phase: String,
        gaps: &[(i64, i64)],
        measured: i64,
        trimmed: i64,
        trim_offered: bool,
    ) -> Self {
        let mut worst = (0, 0, 0);
        for &(from, to) in gaps {
            let minutes = (to - from) / 60;
            if minutes > worst.0 {
                worst = (minutes, from, to);
            }
        }
        GapRefusal {
            phase,
            gap_minutes: worst.0,
            gap_from: worst.1,
            gap_to: worst.2,
            measured_minutes: measured,
            trimmed_minutes: trimmed,
            trim_offered,
        }
    }

    /// The lines the CLI prints on stderr.
    pub fn lines(&self) -> Vec<String> {
        let measured = self.measured_minutes;
        // Time inside the mark that survives a trim; under a minute reads as such.
        let offer = match (self.trim_offered, self.trimmed_minutes) {
            (false, _) => format!("tt: --full logs {measured}m"),
            (true, 0) => format!("tt: --full logs {measured}m, --trim logs under 1m"),
            (true, trimmed) => format!("tt: --full logs {measured}m, --trim logs {trimmed}m"),
        };
        vec![
            format!(
                "tt: {} has {} {}m gap ({}-{})",
                self.phase,
                article(self.gap_minutes),
                self.gap_minutes,
                clock(self.gap_from),
                clock(self.gap_to)
            ),
            offer,
            "tt: or pass the real minutes instead.".to_string(),
        ]
    }
}
