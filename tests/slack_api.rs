//! Slack client against a local mock server.

use serde_json::{Value, json};
use slack_intro_bot::{
    config::{Config, DEFAULT_TEMPLATE},
    pipeline::{self, Profiles},
    slack::{SlackClient, SlackError},
};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{header, method, path, query_param},
};

fn config() -> Config {
    Config::from_lookup(|name| {
        matches!(name, "SLACK_API_RATE_LIMIT" | "SLACK_API_BURST_LIMIT").then(|| "1000".into())
    })
    .unwrap()
}

async fn mock(server: &MockServer, endpoint: &str, body: Value) {
    Mock::given(method("GET"))
        .and(path(format!("/{endpoint}")))
        .and(header("authorization", "Bearer test-token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

fn client(server: &MockServer) -> SlackClient {
    SlackClient::new("test-token", &server.uri(), &config()).unwrap()
}

fn page(matches: Value, pages: usize) -> Value {
    json!({"ok": true, "messages": {"matches": matches, "paging": {"pages": pages}}})
}

fn found(user: Value, text: &str) -> Value {
    json!({
        "user": user,
        "username": "jd",
        "text": text,
        "ts": "1700000000.000100",
        "permalink": "https://x.slack.com/p1"
    })
}

#[tokio::test]
async fn search_resolve_and_profile_lookup() {
    let server = MockServer::start().await;
    let linked = "hi all <https://linkedin.com/in/jane|linkedin.com/in/jane>";
    let pages = [
        ("1", json!([found(json!("U1"), linked)])),
        (
            "2",
            json!([
                found(json!("U1"), "hi all again"),
                found(Value::Null, "hi all, I am a bot")
            ]),
        ),
    ];
    for (number, matches) in pages {
        Mock::given(path("/search.messages"))
            .and(query_param("page", number))
            .and(query_param("query", "in:intros after:2025-11-01"))
            .respond_with(ResponseTemplate::new(200).set_body_json(page(matches, 2)))
            .mount(&server)
            .await;
    }
    Mock::given(path("/users.info"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                json!({"ok": true, "user": {"name": "jane", "real_name": "Jane Doe"}}),
            ),
        )
        .expect(1)
        .mount(&server)
        .await;
    mock(
        &server,
        "users.profile.get",
        json!({"ok": true, "profile": {"title": "linkedin.com/in/from-profile"}}),
    )
    .await;

    let slack = client(&server);
    let messages = slack
        .search_messages("in:intros after:2025-11-01", 100)
        .await
        .unwrap()
        .messages;
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].real_name, "Jane Doe");
    assert_eq!(messages[0].timestamp, "2023-11-14T22:13:20.000Z");

    let profiles = Profiles::Slack(&slack, config().profile_timeout);
    let items = pipeline::process(&messages, &profiles, DEFAULT_TEMPLATE).await;
    assert_eq!(
        items[0].0.linkedin.as_deref(),
        Some("https://linkedin.com/in/jane")
    );
    assert!(!items[0].0.from_profile);
    assert_eq!(
        items[1].0.linkedin.as_deref(),
        Some("https://linkedin.com/in/from-profile")
    );
    assert!(items[1].0.from_profile);
}

#[tokio::test]
async fn api_errors_and_malformed_bodies_fail() {
    for (body, expected) in [
        (
            json!({"ok": false, "error": "invalid_auth"}),
            "invalid_auth",
        ),
        (json!({"ok": true}), "unexpected response"),
        (json!({"messages": {}}), "unknown"),
    ] {
        let server = MockServer::start().await;
        mock(&server, "search.messages", body).await;
        let error = client(&server)
            .search_messages("q", 10)
            .await
            .err()
            .unwrap();
        assert!(error.to_string().contains(expected), "{error}");
        assert!(!format!("{error:?}").contains("test-token"));
    }
}

#[tokio::test]
async fn retries_after_rate_limit() {
    let server = MockServer::start().await;
    Mock::given(path("/search.messages"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "0"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    mock(&server, "search.messages", page(json!([]), 0)).await;
    let messages = client(&server).search_messages("q", 10).await.unwrap();
    assert!(messages.messages.is_empty());
}

#[tokio::test]
async fn gives_up_when_rate_limit_persists() {
    let server = MockServer::start().await;
    Mock::given(path("/search.messages"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "0"))
        .expect(4)
        .mount(&server)
        .await;
    let error = client(&server)
        .search_messages("q", 10)
        .await
        .err()
        .unwrap();
    assert!(matches!(error, SlackError::Status { .. }), "{error}");
}

#[tokio::test]
async fn reports_truncation_only_when_matches_are_left_out() {
    let bot = || found(Value::Null, "hi all");
    for (matches, pages, limit, truncated) in [
        (json!([bot(), bot()]), 1, 2, false),
        (json!([bot(), bot()]), 2, 2, true),
        (json!([bot(), bot()]), 1, 1, true),
    ] {
        let server = MockServer::start().await;
        mock(&server, "search.messages", page(matches, pages)).await;
        let search = client(&server).search_messages("q", limit).await.unwrap();
        assert_eq!(search.truncated, truncated, "pages {pages}, limit {limit}");
    }
}
