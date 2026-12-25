//! What kind of message the user sent: an order to edit, only talk, or something to remember. Told
//! from the words alone, before any AI sees them, so that talk can't change the timeline however a
//! model takes it. When in doubt it is an order: every edit can be undone.

use filmcraft_engine::memory::{Kind, Scope};

/// How the assistant works with the timeline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Edits at once; one Undo takes a request back.
    #[default]
    Edit,
    /// Shows what it would change; nothing stays until the user applies it.
    Preview,
    /// Looks and answers, and can't change anything.
    Talk,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Edit, Mode::Preview, Mode::Talk];
    pub fn id(self) -> &'static str {
        match self {
            Mode::Edit => "edit",
            Mode::Preview => "preview",
            Mode::Talk => "talk",
        }
    }
    pub fn from_id(id: &str) -> Self {
        Self::ALL.into_iter().find(|m| m.id() == id).unwrap_or_default()
    }
    pub fn label(self) -> &'static str {
        match self {
            Mode::Edit => "Edit",
            Mode::Preview => "Show me first",
            Mode::Talk => "Just talk",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Mode::Edit => "Makes the change at once. One click undoes all of it.",
            Mode::Preview => "You see what would change, and apply it or not.",
            Mode::Talk => "Answers questions and gives ideas. It can't change the timeline.",
        }
    }
}

fn plain(text: &str) -> String {
    text.trim().to_lowercase().replace('’', "'")
}

/// Whether `text` is only talk: a plain question about the edit, or an explicit wish that nothing
/// is changed. "Can you cut the start?" is an order, and so is any question with an order after it.
pub(crate) fn is_talk(text: &str) -> bool {
    let t = plain(text);
    const HANDS_OFF: &[&str] = &[
        "don't change anything",
        "do not change anything",
        "don't edit anything",
        "do not edit anything",
        "without changing anything",
        "without editing",
        "no changes yet",
        "don't make any changes",
        "do not make any changes",
        "just talking",
        "just discuss",
        "just asking",
        "let's just talk",
    ];
    if HANDS_OFF.iter().any(|h| t.contains(h)) {
        return true;
    }
    const ASKS: &[&str] = &[
        "what",
        "what's",
        "why",
        "how",
        "how's",
        "which",
        "who",
        "where",
        "when",
        "is",
        "are",
        "was",
        "were",
        "do",
        "does",
        "did",
        "should",
        "would it",
        "will",
        "any ideas",
        "has",
        "have",
    ];
    const POLITE: &[&str] =
        &["can you", "could you", "would you", "will you", "please", "can we", "could we", "how about", "what about", "why don't", "why not", "let's"];
    if !t.ends_with('?') || POLITE.iter().any(|p| t.contains(p)) {
        return false;
    }
    // every sentence must be a question
    let mut sentences = t.split_inclusive(['.', '!', '?', '\n']).map(str::trim).filter(|s| s.chars().any(char::is_alphanumeric)).peekable();
    let asks = |s: &str| s.ends_with('?') && ASKS.iter().any(|a| s.strip_prefix(a).is_some_and(|rest| rest.starts_with([' ', ','])));
    sentences.peek().is_some() && sentences.all(asks)
}

/// A yes to a proposal that is waiting.
pub(crate) fn is_yes(text: &str) -> bool {
    let t = plain(text);
    let t = t.trim_end_matches(['.', '!']);
    ["yes", "ok", "okay", "apply", "apply it", "apply that", "do it", "yes, do it", "go ahead", "keep it", "yes please", "yes, apply it"].contains(&t)
}

/// "Remember that I like yellow captions": something to keep, which needs no AI. Only when it is all
/// the message says; "remember to cut the end" is an order.
pub(crate) fn to_remember(text: &str) -> Option<(Scope, Kind, String)> {
    let t = text.trim();
    let (low, starts) = (plain(t), ["remember that ", "remember this: ", "remember: ", "please remember that "]);
    let start = starts.iter().find(|s| low.starts_with(**s))?;
    // the same number of bytes in both: the beginnings are plain letters
    let note = t.get(start.len()..)?.trim();
    if note.is_empty() || note.contains(['?', '\n']) || note.trim_end_matches('.').contains(". ") {
        return None;
    }
    let here = ["in this project", "for this project", "in this video", "for this video", "this time"].iter().any(|h| low.contains(h));
    let mut letters = note.chars();
    let note = letters.next().map(|c| c.to_uppercase().collect::<String>() + letters.as_str())?;
    Some(if here { (Scope::Project, Kind::Decision, note) } else { (Scope::Creator, Kind::Preference, note) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn talk_is_told_from_orders() {
        for t in [
            "What do you think of the pacing?",
            "why did you cut the dog?",
            "Is the intro too long? Which shot is weakest?",
            "Make it shorter? Don’t change anything yet, don't edit anything",
            "How long is it?",
        ] {
            assert!(is_talk(t), "{t}");
        }
        for t in [
            "Cut the pauses",
            "Can you cut the pauses?",
            "Is the intro too long? Cut it.",
            "Why is there a gap? Please close it",
            "what about a zoom at the start?",
            "Shorten the intro?",
            "Why don't you add music?",
            "Whatever you like?",
            "",
            "?",
        ] {
            assert!(!is_talk(t), "{t}");
        }
    }

    #[test]
    fn only_a_plain_note_is_remembered() {
        assert_eq!(to_remember("Remember that I like yellow captions"), Some((Scope::Creator, Kind::Preference, "I like yellow captions".into())));
        assert_eq!(to_remember("remember: the dog stays in this video.").unwrap().0, Scope::Project);
        for t in ["Remember to cut the end", "remember that clip with the dog? cut it", "Remember that I like it short. Now cut the start", "remember that "] {
            assert_eq!(to_remember(t), None, "{t}");
        }
    }
}
