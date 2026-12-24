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
    Badge,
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
    HoverCard,
    Input,
    InputGroup,
    Item,
    Kbd,
    Label,
    Message,
    MessageScroller,
    Popover,
    Progress,
    RadioGroup,
    Select,
    Separator,
    Sheet,
    Sidebar,
    Skeleton,
    Spinner,
    Switch,
    Tabs,
    Textarea,
    Toggle,
    Tooltip,
    Trace,
    // AI Elements, in the order of its docs index.
    ChainOfThought,
    Conversation,
    Marker,
    Response,
    Confirmation,
    Context,
    Plan,
    PromptInput,
    Reasoning,
    Suggestion,
    Tool,
    // Brindle's own.
    ChoicePreview,
    Icons,
    ImageView,
    Table,
    ThemeScope,
    Thumbnail,
}

impl Page {
    pub(crate) const ALL: [Page; 56] = [
        Page::Alert,
        Page::Attachment,
        Page::Badge,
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
        Page::HoverCard,
        Page::Input,
        Page::InputGroup,
        Page::Item,
        Page::Kbd,
        Page::Label,
        Page::Message,
        Page::MessageScroller,
        Page::Popover,
        Page::Progress,
        Page::RadioGroup,
        Page::Select,
        Page::Separator,
        Page::Sheet,
        Page::Sidebar,
        Page::Skeleton,
        Page::Spinner,
        Page::Switch,
        Page::Tabs,
        Page::Textarea,
        Page::Toggle,
        Page::Tooltip,
        Page::Trace,
        Page::ChainOfThought,
        Page::Conversation,
        Page::Marker,
        Page::Response,
        Page::Confirmation,
        Page::Context,
        Page::Plan,
        Page::PromptInput,
        Page::Reasoning,
        Page::Suggestion,
        Page::Tool,
        Page::ChoicePreview,
        Page::Icons,
        Page::ImageView,
        Page::Table,
        Page::ThemeScope,
        Page::Thumbnail,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Page::Alert => "Alert",
            Page::Attachment => "Attachment",
            Page::Badge => "Badge",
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
            Page::HoverCard => "Hover Card",
            Page::Input => "Input",
            Page::InputGroup => "Input Group",
            Page::Item => "Item",
            Page::Kbd => "Kbd",
            Page::Label => "Label",
            Page::Message => "Message",
            Page::MessageScroller => "Message Scroller",
            Page::Popover => "Popover",
            Page::Progress => "Progress",
            Page::RadioGroup => "Radio Group",
            Page::Select => "Select",
            Page::Separator => "Separator",
            Page::Sheet => "Sheet",
            Page::Sidebar => "Sidebar",
            Page::Skeleton => "Skeleton",
            Page::Spinner => "Spinner",
            Page::Switch => "Switch",
            Page::Tabs => "Tabs",
            Page::Textarea => "Textarea",
            Page::Toggle => "Toggle",
            Page::Tooltip => "Tooltip",
            Page::Trace => "Trace",
            Page::ChainOfThought => "Chain of Thought",
            Page::Conversation => "Conversation",
            Page::Marker => "Marker",
            Page::Response => "Response",
            Page::Confirmation => "Confirmation",
            Page::Context => "Context",
            Page::Plan => "Plan",
            Page::PromptInput => "Prompt Input",
            Page::Reasoning => "Reasoning",
            Page::Suggestion => "Suggestion",
            Page::Tool => "Tool",
            Page::ChoicePreview => "Choice Preview",
            Page::Icons => "Icons",
            Page::ImageView => "Image View",
            Page::Table => "Table",
            Page::ThemeScope => "Theme Scope",
            Page::Thumbnail => "Thumbnail",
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
            | Page::Badge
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
            | Page::HoverCard
            | Page::Input
            | Page::InputGroup
            | Page::Item
            | Page::Kbd
            | Page::Label
            | Page::Message
            | Page::MessageScroller
            | Page::Popover
            | Page::Progress
            | Page::RadioGroup
            | Page::Select
            | Page::Separator
            | Page::Sheet
            | Page::Sidebar
            | Page::Skeleton
            | Page::Spinner
            | Page::Switch
            | Page::Tabs
            | Page::Textarea
            | Page::Toggle
            | Page::Tooltip
            | Page::Trace => Group::Components,
            Page::ChainOfThought
            | Page::Conversation
            | Page::Marker
            | Page::Response
            | Page::Confirmation
            | Page::Context
            | Page::Plan
            | Page::PromptInput
            | Page::Reasoning
            | Page::Suggestion
            | Page::Tool => Group::AiElements,
            Page::ChoicePreview | Page::Icons | Page::ImageView | Page::Table | Page::ThemeScope | Page::Thumbnail => Group::Brindle,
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

    /// The modules of `ui/src/components/` this page shows: the component
    /// the page is for first, then the parts of it that have no page of
    /// their own (their `Follows:` line names another component's docs
    /// page, or only a utility).
    #[cfg(test)]
    pub(crate) fn modules(self) -> &'static [&'static str] {
        match self {
            Page::Alert => &["alert"],
            Page::Attachment => &["attachment"],
            Page::Badge => &["badge"],
            Page::Breadcrumb => &["breadcrumb"],
            Page::Button => &["button"],
            Page::Card => &["card"],
            Page::Checkbox => &["checkbox"],
            Page::CodeBlock => &["code_block", "scroll_area"],
            Page::Collapsible => &["collapsible"],
            Page::Combobox => &["combobox"],
            Page::Command => &["command"],
            Page::ContextMenu => &["context_menu", "menu"],
            Page::Dialog => &["dialog"],
            Page::DropdownMenu => &["dropdown_menu"],
            Page::Empty => &["empty"],
            Page::Field => &["field"],
            Page::HoverCard => &["hover_card"],
            Page::Input => &["input"],
            Page::InputGroup => &["input_group"],
            Page::Item => &["item"],
            Page::Kbd => &["kbd"],
            Page::Label => &["label"],
            Page::Message => &["message"],
            // Its scroll bar is a part of it.
            Page::MessageScroller => &["message_scroller", "scroll_bar"],
            Page::Popover => &["popover"],
            Page::Progress => &["progress"],
            Page::RadioGroup => &["radio_group"],
            Page::Select => &["select"],
            Page::Separator => &["separator"],
            Page::Sheet => &["sheet"],
            Page::Sidebar => &["sidebar", "sidebar_menu"],
            Page::Skeleton => &["skeleton"],
            Page::Spinner => &["spinner", "shimmer"],
            Page::Switch => &["switch"],
            Page::Tabs => &["tabs", "edge_bar"],
            Page::Textarea => &["textarea"],
            Page::Toggle => &["toggle"],
            Page::Tooltip => &["tooltip"],
            Page::Trace => &["trace"],
            Page::ChainOfThought => &["chain_of_thought"],
            // The whole composition: each of its parts has its page too.
            Page::Conversation => &[],
            Page::Marker => &["marker"],
            Page::Response => &["response", "diff"],
            Page::Confirmation => &["confirmation"],
            Page::Context => &["context"],
            Page::Plan => &["plan"],
            Page::PromptInput => &["prompt_input"],
            Page::Reasoning => &["reasoning"],
            Page::Suggestion => &["suggestion"],
            Page::Tool => &["tool"],
            Page::ChoicePreview => &["choice_preview"],
            Page::Icons => &[],
            Page::ImageView => &["image_view"],
            Page::Table => &["table"],
            Page::ThemeScope => &[],
            Page::Thumbnail => &["thumbnail"],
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The modules of `ui/src/components/`, from its `mod.rs`.
    fn component_modules() -> Vec<&'static str> {
        let source = include_str!("../../src/components/mod.rs");
        let modules: Vec<&str> =
            source.lines().filter_map(|line| line.strip_prefix("pub mod ")?.strip_suffix(';')).collect();
        assert!(modules.len() > 40, "the module list wasn't read: {modules:?}");
        modules
    }

    #[test]
    fn every_page_appears_once_in_the_catalogue() {
        let listed: Vec<Page> = catalogue().into_iter().flat_map(|(_, pages)| pages).collect();
        let mut sorted = listed.clone();
        sorted.sort_by_key(|page| page.slug());
        sorted.dedup();
        assert_eq!(sorted.len(), listed.len(), "a page is listed twice: {listed:?}");
        assert_eq!(listed.len(), Page::ALL.len());
        assert_eq!(listed.len(), 56);
    }

    #[test]
    fn slugs_are_unique() {
        let mut slugs: Vec<String> = Page::ALL.iter().map(|page| page.slug()).collect();
        slugs.sort();
        slugs.dedup();
        assert_eq!(slugs.len(), Page::ALL.len());
    }

    #[test]
    fn a_slug_finds_its_page() {
        assert_eq!(page_named("button"), Some(Page::Button));
        assert_eq!(page_named("context-menu"), Some(Page::ContextMenu));
        assert_eq!(page_named("message-scroller"), Some(Page::MessageScroller));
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
        for module in component_modules() {
            let shown = Page::ALL.iter().any(|page| page.modules().contains(&module));
            assert!(shown, "components/{module}.rs is on no gallery page");
        }
    }

    /// A component has a page of its own, with its name, unless it is only a
    /// part of another component's page: these seven follow another
    /// component's docs page (or a utility's), and are shown on it.
    #[test]
    fn only_a_part_of_another_component_shares_a_page() {
        const PARTS: [&str; 7] = ["menu", "sidebar_menu", "edge_bar", "diff", "scroll_area", "scroll_bar", "shimmer"];
        for module in component_modules() {
            let own = Page::ALL.iter().any(|page| page.modules().first() == Some(&module));
            assert_eq!(own, !PARTS.contains(&module), "components/{module}.rs: a page of its own, or a listed part");
        }
    }
}
