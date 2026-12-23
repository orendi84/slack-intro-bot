# Slack Intros Extraction

Generate the daily report of introductions from the #intros Slack channel.

Work in ~/Developments/slack-intro-bot. Build once with `cargo build --release`.

**If `SLACK_USER_TOKEN` is set:** run `target/release/slack-intro-bot` and report where the file was saved.

**Otherwise, fetch with the Slack MCP tools:**
1. Calculate the date range: start_date is today minus 2 days, end_date is today plus 1 day (YYYY-MM-DD).
2. Run `target/release/slack-intro-bot request <start_date> <end_date>` and follow the steps it prints, using `mcp__zapier__slack_find_message` and `mcp__zapier__slack_find_user_by_id`.
3. Report where the file was saved.

The binary does the filtering, LinkedIn extraction, welcome drafts and report formatting. Do not write the report by hand.
