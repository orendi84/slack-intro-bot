//! Request mode: a prompt for an agent that has the Slack MCP tools.

use chrono::{Days, NaiveDate, NaiveDateTime};
use serde::Serialize;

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

    pub fn prompt(&self, channel: &str, today: NaiveDate) -> String {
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
   slack-intro-bot run --input intro_results_{id}.json --profiles intro_profiles_{id}.json
",
            id = self.request_id,
            start = show(self.start_date, "auto-detect from latest report"),
            end = show(self.end_date, "now"),
            filter = self.date_filter(today),
        )
    }
}
