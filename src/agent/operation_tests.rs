//! The operations return typed results and neither print nor exit.

use std::fs;

use super::close::{Close, end_mark};
use super::operations::{begin_mark, cancel_mark, touch_mark};
use super::outcome::{BeginOutcome, Stop};
use crate::audit;
use crate::marks::{self, MarkRef};
use crate::storage;

const MARK: MarkRef = MarkRef {
    project: "demo",
    issue: "7",
    phase: "impl",
    agent: None,
};

fn close<'a>(summary: &'a str, minutes: Option<&'a str>, full: bool) -> Close<'a> {
    Close {
        summary,
        minutes,
        full,
        trim: false,
        session: None,
        data: None,
    }
}

/// An open mark that began `start_ago` minutes ago, with bare beats at the given
/// minutes after its start.
fn write_mark(start_ago: i64, beats_after_start: &[i64]) {
    let dir = marks::mark_dir().expect("a mark dir");
    let key = marks::mark_key(MARK);
    let start = chrono::Local::now().timestamp() - start_ago * 60;
    fs::create_dir_all(dir.join("beats")).unwrap();
    fs::write(marks::mark_path(&dir, &key), format!("{start}\n")).unwrap();
    let beats: String = beats_after_start
        .iter()
        .map(|minute| format!("{}\n", start + minute * 60))
        .collect();
    fs::write(marks::beats_path(&dir, &key), beats).unwrap();
}

fn entry_count() -> usize {
    storage::load_data().unwrap().entries.len()
}

#[test]
fn begin_then_end_logs_one_entry_and_clears_the_mark() {
    let _guard = storage::env_guard();
    storage::env_sandbox("agent-ops-roundtrip");

    let began = begin_mark(MARK).ok().expect("begin succeeds");
    assert!(matches!(began, BeginOutcome::Created { .. }));
    let again = begin_mark(MARK).ok().expect("a second begin succeeds");
    assert!(matches!(again, BeginOutcome::AlreadyOpen { .. }));
    touch_mark(MARK).ok().expect("the mark is open");

    let ended = end_mark(MARK, close("wired the thing", Some("5"), false))
        .ok()
        .expect("end succeeds");

    assert_eq!(ended.recorded.duration.num_minutes(), 5);
    assert_eq!(ended.recorded.project.as_deref(), Some("demo"));
    assert!(ended.recorded.tags.iter().any(|tag| tag == "agent"));
    assert!(ended.clear_error.is_none());
    assert_eq!(entry_count(), 1);
    assert!(marks::open_marks().is_empty(), "the close clears the mark");
}

#[test]
fn touching_an_unmarked_phase_is_rejected_with_code_64() {
    let _guard = storage::env_guard();
    storage::env_sandbox("agent-ops-touch");

    match touch_mark(MARK) {
        Err(Stop::Rejected { code, lines }) => {
            assert_eq!(code, 64);
            assert!(lines[0].contains("nothing to touch"), "{lines:?}");
        }
        _ => panic!("a touch with no mark must be rejected"),
    }
}

#[test]
fn a_bad_minutes_argument_is_rejected_before_anything_is_logged() {
    let _guard = storage::env_guard();
    storage::env_sandbox("agent-ops-minutes");

    match end_mark(MARK, close("x", Some("-5"), false)) {
        Err(Stop::Rejected { code, .. }) => assert_eq!(code, 64),
        _ => panic!("minutes with a sign must be rejected"),
    }
    assert_eq!(entry_count(), 0);
}

#[test]
fn a_flagged_gap_returns_a_refusal_and_keeps_the_mark() {
    let _guard = storage::env_guard();
    storage::env_sandbox("agent-ops-gap");
    let gap = audit::thresholds().gap;
    // One beat a minute in, the next a flagged silence later.
    write_mark(gap + 40, &[1, 1 + gap + 30]);

    let Err(Stop::Refused(refusal)) = end_mark(MARK, close("x", None, false)) else {
        panic!("a close over a flagged gap must be refused");
    };

    assert_eq!(refusal.gap_minutes, gap + 30);
    assert_eq!(refusal.measured_minutes, gap + 31);
    assert_eq!(refusal.trimmed_minutes, 1);
    assert!(refusal.lines()[1].contains("--full logs"), "{refusal:?}");
    assert_eq!(entry_count(), 0, "a refusal logs nothing");
    assert_eq!(marks::open_marks().len(), 1, "the mark stays open");
}

#[test]
fn full_logs_the_measured_span_over_a_flagged_gap() {
    let _guard = storage::env_guard();
    storage::env_sandbox("agent-ops-full");
    let gap = audit::thresholds().gap;
    write_mark(gap + 40, &[1, 1 + gap + 30]);

    let ended = end_mark(MARK, close("x", None, true))
        .ok()
        .expect("full overrides the refusal");

    assert_eq!(ended.recorded.duration.num_minutes(), gap + 31);
    assert_eq!(entry_count(), 1);
}

#[test]
fn cancel_drops_the_mark_and_logs_nothing() {
    let _guard = storage::env_guard();
    storage::env_sandbox("agent-ops-cancel");
    begin_mark(MARK).ok().expect("begin succeeds");

    cancel_mark(MARK).ok().expect("cancel succeeds");

    assert!(marks::open_marks().is_empty());
    assert_eq!(entry_count(), 0);
}

