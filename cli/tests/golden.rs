//! Golden scenario integration test.
//!
//! For every `scenarios/*.jsonl`, run the built CLI in JSON mode and compare
//! stdout byte-for-byte with `expected/<name>.events`, then check the oracle
//! hash in `expected/<name>.hash`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use umpire_core::{parse_intent, State};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scenario_paths(scenarios: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(scenarios)
        .unwrap_or_else(|e| panic!("read {}: {e}", scenarios.display()))
        .map(|entry| entry.expect("read scenario entry").path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("jsonl"))
        .collect();
    paths.sort();
    paths
}

/// Hash from the last `match_over` event line, if the transcript completes.
fn match_over_hash(stdout: &str) -> Option<String> {
    let mut found = None;
    for line in stdout.lines() {
        if !line.contains("\"event\":\"match_over\"") {
            continue;
        }
        let start = line.find("\"hash\":\"")? + "\"hash\":\"".len();
        let rest = &line[start..];
        let end = rest.find('"')?;
        found = Some(rest[..end].to_string());
    }
    found
}

/// Replay a transcript through the authority and return the final state hash.
fn final_state_hash(transcript: &str) -> String {
    let mut state = State::new();
    for line in transcript.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if let Ok(intent) = parse_intent(line.as_bytes()) {
            state.apply(intent);
        }
    }
    format!("0x{:016x}", state.hash())
}

#[test]
fn every_scenario_matches_its_oracle() {
    let root = workspace_root();
    let scenarios = root.join("scenarios");
    let expected = root.join("expected");
    let paths = scenario_paths(&scenarios);
    assert!(
        !paths.is_empty(),
        "no scenarios found in {}",
        scenarios.display()
    );

    for path in paths {
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("scenario file name")
            .to_string();

        let expected_events = fs::read(expected.join(format!("{name}.events")))
            .unwrap_or_else(|e| panic!("read expected/{name}.events: {e}"));
        let expected_hash = fs::read_to_string(expected.join(format!("{name}.hash")))
            .unwrap_or_else(|e| panic!("read expected/{name}.hash: {e}"))
            .trim()
            .to_string();

        let output = Command::new(env!("CARGO_BIN_EXE_umpire-cli"))
            .arg("--scenario")
            .arg(&path)
            .arg("--json")
            .output()
            .unwrap_or_else(|e| panic!("run umpire-cli for {name}: {e}"));

        assert!(
            matches!(output.status.code(), Some(0) | Some(3)),
            "{name}: unexpected exit status {:?}",
            output.status
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "",
            "{name}: unexpected stderr"
        );
        assert_eq!(
            output.stdout, expected_events,
            "{name}: stdout does not match expected/{name}.events"
        );

        let stdout = String::from_utf8_lossy(&output.stdout);
        let transcript = fs::read_to_string(&path).expect("read scenario");
        let actual_hash = match_over_hash(&stdout).unwrap_or_else(|| final_state_hash(&transcript));
        assert_eq!(
            actual_hash, expected_hash,
            "{name}: hash does not match expected/{name}.hash"
        );
    }
}
