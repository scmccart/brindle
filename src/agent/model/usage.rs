//! How full the agent's context window is (OpenSpec change
//! `agents-session-info`, decision 5): the note at the end of the row under
//! the prompt input, and whether it warns.
//!
//! Pure: integers in, a label out.

use crate::agent::transcript::ContextUsage;

use super::ChatModel;

/// The share of the window from which the note warns: agents compact at
/// about 90–95%, so this leaves a few turns to act.
pub const HIGH_USAGE_PERCENT: u64 = 80;

/// Whether the note warns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageLevel {
    /// Drawn muted, as the options are.
    Normal,
    /// [`HIGH_USAGE_PERCENT`] or more of the window used: drawn in the
    /// warning colour.
    High,
}

impl UsageLevel {
    /// The level's name in the dump.
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::High => "high",
        }
    }
}

/// The note the zone shows for its conversation's usage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageNote {
    /// `Context 7% · 29.8k/400k`, or `Context 29.8k` with no size.
    pub label: String,
    pub level: UsageLevel,
    /// The share used, rounded down; `None` with a size of 0.
    pub percent: Option<u64>,
}

/// The note for `usage`: the share used (rounded down, so a window reads
/// full only when it is), then the tokens used and the window's size.
pub fn usage_note(usage: ContextUsage) -> UsageNote {
    let ContextUsage { used, size } = usage;
    if size == 0 {
        return UsageNote { label: format!("Context {}", tokens(used)), level: UsageLevel::Normal, percent: None };
    }
    let (used_wide, size_wide) = (u128::from(used), u128::from(size));
    let percent = u64::try_from(used_wide * 100 / size_wide).unwrap_or(u64::MAX);
    let high = used_wide * 100 >= size_wide * u128::from(HIGH_USAGE_PERCENT);
    UsageNote {
        label: format!("Context {percent}% · {}/{}", tokens(used), tokens(size)),
        level: if high { UsageLevel::High } else { UsageLevel::Normal },
        percent: Some(percent),
    }
}

/// A token count, short: under 1,000 as written; then thousands with one
/// decimal (a trailing `.0` dropped) while that reads under `100k`; whole
/// thousands while under `1000k`; then millions with one decimal. Rounded
/// half up, in integers.
fn tokens(count: u64) -> String {
    let count = u128::from(count);
    if count < 1_000 {
        count.to_string()
    } else if count < 99_950 {
        tenths((count + 50) / 100, "k")
    } else if count < 999_500 {
        format!("{}k", (count + 500) / 1_000)
    } else {
        tenths((count + 50_000) / 100_000, "M")
    }
}

/// `tenths` tenths of a unit, with a trailing `.0` dropped.
fn tenths(tenths: u128, unit: &str) -> String {
    match tenths % 10 {
        0 => format!("{}{unit}", tenths / 10),
        rest => format!("{}.{rest}{unit}", tenths / 10),
    }
}

impl ChatModel {
    /// The usage note for the conversation the zone last saw, so a
    /// reattach, a respawn and a stopped agent follow it; none while the
    /// agent hasn't said.
    pub fn usage_note(&self) -> Option<UsageNote> {
        self.conversation.as_ref()?.usage.map(usage_note)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(used: u64, size: u64) -> UsageNote {
        usage_note(ContextUsage { used, size })
    }

    #[test]
    fn token_counts_read_short() {
        for (count, text) in [
            (0, "0"),
            (1, "1"),
            (950, "950"),
            (999, "999"),
            (1_000, "1k"),
            (9_449, "9.4k"),
            (14_000, "14k"),
            (29_754, "29.8k"),
            (99_949, "99.9k"),
            (99_950, "100k"),
            (258_400, "258k"),
            (922_000, "922k"),
            (999_499, "999k"),
            (999_500, "1M"),
            (1_048_576, "1M"),
            (1_500_000, "1.5M"),
            (u64::MAX, "18446744073709.6M"),
        ] {
            assert_eq!(tokens(count), text, "{count}");
        }
    }

    #[test]
    fn the_note_reads_the_share_then_the_counts() {
        assert_eq!(
            note(29_754, 400_000),
            UsageNote { label: "Context 7% · 29.8k/400k".into(), level: UsageLevel::Normal, percent: Some(7) }
        );
        assert_eq!(note(14_201, 258_400).label, "Context 5% · 14.2k/258k");
        assert_eq!(note(0, 1_048_576).label, "Context 0% · 0/1M");
        assert_eq!(note(1, 1_048_576).percent, Some(0));
        assert_eq!(note(398_400, 400_000).label, "Context 99% · 398k/400k", "rounded down, never a full window");
        assert_eq!(note(412_000, 400_000).label, "Context 103% · 412k/400k", "over the size, as said");
        assert_eq!(note(u64::MAX, u64::MAX).percent, Some(100));
        assert_eq!(note(u64::MAX, 1).percent, Some(u64::MAX), "a share past u64 saturates");
    }

    #[test]
    fn the_note_warns_from_eighty_percent() {
        assert_eq!(note(320_000, 400_000).level, UsageLevel::High, "exactly 80%");
        assert_eq!(note(319_999, 400_000).level, UsageLevel::Normal, "just under");
        assert_eq!(note(340_000, 400_000).level, UsageLevel::High);
        assert_eq!(note(412_000, 400_000).level, UsageLevel::High);
        assert_eq!(note(u64::MAX, u64::MAX).level, UsageLevel::High);
        assert_eq!(UsageLevel::High.name(), "high");
        assert_eq!(UsageLevel::Normal.name(), "normal");
    }

    #[test]
    fn a_window_of_no_size_shows_the_count_alone() {
        assert_eq!(note(29_754, 0), UsageNote { label: "Context 29.8k".into(), level: UsageLevel::Normal, percent: None });
        assert_eq!(note(u64::MAX, 0).level, UsageLevel::Normal);
    }
}
