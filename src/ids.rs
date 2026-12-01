//! Stable identities for windows' tabs and zones (`types R3`): plain
//! values with no entity or view dependency so every layer can name them.

/// A tab's identity for the life of the window: what the strip's triggers,
/// a tab menu and a notification name it by, wherever it moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TabId(pub u64);

/// The tab `ActivateTab` goes to: the nth from the left (from 0; alt-1 to
/// alt-8, `activate_tab_N`), or the last whatever its number (`last_tab`,
/// alt-9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabTarget {
    Nth(usize),
    Last,
}

/// A zone's identity within a tab's split tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ZoneId(pub u64);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_and_zone_ids_compare_by_value() {
        assert_eq!(TabId(1), TabId(1));
        assert_ne!(TabId(1), TabId(2));
        assert_eq!(ZoneId(3), ZoneId(3));
        assert!(ZoneId(1) < ZoneId(2));
        assert_eq!(TabTarget::Nth(0), TabTarget::Nth(0));
        assert_ne!(TabTarget::Nth(0), TabTarget::Last);
    }
}
