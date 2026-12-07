//! `tt agent end`: close a marked phase into one entry. Returns a typed result and
//! never prints or exits, so the CLI and the MCP server share one close.

use chrono::Local;

use crate::audit;
use crate::marks::{self, CloseStart, MarkRef};
use crate::tracker::IdleInterval;

use super::outcome::{Ended, GapRefusal, Stop};
use super::{
    Span, instant, log_request, mark_dir, parse_whole_minutes, phase_name, round_minutes, round_to,
    rounded_minutes, stamp_label, stamp_session, unfinished_close,
};

/// Everything `tt agent end` closes a phase with apart from the phase itself, so the
/// phase stays three plain arguments.
pub struct Close<'a> {
    pub summary: &'a str,
    /// The CLI's own argument text: one parser reads it, whoever the caller is.
    pub minutes: Option<&'a str>,
    pub full: bool,
    pub trim: bool,
    pub session: Option<&'a str>,
    pub data: Option<serde_json::Value>,
}

/// Close a marked phase, measured to its last **bare** heartbeat wherever that sits in
/// the beats file; only a phase with no bare beat measures to now. A flagged silence
/// with nothing said about it **refuses** the close. Explicit minutes win over both
/// flags and skip the mark's timestamps; `full` logs the measured span, `trim` it minus
/// every gap.
pub fn end_mark(mark: MarkRef, close: Close) -> Result<Ended, Stop> {
    let Close {
        summary,
        minutes,
        full,
        trim,
        session,
        data,
    } = close;
    let mut data = stamp_label(data, mark.agent)?;
    if let Some(session) = session {
        data = Some(stamp_session(data, session)?);
    }

    let dir = mark_dir()?;
    if marks::is_closing_in(&dir, mark) {
        return Err(unfinished_close(mark));
    }

    let mut idle = Vec::new();
    let mut split_at_idle = false;
    // Stays `None` on the explicit-minutes path.
    let mut anchor = None;
    // The start of the mark this close read; `None` when it read no mark.
    let mut marked_start = None;

    // What this close leaves for the audit: the mark's head on the explicit-minutes
    // path, one stretch per gap `trim` cuts, nothing at all for `full`.
    let mut remainder: Vec<(i64, i64)> = Vec::new();

    // Read once: the clamp and the stored start must use the same step.
    let step = round_minutes();
    let minutes = match minutes {
        Some(raw) => {
            let minutes = parse_whole_minutes(raw)?;
            // The one mark read on this path, and only to state what it leaves
            // behind: explicit minutes still close a phase with no mark at all.
            if let Some(marked) = marks::read_phase_in(&dir, mark).ok().flatten() {
                marked_start = Some(marked.started);
                let head = (marked.started, Local::now().timestamp() - minutes * 60);
                if head.1 > head.0 {
                    remainder.push(head);
                }
            }
            minutes
        }
        None => {
            let Some(marked) = marks::read_phase_in(&dir, mark)? else {
                return Err(Stop::bad_request(format!(
                    "tt: no mark for {} — pass minutes explicitly",
                    phase_name(mark)
                )));
            };

            marked_start = Some(marked.started);
            // Clamped, so a heartbeat behind the mark is a zero-length phase.
            let ended = marked.measured_end(Local::now().timestamp());
            let measured = (ended - marked.started) / 60;
            // The gaps are epochs on this timeline, so the entry ends where it does.
            anchor = Some(instant(ended)?);

            let gaps = marked.flagged_gaps(ended, audit::thresholds());
            if gaps.is_empty() {
                measured
            } else {
                // One interval per flagged gap whether or not the caller trimmed.
                // The duration floors to whole minutes, so the entry can start
                // after the mark; clamp the gaps to the entry.
                let entry_start = ended - round_to(measured, step) * 60;
                idle = gaps
                    .iter()
                    .filter(|&&(_, to)| to > entry_start)
                    .map(|&(from, to)| {
                        Ok(IdleInterval::new(
                            instant(from.max(entry_start))?,
                            instant(to)?,
                        ))
                    })
                    .collect::<anyhow::Result<Vec<_>>>()?;
                // Every over-threshold gap. Reported, never logged: `split_at_idle` subtracts.
                let silent: i64 = gaps.iter().map(|(from, to)| (to - from) / 60).sum();
                let trimmed = (measured - silent).max(0);

                let trim_offered = trim_leaves_work(marked.started, entry_start, ended, &idle)?;

                if full {
                    measured
                } else if trim {
                    if !trim_offered {
                        // Nothing would be logged: the mark stays open, nothing is written.
                        return Err(Stop::bad_request(format!(
                            "tt: --trim would log 0s, the gaps cover all of the {measured}m span — use --full or pass the real minutes"
                        )));
                    }
                    // The measured span, not `trimmed`: `split_at_idle` cuts the same gaps.
                    split_at_idle = true;
                    remainder = gaps.clone();
                    measured
                } else {
                    return Err(Stop::Refused(GapRefusal::new(
                        phase_name(mark),
                        &gaps,
                        measured,
                        trimmed,
                        trim_offered,
                    )));
                }
            }
        }
    };

    // The gate writes the sentinel inside the store lock, before the entry, so a
    // concurrent closer logs nothing and a failure here logs nothing.
    let logged_minutes = rounded_minutes(minutes, step)?;
    let request = log_request(
        mark.project,
        mark.issue,
        mark.phase,
        summary,
        logged_minutes,
        Span {
            idle,
            trim: split_at_idle,
            ended_at: anchor,
        },
        data,
    );
    let recorded = match crate::commands::record_gated(request, || {
        Ok(marks::begin_close_in(&dir, mark, marked_start)?)
    })? {
        Ok(recorded) => recorded,
        Err(refused) => return Err(refused_close(mark, refused)),
    };

    let warnings = record_remainder(mark, session, &remainder);
    // Cleared only once the entry is recorded; a refusal leaves the mark and its beats.
    let clear_error = marks::cancel_in(&dir, mark)
        .err()
        .map(|err| err.to_string());
    Ok(Ended {
        recorded,
        warnings,
        clear_error,
    })
}

