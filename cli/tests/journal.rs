//! Journal (`--journal` / `--level`) integration test.
//!
//! Stream separation contract: stdout is always the pure canonical output
//! (JSONL under `--json`, human transcript otherwise); `--journal` writes
//! wrapper lines to **stderr**. The journal is observer-only: it never feeds
//! the commitment, so the canonical stream must stay byte-identical with or
//! without `--journal`/`--level`.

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

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn is_journal(line: &str) -> bool {
    line.starts_with("{\"seq\":")
}

fn journal_lines(output: &Output) -> Vec<String> {
    stderr(output)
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
fn negative_journals_every_event_to_stderr_with_contiguous_seqs() {
    let path = scenario("negative");
    let output = run(&["--scenario", path.to_str().unwrap(), "--journal"]);
    let human = stdout(&output);
    let err = stderr(&output);
    let journal = journal_lines(&output);

    // 1 match_started + 5 rounds * 3 events + 3 rejections + 1 match_over.
    assert_eq!(journal.len(), 20, "unexpected journal size:\n{err}");

    let warn: Vec<&String> = journal
        .iter()
        .filter(|line| journal_level(line) == "warn")
        .collect();
    assert_eq!(warn.len(), 3, "expected 3 warn rejections:\n{err}");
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

    // stdout is the human transcript: canonical human lines only, no wrappers.
    assert!(
        !human.lines().any(is_journal),
        "journal leaked to stdout:\n{human}"
    );
    assert!(
        human.starts_with("REJECT no_match"),
        "human transcript:\n{human}"
    );
    assert!(human.contains("RPS_BEGIN"), "human transcript:\n{human}");
    assert!(human.contains("RPS_END"), "human transcript:\n{human}");
    assert!(
        human.contains("REJECT match_over"),
        "human transcript:\n{human}"
    );
}

#[test]
fn level_info_filters_warnings_out_of_stderr() {
    let path = scenario("negative");
    let output = run(&[
        "--scenario",
        path.to_str().unwrap(),
        "--journal",
        "--level",
        "info",
    ]);
    let err = stderr(&output);
    let journal = journal_lines(&output);

    assert!(!journal.is_empty(), "expected info journal lines:\n{err}");
    for line in &journal {
        assert_eq!(journal_level(line), "info", "leaked non-info line: {line}");
    }
    assert!(!err.contains("\"level\":\"warn\""), "warn leaked:\n{err}");
    // Filtering the journal never touches the human transcript on stdout.
    assert!(stdout(&output).contains("RPS_END"));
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
    let err = stderr(&output);

    assert_eq!(output.status.code(), Some(0), "basic should exit 0");
    assert!(
        journal_lines(&output).is_empty(),
        "basic has no rejections; journal should be empty:\n{err}"
    );
    assert!(
        stdout(&output).contains("RPS_END"),
        "normal output still runs:\n{}",
        stdout(&output)
    );
}

#[test]
fn json_stdout_is_the_oracle_with_journal_on_stderr() {
    let path = scenario("basic");
    let output = run(&["--scenario", path.to_str().unwrap(), "--json", "--journal"]);
    let err = stderr(&output);

    let expected = fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("expected")
            .join("basic.events"),
    )
    .expect("read expected/basic.events");

    assert_eq!(
        output.stdout, expected,
        "canonical events changed when --journal was added"
    );
    assert!(
        err.contains("\"seq\":0"),
        "expected journal on stderr:\n{err}"
    );
    assert!(
        err.contains("\"level\":\"info\""),
        "expected an info wrapper on stderr:\n{err}"
    );
    assert!(
        !stdout(&output).lines().any(is_journal),
        "journal leaked to stdout:\n{}",
        stdout(&output)
    );
}

#[test]
fn json_without_journal_has_empty_stderr_and_unchanged_stdout() {
    let path = scenario("basic");
    let with = run(&["--scenario", path.to_str().unwrap(), "--json", "--journal"]);
    let without = run(&["--scenario", path.to_str().unwrap(), "--json"]);

    assert_eq!(
        stderr(&without),
        "",
        "no --journal means no introspection on stderr"
    );
    assert!(
        journal_lines(&without).is_empty(),
        "journal appeared without --journal"
    );
    assert_eq!(
        without.stdout, with.stdout,
        "--journal must not perturb the canonical stdout stream"
    );
}

#[test]
fn level_without_journal_is_inert() {
    let path = scenario("negative");
    let plain = run(&["--scenario", path.to_str().unwrap(), "--json"]);
    let levelled = run(&[
        "--scenario",
        path.to_str().unwrap(),
        "--json",
        "--level",
        "warn",
    ]);

    assert_eq!(stderr(&levelled), "", "--level alone writes no journal");
    assert_eq!(
        levelled.stdout, plain.stdout,
        "--level must not change stdout without --journal"
    );
}
