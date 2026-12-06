//! The session's title, as the Claude Code session list shows it, read from the end of the
//! transcript that hooks name in `transcript_path`. The transcript is not a documented
//! interface: when no title is found, the banner shows the project name alone.

use crate::json::Json;
use std::io::{Read, Seek, SeekFrom};

/// How much of the transcript's end to search, smallest first. Titles are written again and
/// again, so the last few KB nearly always hold one; transcripts can grow to hundreds of MB.
const TAILS: [u64; 2] = [64 * 1024, 1024 * 1024];
const MAX_CHARS: usize = 40;

pub fn session_title(transcript: &str) -> Option<String> {
    let mut file = std::fs::File::open(transcript).ok()?;
    let len = file.metadata().ok()?.len();
    for (i, tail) in TAILS.into_iter().enumerate() {
        let start = len.saturating_sub(tail);
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut buf = Vec::new();
        file.by_ref().take(tail).read_to_end(&mut buf).ok()?;
        let whole = start == 0;
        // a generated title counts only once a user-set one cannot be further back
        let last_try = whole || i + 1 == TAILS.len();
        if let Some(t) = find(&String::from_utf8_lossy(&buf), !whole, last_try) {
            return Some(shorten(&t));
        }
        if whole {
            break;
        }
    }
    None
}

/// The newest user-set title in `text`, else (with `generated`) the newest generated one.
fn find(text: &str, skip_first_line: bool, generated: bool) -> Option<String> {
    let lines: Vec<&str> = text.lines().skip(skip_first_line as usize).collect();
    let title = |line: &str, kind: &str, key: &str| {
        // quotes inside JSON strings are escaped, so message text cannot match this
        if !line.contains(&format!("\"type\":\"{kind}\"")) {
            return None;
        }
        let entry = Json::parse(line).ok()?;
        entry.get(key)?.as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
    };
    let set = lines.iter().rev().find_map(|l| title(l, "custom-title", "customTitle"));
    set.or_else(|| if generated { lines.iter().rev().find_map(|l| title(l, "ai-title", "aiTitle")) } else { None })
}

/// One line, at most `MAX_CHARS` characters.
fn shorten(title: &str) -> String {
    let one_line = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= MAX_CHARS {
        return one_line;
    }
    let cut: String = one_line.chars().take(MAX_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    const AI: &str = r#"{"type":"ai-title","aiTitle":"Fix the login bug","sessionId":"s"}"#;
    const SET: &str = r#"{"type":"custom-title","customTitle":"Login","sessionId":"s"}"#;
    const MSG: &str = r#"{"type":"user","message":{"content":"{\"type\":\"custom-title\",\"customTitle\":\"fake\"}"}}"#;

    #[test]
    fn user_set_title_wins() {
        assert_eq!(find(&[AI, SET, AI, MSG].join("\n"), false, true).as_deref(), Some("Login"));
        assert_eq!(find(&[AI, MSG].join("\n"), false, true).as_deref(), Some("Fix the login bug"));
        assert_eq!(find(&[AI, MSG].join("\n"), false, false), None);
        assert_eq!(find(MSG, false, true), None);
        // the first line of a tail may be cut off
        assert_eq!(find(&[&SET[5..], AI].join("\n"), true, true).as_deref(), Some("Fix the login bug"));
    }

    #[test]
    fn long_titles_are_shortened() {
        assert_eq!(shorten("  two\n lines "), "two lines");
        let long = "a".repeat(60);
        assert_eq!(shorten(&long).chars().count(), MAX_CHARS);
        assert!(shorten(&long).ends_with('…'));
    }

    #[test]
    fn reads_only_the_end_of_a_long_transcript() {
        let path = std::env::temp_dir().join(format!("csn-title-{}.jsonl", std::process::id()));
        let filler = format!("{}\n", r#"{"type":"assistant","message":"x"}"#).repeat(4000); // > 64 KB
        std::fs::write(&path, format!("{SET}\n{filler}{AI}\n")).unwrap();
        // the user-set title is beyond the first tail but within the second
        assert_eq!(session_title(path.to_str().unwrap()).as_deref(), Some("Login"));
        std::fs::write(&path, format!("{filler}{AI}\n")).unwrap();
        assert_eq!(session_title(path.to_str().unwrap()).as_deref(), Some("Fix the login bug"));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(session_title(path.to_str().unwrap()), None);
    }
}
