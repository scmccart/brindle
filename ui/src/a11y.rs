//! Accessibility semantics: what a component's node in the window's
//! accessibility tree says (its role, name, states and value), as a value
//! the component computes with a pure function, and the one place that
//! applies it to an element ([`Semantic`]).
//!
//! gpui 0.3.0 builds an AccessKit tree while assistive technology is active
//! (`Window::is_a11y_active`). A node exists only for an element with an
//! element id and a role, so [`Semantic`] is a trait over gpui's
//! `StatefulInteractiveElement` (elements with an id). Nothing outside this
//! module calls gpui's `role` or `aria_*` setters or `on_a11y_action`
//! (`design R9`, checked by `tests/architecture.rs`): a component decides
//! its semantics in a `*_semantics` function beside its other pure helpers
//! and hands the value here.
//!
//! [`Role`] is closed, listing the roles Brindle's parts take, each mapped
//! to AccessKit's by [`Role::accesskit`]. [`Assistive`] lists the actions a
//! component answers itself; anything else falls to gpui (`Focus` focuses
//! the tracked handle). An assistive click must run the keyboard path, not
//! gpui's fallback of a synthetic pointer press at the node's centre, so
//! `components::activates` answers [`Assistive::Click`] for every control.
//!
//! gpui 0.3.0 has no setter for disabled, modal, live regions, labelled-by
//! or described-by (`ui/README.md`, "Accessibility"), so [`Semantics`] has
//! no field for them.

use gpui::{App, Orientation, SharedString, StatefulInteractiveElement, Toggled, Window, accesskit};

/// The roles Brindle's parts take. A variant is added when a part uses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Alert,
    Article,
    Button,
    Cell,
    CheckBox,
    ColumnHeader,
    ComboBox,
    Dialog,
    Group,
    Link,
    List,
    ListBox,
    ListBoxOption,
    ListItem,
    Log,
    /// A sidebar inset's (`<main>`): the page's main region.
    Main,
    Menu,
    MenuItem,
    MenuItemCheckBox,
    MultilineTextInput,
    Navigation,
    /// A masked input's (`TextInput::masked`): a password field, whose
    /// value assistive technology keeps to itself.
    PasswordInput,
    ProgressIndicator,
    RadioButton,
    RadioGroup,
    Region,
    Row,
    Search,
    SearchInput,
    Splitter,
    Status,
    Switch,
    Tab,
    TabList,
    TabPanel,
    Table,
    TextInput,
    Toolbar,
    Tooltip,
}

impl Role {
    /// Every role, for the mapping's test.
    pub const ALL: [Role; 39] = [
        Role::Alert,
        Role::Article,
        Role::Button,
        Role::Cell,
        Role::CheckBox,
        Role::ColumnHeader,
        Role::ComboBox,
        Role::Dialog,
        Role::Group,
        Role::Link,
        Role::List,
        Role::ListBox,
        Role::ListBoxOption,
        Role::ListItem,
        Role::Log,
        Role::Main,
        Role::Menu,
        Role::MenuItem,
        Role::MenuItemCheckBox,
        Role::MultilineTextInput,
        Role::Navigation,
        Role::PasswordInput,
        Role::ProgressIndicator,
        Role::RadioButton,
        Role::RadioGroup,
        Role::Region,
        Role::Row,
        Role::Search,
        Role::SearchInput,
        Role::Splitter,
        Role::Status,
        Role::Switch,
        Role::Tab,
        Role::TabList,
        Role::TabPanel,
        Role::Table,
        Role::TextInput,
        Role::Toolbar,
        Role::Tooltip,
    ];

