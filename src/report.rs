//! Markdown report rendering and storage.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use chrono::{NaiveDate, NaiveDateTime};

use crate::{intro::Intro, sanitize};

#[derive(Debug, thiserror::Error)]
pub enum ReportError {
    #[error("invalid output directory path: {0}")]
    UnsafeDirectory(PathBuf),
    #[error("cannot write report: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone, Copy)]
pub enum Body<'a> {
    /// Introductions paired with their draft welcome messages.
    Intros(&'a [(Intro, String)]),
    Error(&'a str),
}

pub fn render(body: Body<'_>, date: NaiveDate, generated_at: NaiveDateTime) -> String {
    let mut out = format!(
        "# Daily Introductions - {date}\n\n\
         Generated at: {}\n\n\
         **🚀 This report was generated using LIVE Slack data via MCP Zapier integration!**\n\n",
        generated_at.format("%Y-%m-%d %H:%M:%S")
    );
    match body {
        Body::Error(info) => out += &format!("## ⚠️ Error\n\n{info}\n\n"),
        Body::Intros([]) => out += "*No new introductions found in recent messages.*\n",
        Body::Intros(items) => {
            out += &format!(
                "## Summary\n\nFound **{}** introduction(s) from recent days.\n\n---\n\n",
                items.len()
            );
            out += &entries(items, 1);
        }
    }
    out
}

fn entries(items: &[(Intro, String)], first: usize) -> String {
    let entries: Vec<String> = items
        .iter()
        .zip(first..)
        .map(|((intro, welcome), number)| entry(number, intro, welcome))
        .collect();
    entries.join("---\n\n")
}

/// Add newer introductions after those already in a rendered report. Returns
/// `None` if the report has no introduction count to extend.
pub fn append(existing: &str, items: &[(Intro, String)]) -> Option<String> {
    if items.is_empty() {
        return Some(existing.to_string());
    }
    let (head, tail) = existing.split_once("Found **")?;
    let (count, tail) = tail.split_once("**")?;
    let count: usize = count.parse().ok()?;
    Some(format!(
        "{head}Found **{}**{tail}---\n\n{}",
        count + items.len(),
        entries(items, count + 1)
    ))
}

fn entry(number: usize, intro: &Intro, welcome: &str) -> String {
    let linkedin = match &intro.linkedin {
        Some(url) => {
            let source = if intro.from_profile {
                " (from profile)"
            } else {
                ""
            };
            format!("[{url}]({url}){source}")
        }
        None => "*Not provided*".to_string(),
    };
    let permalink = if intro.permalink.is_empty() {
        String::new()
    } else {
        format!("- **Message Link:** [View in Slack]({})\n", intro.permalink)
    };
    format!(
        "## {number}. {name}\n\n\
         ### 👤 User Information\n\
         - **Name:** {name}\n\
         - **Username:** @{username}\n\
         - **LinkedIn:** {linkedin}\n\
         {permalink}\
         - **Posted:** {posted}\n\n\
         ### 💬 Draft Welcome Message\n\n\
         ```\n{welcome}\n```\n\n\
         ### 📝 Original Introduction\n\n\
         > {quoted}\n\n",
        name = intro.real_name,
        username = intro.username,
        posted = intro.timestamp,
        quoted = intro.text.replace('\n', "\n> "),
    )
}

/// Appended to a report whose search was cut off. Such a report is never used
/// as a resume checkpoint, because older messages are missing from it.
pub const INCOMPLETE_MARKER: &str = "<!-- incomplete: not a resume checkpoint -->";

pub fn incomplete_notice() -> String {
    format!(
        "\n**⚠️ Incomplete:** the search hit SLACK_SEARCH_LIMIT, so older messages are missing. \
         Raise the limit (up to 1000) and run again.\n\n{INCOMPLETE_MARKER}\n"
    )
}

pub fn file_name(date: NaiveDate) -> String {
    format!("daily_intros_{date}.md")
}

/// Write the report with owner-only permissions. `dir` must lie inside `base`.
pub fn save(
    base: &Path,
    dir: &Path,
    date: NaiveDate,
    content: &str,
) -> Result<PathBuf, ReportError> {
    if !sanitize::is_safe_output_dir(base, dir) {
        return Err(ReportError::UnsafeDirectory(dir.to_path_buf()));
    }
    let dir = base.join(dir);
    fs::create_dir_all(&dir)?;
    let path = dir.join(file_name(date));

    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&path)?;
    // An existing file keeps its old mode, so tighten it before writing.
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    file.write_all(content.as_bytes())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{intro, pipeline};

    #[test]
    fn repeated_runs_preserve_report_and_checkpoint() {
        let item = |second: u8| {
            let message = intro::Message {
                real_name: format!("User {second}"),
                text: "hi all".into(),
                timestamp: format!("2025-11-02T09:00:0{second}.000Z"),
                ..intro::Message::default()
            };
            (intro::parse(&message).unwrap(), "welcome".to_string())
        };
        let date = "2025-11-02".parse().unwrap();
        let first = render(Body::Intros(&[item(1)]), date, NaiveDateTime::default());

        assert_eq!(append(&first, &[]).unwrap(), first);

        let second = append(&first, &[item(2)]).unwrap();
        let both = [item(1), item(2)];
        assert_eq!(
            second,
            render(Body::Intros(&both), date, NaiveDateTime::default())
        );
        assert_eq!(
            pipeline::checkpoint_of(&second).unwrap(),
            "2025-11-02T09:00:02.000Z"
        );
        assert_eq!(append("no count here", &[item(2)]), None);
    }
}
