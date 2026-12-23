//! LinkedIn URL extraction.
//!
//! Message text and profile fields use different rules: message links keep their
//! case and may point at posts; profile links are lower-cased and may be `/pub/`.

use std::sync::LazyLock;

use regex::Regex;

/// What must follow the slug for a match to count. Stands in for a look-ahead,
/// which the `regex` crate does not support.
#[derive(Clone, Copy)]
enum Follow {
    Anything,
    /// Whitespace or end of text.
    Space,
    /// Whitespace, end of text or `>`.
    SpaceOrAngle,
    /// As above, or the word "linkedin".
    SpaceAngleOrBrand,
}

impl Follow {
    fn accepts(self, rest: &str) -> bool {
        let next = rest.chars().next();
        let space = next.is_none_or(char::is_whitespace);
        match self {
            Follow::Anything => true,
            Follow::Space => space,
            Follow::SpaceOrAngle => space || next == Some('>'),
            Follow::SpaceAngleOrBrand => {
                space
                    || next == Some('>')
                    || rest
                        .get(..8)
                        .is_some_and(|s| s.eq_ignore_ascii_case("linkedin"))
            }
        }
    }
}

enum Pattern {
    /// The whole match comes from the regex.
    Plain(Regex),
    /// Prefix, then `[\w\-.]+/?`, then a required follower.
    Slug(Regex, Follow),
}

fn re(pattern: &str) -> Regex {
    Regex::new(&format!("(?i){pattern}")).expect("static pattern")
}

static SLUG: LazyLock<Regex> = LazyLock::new(|| re(r"^[\w\-.]*"));

impl Pattern {
    fn find<'a>(&self, text: &'a str) -> Option<&'a str> {
        match self {
            Pattern::Plain(regex) => regex.find(text).map(|m| m.as_str()),
            Pattern::Slug(prefix, follow) => {
                let mut from = 0;
                while let Some(head) = prefix.find_at(text, from) {
                    let tail = &text[head.end()..];
                    let slug = SLUG.find(tail).map_or(0, |m| m.end());
                    // Longest first, giving back characters as a backtracking engine would.
                    let ends = tail[..slug]
                        .char_indices()
                        .rev()
                        .map(|(i, c)| i + c.len_utf8());
                    for end in ends {
                        let slash = tail[end..].starts_with('/').then_some(end + 1);
                        for stop in slash.into_iter().chain([end]) {
                            if follow.accepts(&tail[stop..]) {
                                return Some(&text[head.start()..head.end() + stop]);
                            }
                        }
                    }
                    // Prefixes start with an ASCII character, so this is a char boundary.
                    from = head.start() + 1;
                }
                None
            }
        }
    }
}

const ANGLE: &str = r"<https?://(?:www\.)?linkedin\.com/in/[^>]+>";
const PARENS: &str = r"\(https?://(?:www\.)?linkedin\.com/in/[^)]+\)";
const FULL_IN: &str = r"https?://(?:www\.)?linkedin\.com/in/";

static MESSAGE: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    use Pattern::{Plain, Slug};
    vec![
        Plain(re(ANGLE)),
        Plain(re(PARENS)),
        Slug(re(FULL_IN), Follow::SpaceAngleOrBrand),
        Plain(re(r"https?://(?:www\.)?linkedin\.com/posts/[^\s>)\],]+")),
        Slug(
            re(r"(?:www\.)?linkedin\.com/in/"),
            Follow::SpaceAngleOrBrand,
        ),
        Slug(re(FULL_IN), Follow::Anything),
    ]
});

static PROFILE: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    use Pattern::{Plain, Slug};
    vec![
        Plain(re(ANGLE)),
        Plain(re(PARENS)),
        Slug(re(FULL_IN), Follow::SpaceAngleOrBrand),
        Slug(re(r"https?://(?:www\.)?linkedin\.com/pub/"), Follow::Space),
        Slug(re(r"linkedin\.com/in/"), Follow::SpaceOrAngle),
        Slug(re(r"linkedin\.com/pub/"), Follow::SpaceOrAngle),
    ]
});

static CLEANUP: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (r"[.,;!?]+$", ""),
        (r"LinkedIn>$", ""),
        (r"(?i)linkedin>$", ""),
        (r"This$", ""),
        (r"/+$", "/"),
    ]
    .into_iter()
    .map(|(p, r)| (Regex::new(p).expect("static pattern"), r))
    .collect()
});

fn first_match<'a>(patterns: &[Pattern], text: &'a str) -> Option<&'a str> {
    let url = patterns.iter().find_map(|p| p.find(text))?;
    let inner = |open, close| url.strip_prefix(open)?.strip_suffix(close);
    Some(inner('<', '>').or_else(|| inner('(', ')')).unwrap_or(url))
}

fn with_scheme(url: String) -> String {
    let has_scheme = url.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("http"));
    if has_scheme {
        url
    } else {
        format!("https://{url}")
    }
}

/// Extract a LinkedIn link from an introduction message.
pub fn from_message(text: &str) -> Option<String> {
    let url = first_match(&MESSAGE, text)?.to_string();
    let url = CLEANUP.iter().fold(url, |acc, (regex, replacement)| {
        regex.replace_all(&acc, *replacement).into_owned()
    });
    Some(with_scheme(url))
}

/// Extract a LinkedIn link from a Slack profile field.
pub fn from_profile(text: &str) -> Option<String> {
    first_match(&PROFILE, text).map(|url| with_scheme(url.to_string()).to_lowercase())
}