    /// AccessKit's role for this one.
    pub fn accesskit(self) -> accesskit::Role {
        match self {
            Role::Alert => accesskit::Role::Alert,
            Role::Article => accesskit::Role::Article,
            Role::Button => accesskit::Role::Button,
            Role::Cell => accesskit::Role::Cell,
            Role::CheckBox => accesskit::Role::CheckBox,
            Role::ColumnHeader => accesskit::Role::ColumnHeader,
            Role::ComboBox => accesskit::Role::ComboBox,
            Role::Dialog => accesskit::Role::Dialog,
            Role::Group => accesskit::Role::Group,
            Role::Link => accesskit::Role::Link,
            Role::List => accesskit::Role::List,
            Role::ListBox => accesskit::Role::ListBox,
            Role::ListBoxOption => accesskit::Role::ListBoxOption,
            Role::ListItem => accesskit::Role::ListItem,
            Role::Log => accesskit::Role::Log,
            Role::Main => accesskit::Role::Main,
            Role::Menu => accesskit::Role::Menu,
            Role::MenuItem => accesskit::Role::MenuItem,
            Role::MenuItemCheckBox => accesskit::Role::MenuItemCheckBox,
            Role::MultilineTextInput => accesskit::Role::MultilineTextInput,
            Role::Navigation => accesskit::Role::Navigation,
            Role::PasswordInput => accesskit::Role::PasswordInput,
            Role::ProgressIndicator => accesskit::Role::ProgressIndicator,
            Role::RadioButton => accesskit::Role::RadioButton,
            Role::RadioGroup => accesskit::Role::RadioGroup,
            Role::Region => accesskit::Role::Region,
            Role::Row => accesskit::Role::Row,
            Role::Search => accesskit::Role::Search,
            Role::SearchInput => accesskit::Role::SearchInput,
            Role::Splitter => accesskit::Role::Splitter,
            Role::Status => accesskit::Role::Status,
            Role::Switch => accesskit::Role::Switch,
            Role::Tab => accesskit::Role::Tab,
            Role::TabList => accesskit::Role::TabList,
            Role::TabPanel => accesskit::Role::TabPanel,
            Role::Table => accesskit::Role::Table,
            Role::TextInput => accesskit::Role::TextInput,
            Role::Toolbar => accesskit::Role::Toolbar,
            Role::Tooltip => accesskit::Role::Tooltip,
        }
    }
}

/// A checkbox's, a switch's or a toggle's state. No `Mixed`: Brindle's
/// checkbox has no indeterminate state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    On,
    Off,
}

impl Checked {
    fn accesskit(self) -> Toggled {
        match self {
            Checked::On => Toggled::True,
            Checked::Off => Toggled::False,
        }
    }
}

impl From<bool> for Checked {
    fn from(on: bool) -> Self {
        if on { Checked::On } else { Checked::Off }
    }
}

/// The states a node carries, each `None` when its role doesn't carry it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub checked: Option<Checked>,
    /// A form control that needs an answer (`aria-required`). gpui 0.3.0
    /// has no setter for AccessKit's `required`, so the applier reads it in
    /// the description ([`spoken_description`]).
    pub required: Option<bool>,
}

/// What a required control's description starts with.
pub const REQUIRED: &str = "Required";

/// The description a node is given: [`REQUIRED`] when its state says it is
/// required, then its error ([`Semantics::error`]), then its own, each
/// after a full stop (`Required. Name needs at least 3 characters. Your
/// full name`). gpui 0.3.0 can't set AccessKit's `required`, `invalid` or
/// error message, so a screen reader hears them read after the name, role
/// and value; the error comes before the field's note, which can be long.
pub fn spoken_description(s: &Semantics) -> Option<SharedString> {
    let required = (s.state.required == Some(true)).then_some(REQUIRED);
    let lead: Vec<&str> = required.into_iter().chain(s.error.as_deref()).collect();
    match (lead.is_empty(), &s.description) {
        (true, description) => description.clone(),
        (false, Some(description)) => Some(format!("{}. {description}", lead.join(". ")).into()),
        (false, None) => Some(lead.join(". ").into()),
    }
}

/// A range's value, `min <= now <= max` ([`Range::new`] clamps `now`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    now: f64,
    min: f64,
    max: f64,
}

impl Range {
    /// `now` between `min` and `max`, clamped into it; `min` and `max`
    /// swapped if given the wrong way round. A NaN `now` is `min`.
    pub fn new(now: f64, min: f64, max: f64) -> Self {
        let (min, max) = if min <= max { (min, max) } else { (max, min) };
        let now = if now.is_nan() { min } else { now.clamp(min, max) };
        Self { now, min, max }
    }

    pub fn now(&self) -> f64 {
        self.now
    }

    pub fn min(&self) -> f64 {
        self.min
    }

    pub fn max(&self) -> f64 {
        self.max
    }
}

/// A node's value: a text input's text, or a range's number. One or the
/// other, so a text can't carry a range or a progress bar a placeholder.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text { text: SharedString, placeholder: Option<SharedString> },
    Range(Range),
}

/// A node's place in its set, 1-based as AccessKit wants: `position` of
/// `size`, `1 <= position <= size`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetPosition {
    position: usize,
    size: usize,
}

