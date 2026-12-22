//! The gallery's pages: one per component, grouped as the pinned reference's
//! docs group them. Pure data and functions, with unit tests.

use brindle_ui::Icon;

/// A sidebar group, in the order the sidebar lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Group {
    /// shadcn's components.
    Components,
    /// shadcn's AI Elements.
    AiElements,
    /// Components with no counterpart in the reference.
    Brindle,
}

impl Group {
    pub(crate) const ALL: [Group; 3] = [Group::Components, Group::AiElements, Group::Brindle];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Group::Components => "Components",
            Group::AiElements => "AI Elements",
            Group::Brindle => "Brindle",
        }
    }

    /// The icon on each of the group's items.
    pub(crate) fn icon(self) -> Icon {
        match self {
            Group::Components => Icon::AppWindow,
            Group::AiElements => Icon::Sparkles,
            Group::Brindle => Icon::Terminal,
        }
    }
}

/// One page of the gallery: one component's page. The variants are in the
/// sidebar's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Page {
    Alert,
    Attachment,
    Breadcrumb,
    Button,
    Card,
    Checkbox,
    CodeBlock,
    Collapsible,
    Combobox,
    Command,
    ContextMenu,
    Dialog,
    DropdownMenu,
    Empty,
    Field,
    Input,
    Item,
    Kbd,
    Label,
    Popover,
    Progress,
    RadioGroup,
    Select,
    Separator,
    Sheet,
    Sidebar,
    Spinner,
    Switch,
    Tabs,
    Toggle,
    Tooltip,
    // AI Elements, in the order of its docs index.
    ChainOfThought,
    Conversation,
    Marker,
    Response,
    Confirmation,
    Context,
    Plan,
    Reasoning,
    Tool,
    // Brindle's own.
    Icons,
    Table,
    ThemeScope,
}

