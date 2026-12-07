//! The mark and ledger operations of `tt agent`, minus `end` (see `close`). Each
//! returns a typed result and never prints or exits.

use chrono::Local;

use crate::commands::{self, Recorded};
use crate::marks::{self, Begin, MarkRef, Touch};
use crate::tracker::IdleInterval;

use super::outcome::{BeginOutcome, Stop};
use super::{
    description, mark_dir, open_leases, phase_name, stamp_session, unaccounted_at, unfinished_close,
};

/// Open a mark, or keep the one already open: the original start wins.
pub fn begin_mark(mark: MarkRef) -> Result<BeginOutcome, Stop> {
    let dir = mark_dir()?;
    match marks::begin_in(&dir, mark)? {
        Begin::Created(start) => Ok(BeginOutcome::Created { start }),
        Begin::AlreadyOpen(since) => Ok(BeginOutcome::AlreadyOpen { since }),
        Begin::Closing => Err(unfinished_close(mark)),
    }
}

/// One heartbeat. A phase nobody began is rejected, and nothing is written.
pub fn touch_mark(mark: MarkRef) -> Result<(), Stop> {
    let dir = mark_dir()?;
    match marks::touch_in(&dir, mark)? {
        Touch::Recorded => Ok(()),
        Touch::NoMark => Err(Stop::bad_request(format!(
            "tt: no mark for {} — nothing to touch",
            phase_name(mark)
        ))),
    }
}

/// Drop a mark without logging, present or not.
pub fn cancel_mark(mark: MarkRef) -> Result<(), Stop> {
    let dir = mark_dir()?;
    marks::cancel_in(&dir, mark)?;
    Ok(())
}

/// Every open mark, newest first, narrowed to one project when given.
pub fn open_leases_of(project: Option<&str>) -> Vec<marks::Lease> {
    let mut leases = open_leases();
    if let Some(project) = project {
        leases.retain(|lease| marks::owned_by(&lease.mark, project));
    }
    leases
}

/// Cover the audit row with that session and start with one entry spanning it exactly.
/// The project is the matched row's, never an argument, and the span is logged
/// unrounded: a rounded duration reaches back past the row's start. A pair matching no
/// row writes nothing.
pub fn resolve_row(
    session: &str,
    start: i64,
    issue: &str,
    phase: &str,
    summary: &str,
) -> Result<Recorded, Stop> {
    // A row is addressed by the sanitised key its session file is named with.
    let session = crate::paths::sanitise_key(session);
    let rows = unaccounted_at(Local::now())?;
    let Some(row) = rows
        .iter()
        .find(|row| row.session_id == session && row.start.timestamp() == start)
    else {
        return Err(Stop::Rejected {
            code: 64,
            lines: vec![
                format!("tt: no unaccounted row for session {session} starting at {start}"),
                "tt: run tt agent audit --json to list the rows and the addresses they take."
                    .to_string(),
            ],
        });
    };

    let request = commands::LogRequest {
        description: description(&row.project, issue, phase, summary),
        // The row's own span, never rounded: `ended_at` is pinned, so a longer
        // duration would reach back past the row's start.
        time: row.end.signed_duration_since(row.start),
        extra_tags: Vec::new(),
        project: Some(row.project.clone()),
        idle: Vec::new(),
        // The row is one contiguous active stretch; nothing here may cut it again.
        trim: false,
        ended_at: Some(row.end),
        // Names the session, so this entry covers that agent's row and not a
        // concurrent agent's row over the same minutes.
        data: Some(stamp_session(None, &session)?),
        confirm_on_stderr: false,
    };
    match commands::record_gated(request, || Ok(marks::CloseStart::Started))? {
        Ok(recorded) => Ok(recorded),
        Err(_) => unreachable!("the always-open gate lets the entry through"),
    }
}

/// Record that one session's stretch of clock time was not work. Records the span as
/// given and matches no row: it is a statement about clock time, not an operation on a row.
pub fn dismiss_span(
    session: &str,
    project: &str,
    span: &IdleInterval,
    reason: Option<&str>,
) -> Result<(), Stop> {
    let (from, until) = (span.start.timestamp(), span.end.timestamp());
    if until <= from {
        return Err(Stop::bad_request(format!(
            "tt: a dismissal needs a span that ends after it starts, got {from}-{until}"
        )));
    }
    let dir = crate::dismissed::dismissed_dir().ok_or_else(|| {
        anyhow::anyhow!("could not determine a cache directory for the dismissals")
    })?;
    crate::dismissed::write_in(
        &dir,
        &crate::dismissed::Dismissal {
            project: project.to_string(),
            // The ledger matches an activity session by its file name, which is the
            // sanitised id; a raw id that sanitises differently would match no row.
            session_id: crate::paths::sanitise_key(session),
            start: from,
            end: until,
            reason: reason.map(str::to_string),
        },
    )?;
    Ok(())
}
