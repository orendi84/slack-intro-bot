//! Validation and sanitisation of untrusted Slack text and output paths.

use std::{
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};

use regex::Regex;

pub const MAX_INPUT_LENGTH: usize = 10_000;

/// Applied in order, so a later pattern also sees what an earlier one left behind.
static DANGEROUS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r#"[<>"']"#,
        r"(?i)javascript:",
        r"(?i)data:",
        r"(?i)vbscript:",
        r"(?i)on\w+\s*=",
        r"(?i)<script",
        r"(?i)<iframe",
        r"(?i)<object",
        r"(?i)<embed",
        r"(?i)<link",
        r"(?i)<meta",
        r"\.\./",
        r"\.\.\\",
        r"[;&|`$]",
        r"[\x00-\x08\x0B\x0C\x0E-\x1F\x7F]",
    ]
    .into_iter()
    .map(|p| Regex::new(p).expect("static pattern"))
    .collect()
});

static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-zA-Z0-9\s\-.']{1,100}$").expect("static pattern"));
static USERNAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-zA-Z0-9_\-.]{1,50}$").expect("static pattern"));
static TIMESTAMP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$").expect("static pattern")
});

pub fn sanitize_text(text: &str, max_chars: usize) -> String {
    let truncated: String = text.chars().take(max_chars).collect();
    DANGEROUS
        .iter()
        .fold(truncated, |acc, re| re.replace_all(&acc, "").into_owned())
        .trim()
        .to_string()
}

/// A name that fails validation is cleaned rather than rejected.
pub fn name(value: &str) -> String {
    if NAME.is_match(value.trim()) {
        value.to_string()
    } else {
        sanitize_text(value, 100)
    }
}

pub fn username(value: &str) -> String {
    if USERNAME.is_match(value.trim()) {
        value.to_string()
    } else {
        sanitize_text(value, 50)
    }
}

/// A malformed timestamp is dropped entirely.
pub fn timestamp(value: &str) -> String {
    if TIMESTAMP.is_match(value.trim()) {
        value.to_string()
    } else {
        String::new()
    }
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// True when `dir` stays inside `base` and its last component is a plain name.
pub fn is_safe_output_dir(base: &Path, dir: &Path) -> bool {
    if dir.as_os_str().is_empty() {
        return false;
    }
    let base = normalize(base);
    let full = normalize(&base.join(dir));
    let plain_name = full
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.len() <= 255 && !n.contains(['\\', ':', '*', '?', '"', '<', '>', '|']));
    full.starts_with(&base) && (full == base || plain_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_validation() {
        for ok in ["John Doe", "O'Brien", "Mary-Jane", "Dr. Smith"] {
            assert_eq!(name(ok), ok);
        }
        assert_eq!(name("user123; DROP"), "user123 DROP");
        for ok in ["johndoe", "john_doe", "john-doe", "john.doe", "user123"] {
            assert_eq!(username(ok), ok);
        }
        assert_eq!(username("<script>"), "script");
        assert_eq!(
            timestamp("2025-09-29T10:30:45.123Z"),
            "2025-09-29T10:30:45.123Z"
        );
        assert_eq!(timestamp("2025-09-29 10:30:45"), "");
    }

    #[test]
    fn length_limit() {
        assert_eq!(sanitize_text(&"a".repeat(20_000), 10_000).len(), 10_000);
    }

    #[test]
    fn output_directory_must_stay_inside_base() {
        let base = Path::new("/srv/bot");
        for ok in [
            ".",
            "welcome_messages",
            "./welcome_messages",
            "a/b",
            "/srv/bot/out",
        ] {
            assert!(is_safe_output_dir(base, Path::new(ok)), "{ok}");
        }
        for bad in [
            "",
            "..",
            "../../../etc",
            "/etc",
            "test/../../x",
            "/srv/bot-evil",
            "a:b",
        ] {
            assert!(!is_safe_output_dir(base, Path::new(bad)), "{bad}");
        }
    }
}
