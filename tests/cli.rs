//! End-to-end runs of the binary, with a cleared environment.

use std::{
    path::Path,
    process::{Command, Output},
};

const INPUT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/messages.json");

fn bot(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_slack-intro-bot"))
        .args(args)
        .current_dir(dir)
        .env_clear()
        .output()
        .unwrap()
}

fn without_timestamp(report: &str) -> String {
    report
        .lines()
        .filter(|l| !l.starts_with("Generated at: "))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn dry_run_matches_legacy_report_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let out = bot(dir.path(), &["2025-11-03", "--input", INPUT, "--dry-run"]);
    assert!(out.status.success());
    assert_eq!(
        without_timestamp(&String::from_utf8(out.stdout).unwrap()),
        without_timestamp(include_str!("fixtures/report_full.md"))
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn writes_owner_only_report() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let out = bot(dir.path(), &["run", "2025-11-03", "--input", INPUT]);
    assert!(out.status.success());
    let path = dir
        .path()
        .join("welcome_messages/daily_intros_2025-11-03.md");
    let mode = std::fs::metadata(path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn rejects_output_outside_working_directory() {
    let dir = tempfile::tempdir().unwrap();
    let out = bot(
        dir.path(),
        &["--input", INPUT, "--output-dir", "../../../etc"],
    );
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid output directory"));
}

#[test]
fn missing_token_writes_error_report_and_fails() {
    let dir = tempfile::tempdir().unwrap();
    let out = bot(dir.path(), &["2025-11-03"]);
    assert!(!out.status.success());
    let report = std::fs::read_to_string(
        dir.path()
            .join("welcome_messages/daily_intros_2025-11-03.md"),
    )
    .unwrap();
    assert!(report.contains("## ⚠️ Error"));
    assert!(report.contains("SLACK_USER_TOKEN is not set"));
}

#[test]
fn malformed_input_fails_without_a_report() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("bad.json"), r#"{"nothing": []}"#).unwrap();
    let out = bot(dir.path(), &["--input", "bad.json"]);
    assert!(!out.status.success());
    assert!(!dir.path().join("welcome_messages").exists());
}

#[test]
fn request_mode_prints_prompt_and_saves_json() {
    let dir = tempfile::tempdir().unwrap();
    let auto = ["auto", "2025-10-01", "2025-10-09"];
    let request = [
        "request",
        "2025-10-01",
        "2025-10-09",
        "--output",
        "req/r.json",
    ];
    for args in [&auto[..], &request[..]] {
        let out = bot(dir.path(), args);
        assert!(out.status.success());
        let prompt = String::from_utf8(out.stdout).unwrap();
        assert!(prompt.contains("in:intros after:2025-10-01 before:2025-10-09"));
        assert!(prompt.contains("mcp_Zapier_slack_find_message"));
        let command = format!("'{}' run --input ", env!("CARGO_BIN_EXE_slack-intro-bot"));
        assert!(prompt.contains(&command));
    }
    let saved = std::fs::read_to_string(dir.path().join("req/r.json")).unwrap();
    assert!(saved.contains("\"start_date\": \"2025-10-01\""));
}
