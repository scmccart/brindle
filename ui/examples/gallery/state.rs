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

/// The command list the gallery shows, inline and in its hosts. Items are
/// numbered across the groups: New Tab 0, Close Tab 1, Split Right 2, Split
/// Down 3, Attach 4 (disabled), Reload Config 5. A separator sits between
/// each two groups, as shadcn's demo puts `<CommandSeparator />` there.
pub(crate) fn command_groups() -> Vec<CommandGroup> {
    vec![
        CommandGroup::new(
            "Tabs",
            [CommandItem::new("New Tab").shortcut("ctrl-shift-t"), CommandItem::new("Close Tab").shortcut("ctrl-shift-w")],
        ),
        CommandGroup::new(
            "Panes",
            [
                CommandItem::new("Split Right").detail("a zone to the right"),
                CommandItem::new("Split Down").detail("a zone below"),
                CommandItem::new("Attach").detail("no detached session").disabled(true),
            ],
        )
        .separator(true),
        CommandGroup::unnamed(["Reload Config"]).separator(true),
    ]
}

/// The family the gallery draws code in: the first installed of the
/// monospace families Brindle falls back to (`resolve_family` in the app's
/// `settings.rs`), else any installed family named "mono". The generic
/// `monospace` is the last resort: fontconfig resolves it, but DirectWrite
/// has no such family and GPUI panics on it.
pub(crate) fn code_family(installed: &[String]) -> String {
    ["DejaVu Sans Mono", "Liberation Mono", "Noto Sans Mono", "Ubuntu Mono", "Cascadia Mono", "Consolas"]
        .into_iter()
        .find_map(|want| installed.iter().find(|have| have.eq_ignore_ascii_case(want)))
        .or_else(|| installed.iter().find(|name| name.to_lowercase().contains("mono")))
        .cloned()
        .unwrap_or_else(|| "monospace".into())
}

/// The shells the gallery's select offers: `zsh` is disabled.
pub(crate) fn shells() -> Vec<SelectOption> {
    vec!["bash".into(), "fish".into(), "foot".into(), SelectOption::new("zsh").disabled(true), "nu".into()]
}

/// The combobox's options: font families, monospace ones first under their
/// own heading, as the settings dialog lists them.
pub(crate) fn families() -> Vec<CommandGroup> {
    vec![
        CommandGroup::unnamed(["Default"]),
        CommandGroup::new("Monospace", ["Cascadia Mono", "Consolas", "DejaVu Sans Mono", "JetBrains Mono"]),
        CommandGroup::new("Other", ["Arial", "Cantarell", "DejaVu Sans", "Inter", "Segoe UI", "Ubuntu"]),
    ]
}

/// The context menu's entries: a tab's menu, as Brindle's (Move Tab Left
/// disabled, for the first tab). Enabled items are 0, 2 and 4.
pub(crate) fn context_entries() -> Vec<MenuEntry> {
    vec![
        MenuItem::new("Rename Tab").shortcut("ctrl-shift-r").into(),
        MenuItem::new("Move Tab Left").disabled(true).into(),
        MenuItem::new("Move Tab Right").into(),
        MenuEntry::Separator,
        MenuItem::new("Close Tab").shortcut("ctrl-shift-w").into(),
    ]
}

/// The dropdown's entries: a profile menu, with descriptions under some
/// labels and `zsh` disabled.
pub(crate) fn dropdown_entries() -> Vec<MenuEntry> {
    vec![
        MenuItem::new("bash").description("the default shell").shortcut("ctrl-alt-1").into(),
        MenuItem::new("fish").shortcut("ctrl-alt-2").into(),
        MenuItem::new("toolbox").description("toolbox container · dev").shortcut("ctrl-alt-3").into(),
        MenuItem::new("zsh").description("not installed").disabled(true).into(),
        MenuEntry::Separator,
        MenuItem::new("Settings…").into(),
    ]
}

/// A menu taller than the window: forty profiles, the first nine with keys.
pub(crate) fn long_entries() -> Vec<MenuEntry> {
    (1..=40)
        .map(|n| {
            let item = MenuItem::new(format!("Profile {n}"));
            if n <= 9 { item.shortcut(format!("ctrl-alt-{n}")) } else { item }.into()
        })
        .collect()
}

