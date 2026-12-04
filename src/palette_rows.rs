//! Plain palette rows and groups (`PaletteRow`, `PaletteGroup`), kept
//! separate from the `Palette` entity so lower modules can build rows
//! without naming `picker`.

use gpui::SharedString;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteRow {
    pub label: SharedString,
    pub detail: Option<SharedString>,
    pub shortcut: Option<SharedString>,
    /// Listed muted, and can't be highlighted or chosen.
    pub disabled: bool,
}

/// Rows under a heading, or none. A group after the first has a separator
/// above it, which the command list shows only while the groups on both
/// sides list rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteGroup {
    pub heading: Option<SharedString>,
    pub rows: Vec<PaletteRow>,
}

impl PaletteGroup {
    pub fn unnamed(rows: Vec<PaletteRow>) -> Self {
        Self {
            heading: None,
            rows,
        }
    }

    pub fn named(heading: impl Into<SharedString>, rows: Vec<PaletteRow>) -> Self {
        Self {
            heading: Some(heading.into()),
            rows,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_record_their_heading_and_rows() {
        let row = PaletteRow {
            label: "Shell".into(),
            detail: Some("bash".into()),
            shortcut: Some("ctrl-alt-1".into()),
            disabled: false,
        };
        let unnamed = PaletteGroup::unnamed(vec![row.clone()]);
        assert_eq!(unnamed.heading, None);
        assert_eq!(unnamed.rows, vec![row.clone()]);

        let named = PaletteGroup::named("This machine", vec![row.clone()]);
        assert_eq!(
            named.heading.as_ref().map(SharedString::as_str),
            Some("This machine")
        );
        assert_eq!(named.rows, vec![row]);
    }
}