#[test]
fn minutes_too_large_to_back_date_are_rejected_not_overflowed() {
    let _guard = storage::env_guard();
    storage::env_sandbox("agent-ops-overflow");

    for raw in [
        "9223372036854775807",
        "153722867280912931",
        "99999999999999999999",
    ] {
        match end_mark(MARK, close("x", Some(raw), false)) {
            Err(Stop::Rejected { code, .. }) => assert_eq!(code, 64, "{raw}"),
            _ => panic!("{raw} must be rejected"),
        }
    }
    assert_eq!(entry_count(), 0);
}
#[test]
fn a_mark_that_cannot_be_cleared_still_returns_the_recorded_entry() {
    let _guard = storage::env_guard();
    storage::env_sandbox("agent-ops-uncleared");
    let dir = marks::mark_dir().expect("a mark dir");
    // A directory where the beats file belongs: removing it as a file fails.
    fs::create_dir_all(marks::beats_path(&dir, &marks::mark_key(MARK))).unwrap();

    let ended = end_mark(MARK, close("x", Some("5"), false))
        .ok()
        .expect("the entry is recorded");

    assert!(ended.clear_error.is_some());
    assert_eq!(entry_count(), 1);
}

#[test]
fn rounding_up_past_the_back_date_limit_is_rejected() {
    assert_eq!(super::rounded_minutes(5, 15).ok(), Some(15));
    match super::rounded_minutes(1, i64::MAX / 100) {
        Err(Stop::Rejected { code, .. }) => assert_eq!(code, 64),
        _ => panic!("a rounded count past the limit must be rejected"),
    }
}

/// A flagged silence from the start to the first beat, then 30 s to the last
/// beat: whole minutes floor the remainder to 0, the recorder stores 30 s.
fn write_mark_with_a_30_second_remainder() {
    let gap = audit::thresholds().gap;
    let first_beat = (gap + 20) * 60;
    write_mark(gap + 30, &[]);
    let dir = marks::mark_dir().expect("a mark dir");
    let key = marks::mark_key(MARK);
    let start: i64 = fs::read_to_string(marks::mark_path(&dir, &key))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    fs::write(
        marks::beats_path(&dir, &key),
        format!("{}\n{}\n", start + first_beat, start + first_beat + 30),
    )
    .unwrap();
}

#[test]
fn trim_keeps_a_sub_minute_remainder_and_logs_it() {
    let _guard = storage::env_guard();
    storage::env_sandbox("agent-ops-trim-remainder");
    write_mark_with_a_30_second_remainder();
    let mut request = close("x", None, false);
    request.trim = true;

    let ended = end_mark(MARK, request)
        .ok()
        .expect("a trim that leaves 30 s is accepted");

    assert_eq!(entry_count(), 1);
    assert_eq!(ended.recorded.duration.num_seconds(), 30);
}

#[test]
fn the_refusal_offers_trim_when_a_sub_minute_remainder_survives() {
    let _guard = storage::env_guard();
    storage::env_sandbox("agent-ops-refusal-remainder");
    write_mark_with_a_30_second_remainder();

    let Err(Stop::Refused(refusal)) = end_mark(MARK, close("x", None, false)) else {
        panic!("a close over a flagged gap must be refused");
    };

    assert_eq!(refusal.trimmed_minutes, 0, "whole minutes see nothing");
    assert!(refusal.trim_offered, "seconds see 30 s");
    assert!(refusal.lines()[1].contains("--trim logs under 1m"));
}

#[test]
fn rounding_padding_before_the_mark_is_not_work_a_trim_can_keep() {
    let _guard = storage::env_guard();
    let dir = storage::env_sandbox("agent-ops-trim-padding");
    fs::write(dir.join("config.toml"), "[agent]\nround_minutes = 15\n").unwrap();
    // No beat: 130 minutes is one flagged silence, and 135 rounded starts 5 before the mark.
    write_mark(130, &[]);
    let mut trimming = close("x", None, false);
    trimming.trim = true;

    match end_mark(MARK, trimming) {
        Err(Stop::Rejected { code, .. }) => assert_eq!(code, 64),
        _ => panic!("a trim with only padding left must be rejected"),
    }
    let Err(Stop::Refused(refusal)) = end_mark(MARK, close("x", None, false)) else {
        panic!("the plain close is refused");
    };

    assert!(!refusal.trim_offered, "trim is not offered either");
    assert_eq!(entry_count(), 0);
    assert_eq!(marks::open_marks().len(), 1, "the mark stays open");
}
#[test]
fn trim_over_a_span_that_is_all_gap_is_rejected_and_keeps_the_mark() {
    let _guard = storage::env_guard();
    storage::env_sandbox("agent-ops-trim-all-gap");
    // No beat at all: the whole span is one flagged silence.
    write_mark(audit::thresholds().unvouched + 10, &[]);
    let mut request = close("x", None, false);
    request.trim = true;

    match end_mark(MARK, request) {
        Err(Stop::Rejected { code, lines }) => {
            assert_eq!(code, 64);
            assert!(lines[0].contains("--trim would log 0s"), "{lines:?}");
        }
        _ => panic!("a trim that leaves nothing must be rejected"),
    }

    assert_eq!(entry_count(), 0);
    assert_eq!(marks::open_marks().len(), 1, "the mark stays open");
}
