//! The three phases: parse messages, search profiles, draft welcomes.

use std::{collections::HashMap, fs, path::Path, sync::LazyLock, time::Duration};

use anyhow::Context;
use chrono::NaiveDate;
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::{
    intro::{self, Intro, Message},
    linkedin,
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
    permalink: String,
}

#[derive(Deserialize)]
struct ExportUser {
    id: String,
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

/// The newest timestamp in the latest report from before `today`, or in the
/// newest report of all if there is no earlier one.
pub fn cutoff_from_reports(dir: &Path, today: NaiveDate) -> String {
    static STAMP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z").expect("static pattern")
    });
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("daily_intros_") && n.ends_with(".md"))
        .collect();
    names.sort();
    let today = format!("daily_intros_{today}.md");
    let latest = names
        .iter()
        .rev()
        .find(|n| **n != today)
        .or_else(|| names.last());

    latest
        .and_then(|name| fs::read_to_string(dir.join(name)).ok())
        .and_then(|content| {
            STAMP
                .find_iter(&content)
                .map(|m| m.as_str().to_string())
                .max()
        })
        .unwrap_or_else(|| DEFAULT_CUTOFF.to_string())
}
