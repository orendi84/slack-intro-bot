//! Introduction detection, parsing and welcome messages.

use crate::{linkedin, sanitize};

const KEYWORDS: [&str; 17] = [
    "hi everyone",
    "hello everyone",
    "hey everyone",
    "hey all",
    "hi all",
    "i'm ",
    "my name is",
    "introduction",
    "nice to meet",
    "pleased to meet",
    "excited to be here",
    "happy to be here",
    "i am",
    "i have been",
    "based",
    "working",
    "fun fact",
];

/// A Slack message with its author resolved.
#[derive(Debug, Clone, Default)]
pub struct Message {
    pub user_id: String,
    pub real_name: String,
    pub username: String,
    pub text: String,
    pub timestamp: String,
    pub permalink: String,
}

/// A sanitised introduction, ready for reporting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Intro {
    pub first_name: String,
    pub real_name: String,
    pub username: String,
    pub user_id: String,
    pub linkedin: Option<String>,
    pub text: String,
    pub timestamp: String,
    pub permalink: String,
    /// The LinkedIn link came from the Slack profile.
    pub from_profile: bool,
}

pub fn is_intro(text: &str) -> bool {
    let lower = text.to_lowercase();
    KEYWORDS.iter().any(|k| lower.contains(k))
}

pub fn first_name(real_name: &str, username: &str) -> String {
    if !real_name.is_empty() {
        real_name
            .split_whitespace()
            .next()
            .unwrap_or(real_name)
            .to_string()
    } else if !username.is_empty() {
        username.to_string()
    } else {
        "there".to_string()
    }
}

/// Returns `None` when the message does not look like an introduction.
pub fn parse(message: &Message) -> Option<Intro> {
    if !is_intro(&message.text) {
        return None;
    }
    let real_name = sanitize::name(&message.real_name);
    let username = sanitize::username(&message.username);
    let text = sanitize::sanitize_text(&message.text, sanitize::MAX_INPUT_LENGTH);
    Some(Intro {
        first_name: first_name(&real_name, &username),
        linkedin: linkedin::from_message(&text),
        user_id: sanitize::username(&message.user_id),
        timestamp: sanitize::timestamp(&message.timestamp),
        permalink: sanitize::sanitize_text(&message.permalink, sanitize::MAX_INPUT_LENGTH),
        from_profile: false,
        real_name,
        username,
        text,
    })
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first
            .to_uppercase()
            .chain(chars.as_str().to_lowercase().chars())
            .collect()
    })
}

pub fn welcome_message(template: &str, intro: &Intro) -> String {
    template.replace("{first_name}", &capitalize(&intro.first_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_and_names() {
        assert!(is_intro("Fun Fact: I ski"));
        assert!(is_intro("HI ALL"));
        assert!(!is_intro("lunch anyone?"));
        assert_eq!(first_name("Jane Doe", "jd"), "Jane");
        assert_eq!(first_name("", "jd"), "jd");
        assert_eq!(first_name("", ""), "there");
        assert_eq!(capitalize("jANE"), "Jane");
    }
}