/// A tab in one of the gallery's tab lists.
#[derive(Clone, Debug)]
pub struct DemoTab {
    /// Its trigger's element id, kept when it moves.
    pub id: usize,
    pub label: SharedString,
    pub(crate) disabled: bool,
    /// The surface and text colours it is drawn in, active or not, as a
    /// terminal's background and foreground.
    pub(crate) colors: Option<(u32, u32)>,
    /// A leading icon, as a remote tab's marker.
    pub(crate) icon: bool,
    /// A status dot in this colour, and a bell dot.
    pub(crate) status: Option<u32>,
    pub(crate) bell: bool,
    /// A progress bar along its bottom edge: the share filled and its colour.
    pub(crate) bar: Option<(f32, u32)>,
    /// A warning-icon badge after its label: the user it names in its
    /// tooltip, and its colour.
    pub(crate) badge: Option<(&'static str, u32)>,
}

impl DemoTab {
    pub(crate) fn new(id: usize, label: impl Into<SharedString>) -> Self {
        Self {
            id,
            label: label.into(),
            disabled: false,
            colors: None,
            icon: false,
            status: None,
            bell: false,
            bar: None,
            badge: None,
        }
    }
}

/// One of the gallery's tab lists: its tabs and the active one.
#[derive(Clone, Debug)]
pub struct TabsDemo {
    pub tabs: Vec<DemoTab>,
    pub active: usize,
}

/// The tab lists as they start, by name:
/// - `default` (pill): Account, Password (active), Billing (disabled),
///   Settings;
/// - `plain`: Overview, Analytics (active), Reports, Notifications;
/// - `strip`: a tab strip whose tabs close, move and show a tooltip: bash
///   (active, the spec's `#c0caf5` on `#1a1b26`), a long nvim title
///   (Solarized light colours, inactive but on its own surface), ssh (a
///   leading icon, the tokens' colours) and a build with a status dot and
///   a bell before its label, a progress bar 40% along its bottom edge and
///   a yellow warning-icon badge ("Running as root");
/// - `crowded`: six sessions in a list too narrow for them;
/// - `long`: the strip's long nvim title alone in a list of its own, which
///   is as wide as the trigger's maximum and the list's padding.
pub(crate) fn initial_tabs() -> HashMap<&'static str, TabsDemo> {
    let labelled = |labels: &[&'static str]| -> Vec<DemoTab> {
        labels.iter().enumerate().map(|(id, label)| DemoTab::new(id, *label)).collect()
    };
    let mut pill = labelled(&["Account", "Password", "Billing", "Settings"]);
    pill[2].disabled = true;
    let plain = labelled(&["Overview", "Analytics", "Reports", "Notifications"]);
    let strip = vec![
        DemoTab { colors: Some((0x1a1b26, 0xc0caf5)), ..DemoTab::new(0, "bash") },
        DemoTab { colors: Some((0xfdf6e3, 0x657b83)), ..DemoTab::new(1, "nvim ~/src/brindle/ui/src/components/tabs.rs") },
        DemoTab { icon: true, ..DemoTab::new(2, "ssh: work") },
        DemoTab {
            status: Some(0xe0af68),
            bell: true,
            bar: Some((0.4, 0xe0af68)),
            badge: Some(("root", 0xe0af68)),
            ..DemoTab::new(3, "cargo build")
        },
    ];
    let crowded = (0..6).map(|n| DemoTab::new(n, format!("Session {}", n + 1))).collect();
    let long = vec![DemoTab::new(0, "nvim ~/src/brindle/ui/src/components/tabs.rs")];
    HashMap::from([
        ("default", TabsDemo { tabs: pill, active: 1 }),
        ("plain", TabsDemo { tabs: plain, active: 1 }),
        ("strip", TabsDemo { tabs: strip, active: 0 }),
        ("crowded", TabsDemo { tabs: crowded, active: 0 }),
        ("long", TabsDemo { tabs: long, active: 0 }),
    ])
}