impl SetPosition {
    /// `position` (1-based) of `size`; `None` for position 0 or past the
    /// size.
    pub fn new(position: usize, size: usize) -> Option<Self> {
        (position >= 1 && position <= size).then_some(Self { position, size })
    }

    /// The row at 0-based `index` of `len` rows as drawn.
    pub fn of_index(index: usize, len: usize) -> Option<Self> {
        Self::new(index + 1, len)
    }

    pub fn position(&self) -> usize {
        self.position
    }

    pub fn size(&self) -> usize {
        self.size
    }
}

/// A table's size, or a row's or a cell's place in its table, 0-based as
/// AccessKit counts them: a table says how many rows (its header's and
/// footer's included) and columns it has, a row its index, a cell its row
/// and column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TablePlace {
    Table { rows: usize, columns: usize },
    Row { row: usize },
    Cell { row: usize, column: usize },
}

/// What a node says to assistive technology.
#[derive(Clone, Debug, PartialEq)]
pub struct Semantics {
    pub role: Role,
    pub name: Option<SharedString>,
    pub description: Option<SharedString>,
    /// Why a form control's value is refused, as shown under it
    /// (`aria-errormessage`): read in the description
    /// ([`spoken_description`]).
    pub error: Option<SharedString>,
    pub value: Option<Value>,
    pub state: State,
    pub set: Option<SetPosition>,
    /// A table's size, or a row's or cell's place in it.
    pub table: Option<TablePlace>,
    pub orientation: Option<Orientation>,
    /// Report this node as the focused one while an ancestor has focus
    /// (gpui's `aria_active_descendant`): a list's highlighted option.
    pub active_descendant: bool,
}

impl Semantics {
    /// A node of `role` with nothing else said.
    pub fn new(role: Role) -> Self {
        Self {
            role,
            name: None,
            description: None,
            error: None,
            value: None,
            state: State::default(),
            set: None,
            table: None,
            orientation: None,
            active_descendant: false,
        }
    }

    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn maybe_name(mut self, name: Option<SharedString>) -> Self {
        self.name = name;
        self
    }

    /// The description; an empty one is none.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        let description = description.into();
        self.description = (!description.is_empty()).then_some(description);
        self
    }

    pub fn maybe_description(self, description: Option<SharedString>) -> Self {
        match description {
            Some(description) => self.description(description),
            None => Self { description: None, ..self },
        }
    }

    pub fn value(mut self, value: Value) -> Self {
        self.value = Some(value);
        self
    }

    /// A text value with its placeholder.
    pub fn text(self, text: impl Into<SharedString>, placeholder: Option<SharedString>) -> Self {
        self.value(Value::Text { text: text.into(), placeholder })
    }

    pub fn range(self, range: Range) -> Self {
        self.value(Value::Range(range))
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.state.selected = Some(selected);
        self
    }

    pub fn expanded(mut self, expanded: bool) -> Self {
        self.state.expanded = Some(expanded);
        self
    }

    pub fn checked(mut self, checked: impl Into<Checked>) -> Self {
        self.state.checked = Some(checked.into());
        self
    }

    /// Whether the control needs an answer ([`State::required`]).
    pub fn required(mut self, required: bool) -> Self {
        self.state.required = Some(required);
        self
    }

    /// Why the control's value is refused ([`Semantics::error`]); an
    /// empty one is none.
    pub fn error(mut self, error: Option<SharedString>) -> Self {
        self.error = error.filter(|error| !error.is_empty());
        self
    }

    pub fn set(mut self, set: Option<SetPosition>) -> Self {
        self.set = set;
        self
    }

    pub fn table(mut self, place: TablePlace) -> Self {
        self.table = Some(place);
        self
    }

    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = Some(orientation);
        self
    }

    pub fn active_descendant(mut self, active: bool) -> Self {
        self.active_descendant = active;
        self
    }
}

/// The actions a component answers itself, rather than leaving to gpui.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assistive {
    /// Activate, as enter or space does.
    Click,
    /// Open what the trigger controls.
    Expand,
    /// Close what the trigger controls.
    Collapse,
    /// Open the node's context menu, as a right-click does.
    ShowContextMenu,
}

