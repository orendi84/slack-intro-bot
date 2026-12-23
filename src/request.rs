//! Request mode: a prompt for an agent that has the Slack MCP tools.

use std::path::Path;

use chrono::{Days, NaiveDate, NaiveDateTime};
use serde::Serialize;

/// Where `cargo build --release` puts the binary, relative to the repository.
const FALLBACK_BINARY: &str = "./target/release/slack-intro-bot";

/// `path` as one POSIX shell word. A missing or non-UTF-8 path gives the
/// repository-relative binary instead.
fn shell_word(path: Option<&Path>) -> String {
    let path = path.and_then(Path::to_str).unwrap_or(FALLBACK_BINARY);
    format!("'{}'", path.replace('\'', r"'\''"))
}

#[derive(Debug, Serialize)]
pub struct Request {
    pub request_id: String,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    pub timestamp: String,
}

impl Request {
    pub fn new(start: Option<NaiveDate>, end: Option<NaiveDate>, now: NaiveDateTime) -> Self {
        Self {
            request_id: now.format("%Y%m%d_%H%M%S").to_string(),
            start_date: start,
            end_date: end,
            timestamp: now.format("%Y-%m-%dT%H:%M:%S%.6f").to_string(),
        }
    }

    fn date_filter(&self, today: NaiveDate) -> String {
        match (self.start_date, self.end_date) {
            (Some(start), Some(end)) => format!("after:{start} before:{end}"),
            (Some(start), None) => format!("after:{start}"),
            (None, Some(end)) => format!("before:{end}"),
            (None, None) => format!("after:{}", today - Days::new(7)),
        }
    }

    /// `binary` is the executable the agent should run to generate the report.
    pub fn prompt(&self, channel: &str, today: NaiveDate, binary: Option<&Path>) -> String {
        let show = |date: Option<NaiveDate>, fallback: &str| {
            date.map_or_else(|| fallback.to_string(), |d| d.to_string())
        };
        format!(
            "Please extract Slack introductions using the following parameters:

Request ID: {id}
Start Date: {start}
End Date: {end}
Search Query: in:{channel} {filter}

Execute the following steps:
1. Search #{channel} with mcp_Zapier_slack_find_message using the query above
2. Save the raw response to intro_results_{id}.json as {{\"results\": [...]}}
3. For authors without a LinkedIn link in their message, call mcp_Zapier_slack_find_user_by_id
   and save the responses to intro_profiles_{id}.json as {{\"<user id>\": {{\"profile\": {{...}}}}}}
4. Generate the report:
   {binary} run --input intro_results_{id}.json --profiles intro_profiles_{id}.json
",
            id = self.request_id,
            binary = shell_word(binary),
            start = show(self.start_date, "auto-detect from latest report"),
            end = show(self.end_date, "now"),
            filter = self.date_filter(today),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(binary: Option<&Path>) -> String {
        let today = NaiveDate::from_ymd_opt(2025, 10, 9).unwrap();
        let now = today.and_hms_opt(12, 0, 0).unwrap();
        Request::new(None, None, now).prompt("intros", today, binary)
    }

    #[test]
    fn report_command_uses_the_quoted_executable_path() {
        let text = prompt(Some(Path::new("/opt/my bots/slack-intro-bot")));
        assert!(text.contains("\n   '/opt/my bots/slack-intro-bot' run --input "));
    }

    #[test]
    fn report_command_falls_back_to_the_release_binary() {
        let text = prompt(None);
        assert!(text.contains("\n   './target/release/slack-intro-bot' run --input "));
    }

    #[cfg(unix)]
    #[test]
    fn shell_reads_the_quoted_path_back_unchanged() {
        let path = "/tmp/it's a $HOME `id` \"dir\"; \\ */slack-intro-bot";
        let script = format!("printf %s {}", shell_word(Some(Path::new(path))));
        let out = std::process::Command::new("sh")
            .args(["-c", &script])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), path);
    }
}