/// The strip and crowded lists' trigger limits: 5rem to 15rem.
pub(crate) fn demo_tab_width() -> TabWidth {
    TabWidth::new(rems(5.), rems(15.))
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
    /// The layout section's two narrow disabled prompt inputs: the reason
    /// `LAYOUT_REASON`, and a one-letter reason to measure it against.
    pub(crate) narrow_prompts: [Entity<PromptInput>; 2],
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
    /// The demo response's selection within one text (OpenSpec change
    /// `agents-chat-selection`): the text, the anchor and head offsets, and
    /// whether a drag holds it.
    pub(crate) response_selection: Option<(usize, usize, usize)>,
    pub(crate) response_dragging: bool,
    /// The demo response's texts as last drawn, for the drag's hit tests.
    pub(crate) response_frame: brindle_ui::SelectionFrame<usize>,
    pub(crate) scroll: ScrollHandle,
    pub(crate) _subscriptions: Vec<Subscription>,
}

/// One item of the demo conversation.
#[derive(Clone)]
pub(crate) enum DemoItem {
    Message(MessageFrom, BubblePart, SharedString),
    Tool(Icon, &'static str, TraceStatus),
}

pub(crate) fn demo_conversation() -> Vec<DemoItem> {
    use DemoItem::{Message, Tool};
    let mut items = vec![
        Message(MessageFrom::User, BubblePart::Whole, "Why does the build fail on Windows?".into()),
        Tool(Icon::FileText, "Read build-windows.yml", TraceStatus::Plain),
        Tool(Icon::Terminal, "cargo build --release --locked --target x86_64-pc-windows-msvc", TraceStatus::Error),
        Message(MessageFrom::Assistant, BubblePart::First, "The release build needs the SDK's fxc.exe.".into()),
        Message(
            MessageFrom::Assistant,
            BubblePart::Middle,
            "It is looked for on PATH, then in SDK 10.0.26100.0, then where GPUI_FXC_PATH says.".into(),
        ),
        Message(MessageFrom::Assistant, BubblePart::Last, "Set GPUI_FXC_PATH from the runner's newest SDK.".into()),
    ];
    for n in 1..=6 {
        items.push(Message(MessageFrom::User, BubblePart::Whole, format!("Another question, number {n}.").into()));
        items.push(Message(MessageFrom::Assistant, BubblePart::Whole, format!("Another answer,\nnumber {n}.").into()));
    }
    items
}

pub(crate) fn render_demo_item(item: &DemoItem, ix: usize) -> gpui::AnyElement {
    let item = match item {
        DemoItem::Message(from, part, text) => {
            let message = Message::text(("demo-message", ix), *from, text.clone()).part(*part);
            let message = match (from, part) {
                (MessageFrom::Assistant, BubblePart::Whole | BubblePart::Last) => message.action(
                    Button::icon_only(("demo-copy", ix), Icon::Copy, "Copy")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::IconXs)
                        .tooltip_for("Copy", None),
                ),
                (MessageFrom::Assistant, BubblePart::First | BubblePart::Middle) | (MessageFrom::User, _) => message,
            };
            message.into_any_element()
        }
        DemoItem::Tool(icon, title, status) => {
            div().py_1().child(Tool::new(TraceIcon::Icon(*icon), *title, *status)).into_any_element()
        }
    };
    div().px_4().child(item).into_any_element()
}

/// The demo conversation's top row: an agent zone's "Earlier messages"
/// while it loads, its loader still.
pub(crate) fn render_demo_top_row(cx: &App) -> gpui::AnyElement {
    let t = cx.ui_theme();
    div()
        .px_4()
        .py_2()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .text_size(px(12.))
        .text_color(t.muted_foreground)
        .child(Spinner::new().id("loading-earlier").color(t.muted_foreground))
        .child("Earlier messages")
        .into_any_element()
}

