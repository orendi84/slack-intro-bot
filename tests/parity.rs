//! Output compared with fixtures captured from the Python implementation.

use chrono::{NaiveDate, NaiveDateTime};
use serde_json::Value;
use slack_intro_bot::{
    config::DEFAULT_TEMPLATE,
    intro::{Intro, Message},
    linkedin,
    pipeline::{self, Profiles},
    report::{self, Body},
    sanitize,
};

fn date() -> NaiveDate {
    "2025-11-03".parse().unwrap()
}

fn render(body: Body<'_>) -> String {
    let generated_at: NaiveDateTime = "2025-11-03T09:08:07".parse().unwrap();
    report::render(body, date(), generated_at)
}

async fn items() -> Vec<(Intro, String)> {
    let messages = pipeline::parse_export(include_str!("fixtures/messages.json")).unwrap();
    let profiles = Profiles::Offline(Default::default());
    pipeline::process(&messages, &profiles, DEFAULT_TEMPLATE).await
}

#[tokio::test]
async fn full_report() {
    assert_eq!(
        render(Body::Intros(&items().await)),
        include_str!("fixtures/report_full.md")
    );
}

#[tokio::test]
async fn profile_sourced_links() {
    let mut items = items().await;
    for (intro, _) in &mut items {
        if intro.linkedin.is_none() {
            intro.linkedin = Some("https://linkedin.com/in/found".into());
            intro.from_profile = true;
        }
    }
    assert_eq!(
        render(Body::Intros(&items)),
        include_str!("fixtures/report_profile.md")
    );
}

#[test]
fn empty_and_error_reports() {
    assert_eq!(
        render(Body::Intros(&[])),
        include_str!("fixtures/report_empty.md")
    );
    assert_eq!(
        render(Body::Error("**Unexpected Error**\n\nboom\n")),
        include_str!("fixtures/report_error.md")
    );
}

#[test]
fn linkedin_extraction() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/linkedin.json")).unwrap();
    for case in cases {
        let text = case["text"].as_str().unwrap();
        assert_eq!(
            linkedin::from_message(text).as_deref(),
            case["message"].as_str(),
            "message: {text:?}"
        );
        assert_eq!(
            linkedin::from_profile(text).as_deref(),
            case["profile"].as_str(),
            "profile: {text:?}"
        );
    }
}

/// Deliberate difference: Python prefixed a second scheme here.
#[test]
fn upper_case_scheme_is_kept() {
    assert_eq!(
        linkedin::from_message("HTTPS://linkedin.com/in/a").as_deref(),
        Some("HTTPS://linkedin.com/in/a")
    );
}

#[test]
fn very_long_text() {
    let filler = "This is a very long text. ".repeat(1000);
    let text = format!("{filler}https://linkedin.com/in/johndoe {filler}");
    assert_eq!(
        linkedin::from_message(&text).as_deref(),
        Some("https://linkedin.com/in/johndoe")
    );
}

#[test]
fn sanitizer() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/sanitize.json")).unwrap();
    for case in cases {
        let text = case["text"].as_str().unwrap();
        assert_eq!(
            sanitize::sanitize_text(text, sanitize::MAX_INPUT_LENGTH),
            case["clean"].as_str().unwrap(),
            "{text:?}"
        );
    }
}

#[tokio::test]
async fn offline_profile_lookup() {
    let message = Message {
        user_id: "U9".into(),
        text: "hi all".into(),
        ..Message::default()
    };
    let profile = serde_json::json!({"profile": {
        "title": "Engineer",
        "fields": {"Xf1": {"value": "https://LinkedIn.com/in/Custom", "label": "LinkedIn"}}
    }});
    let profiles = Profiles::Offline([("U9".to_string(), profile)].into());
    let items = pipeline::process(&[message], &profiles, DEFAULT_TEMPLATE).await;
    assert_eq!(
        items[0].0.linkedin.as_deref(),
        Some("https://linkedin.com/in/custom")
    );
    assert!(items[0].0.from_profile);
}

#[test]
fn search_queries() {
    let day = |s: &str| s.parse::<NaiveDate>().ok();
    let query = |start, end| pipeline::search_query("intros", start, day(end));
    assert_eq!(
        query("2025-11-01", "2025-11-01"),
        "in:intros during:2025-11-01"
    );
    assert_eq!(
        query("2025-11-01T10:00:00.000Z", "2025-11-03"),
        "in:intros after:2025-11-01 before:2025-11-03"
    );
    assert_eq!(query("2025-11-01", ""), "in:intros after:2025-11-01");
}

#[test]
fn cutoff_comes_from_latest_earlier_report() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        pipeline::cutoff_from_reports(dir.path(), date()),
        pipeline::DEFAULT_CUTOFF
    );
    let write = |day: &str, body: &str| {
        std::fs::write(dir.path().join(format!("daily_intros_{day}.md")), body).unwrap()
    };
    write("2025-11-01", "2025-11-01T09:00:00.000Z");
    write(
        "2025-11-02",
        "2025-11-02T08:00:00.000Z 2025-11-02T11:00:00.000Z",
    );
    write("2025-11-03", "2025-11-03T07:00:00.000Z");
    assert_eq!(
        pipeline::cutoff_from_reports(dir.path(), date()),
        "2025-11-02T11:00:00.000Z"
    );
}