impl Page {
    pub(crate) const ALL: [Page; 43] = [
        Page::Alert,
        Page::Attachment,
        Page::Breadcrumb,
        Page::Button,
        Page::Card,
        Page::Checkbox,
        Page::CodeBlock,
        Page::Collapsible,
        Page::Combobox,
        Page::Command,
        Page::ContextMenu,
        Page::Dialog,
        Page::DropdownMenu,
        Page::Empty,
        Page::Field,
        Page::Input,
        Page::Item,
        Page::Kbd,
        Page::Label,
        Page::Popover,
        Page::Progress,
        Page::RadioGroup,
        Page::Select,
        Page::Separator,
        Page::Sheet,
        Page::Sidebar,
        Page::Spinner,
        Page::Switch,
        Page::Tabs,
        Page::Toggle,
        Page::Tooltip,
        Page::ChainOfThought,
        Page::Conversation,
        Page::Marker,
        Page::Response,
        Page::Confirmation,
        Page::Context,
        Page::Plan,
        Page::Reasoning,
        Page::Tool,
        Page::Icons,
        Page::Table,
        Page::ThemeScope,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Page::Alert => "Alert",
            Page::Attachment => "Attachment",
            Page::Breadcrumb => "Breadcrumb",
            Page::Button => "Button",
            Page::Card => "Card",
            Page::Checkbox => "Checkbox",
            Page::CodeBlock => "Code Block",
            Page::Collapsible => "Collapsible",
            Page::Combobox => "Combobox",
            Page::Command => "Command",
            Page::ContextMenu => "Context Menu",
            Page::Dialog => "Dialog",
            Page::DropdownMenu => "Dropdown Menu",
            Page::Empty => "Empty",
            Page::Field => "Field",
            Page::Input => "Input",
            Page::Item => "Item",
            Page::Kbd => "Kbd",
            Page::Label => "Label",
            Page::Popover => "Popover",
            Page::Progress => "Progress",
            Page::RadioGroup => "Radio Group",
            Page::Select => "Select",
            Page::Separator => "Separator",
            Page::Sheet => "Sheet",
            Page::Sidebar => "Sidebar",
            Page::Spinner => "Spinner",
            Page::Switch => "Switch",
            Page::Tabs => "Tabs",
            Page::Toggle => "Toggle",
            Page::Tooltip => "Tooltip",
            Page::ChainOfThought => "Chain of Thought",
            Page::Conversation => "Conversation",
            Page::Marker => "Marker",
            Page::Response => "Response",
            Page::Confirmation => "Confirmation",
            Page::Context => "Context",
            Page::Plan => "Plan",
            Page::Reasoning => "Reasoning",
            Page::Tool => "Tool",
            Page::Icons => "Icons",
            Page::Table => "Table",
            Page::ThemeScope => "Theme Scope",
        }
    }

    /// The name `--page` takes: the title, lower-case, with dashes.
    pub(crate) fn slug(self) -> String {
        self.title().to_lowercase().replace(' ', "-")
    }

    pub(crate) fn group(self) -> Group {
        match self {
            Page::Alert
            | Page::Attachment
            | Page::Breadcrumb
            | Page::Button
            | Page::Card
            | Page::Checkbox
            | Page::CodeBlock
            | Page::Collapsible
            | Page::Combobox
            | Page::Command
            | Page::ContextMenu
            | Page::Dialog
            | Page::DropdownMenu
            | Page::Empty
            | Page::Field
            | Page::Input
            | Page::Item
            | Page::Kbd
            | Page::Label
            | Page::Popover
            | Page::Progress
            | Page::RadioGroup
            | Page::Select
            | Page::Separator
            | Page::Sheet
            | Page::Sidebar
            | Page::Spinner
            | Page::Switch
            | Page::Tabs
            | Page::Toggle
            | Page::Tooltip => Group::Components,
            Page::ChainOfThought
            | Page::Conversation
            | Page::Marker
            | Page::Response
            | Page::Confirmation
            | Page::Context
            | Page::Plan
            | Page::Reasoning
            | Page::Tool => Group::AiElements,
            Page::Icons | Page::Table | Page::ThemeScope => Group::Brindle,
        }
    }

    /// The breadcrumb over the page: its group, then the page's title.
    pub(crate) fn crumb(self) -> [&'static str; 2] {
        [self.group().title(), self.title()]
    }

    /// The reference's docs page for the component, if it has one.
    pub(crate) fn docs_url(self) -> Option<String> {
        match self.group() {
            Group::Components => Some(format!("https://ui.shadcn.com/docs/components/{}", self.slug())),
            Group::AiElements => {
                // The chat docs hold the conversation, its markers and the
                // markdown response.
                let docs = match self {
                    Page::Conversation | Page::Marker | Page::Response => "chat".to_string(),
                    _ => self.slug(),
                };
                Some(format!("https://ui.shadcn.com/docs/ai-elements/radix/{docs}"))
            }
            Group::Brindle => None,
        }
    }

    /// The modules of `ui/src/components/` this page shows, the main one
    /// first.
    #[cfg(test)]
    pub(crate) fn modules(self) -> &'static [&'static str] {
        match self {
            Page::Alert => &["alert"],
            Page::Attachment => &["attachment"],
            Page::Breadcrumb => &["breadcrumb", "badge"],
            Page::Button => &["button"],
            Page::Card => &["card"],
            Page::Checkbox => &["checkbox"],
            Page::CodeBlock => &["code_block"],
            Page::Collapsible => &["collapsible"],
            Page::Combobox => &["combobox"],
            Page::Command => &["command"],
            Page::ContextMenu => &["context_menu", "menu"],
            Page::Dialog => &["dialog"],
            Page::DropdownMenu => &["dropdown_menu"],
            Page::Empty => &["empty"],
            Page::Field => &["field"],
            Page::Input => &["input"],
            Page::Item => &["item"],
            Page::Kbd => &["kbd"],
            Page::Label => &["label"],
            Page::Popover => &["popover"],
            Page::Progress => &["progress"],
            Page::RadioGroup => &["radio_group"],
            Page::Select => &["select"],
            Page::Separator => &["separator"],
            Page::Sheet => &["sheet"],
            Page::Sidebar => &["sidebar", "sidebar_menu", "skeleton"],
            Page::Spinner => &["spinner", "shimmer"],
            Page::Switch => &["switch"],
            Page::Tabs => &["tabs", "edge_bar"],
            Page::Toggle => &["toggle"],
            Page::Tooltip => &["tooltip"],
            Page::ChainOfThought => &["chain_of_thought", "trace"],
            Page::Conversation => &["message", "message_scroller", "prompt_input", "suggestion", "textarea"],
            Page::Marker => &["marker"],
            Page::Response => &["response", "diff"],
            Page::Confirmation => &["confirmation"],
            Page::Context => &["context"],
            Page::Plan => &["plan"],
            Page::Reasoning => &["reasoning"],
            Page::Tool => &["tool"],
            Page::Icons => &[],
            Page::Table => &["table"],
            Page::ThemeScope => &[],
        }
    }
}