/// A piece of a demo text: its text, its style and, when it is a link, its
/// target and whether it shows the target as a tooltip.
pub(crate) type Piece<'a> = (&'a str, RunStyle, Option<(&'a str, bool)>);

/// A text from pieces.
pub(crate) fn rich(pieces: &[Piece]) -> Inline {
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut links = Vec::new();
    for (piece, style, link) in pieces {
        let start = text.len();
        text.push_str(piece);
        runs.push((piece.len(), *style));
        if let Some((target, tooltip)) = link {
            let target: SharedString = target.to_string().into();
            links.push(InlineLink { range: start..text.len(), tooltip: tooltip.then(|| target.clone()), target });
        }
    }
    Inline::new(text, runs, links).expect("the demo's texts are valid")
}

/// The demo response: every block kind, every inline style, links with and
/// without tooltips, a labelled and an unlabelled code block and a table
/// with each alignment.
/// A table of seven rows drawn as three pieces, as an agent zone draws a
/// long one (OpenSpec change `agents-markdown-long-blocks`): first, middle
/// and last, each its own block, one under another with no gap.
pub(crate) fn table_pieces() -> Vec<(&'static str, Arc<RichBlock>)> {
    let text = |s: String| Inline::plain(s);
    let head = vec![text("Row".into()), text("Note".into())];
    let rows = |range: std::ops::Range<usize>| -> Vec<Vec<Inline>> {
        range.map(|n| vec![text(n.to_string()), text(if n == 4 { "a longer note that wraps".into() } else { format!("note {n}") })]).collect()
    };
    let piece = |rows: Vec<Vec<Inline>>, piece: TablePiece| {
        Arc::new(RichBlock::Table(Table::new(vec![ColumnAlign::End, ColumnAlign::Start], head.clone(), rows).with_piece(piece)))
    };
    vec![
        ("table-piece:first", piece(rows(1..3), TablePiece::First)),
        ("table-piece:middle", piece(rows(3..6), TablePiece::Middle)),
        ("table-piece:last", piece(rows(6..8), TablePiece::Last)),
    ]
}

pub(crate) fn demo_response() -> Vec<Arc<RichBlock>> {
    let plain = RunStyle::default();
    let strong = RunStyle { strong: true, ..plain };
    let emphasis = RunStyle { emphasis: true, ..plain };
    let strike = RunStyle { strike: true, ..plain };
    let code = RunStyle { code: true, ..plain };
    let muted = RunStyle { muted: true, ..plain };
    let text = |s: &str| Inline::plain(s.to_string());
    let paragraph = |s: &str| RichBlock::Paragraph(text(s));
    let item = |task, blocks| ListItem { task, blocks };
    let blocks = vec![
        RichBlock::Heading { level: HeadingLevel::H1, text: text("Why the Windows build fails") },
        RichBlock::Paragraph(rich(&[
            ("The release build needs ", plain, None),
            ("fxc.exe", code, None),
            (", which is ", plain, None),
            ("not", strong, None),
            (" on ", plain, None),
            ("every", emphasis, None),
            (" runner (", plain, None),
            ("it was", strike, None),
            ("). See ", plain, None),
            ("the SDK notes", plain, Some(("https://learn.microsoft.com/windows/sdk", true))),
            (" or ", plain, None),
            ("https://github.com/zed-industries/zed", plain, Some(("https://github.com/zed-industries/zed", false))),
            (".", plain, None),
        ])),
        RichBlock::Heading { level: HeadingLevel::H2, text: text("Steps") },
        RichBlock::List {
            kind: ListKind::Numbered { start: 3 },
            items: vec![
                item(None, vec![paragraph("Find the newest SDK.")]),
                item(
                    None,
                    vec![
                        paragraph("Point the build at it:"),
                        RichBlock::List {
                            kind: ListKind::Bullet,
                            items: vec![
                                item(None, vec![paragraph("set GPUI_FXC_PATH")]),
                                item(None, vec![paragraph("or put fxc.exe on PATH")]),
                            ],
                        },
                    ],
                ),
            ],
        },
        RichBlock::Heading { level: HeadingLevel::H3, text: text("Done so far") },
        RichBlock::List {
            kind: ListKind::Bullet,
            items: vec![
                item(Some(Task::Done), vec![paragraph("read the workflow")]),
                item(Some(Task::Open), vec![paragraph("rerun the job")]),
            ],
        },
        RichBlock::Quote(vec![paragraph("fxc.exe is part of the Windows SDK, not of Visual Studio.")]),
        RichBlock::Code(Code::new(
            Some("powershell".into()),
            "$sdk = Get-ChildItem 'C:/Program Files (x86)/Windows Kits/10/bin' |\n    Sort-Object Name | Select-Object -Last 1\n$env:GPUI_FXC_PATH = \"$sdk/x64/fxc.exe\"\n".into(),
        )),
        RichBlock::Code(Code::new(None, "error: fxc.exe not found\n".into())),
        RichBlock::Rule,
        RichBlock::Table(Table::new(
            vec![ColumnAlign::Start, ColumnAlign::Center, ColumnAlign::End],
            vec![text("SDK"), text("fxc.exe"), text("Size")],
            vec![
                vec![text("10.0.22621.0"), text("yes"), text("1.2 MB")],
                vec![text("10.0.26100.0, the newest, which moved its tools into a versioned folder"), text("yes")],
            ],
        )),
        RichBlock::Paragraph(rich(&[
            ("[image: the build log]", muted, Some(("https://example.com/build-log.png", true))),
        ])),
    ];
    blocks.into_iter().map(Arc::new).collect()
}

// ---- the dialog ---------------------------------------------------------------

/// The demo dialog: an input, a select and two buttons, with a close `X`.
/// The stubborn one answers `Dismiss` itself, so Escape and the backdrop
/// leave it open with a warning, and only Discard (or Save) closes it.
pub struct DemoDialog {
    focus: FocusHandle,
    pub name: Entity<TextInput>,
    pub shell: Entity<Select>,
    pub cancel: FocusHandle,
    pub save: FocusHandle,
    pub close: FocusHandle,
    pub discard: FocusHandle,
    pub stubborn: bool,
    pub warned: bool,
    pub dismiss_requests: usize,
    pub saves: usize,
    /// The select trigger's painted bounds, for the pointer checks.
    pub shell_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl EventEmitter<DismissEvent> for DemoDialog {}

impl Focusable for DemoDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FocusStops for DemoDialog {
    /// The body, the footer, then the close button, as in shadcn's markup.
    fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        let mut stops = vec![
            self.name.focus_handle(cx),
            self.shell.focus_handle(cx),
            self.cancel.clone(),
        ];
        if self.warned {
            stops.push(self.discard.clone());
        }
        stops.push(self.save.clone());
        stops.push(self.close.clone());
        stops
    }
}

impl DemoDialog {
    pub(crate) fn new(stubborn: bool, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            name: cx.new(|cx| TextInput::new("", cx).with_placeholder("Profile name").with_name("Name")),
            shell: cx.new(|cx| Select::new(["bash", "fish", "foot"], Some(0), cx).with_name("Shell")),
            cancel: cx.focus_handle(),
            save: cx.focus_handle(),
            close: cx.focus_handle(),
            discard: cx.focus_handle(),
            stubborn,
            warned: false,
            dismiss_requests: 0,
            saves: 0,
            shell_bounds: Rc::default(),
        }
    }

    /// What a dismiss request does: the plain dialog closes, the stubborn
    /// one warns and stays.
    fn request_close(&mut self, cx: &mut Context<Self>) {
        self.dismiss_requests += 1;
        if self.stubborn {
            self.warned = true;
            cx.notify();
        } else {
            cx.emit(DismissEvent);
        }
    }
}