impl Assistive {
    pub fn accesskit(self) -> accesskit::Action {
        match self {
            Assistive::Click => accesskit::Action::Click,
            Assistive::Expand => accesskit::Action::Expand,
            Assistive::Collapse => accesskit::Action::Collapse,
            Assistive::ShowContextMenu => accesskit::Action::ShowContextMenu,
        }
    }
}

/// What an expand or collapse request does to a trigger that is `open`:
/// `Some(true)` to open it, `Some(false)` to close it, `None` when it is
/// already in the state asked for (or the action is neither).
pub fn expand_request(open: bool, action: Assistive) -> Option<bool> {
    match action {
        Assistive::Expand => (!open).then_some(true),
        Assistive::Collapse => open.then_some(false),
        Assistive::Click | Assistive::ShowContextMenu => None,
    }
}

/// The one applier of [`Semantics`] to an element. It decides nothing: it
/// calls gpui's setters with what the value holds.
pub trait Semantic: StatefulInteractiveElement + Sized {
    /// Gives the element its node's role, name, states and value.
    fn semantics(self, s: &Semantics) -> Self {
        let mut element = self.role(s.role.accesskit());
        if let Some(name) = &s.name {
            element = element.aria_label(name.clone());
        }
        if let Some(description) = spoken_description(s) {
            element = element.aria_description(description);
        }
        match &s.value {
            Some(Value::Text { text, placeholder }) => {
                element = element.aria_value(text.clone());
                if let Some(placeholder) = placeholder {
                    element = element.aria_placeholder(placeholder.clone());
                }
            }
            Some(Value::Range(range)) => {
                element = element
                    .aria_numeric_value(range.now)
                    .aria_min_numeric_value(range.min)
                    .aria_max_numeric_value(range.max);
            }
            None => {}
        }
        if let Some(selected) = s.state.selected {
            element = element.aria_selected(selected);
        }
        if let Some(expanded) = s.state.expanded {
            element = element.aria_expanded(expanded);
        }
        if let Some(checked) = s.state.checked {
            element = element.aria_toggled(checked.accesskit());
        }
        if let Some(set) = s.set {
            element = element.aria_position_in_set(set.position).aria_size_of_set(set.size);
        }
        match s.table {
            Some(TablePlace::Table { rows, columns }) => element = element.aria_row_count(rows).aria_column_count(columns),
            Some(TablePlace::Row { row }) => element = element.aria_row_index(row),
            Some(TablePlace::Cell { row, column }) => element = element.aria_row_index(row).aria_column_index(column),
            None => {}
        }
        if let Some(orientation) = s.orientation {
            element = element.aria_orientation(orientation);
        }
        if s.active_descendant {
            element = element.aria_active_descendant();
        }
        element
    }

    /// Runs `handler` when assistive technology asks the node for `action`.
    fn on_assistive(self, action: Assistive, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_a11y_action(action.accesskit(), move |_, window, cx| handler(window, cx))
    }

    /// Gives the node one text child holding `text` (a message's plain
    /// text), a node of no element. `None` adds nothing: the owner passes
    /// the text only while the tree is active (`Window::is_a11y_active`).
    fn text_child(self, text: Option<SharedString>) -> Self {
        match text {
            Some(text) => self.a11y_synthetic_children(move |builder| {
                let id = builder.synthetic_node_id("text");
                let mut node = accesskit::Node::new(accesskit::Role::Label);
                node.set_value(text.to_string());
                builder.push_child(id, node);
            }),
            None => self,
        }
    }
}

impl<E: StatefulInteractiveElement + Sized> Semantic for E {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every role maps to AccessKit's role of the same name, none to the
    /// generic container gpui filters out.
    #[test]
    fn every_role_maps_to_its_accesskit_role() {
        for role in Role::ALL {
            let mapped = role.accesskit();
            assert_ne!(mapped, accesskit::Role::GenericContainer);
            assert_eq!(format!("{role:?}"), format!("{mapped:?}"));
        }
        let distinct: std::collections::HashSet<_> = Role::ALL.iter().map(|role| role.accesskit()).collect();
        assert_eq!(distinct.len(), Role::ALL.len());
    }

    #[test]
    fn set_positions_are_one_based_and_within_the_set() {
        assert_eq!(SetPosition::new(0, 3), None);
        assert_eq!(SetPosition::new(4, 3), None);
        assert_eq!(SetPosition::new(1, 0), None);
        let second = SetPosition::new(2, 3).expect("2 of 3");
        assert_eq!((second.position(), second.size()), (2, 3));
        assert_eq!(SetPosition::of_index(1, 3), Some(second));
        assert_eq!(SetPosition::of_index(3, 3), None);
    }

