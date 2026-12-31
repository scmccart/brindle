//! The gallery's demo state: the window view `Gallery` and what its pages
//! keep on it, the demo data (menus, tab lists, the conversation and the
//! response), and the demo views its overlays open.

use crate::*;

/// Bounds the gallery records as components paint, by name, for the checks
/// (and the popovers' triggers).
pub(crate) type Records = Rc<RefCell<HashMap<String, Bounds<Pixels>>>>;

/// Click counts by control name.
pub(crate) type Counts = Rc<RefCell<HashMap<String, usize>>>;

/// What the command hosts (dialog and popover) confirmed, in order.
pub(crate) type Confirmed = Rc<RefCell<Vec<String>>>;

/// The family the gallery draws code in: the first installed of the
/// monospace families Brindle falls back to (`resolve_family` in the app's
/// `settings.rs`), else any installed family named "mono", else the first
/// installed one. The generic `monospace` is no last resort: GPUI's text
/// systems have no such family, and it panics when its fallbacks have none
/// either.
pub(crate) fn code_family(installed: &[String]) -> String {
    ["DejaVu Sans Mono", "Liberation Mono", "Noto Sans Mono", "Ubuntu Mono", "Cascadia Mono", "Consolas"]
        .into_iter()
        .find_map(|want| installed.iter().find(|have| have.eq_ignore_ascii_case(want)))
        .or_else(|| installed.iter().find(|name| name.to_lowercase().contains("mono")))
        .or_else(|| installed.iter().find(|name| !name.starts_with(['.', '@'])))
        .cloned()
        .unwrap_or_else(|| "monospace".into())
}

// ---- the gallery ---------------------------------------------------------------