impl Render for DemoDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.ui_theme();
        let field = |name: &'static str, control: gpui::AnyElement| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(div().w(px(64.)).flex_none().text_color(t.muted_foreground).child(name))
                .child(div().flex_1().child(control))
        };
        let shell_bounds = self.shell_bounds.clone();
        let shell = div().child(self.shell.clone()).on_children_prepainted(move |painted, _, _| {
            if let Some(first) = painted.first() {
                shell_bounds.set(Some(*first));
            }
        });
        div()
            .track_focus(&self.focus)
            // The stubborn dialog answers Dismiss itself; the layer's
            // default (closing) never sees it.
            .when(self.stubborn, |d| d.on_action(cx.listener(|this, _: &Dismiss, _, cx| this.request_close(cx))))
            .child(
                Dialog::new("profile-dialog", if self.stubborn { "Unsaved profile" } else { "Edit profile" })
                    .title(if self.stubborn { "Unsaved profile" } else { "Edit profile" })
                    .description("The name shows in the tab strip; the shell starts in new tabs.")
                    .close_focus(&self.close)
                    .on_close(cx.listener(|this, _: &ClickEvent, _, cx| this.request_close(cx)))
                    .child(field("Name", Input::new(&self.name).into_any_element()))
                    .child(field("Shell", shell.into_any_element()))
                    .when(self.warned, |d| {
                        d.child(div().text_color(t.destructive).child("Unsaved changes: discard them to close."))
                    })
                    .footer(
                        Button::new("cancel", "Cancel")
                            .variant(ButtonVariant::Outline)
                            .focus(&self.cancel)
                            .on_click(cx.listener(|this, _, _, cx| this.request_close(cx))),
                    )
                    .when(self.warned, |d| {
                        d.footer(
                            Button::new("discard", "Discard")
                                .variant(ButtonVariant::Destructive)
                                .focus(&self.discard)
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                        )
                    })
                    .footer(Button::new("save", "Save").focus(&self.save).on_click(cx.listener(|this, _, _, cx| {
                        this.saves += 1;
                        cx.emit(DismissEvent);
                    }))),
            )
    }
}

