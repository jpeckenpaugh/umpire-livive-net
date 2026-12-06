//! Journal (`--journal` / `--level`) integration test.
//!
//! The journal is observer-only: it never feeds the commitment, so the canonical
//! event stream must stay byte-identical with or without `--journal`.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn scenario(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("scenarios")
        .join(format!("{name}.jsonl"))
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_umpire-cli"))
        .args(args)
        .output()
        .expect("run umpire-cli")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn is_journal(line: &str) -> bool {
    line.starts_with("{\"seq\":")
}

fn journal_lines(output: &Output) -> Vec<String> {
    stdout(output)
        .lines()
        .filter(|line| is_journal(line))
        .map(str::to_string)
        .collect()
}

/// Extract the `seq` integer from a journal wrapper line.
fn journal_seq(line: &str) -> u32 {
    let start = line.find("\"seq\":").expect("seq key") + "\"seq\":".len();
    let rest = &line[start..];
    let end = rest.find(',').expect("seq terminator");
    rest[..end].parse().expect("seq is u32")
}

fn journal_level(line: &str) -> &str {
    let start = line.find("\"level\":\"").expect("level key") + "\"level\":\"".len();
    let rest = &line[start..];
    let end = rest.find('"').expect("level terminator");
    &rest[..end]
}

#[test]
fn negative_journals_every_event_with_contiguous_seqs() {
    let path = scenario("negative");
    let output = run(&["--scenario", path.to_str().unwrap(), "--journal"]);
    let text = stdout(&output);
    let journal = journal_lines(&output);

    // 1 match_started + 5 rounds * 3 events + 3 rejections + 1 match_over.
    assert_eq!(journal.len(), 20, "unexpected journal size:\n{text}");

    let warn: Vec<&String> = journal
        .iter()
        .filter(|line| journal_level(line) == "warn")
        .collect();
    assert_eq!(warn.len(), 3, "expected 3 warn rejections:\n{text}");
    for line in &warn {
        assert!(
            line.contains("\"event\":\"rejected\""),
            "not a rejection: {line}"
        );
    }

    let seqs: Vec<u32> = journal.iter().map(|line| journal_seq(line)).collect();
    assert_eq!(
        seqs,
        (0..journal.len() as u32).collect::<Vec<u32>>(),
        "journal seq must be contiguous from 0 (oldest first)"
    );
}

#[test]
fn level_info_filters_out_warnings() {
    let path = scenario("negative");
    let output = run(&[
        "--scenario",
        path.to_str().unwrap(),
        "--journal",
        "--level",
        "info",
    ]);
    let text = stdout(&output);
    let journal = journal_lines(&output);

    assert!(!journal.is_empty(), "expected info journal lines:\n{text}");
    for line in &journal {
        assert_eq!(journal_level(line), "info", "leaked non-info line: {line}");
    }
    assert!(!text.contains("\"level\":\"warn\""), "warn leaked:\n{text}");
}

#[test]
fn level_warn_on_basic_is_empty_and_succeeds() {
    let path = scenario("basic");
    let output = run(&[
        "--scenario",
        path.to_str().unwrap(),
        "--journal",
        "--level",
        "warn",
    ]);
    let text = stdout(&output);

    assert_eq!(output.status.code(), Some(0), "basic should exit 0");
    assert!(
        journal_lines(&output).is_empty(),
        "basic has no rejections; journal should be empty:\n{text}"
    );
    assert!(
        text.contains("RPS_END"),
        "normal output still runs:\n{text}"
    );
}

#[test]
fn json_event_stream_is_unchanged_by_journal() {
    let path = scenario("basic");
    let output = run(&["--scenario", path.to_str().unwrap(), "--json", "--journal"]);
    let text = stdout(&output);

    // Strip journal wrapper lines; what remains must be the canonical oracle.
    let events: String = text
        .lines()
        .filter(|line| !is_journal(line))
        .map(|line| format!("{line}\n"))
        .collect();

    let expected = fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("expected")
            .join("basic.events"),
    )
    .expect("read expected/basic.events");

    assert_eq!(
        events.as_bytes(),
        expected.as_slice(),
        "canonical events changed when --journal was added"
    );
    assert!(
        !journal_lines(&output).is_empty(),
        "expected journal lines after the events"
    );
}