/// The page whose slug is `slug`.
pub(crate) fn page_named(slug: &str) -> Option<Page> {
    Page::ALL.iter().copied().find(|page| page.slug() == slug)
}

/// The sidebar's groups in order, each with its pages: alphabetical by
/// title, except AI Elements, which keep the order of its docs index.
pub(crate) fn catalogue() -> Vec<(Group, Vec<Page>)> {
    Group::ALL
        .into_iter()
        .map(|group| (group, Page::ALL.iter().copied().filter(|page| page.group() == group).collect()))
        .collect()
}

/// Components of `ui/src/components/` the gallery shows on no page yet.
#[cfg(test)]
const NOT_SHOWN: [&str; 4] = ["choice_preview", "hover_card", "input_group", "scroll_bar"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_appears_once_in_the_catalogue() {
        let listed: Vec<Page> = catalogue().into_iter().flat_map(|(_, pages)| pages).collect();
        let mut sorted = listed.clone();
        sorted.sort_by_key(|page| page.slug());
        sorted.dedup();
        assert_eq!(sorted.len(), listed.len(), "a page is listed twice: {listed:?}");
        assert_eq!(listed.len(), 43);
    }

    #[test]
    fn slugs_are_unique() {
        let mut slugs: Vec<String> = Page::ALL.iter().map(|page| page.slug()).collect();
        slugs.sort();
        slugs.dedup();
        assert_eq!(slugs.len(), 43);
    }

    #[test]
    fn a_slug_finds_its_page() {
        assert_eq!(page_named("button"), Some(Page::Button));
        assert_eq!(page_named("context-menu"), Some(Page::ContextMenu));
        assert_eq!(page_named("no-such-page"), None);
    }

    #[test]
    fn components_are_alphabetical_by_title() {
        for (group, pages) in catalogue() {
            if group == Group::AiElements {
                continue;
            }
            let titles: Vec<&str> = pages.iter().map(|page| page.title()).collect();
            let mut sorted = titles.clone();
            sorted.sort();
            assert_eq!(titles, sorted, "{group:?} isn't alphabetical");
        }
    }

    /// A component file no page shows fails here, so a new component can't
    /// be left out of the gallery.
    #[test]
    fn every_component_module_has_a_page() {
        let source = include_str!("../../src/components/mod.rs");
        let modules: Vec<&str> =
            source.lines().filter_map(|line| line.strip_prefix("pub mod ")?.strip_suffix(';')).collect();
        assert!(modules.len() > 40, "the module list wasn't read: {modules:?}");
        for module in modules {
            let shown = Page::ALL.iter().any(|page| page.modules().contains(&module));
            assert!(shown || NOT_SHOWN.contains(&module), "components/{module}.rs is on no gallery page");
        }
    }
}