// ---- command hosts ------------------------------------------------------------

/// Where a [`CommandHost`] shows its command list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chrome {
    Dialog,
    Popover,
}

/// A managed view around a [`Command`]: in a dialog or in a popover. It
/// turns `Cancelled` into its own dismissal, and on `Confirmed` closes
/// first, then records the item.
pub struct CommandHost {
    focus: FocusHandle,
    pub command: Entity<Command>,
    chrome: Chrome,
    confirmed: Confirmed,
    _subscription: Subscription,
}

impl EventEmitter<DismissEvent> for CommandHost {}

impl Focusable for CommandHost {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FocusStops for CommandHost {
    fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        vec![self.command.focus_handle(cx)]
    }
}

impl CommandHost {
    pub(crate) fn new(chrome: Chrome, confirmed: Confirmed, cx: &mut Context<Self>) -> Self {
        let command = cx.new(|cx| Command::new(command_groups(), cx).with_name("Commands", cx));
        let subscription = cx.subscribe(&command, |this, command, event: &CommandEvent, cx| match event {
            CommandEvent::Confirmed(ix) => {
                let label = command.read(cx).item(*ix).map(|item| item.label.to_string());
                // Close before acting on the item.
                cx.emit(DismissEvent);
                if let Some(label) = label {
                    this.confirmed.borrow_mut().push(label);
                }
            }
            CommandEvent::Cancelled => cx.emit(DismissEvent),
            // This list takes no item menus.
            CommandEvent::ItemMenu { .. } => {}
        });
        Self { focus: cx.focus_handle(), command, chrome, confirmed, _subscription: subscription }
    }
}

impl Render for CommandHost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let panel = match self.chrome {
            Chrome::Dialog => Dialog::new("command-dialog", "Run a command")
                .title("Run a command")
                .description("Type to filter; enter runs the highlighted command.")
                .child(self.command.clone())
                .into_any_element(),
            Chrome::Popover => PopoverContent::new("command-popover", "Run a command").p_0().child(self.command.clone()).into_any_element(),
        };
        div().track_focus(&self.focus).child(panel)
    }
}

// ---- the corner popovers --------------------------------------------------------

/// A corner popover's content: a note and a Close button. It records its
/// panel's painted bounds for the placement checks.
pub struct NotePopover {
    focus: FocusHandle,
    pub close: FocusHandle,
    corner: usize,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl EventEmitter<DismissEvent> for NotePopover {}

impl Focusable for NotePopover {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FocusStops for NotePopover {
    fn stops(&self, _: &App) -> Vec<FocusHandle> {
        vec![self.close.clone()]
    }
}

impl NotePopover {
    pub(crate) fn new(corner: usize, bounds: Rc<Cell<Option<Bounds<Pixels>>>>, cx: &mut Context<Self>) -> Self {
        bounds.set(None);
        Self { focus: cx.focus_handle(), close: cx.focus_handle(), corner, bounds }
    }
}

impl Drop for NotePopover {
    fn drop(&mut self) {
        self.bounds.set(None);
    }
}

impl Render for NotePopover {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = self.bounds.clone();
        div()
            .track_focus(&self.focus)
            .on_children_prepainted(move |painted, _, _| {
                if let Some(first) = painted.first() {
                    bounds.set(Some(*first));
                }
            })
            .child(
                PopoverContent::new("note-popover", "Note")
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().font_weight(gpui::FontWeight::MEDIUM).child(format!("Popover {}", self.corner)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(cx.ui_theme().muted_foreground)
                            .child("Anchored below its trigger, centred; it flips and stays inside the window."),
                    )
                    .child(
                        Button::new("close", "Close")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .focus(&self.close)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                    ),
            )
    }
}