    #[test]
    fn an_expand_request_is_a_no_op_in_the_state_already_held() {
        assert_eq!(expand_request(false, Assistive::Expand), Some(true));
        assert_eq!(expand_request(true, Assistive::Expand), None);
        assert_eq!(expand_request(true, Assistive::Collapse), Some(false));
        assert_eq!(expand_request(false, Assistive::Collapse), None);
        for open in [false, true] {
            assert_eq!(expand_request(open, Assistive::Click), None);
            assert_eq!(expand_request(open, Assistive::ShowContextMenu), None);
        }
    }

    #[test]
    fn a_range_keeps_its_value_between_its_bounds() {
        let range = Range::new(40., 0., 100.);
        assert_eq!((range.now(), range.min(), range.max()), (40., 0., 100.));
        assert_eq!(Range::new(140., 0., 100.).now(), 100.);
        assert_eq!(Range::new(-1., 0., 100.).now(), 0.);
        assert_eq!(Range::new(f64::NAN, 0., 100.).now(), 0.);
        let swapped = Range::new(5., 10., 0.);
        assert_eq!((swapped.min(), swapped.max(), swapped.now()), (0., 10., 5.));
    }

    #[test]
    fn assistive_actions_map_to_accesskit_actions() {
        assert_eq!(Assistive::Click.accesskit(), accesskit::Action::Click);
        assert_eq!(Assistive::Expand.accesskit(), accesskit::Action::Expand);
        assert_eq!(Assistive::Collapse.accesskit(), accesskit::Action::Collapse);
        assert_eq!(Assistive::ShowContextMenu.accesskit(), accesskit::Action::ShowContextMenu);
    }

    #[test]
    fn the_builder_records_what_it_is_given() {
        let s = Semantics::new(Role::Tab)
            .name("build")
            .description("")
            .selected(true)
            .set(SetPosition::new(2, 3))
            .orientation(Orientation::Horizontal);
        assert_eq!(s.name.as_deref(), Some("build"));
        // An empty description is none.
        assert_eq!(s.description, None);
        assert_eq!(s.state, State { selected: Some(true), expanded: None, checked: None, required: None });
        assert_eq!(s.set, SetPosition::new(2, 3));
        let s = Semantics::new(Role::Switch).checked(true);
        assert_eq!(s.state.checked, Some(Checked::On));
        assert_eq!(Checked::from(false), Checked::Off);
    }

    /// A required control's description starts `Required`, its own after
    /// it; one not required, or saying nothing, keeps its own.
    #[test]
    fn a_required_control_says_so_in_its_description() {
        let input = Semantics::new(Role::TextInput).name("Name");
        assert_eq!(spoken_description(&input.clone().required(true)).as_deref(), Some("Required"));
        assert_eq!(spoken_description(&input.clone().required(true).description("Your full name")).as_deref(), Some("Required. Your full name"));
        assert_eq!(spoken_description(&input.clone().required(false).description("Your full name")).as_deref(), Some("Your full name"));
        assert_eq!(spoken_description(&input.clone().required(false)), None);
        assert_eq!(spoken_description(&input), None);
        assert_eq!(input.required(true).state.required, Some(true));
    }

    /// A control's error is read in its description: after `Required`,
    /// before its own; an empty error is none.
    #[test]
    fn a_controls_error_is_read_in_its_description() {
        let input = Semantics::new(Role::TextInput).name("Name");
        let error = || Some(SharedString::from("Name needs at least 3 characters"));
        let spoken = |s: Semantics| spoken_description(&s).map(|s| s.to_string());
        assert_eq!(spoken(input.clone().error(error())).as_deref(), Some("Name needs at least 3 characters"));
        assert_eq!(
            spoken(input.clone().required(true).error(error())).as_deref(),
            Some("Required. Name needs at least 3 characters")
        );
        assert_eq!(
            spoken(input.clone().required(true).error(error()).description("Your full name")).as_deref(),
            Some("Required. Name needs at least 3 characters. Your full name")
        );
        assert_eq!(
            spoken(input.clone().error(error()).description("Your full name")).as_deref(),
            Some("Name needs at least 3 characters. Your full name")
        );
        assert_eq!(input.clone().error(Some("".into())).error, None);
        assert_eq!(spoken(input.error(None)), None);
    }
}