/// The window's root view: every component, and the slots of its overlays.
/// Its root is a focus scope over every enabled control ([`FocusStops`]),
/// so Tab and shift-Tab move through them as on a web page.
pub struct Gallery {
    pub(crate) focus: FocusHandle,
    /// The family code is drawn in: [`code_family`] of the installed ones.
    pub(crate) code_font: SharedString,
    pub(crate) dark: bool,
    pub(crate) handles: HashMap<String, FocusHandle>,
    pub(crate) clicks: Counts,
    pub(crate) records: Records,
    /// What the theme scope section's probes read, for `theme-scope-phases`.
    pub(crate) scope_readings: ScopeReadings,
    pub(crate) checked: bool,
    pub(crate) switched: bool,
    /// The Airplane Mode switch beside its `Label`.
    pub(crate) airplane: bool,
    /// Each toggle's pressed state, by name (unpressed when missing).
    pub(crate) pressed: HashMap<String, bool>,
    pub(crate) name: Entity<TextInput>,
    pub(crate) email: Entity<TextInput>,
    /// The Sidebar page's search input, in its header.
    pub(crate) search: Entity<TextInput>,
    /// The Input page's masked input.
    pub(crate) password: Entity<TextInput>,
    /// The Textarea page's text areas: an empty one, one marked invalid and
    /// a read-only one; and the Input Group page's.
    pub(crate) area: Entity<TextArea>,
    pub(crate) area_invalid: Entity<TextArea>,
    pub(crate) area_read_only: Entity<TextArea>,
    /// The Textarea page's text area holding inline tokens, and the ids it
    /// said were removed, in order.
    pub(crate) area_tokens: Entity<TextArea>,
    pub(crate) removed_tokens: Vec<u64>,
    /// The Textarea page's area in the code font (G49).
    pub(crate) area_code: Entity<TextArea>,
    pub(crate) group_area: Entity<TextArea>,
    /// The Hover Card page's card, which its timer moves on, and the task
    /// that is waiting for the next change.
    pub(crate) hover: HoverCardState,
    pub(crate) hover_timer: Option<gpui::Task<()>>,
    /// The choice the Choice Preview page's lists show the preview of.
    pub(crate) preview_choice: Option<SharedString>,
    /// The Trace page's line whose content shows.
    pub(crate) trace_open: bool,
    pub(crate) shell: Entity<Select>,
    /// Every `SelectEvent::Changed` from `shell`, in order.
    pub(crate) shell_changes: Vec<usize>,
    pub(crate) editor: Entity<Select>,
    pub(crate) off: Entity<Select>,
    pub(crate) family: Entity<Combobox>,
    /// Every `ComboboxEvent::Changed` from `family`, in order.
    pub(crate) family_changes: Vec<usize>,
    pub(crate) command: Entity<Command>,
    /// What the inline command list reported, in order.
    pub(crate) command_log: Vec<String>,
    pub(crate) dialog: Overlay<DemoDialog>,
    /// A dialog whose slot ignores presses on the backdrop.
    pub(crate) sticky_dialog: Overlay<DemoDialog>,
    pub(crate) command_dialog: Overlay<CommandHost>,
    pub(crate) confirmed: Confirmed,
    pub(crate) context_menu: Entity<ContextMenu>,
    pub(crate) dropdown: Entity<DropdownMenu>,
    pub(crate) long_dropdown: Entity<DropdownMenu>,
    /// The breadcrumb page's menu item.
    pub(crate) crumb_menu: Entity<DropdownMenu>,
    /// What the menus chose, in order, as `menu:label`.
    pub(crate) menu_log: Vec<String>,
    /// The tab lists' tabs and active indices, by list name.
    pub(crate) tabs: HashMap<&'static str, TabsDemo>,
    /// What the tab lists asked for, in order: `list:activate:N:pointer`,
    /// `list:close:N`, `list:move:A->B`, `list:menu:N`.
    pub(crate) tab_log: Vec<String>,
    /// Each corner popover's panel bounds while it is open.
    pub(crate) corners: [Rc<Cell<Option<Bounds<Pixels>>>>; 4],
    /// The AI elements: a conversation and its items, a prompt input, a
    /// reasoning block and a permission.
    pub(crate) conversation: Entity<MessageScroller>,
    pub(crate) conversation_items: Rc<RefCell<Vec<DemoItem>>>,
    pub(crate) prompt: Entity<PromptInput>,
    /// A prompt input whose footer is a warning note alone.
    pub(crate) full_prompt: Entity<PromptInput>,
    /// The Prompt Input page's third: a pasted text and its token.
    pub(crate) token_prompt: Entity<PromptInput>,
    /// The layout section's two narrow disabled prompt inputs: the reason
    /// `LAYOUT_REASON`, and a one-letter reason to measure it against.
    pub(crate) narrow_prompts: [Entity<PromptInput>; 2],
    /// The Table page's narrow table's width: [`crate::pages::TABLE_NARROW`]
    /// for a person, and what its check sets while it narrows the table.
    pub(crate) table_narrow: f32,
    /// What the prompt input asked, in order: `submit:TEXT`, `stop`,
    /// `remove`, `resend`.
    pub(crate) prompt_log: Vec<String>,
    pub(crate) thought_open: bool,
    /// The interactive sidebar's state, which its trigger and rail change.
    pub(crate) sidebar: SidebarState,
    /// The sidebar's collapsible group and its collapsible sub-menu show,
    /// and the collapsible on its own.
    pub(crate) sidebar_group_open: bool,
    pub(crate) sidebar_sub_open: bool,
    pub(crate) collapsible_open: bool,
    /// The login questionnaire's chosen method.
    pub(crate) login_choice: Option<SharedString>,
    /// The edit tool row's content shows.
    pub(crate) tool_open: bool,
    /// The plan's items show, and whether it was dismissed.
    pub(crate) plan_open: bool,
    pub(crate) plan_dismissed: bool,
    pub(crate) permission: ConfirmationState,
    /// The permission's actions pressed, by label, in order.
    pub(crate) permission_log: Vec<String>,
    /// The loader's and the shimmer's step: moved 10 times a second by a
    /// gallery-local timer (as Brindle's motion clock does), never under
    /// `--check`, so the checks draw a still frame.
    pub(crate) motion_step: u32,
    /// The demo response's blocks, built once.
    pub(crate) response: Vec<Arc<RichBlock>>,
    /// What the responses and the code block told the gallery, in order:
    /// `link:TARGET:ctrl|plain` and `copy:TEXT`.
    pub(crate) response_log: Vec<String>,
    /// The long code's Scroll Area on the Code Block page.
    pub(crate) code_scroll: ScrollAreaState,
    /// The demo response's selection within one text (OpenSpec change
    /// `agents-chat-selection`): the text, the anchor and head offsets, and
    /// whether a drag holds it.
    pub(crate) response_selection: Option<(usize, usize, usize)>,
    pub(crate) response_dragging: bool,
    /// The demo response's texts as last drawn, for the drag's hit tests.
    pub(crate) response_frame: brindle_ui::SelectionFrame<usize>,
    pub(crate) scroll: ScrollHandle,
    /// The page the window shows, the sidebar's own state (collapsed to
    /// icons, the narrow sheet) and the groups the person closed.
    pub(crate) page: Page,
    pub(crate) nav: SidebarState,
    pub(crate) closed_groups: HashSet<Group>,
    /// The window's width as last drawn: below 768px the sidebar is a sheet,
    /// and what it draws decides the navigation's Tab stops.
    pub(crate) viewport_width: Pixels,
    pub(crate) _subscriptions: Vec<Subscription>,
}