/// Whether a trim records time **inside the mark**, judged in seconds. Whole minutes
/// hide a sub-minute remainder, and the rounding step can pad the entry before the
/// mark, which is no work. The guard and the refusal's options both ask this.
fn trim_leaves_work(
    mark_start: i64,
    entry_start: i64,
    ended: i64,
    idle: &[IdleInterval],
) -> anyhow::Result<bool> {
    let spans = crate::tracker::trim_spans_within(
        instant(entry_start.max(mark_start))?,
        instant(ended)?,
        idle,
    );
    Ok(!spans.is_empty())
}

/// Why the gate let no entry through.
fn refused_close(mark: MarkRef, refused: CloseStart) -> Stop {
    match refused {
        CloseStart::Unfinished => unfinished_close(mark),
        CloseStart::Gone => Stop::Rejected {
            // Not 64: that code tells an agent to log the phase with `item`.
            code: 66,
            lines: vec![format!(
                "tt: {} is closed already — another close took it. Nothing was logged here. Do not log it again.",
                phase_name(mark)
            )],
        },
        CloseStart::Started => unreachable!("a started close records its entry"),
    }
}

/// Dismiss what a close left uncovered, for the session it names. Keyed by session
/// and never by mark: several labelled marks under one orchestrator clear against the
/// same session's rows. **Warns and returns**, whatever fails — the close is already
/// recorded, and `end`'s exit codes are a documented contract.
fn record_remainder(mark: MarkRef, session: Option<&str>, remainder: &[(i64, i64)]) -> Vec<String> {
    if remainder.is_empty() {
        return Vec::new();
    }
    let Some(session) = session else {
        let minutes: i64 = remainder.iter().map(|(from, to)| (to - from) / 60).sum();
        return vec![
            format!(
                "tt: {}m of {}'s span is not covered by this entry",
                minutes,
                phase_name(mark)
            ),
            format!(
                "tt: pass --session <id> to dismiss it, or clear it with tt agent audit --json --project {}",
                mark.project
            ),
        ];
    };

    let Some(dir) = crate::dismissed::dismissed_dir() else {
        return vec![
            "tt: no cache directory for the dismissals — the remainder stays unaccounted"
                .to_string(),
        ];
    };
    let mut warnings = Vec::new();
    for &(start, end) in remainder {
        let record = crate::dismissed::Dismissal {
            project: mark.project.to_string(),
            session_id: crate::paths::sanitise_key(session),
            start,
            end,
            reason: Some(format!("not billed by the close of {}", phase_name(mark))),
        };
        if let Err(err) = crate::dismissed::write_in(&dir, &record) {
            warnings.push(format!(
                "tt: the remainder of {} was not dismissed: {err}",
                phase_name(mark)
            ));
        }
    }
    warnings
}
