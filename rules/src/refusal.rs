//! Why a text isn't a filter that a rule can have, and where.

use std::fmt;

/// The most characters of a word that a refusal repeats.
const SHOWN: usize = 40;

/// A text that can't be a rule's filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The character it is about, counted from 1. One past the last when
    /// something is missing at the end.
    pub place: usize,
    pub why: Why,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// More than 4 KiB.
    TooLong,
    /// Too many brackets, `|`, `and`, and `or`.
    TooNested,
    /// Too many `,`, `//`, and comparisons.
    TooManyOperators,
    /// A part of jq that rules don't have, or no part of jq: the word or the
    /// character, cut and with nothing in it that a line can't show.
    NotForRules(String),
    /// Something in `.[ ]` that isn't one place in a list or an object.
    NotAPlace,
    /// A number that can't be held.
    NotANumber,
    /// This function takes one text in quotes.
    TakesAText(String),
    /// `runs` takes the first words of one simple command.
    TakesACommand,
    /// `mentions` takes one word.
    TakesAWord,
    /// This function takes one filter.
    TakesAFilter(String),
    /// This word takes nothing.
    TakesNothing(String),
    /// This bracket or quote is never closed.
    NeverClosed(char),
    /// Something else had to come here.
    Expected(String),
}

impl Refusal {
    /// A refusal at the byte `offset` of `text`.
    pub(crate) fn new(text: &str, offset: usize, why: Why) -> Refusal {
        let place = text.char_indices().take_while(|(at, _)| *at < offset).count() + 1;
        Refusal { place, why }
    }
}

impl Why {
    /// `word` isn't for rules.
    pub(crate) fn not_for_rules(word: &str) -> Why {
        let mut shown = String::new();
        for (count, c) in word.chars().enumerate() {
            if count == SHOWN {
                shown.push('…');
                break;
            }
            // `escape_debug` would put a backslash before a quote.
            if c.is_ascii_graphic() {
                shown.push(c);
            } else {
                shown.extend(c.escape_debug());
            }
        }
        Why::NotForRules(shown)
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (at {})", self.why, self.place)
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Why::TooLong => write!(f, "the filter is longer than 4 KiB"),
            Why::TooNested => write!(f, "the filter has too many brackets, `|`, `and`, and `or`"),
            Why::TooManyOperators => write!(f, "the filter has too many commas and comparisons"),
            Why::NotForRules(word) => write!(f, "`{word}` isn't something a rule can use"),
            Why::NotAPlace => write!(f, "`[ ]` takes a number from 0, a text in quotes, or nothing"),
            Why::NotANumber => write!(f, "this number is too large"),
            Why::TakesAText(word) => write!(f, "`{word}` takes one text in quotes"),
            Why::TakesACommand => write!(f, "`runs` takes the first words of one simple command, such as \"cargo test\""),
            Why::TakesAWord => write!(f, "`mentions` takes one word, such as \"rm\""),
            Why::TakesAFilter(word) => write!(f, "`{word}` takes one filter"),
            Why::TakesNothing(word) => write!(f, "`{word}` takes nothing in brackets"),
            Why::NeverClosed(open) => write!(f, "`{open}` is never closed"),
            Why::Expected(what) => write!(f, "expected {what}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_counts_characters_not_bytes() {
        let refusal = Refusal::new("\"é\" + 1", 5, Why::not_for_rules("+"));
        assert_eq!(refusal.place, 5);
        assert_eq!(refusal.to_string(), "`+` isn't something a rule can use (at 5)");
        assert_eq!(Refusal::new("ab", 2, Why::TooLong).place, 3);
        assert_eq!(Refusal::new("", 0, Why::TooLong).place, 1);
    }

    #[test]
    fn a_word_is_shown_cut_and_with_nothing_hidden() {
        assert_eq!(Why::not_for_rules("'"), Why::NotForRules("'".into()));
        assert_eq!(Why::not_for_rules("\u{202e}"), Why::NotForRules("\\u{202e}".into()));
        assert_eq!(Why::not_for_rules("\u{1b}"), Why::NotForRules("\\u{1b}".into()));
        let long = "a".repeat(41);
        assert_eq!(Why::not_for_rules(&long), Why::NotForRules(format!("{}…", &long[..40])));
        assert_eq!(Why::not_for_rules(&long[..40]), Why::NotForRules(long[..40].into()));
    }
}
