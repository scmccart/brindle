//! File mentions in an agent zone's prompt (OpenSpec change
//! `agents-file-mentions`, design decisions 6 and 7): where an `@` word is
//! in the text ([`word`]), and the text once a file is chosen for that word
//! ([`complete`]).
//!
//! Pure: values in, values out. Which files the list shows comes from the
//! terminal server's search of the session's directory (`model/mention.rs`
//! keeps what was asked and answered).

use std::ops::Range;

use brindle_ui::TOKEN_CHAR;

/// The mention word under the cursor: its bytes in the text, `@`
/// included, and what follows the `@`, with `\` read as `/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub range: Range<usize>,
    pub query: String,
}

/// Whether `c` may be part of a mention's path: a letter or digit of any
/// script, or one of `._-/\~+`.
fn path_like(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | '\\' | '~' | '+')
}

/// Whether `c` ends a word: whitespace, or a pasted text's chip, which
/// stands between words as a space does.
fn breaks(c: char) -> bool {
    c.is_whitespace() || c == TOKEN_CHAR
}

/// The mention word around byte `cursor` of `text`: the run of characters
/// without whitespace around it, when it starts with `@` at the start of
/// the text or after whitespace, the cursor is past that `@`, and the rest
/// holds only path-like characters. `None` for any other text, so an
/// address (`me@example.com`), an `@` inside a word, `@{` and a second `@`
/// are no mention.
pub fn word(text: &str, cursor: usize) -> Option<Mention> {
    if cursor > text.len() || !text.is_char_boundary(cursor) {
        return None;
    }
    let start = text[..cursor]
        .char_indices()
        .rev()
        .find(|(_, c)| breaks(*c))
        .map_or(0, |(at, c)| at + c.len_utf8());
    let end = text[cursor..].find(breaks).map_or(text.len(), |at| cursor + at);
    let found = &text[start..end];
    let rest = found.strip_prefix('@')?;
    if cursor <= start || !rest.chars().all(path_like) {
        return None;
    }
    Some(Mention { range: start..end, query: rest.replace('\\', "/") })
}

/// How many words of `text` are `@` and `name`.
pub fn naming(text: &str, name: &str) -> usize {
    text.split(breaks).filter(|word| word.strip_prefix('@') == Some(name)).count()
}

/// `text` with the bytes `range` (a mention word) written out as `@` and
/// the chosen file's `name`, and the cursor past the space after it: the
/// one already there, else one added.
pub fn complete(text: &str, range: Range<usize>, name: &str) -> (String, usize) {
    let (before, after) = (&text[..range.start.min(text.len())], &text[range.end.min(text.len())..]);
    let after = after.strip_prefix(' ').unwrap_or(after);
    let written = format!("{before}@{name} ");
    let cursor = written.len();
    (written + after, cursor)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(text: &str, cursor: usize) -> Option<String> {
        word(text, cursor).map(|mention| mention.query)
    }

    #[test]
    fn a_mention_is_an_at_word_at_the_start_or_after_whitespace() {
        assert_eq!(word("@ma", 3), Some(Mention { range: 0..3, query: "ma".into() }));
        assert_eq!(word("see @src/ma and", 11), Some(Mention { range: 4..11, query: "src/ma".into() }));
        assert_eq!(query("see\n@x", 6).as_deref(), Some("x"), "after a line break");
        assert_eq!(query("@", 1).as_deref(), Some(""), "the `@` alone lists everything");
        // The cursor anywhere after the `@` in the word.
        assert_eq!(query("@main.rs", 2).as_deref(), Some("main.rs"));
        assert_eq!(query("@main.rs", 0), None, "before the `@`");
        assert_eq!(query("@a b", 3), None, "past the word");
    }

    /// A pasted text's chip is between words, as a space is.
    #[test]
    fn an_at_against_a_chip_is_a_mention() {
        let text = format!("{TOKEN_CHAR}@ma{TOKEN_CHAR}");
        let start = TOKEN_CHAR.len_utf8();
        assert_eq!(word(&text, start + 3), Some(Mention { range: start..start + 3, query: "ma".into() }));
        assert_eq!(query(&format!("x{TOKEN_CHAR}@"), 1 + TOKEN_CHAR.len_utf8() + 1).as_deref(), Some(""));
    }

    #[test]
    fn addresses_words_and_other_characters_are_no_mention() {
        assert_eq!(query("me@example.com", 5), None);
        assert_eq!(query("x@y", 2), None);
        assert_eq!(query("@{", 2), None);
        assert_eq!(query("@a@b", 2), None, "a second `@`");
        assert_eq!(query("@a,b", 2), None);
        assert_eq!(query("@a*", 2), None);
    }

    #[test]
    fn path_characters_of_every_kind_are_taken() {
        assert_eq!(query("@~/a_b-c+d.e", 12).as_deref(), Some("~/a_b-c+d.e"));
        assert_eq!(query("@src\\agent\\ma", 13).as_deref(), Some("src/agent/ma"), "`\\` reads as `/`");
        assert_eq!(query("voir @café", 11).as_deref(), Some("café"));
        assert_eq!(query("@é", 1).as_deref(), Some("é"));
        assert_eq!(query("@é", 2), None, "not a character boundary");
    }

    #[test]
    fn words_naming_a_file_are_whole_words() {
        let text = format!("@a.rs b @a.rs{TOKEN_CHAR}@a.rs\nx@a.rs @a.rsx a.rs @src/a.rs");
        assert_eq!(naming(&text, "a.rs"), 3);
        assert_eq!(naming("", "a.rs"), 0);
    }

    #[test]
    fn a_completed_word_is_the_name_with_one_space_after_it() {
        let main = "main.rs";
        assert_eq!(complete("fix @ma now", 4..7, main), ("fix @main.rs now".into(), 13));
        assert_eq!(complete("fix @ma", 4..7, main), ("fix @main.rs ".into(), 13));
        assert_eq!(complete("@", 0..1, main), ("@main.rs ".into(), 9));
        assert_eq!(complete("a\n@ma\nb", 2..5, "é.rs"), ("a\n@é.rs \nb".into(), 9), "the line break stays");
        let chip = format!("@ma{TOKEN_CHAR}");
        assert_eq!(complete(&chip, 0..3, "a"), (format!("@a {TOKEN_CHAR}"), 3), "the chip stays");
    }
}
