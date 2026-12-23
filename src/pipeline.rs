//! The three phases: parse messages, search profiles, draft welcomes.

use std::{collections::HashMap, fs, path::Path, sync::LazyLock, time::Duration};

use anyhow::Context;
use chrono::NaiveDate;
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::{
    intro::{self, Intro, Message},
    linkedin, report,
    slack::{self, SlackClient},
};

pub const DEFAULT_CUTOFF: &str = "2025-09-17T00:00:00.000Z";

const PROFILE_FIELDS: [&str; 9] = [
    "status_text",
    "title",
    "phone",
    "skype",
    "real_name_normalized",
    "display_name",
    "display_name_normalized",
    "real_name",
    "email",
];

/// Where profile data comes from when a message has no LinkedIn link.
pub enum Profiles<'a> {
    Slack(&'a SlackClient, Duration),
    /// Pre-fetched `{"<user id>": {"profile": {...}}}` data.
    Offline(HashMap<String, Value>),
}

impl Profiles<'_> {
    async fn linkedin_for(&self, user_id: &str) -> Option<String> {
        match self {
            Profiles::Offline(map) => map.get(user_id).and_then(linkedin_in_profile),
            Profiles::Slack(client, limit) => {
                match tokio::time::timeout(*limit, client.user_profile(user_id)).await {
                    Ok(Ok(profile)) => linkedin_in_profile(&profile),
                    Ok(Err(error)) => {
                        tracing::warn!(user = user_id, %error, "profile search failed");
                        None
                    }
                    Err(_) => {
                        tracing::warn!(user = user_id, "profile search timed out");
                        None
                    }
                }
            }
        }
    }
}

/// Search standard fields first, then custom fields.
pub fn linkedin_in_profile(response: &Value) -> Option<String> {
    let profile = response.get("profile")?;
    let standard = PROFILE_FIELDS.iter().filter_map(|name| profile.get(name));
    let custom = profile
        .get("fields")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|fields| fields.values())
        .filter_map(|field| {
            if field.is_object() {
                field.get("value")
            } else {
                Some(field)
            }
        });
    standard
        .chain(custom)
        .filter_map(Value::as_str)
        .find_map(linkedin::from_profile)
}

/// Returns each introduction with its draft welcome message, in input order.
pub async fn process(
    messages: &[Message],
    profiles: &Profiles<'_>,
    template: &str,
) -> Vec<(Intro, String)> {
    let mut results = Vec::new();
    for mut found in messages.iter().filter_map(intro::parse) {
        if found.linkedin.is_none()
            && !found.user_id.is_empty()
            && let Some(url) = profiles.linkedin_for(&found.user_id).await
        {
            found.linkedin = Some(url);
            found.from_profile = true;
        }
        let welcome = intro::welcome_message(template, &found);
        results.push((found, welcome));
    }
    results
}

#[derive(Deserialize)]
struct Export {
    results: Vec<ExportMessage>,
}

#[derive(Deserialize)]
struct ExportMessage {
    user: ExportUser,
    raw_text: Option<String>,
    text: Option<String>,
    ts_time: String,
    #[serde(default)]
    permalink: String,
}

#[derive(Deserialize)]
struct ExportUser {
    id: String,
    #[serde(default)]
    real_name: String,
    name: String,
}

/// Parse search results fetched through the Slack MCP tools.
pub fn parse_export(json: &str) -> anyhow::Result<Vec<Message>> {
    let export: Export = serde_json::from_str(json).context("invalid search results JSON")?;
    Ok(export
        .results
        .into_iter()
        .map(|m| Message {
            user_id: m.user.id,
            real_name: m.user.real_name,
            username: m.user.name,
            text: slack::plain_text(&m.raw_text.or(m.text).unwrap_or_default()),
            timestamp: m.ts_time,
            permalink: m.permalink,
        })
        .collect())
}

/// Build the Slack search query. `before:` and `after:` are exclusive.
pub fn search_query(channel: &str, start: &str, end: Option<NaiveDate>) -> String {
    let start = start.split('T').next().unwrap_or(start);
    match end.map(|d| d.to_string()) {
        Some(end) if end == start => format!("in:{channel} during:{start}"),
        Some(end) => format!("in:{channel} after:{start} before:{end}"),
        None => format!("in:{channel} after:{start}"),
    }
}

/// The day to search after so that the whole day of `stamp` is included,
/// since Slack's `after:` is exclusive.
pub fn resume_after(stamp: &str) -> anyhow::Result<NaiveDate> {
    let day: NaiveDate = stamp.get(..10).unwrap_or(stamp).parse()?;
    day.pred_opt().context("checkpoint date is out of range")
}

/// Drop messages not newer than `since`. Returns whether newer ones may still be
/// missing: results are newest first, so reaching `since` means none are.
pub fn newer_than(messages: &mut Vec<Message>, since: &str, truncated: bool) -> bool {
    let before = messages.len();
    messages.retain(|m| m.timestamp.as_str() > since);
    truncated && messages.len() == before
}

/// The resume checkpoint a report provides: its newest timestamp, unless the
/// report is incomplete.
pub fn checkpoint_of(content: &str) -> Option<String> {
    static STAMP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z").expect("static pattern")
    });
    if content.lines().any(|l| l == report::INCOMPLETE_MARKER) {
        return None;
    }
    STAMP
        .find_iter(content)
        .map(|m| m.as_str().to_string())
        .max()
}

/// The newest timestamp in the latest report from before `today`, or in today's
/// if there is no earlier one. Incomplete reports and reports without any
/// timestamp are passed over.
pub fn cutoff_from_reports(dir: &Path, today: NaiveDate) -> String {
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("daily_intros_") && n.ends_with(".md"))
        .collect();
    names.sort_by(|a, b| b.cmp(a));
    let today = format!("daily_intros_{today}.md");
    if names.iter().any(|n| *n != today) {
        names.retain(|n| *n != today);
    }

    names
        .iter()
        .filter_map(|name| fs::read_to_string(dir.join(name)).ok())
        .find_map(|content| checkpoint_of(&content))
        .unwrap_or_else(|| DEFAULT_CUTOFF.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_includes_cutoff_day_and_filters_by_full_timestamp() {
        let since = "2025-11-02T11:00:00.000Z";
        let after = resume_after(since).unwrap().to_string();
        assert_eq!(
            search_query("intros", &after, None),
            "in:intros after:2025-11-01"
        );

        let message = |timestamp: &str| Message {
            timestamp: timestamp.into(),
            ..Message::default()
        };
        let mut messages = vec![
            message("2025-11-02T11:00:00.001Z"),
            message(since),
            message("2025-11-02T10:59:59.999Z"),
        ];
        // The search reached the checkpoint, so truncation lost nothing new.
        assert!(!newer_than(&mut messages, since, true));
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].timestamp, "2025-11-02T11:00:00.001Z");
        assert!(newer_than(&mut messages, since, true));
        assert!(!newer_than(&mut messages, since, false));
    }

    #[test]
    fn export_without_real_name_or_permalink_is_accepted() {
        let messages = parse_export(
            r#"{"results": [{"user": {"id": "U1", "name": "jd"},
                "text": "hi all", "ts_time": "2025-11-02T09:00:00.000Z"}]}"#,
        )
        .unwrap();
        assert_eq!(messages[0].username, "jd");
        assert!(messages[0].real_name.is_empty());
        assert!(messages[0].permalink.is_empty());
    }

    #[test]
    fn incomplete_report_does_not_advance_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let write = |day: &str, body: String| {
            fs::write(
                dir.path().join(report::file_name(day.parse().unwrap())),
                body,
            )
            .unwrap()
        };
        write("2025-11-01", "2025-11-01T09:00:00.000Z".into());
        write(
            "2025-11-02",
            format!("2025-11-02T09:00:00.000Z{}", report::incomplete_notice()),
        );
        write("2025-11-03", "no introductions".into());
        assert_eq!(
            cutoff_from_reports(dir.path(), "2025-11-04".parse().unwrap()),
            "2025-11-01T09:00:00.000Z"
        );
    }
}
