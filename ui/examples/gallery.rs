//! The gallery: every component in every variant and size, light or dark,
//! with the dialog, popover, select and command cases of the spec.
//!
//! ```sh
//! cargo run -p brindle-ui --example gallery              # for a person
//! cargo run -p brindle-ui --example gallery -- --check   # drives the checks
//! ```
//!
//! `--check` runs the scenarios of the `ui-components` spec from inside the
//! app, the way Brindle's `--action` and `--dump-screen-after` hooks do:
//! key presses go through `Window::dispatch_keystroke` (gpui's own key
//! dispatch, bindings and all), and the state is read back from the
//! components' entities and focus handles. Key releases and pointer presses
//! have no such hook (`Window::dispatch_event` returns a type private to
//! gpui), so on Windows they are posted as `WM_KEYUP` and mouse messages to
//! the gallery's own window, at the bounds the components painted: messages
//! to one window, not input to the desktop (the rule Brindle's e2e probes
//! follow). Where a check is about what is drawn (the focus ring), the
//! gallery renders its own window with `PrintWindow`, also on Windows only.
//! Elsewhere those checks are skipped. It prints one `ok NAME`,
//! `FAIL NAME: why` or `SKIP NAME: why` line per check and exits non-zero
//! when any check failed or the app panicked.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use brindle_ui::{
    ActiveTheme, Button, ButtonSize, ButtonVariant, Card, CardColors, CardHeader, Checkbox, Combobox, ComboboxEvent, Command,
    CommandEvent, CommandGroup, CommandItem, ItemMenuVia,
    Badge, ContextMenu, ContextMenuTarget, Dialog, Dismiss, DropdownMenu, DropdownTrigger, EdgeBar, FocusScope, FocusStops, Icon, Input, ItemKey, Kbd,
    Label,
    MenuEntry, MenuEvent, MenuItem, Modality, Overlay, Popover, PopoverContent, Select, SelectEvent, SelectOption,
    Separator,
    Switch, TabActivate, TabContextMenu, TabList, TabMenuVia, TabMove, TabTrigger, TabWidth, TextInput, Toggle, ToggleSize,
    ThemeScope, ToggleVariant, Tokens, Tooltip, TooltipFor, UiTheme,
};
use brindle_ui::{
    Alert, AlertAction, AlertVariant, BubblePart, Confirmation, ConfirmationAction, ConfirmationState, ConfirmationTone,
    Item, ItemSize, ItemVariant, Marker, MarkerVariant, Message, MessageFrom, MessageScroller, Plan, PlanItem, PlanStatus,
    PromptInput, PromptInputEvent, PromptStatus, Reasoning, SPINNER_STEPS, Shimmer, Spinner, Tool, TraceIcon, TraceStatus,
};
use brindle_ui::{CodeLine, CodeLineVariant, ContextLimit, ContextUsage, ContextValues, Diff, Empty, Progress, RadioGroup, RadioItem};
use brindle_ui::{Attachment, AttachmentSize, AttachmentState, Sheet, SheetFooter};
use brindle_ui::{ChainOfThought, StepInset};
use brindle_ui::{
    Collapsible, CollapsibleContent, Sidebar, SidebarCollapsible, SidebarContent, SidebarFooter, SidebarGroup,
    SidebarGroupAction, SidebarGroupContent, SidebarGroupLabel, SidebarHeader, SidebarInset, SidebarInsetContent,
    SidebarInsetHeader, SidebarMenu, SidebarMenuAction, SidebarMenuBadge, SidebarMenuButton, SidebarMenuButtonSize,
    SidebarMenuButtonVariant, SidebarMenuItem, SidebarMenuSkeleton, SidebarMenuSub, SidebarMenuSubButton, SidebarMenuSubItem,
    SidebarProvider, SidebarRail, SidebarSeparator, SidebarSide, SidebarState, SidebarVariant, Skeleton,
};
use brindle_ui::{Breadcrumb, BreadcrumbItem};
use brindle_ui::suggestion::{Suggestion, Suggestions};
use brindle_ui::table::{self, TableBody, TableCaption, TableCell, TableFooter, TableHead, TableHeader, TableRow};
use brindle_ui::{
    Code, CodeBlock, ColumnAlign, HeadingLevel, Inline, InlineLink, ListItem, ListKind, Piece as TablePiece, Response, RichBlock,
    RunStyle, Table, Task,
};
use std::sync::Arc;
use gpui::{
    App, Bounds, ClickEvent, Context, DismissEvent, Div, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable, Hsla,
    MouseDownEvent, Pixels, Point, ScrollHandle, SharedString, Subscription, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, rems, rgb, size,
};

/// Bounds the gallery records as components paint, by name, for the checks
/// (and the popovers' triggers).
type Records = Rc<RefCell<HashMap<String, Bounds<Pixels>>>>;

/// Click counts by control name.
type Counts = Rc<RefCell<HashMap<String, usize>>>;

/// The phases a [`ScopeProbe`] runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Layout,
    Prepaint,
    Paint,
}

/// What the theme scope section's probes read in the last frame, by probe
/// name: the active set's background in each phase, in order.
type ScopeReadings = Rc<RefCell<HashMap<&'static str, Vec<(Phase, Hsla)>>>>;

/// The theme scope section's panel: a few components, a ringed card (its
/// ring the owner's when given) and a probe. A component, so it reads the
/// active set when it renders, inside a scope round it.
#[derive(IntoElement)]
struct ScopePanel {
    name: &'static str,
    ring: Option<Hsla>,
    readings: ScopeReadings,
    /// The gallery's context menu, opened by a secondary press on the
    /// panel in the set the panel is drawn in.
    menu: Entity<ContextMenu>,
}

impl RenderOnce for ScopePanel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { name, ring, readings, menu } = self;
        let t = cx.ui_theme();
        let scope = cx.scoped_theme();
        let id = |part: &str| SharedString::from(format!("scope-{name}-{part}"));
        div()
            .id(id("panel"))
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(t.background)
            .text_color(t.foreground)
            .on_context_menu(move |event, window, cx| {
                menu.update(cx, |menu, cx| {
                    menu.set_tokens(scope);
                    menu.open_on_press(event, context_entries(), window, cx);
                });
            })
            .child(div().text_size(px(12.)).text_color(t.muted_foreground).child("Right-click for a menu in this set"))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(Button::new(id("default"), "Default").tooltip_for("A tooltip in this set", None))
                    .child(Button::new(id("outline"), "Outline").variant(ButtonVariant::Outline)),
            )
            .child(
                Card::new(id("card"))
                    .w(px(CARD_DEMO_WIDTH))
                    .h(px(64.))
                    .ring(true)
                    .colors(CardColors { ring, ..CardColors::default() })
                    .header(
                        CardHeader::new(id("card-header"))
                            .title("Card, ring on")
                            .badge(Badge::new("badge", t.muted_foreground).tooltip("The badge's tooltip")),
                    )
                    .child(div().px_2().py_1().text_size(px(12.)).child("bg-card")),
            )
            .child(ScopeProbe { name, readings })
    }
}

/// An empty element that records the active token set's background in each
/// of its phases (a layout starts the probe's record over).
struct ScopeProbe {
    name: &'static str,
    readings: ScopeReadings,
}

impl ScopeProbe {
    fn record(&self, phase: Phase, cx: &App) {
        let bg = cx.ui_theme().background;
        let mut readings = self.readings.borrow_mut();
        let record = readings.entry(self.name).or_default();
        if phase == Phase::Layout {
            record.clear();
        }
        record.push((phase, bg));
    }
}

impl gpui::Element for ScopeProbe {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, ()) {
        self.record(Phase::Layout, cx);
        (window.request_layout(gpui::Style::default(), None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        cx: &mut App,
    ) {
        self.record(Phase::Prepaint, cx);
    }

    fn paint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        cx: &mut App,
    ) {
        self.record(Phase::Paint, cx);
    }
}

/// What the command hosts (dialog and popover) confirmed, in order.
type Confirmed = Rc<RefCell<Vec<String>>>;

/// The icon-only button sizes, with their side in rems.
const ICON_SIZES: [ButtonSize; 3] = [ButtonSize::Icon, ButtonSize::IconSm, ButtonSize::IconXs];

/// The layout section's widths: a conversation's row, and a narrow column
/// (a split zone's prompt input, a code block's label without room).
const LAYOUT_ROW: f32 = 360.;
const LAYOUT_NARROW: f32 = 240.;

/// The narrow prompt input's reason, an agent zone's while it connects.
const LAYOUT_REASON: &str = "connecting to the terminal server";

/// An 8×8 PNG, a red and green gradient on blue: the image attachment's
/// picture in the prompt input's row.
const GALLERY_PNG: [u8; 166] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 8, 0, 0, 0, 8, 8, 2, 0, 0, 0, 75, 109, 41,
    220, 0, 0, 0, 109, 73, 68, 65, 84, 120, 218, 21, 206, 81, 17, 0, 81, 8, 66, 81, 163, 24, 133, 40, 68, 49, 202, 141,
    66, 20, 162, 236, 91, 63, 57, 12, 227, 204, 176, 131, 6, 15, 55, 48, 100, 232, 48, 179, 236, 162, 197, 203, 45, 44,
    89, 186, 15, 196, 10, 9, 139, 19, 136, 136, 234, 129, 89, 35, 99, 115, 6, 19, 83, 63, 56, 246, 208, 225, 227, 14,
    142, 28, 189, 7, 255, 236, 27, 120, 213, 23, 254, 23, 232, 123, 98, 194, 6, 5, 135, 203, 31, 39, 52, 15, 202, 22,
    21, 151, 235, 95, 78, 105, 249, 0, 222, 168, 96, 1, 180, 155, 180, 109, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96,
    130,
];

/// The window's size: fixed, so the edge cases know where the edges are.
const WINDOW_SIZE: gpui::Size<Pixels> = size(px(1000.), px(700.));

fn main() {
    let check = std::env::args().skip(1).any(|arg| arg == "--check");
    if check {
        check::install_guards();
    }
    // A title of its own per check run, which is how the checks find the
    // window to post messages to.
    let title: SharedString =
        if check { format!("brindle-ui gallery --check {}", std::process::id()).into() } else { "brindle-ui gallery".into() };
    gpui_platform::application().run(move |cx: &mut App| {
        brindle_ui::init(cx);
        cx.bind_keys(brindle_ui::default_bindings());
        UiTheme::set(Tokens::neutral_light(), cx);
        let bounds = Bounds::centered(None, WINDOW_SIZE, cx);
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions { title: Some(title.clone()), ..Default::default() }),
                window_min_size: Some(WINDOW_SIZE),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| Gallery::new(window, cx)),
        );
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                // Not inside the close: the platform's window state is still
                // borrowed there (as in Brindle's main).
                cx.spawn(async |cx| cx.update(|cx| cx.quit())).detach();
            }
        })
        .detach();
        cx.activate(true);
        // Windows open asynchronously: the rest waits for this one.
        cx.spawn(async move |cx| {
            let window = opening.await.expect("the gallery window opens");
            if check {
                check::run(window, title, cx.clone()).await;
                return;
            }
            // The loader and the shimmer move at 10 steps a second, as in
            // Brindle; the checks keep them still.
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
                let stepped = window.update(cx, |gallery, _, cx| {
                    gallery.motion_step = gallery.motion_step.wrapping_add(1);
                    cx.notify();
                });
                if stepped.is_err() {
                    break;
                }
            }
        })
        .detach();
    });
}

/// The command list the gallery shows, inline and in its hosts. Items are
/// numbered across the groups: New Tab 0, Close Tab 1, Split Right 2, Split
/// Down 3, Attach 4 (disabled), Reload Config 5. A separator sits between
/// each two groups, as shadcn's demo puts `<CommandSeparator />` there.
fn command_groups() -> Vec<CommandGroup> {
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
fn code_family(installed: &[String]) -> String {
    ["DejaVu Sans Mono", "Liberation Mono", "Noto Sans Mono", "Ubuntu Mono", "Cascadia Mono", "Consolas"]
        .into_iter()
        .find_map(|want| installed.iter().find(|have| have.eq_ignore_ascii_case(want)))
        .or_else(|| installed.iter().find(|name| name.to_lowercase().contains("mono")))
        .cloned()
        .unwrap_or_else(|| "monospace".into())
}

/// The shells the gallery's select offers: `zsh` is disabled.
fn shells() -> Vec<SelectOption> {
    vec!["bash".into(), "fish".into(), "foot".into(), SelectOption::new("zsh").disabled(true), "nu".into()]
}

/// The combobox's options: font families, monospace ones first under their
/// own heading, as the settings dialog lists them.
fn families() -> Vec<CommandGroup> {
    vec![
        CommandGroup::unnamed(["Default"]),
        CommandGroup::new("Monospace", ["Cascadia Mono", "Consolas", "DejaVu Sans Mono", "JetBrains Mono"]),
        CommandGroup::new("Other", ["Arial", "Cantarell", "DejaVu Sans", "Inter", "Segoe UI", "Ubuntu"]),
    ]
}

/// The context menu's entries: a tab's menu, as Brindle's (Move Tab Left
/// disabled, for the first tab). Enabled items are 0, 2 and 4.
fn context_entries() -> Vec<MenuEntry> {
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
fn dropdown_entries() -> Vec<MenuEntry> {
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
fn long_entries() -> Vec<MenuEntry> {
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
    disabled: bool,
    /// The surface and text colours it is drawn in, active or not, as a
    /// terminal's background and foreground.
    colors: Option<(u32, u32)>,
    /// A leading icon, as a remote tab's marker.
    icon: bool,
    /// A status dot in this colour, and a bell dot.
    status: Option<u32>,
    bell: bool,
    /// A progress bar along its bottom edge: the share filled and its colour.
    bar: Option<(f32, u32)>,
    /// A warning-icon badge after its label: the user it names in its
    /// tooltip, and its colour.
    badge: Option<(&'static str, u32)>,
}

impl DemoTab {
    fn new(id: usize, label: impl Into<SharedString>) -> Self {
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
fn initial_tabs() -> HashMap<&'static str, TabsDemo> {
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
fn demo_tab_width() -> TabWidth {
    TabWidth::new(rems(5.), rems(15.))
}

/// A 6px dot, as a tab's leading status and bell dots.
/// The demo cards' size.
const CARD_DEMO_WIDTH: f32 = 240.;
const CARD_DEMO_HEIGHT: f32 = 120.;

/// The headerless card's content: a square background, painted to its
/// box's corners.
const CARD_SQUARE: u32 = 0xd946ef;

/// What the owner-coloured cards sit on.
const OWNER_CARD_SURROUND: u32 = 0x16161e;

/// A terminal's colours, as an app gives them to a card: tokyo-night's
/// background and foreground, a muted mix and the 12% border mix, on a
/// darker surround.
fn owner_card_colors() -> CardColors {
    CardColors {
        surface: Some(rgb(0x1a1b26).into()),
        text: Some(rgb(0xc0caf5).into()),
        muted: Some(rgb(0x737aa2).into()),
        border: Some(rgb(0x2e303f).into()),
        surround: Some(rgb(OWNER_CARD_SURROUND).into()),
        ring: None,
    }
}

fn dot(color: Hsla) -> Div {
    div().flex_none().size(px(6.)).rounded_full().bg(color)
}

/// The label of the entry of `entries` keyed `key`, for the menu log.
fn entry_label(entries: &[MenuEntry], key: &ItemKey) -> String {
    entries
        .iter()
        .find(|entry| entry.key() == Some(key))
        .and_then(MenuEntry::label)
        .map_or_else(|| format!("#{}", key.as_str()), str::to_string)
}

/// A `div` around `element` that records the element's painted bounds under
/// `name`, in window coordinates.
fn recorded(element: impl IntoElement, name: &str, records: &Records) -> Div {
    let (name, records) = (name.to_string(), records.clone());
    div().child(element).on_children_prepainted(move |bounds, _, _| {
        if let Some(first) = bounds.first() {
            records.borrow_mut().insert(name.clone(), *first);
        }
    })
}

/// A small sidebar for the sidebar section: a header, one labelled group of
/// two items (the first active) and a footer, in the variant, on the side
/// and collapsible mode given, as open as `open` says.
fn sidebar_sample(
    name: &'static str,
    side: SidebarSide,
    variant: SidebarVariant,
    collapsible: SidebarCollapsible,
    open: bool,
) -> SidebarProvider {
    SidebarProvider::new(name, SidebarState { open, open_mobile: false })
        .child(
            Sidebar::new()
                .side(side)
                .variant(variant)
                .collapsible(collapsible)
                .child(SidebarHeader::new().child(div().px_2().font_weight(gpui::FontWeight::MEDIUM).child("Acme")))
                .child(
                    SidebarContent::new().child(
                        SidebarGroup::new().child(SidebarGroupLabel::new("Workspace")).child(
                            SidebarGroupContent::new().child(
                                SidebarMenu::new(name)
                                    .item(SidebarMenuItem::new("one").button(
                                        SidebarMenuButton::new("one-button", "Sessions").icon(Icon::Terminal).active(true),
                                    ))
                                    .item(SidebarMenuItem::new("two").button(
                                        SidebarMenuButton::new("two-button", "Tabs").icon(Icon::FileText),
                                    )),
                            ),
                        ),
                    ),
                )
                .child(SidebarFooter::new().child(div().px_2().text_size(px(12.)).child("Footer")))
                .child(SidebarRail::new()),
        )
        .child(SidebarInset::new().child(SidebarInsetContent::new().child(div().child("Page"))))
}

/// A section heading.
fn heading(text: &'static str, cx: &App) -> Div {
    div().text_size(px(12.)).font_weight(gpui::FontWeight::MEDIUM).text_color(cx.ui_theme().muted_foreground).child(text)
}

/// A label beside a control.
fn label(text: impl Into<SharedString>, cx: &App) -> Div {
    div().w(px(96.)).flex_none().text_color(cx.ui_theme().muted_foreground).child(text.into())
}

// ---- the gallery ---------------------------------------------------------------

/// The window's root view: every component, and the slots of its overlays.
/// Its root is a focus scope over every enabled control ([`FocusStops`]),
/// so Tab and shift-Tab move through them as on a web page.
pub struct Gallery {
    focus: FocusHandle,
    /// The family code is drawn in: [`code_family`] of the installed ones.
    code_font: SharedString,
    dark: bool,
    handles: HashMap<String, FocusHandle>,
    clicks: Counts,
    records: Records,
    /// What the theme scope section's probes read, for `theme-scope-phases`.
    scope_readings: ScopeReadings,
    checked: bool,
    switched: bool,
    /// The Airplane Mode switch beside its `Label`.
    airplane: bool,
    /// Each toggle's pressed state, by name (unpressed when missing).
    pressed: HashMap<String, bool>,
    name: Entity<TextInput>,
    email: Entity<TextInput>,
    shell: Entity<Select>,
    /// Every `SelectEvent::Changed` from `shell`, in order.
    shell_changes: Vec<usize>,
    editor: Entity<Select>,
    off: Entity<Select>,
    family: Entity<Combobox>,
    /// Every `ComboboxEvent::Changed` from `family`, in order.
    family_changes: Vec<usize>,
    command: Entity<Command>,
    /// What the inline command list reported, in order.
    command_log: Vec<String>,
    dialog: Overlay<DemoDialog>,
    /// A dialog whose slot ignores presses on the backdrop.
    sticky_dialog: Overlay<DemoDialog>,
    command_dialog: Overlay<CommandHost>,
    confirmed: Confirmed,
    context_menu: Entity<ContextMenu>,
    dropdown: Entity<DropdownMenu>,
    long_dropdown: Entity<DropdownMenu>,
    /// What the menus chose, in order, as `menu:label`.
    menu_log: Vec<String>,
    /// The tab lists' tabs and active indices, by list name.
    tabs: HashMap<&'static str, TabsDemo>,
    /// What the tab lists asked for, in order: `list:activate:N:pointer`,
    /// `list:close:N`, `list:move:A->B`, `list:menu:N`.
    tab_log: Vec<String>,
    /// Each corner popover's panel bounds while it is open.
    corners: [Rc<Cell<Option<Bounds<Pixels>>>>; 4],
    /// The AI elements: a conversation and its items, a prompt input, a
    /// reasoning block and a permission.
    conversation: Entity<MessageScroller>,
    conversation_items: Rc<RefCell<Vec<DemoItem>>>,
    prompt: Entity<PromptInput>,
    /// A prompt input whose footer is a warning note alone.
    full_prompt: Entity<PromptInput>,
    /// The layout section's two narrow disabled prompt inputs: the reason
    /// `LAYOUT_REASON`, and a one-letter reason to measure it against.
    narrow_prompts: [Entity<PromptInput>; 2],
    /// What the prompt input asked, in order: `submit:TEXT`, `stop`,
    /// `remove`, `resend`.
    prompt_log: Vec<String>,
    thought_open: bool,
    /// The interactive sidebar's state, which its trigger and rail change.
    sidebar: SidebarState,
    /// The sidebar's collapsible group and its collapsible sub-menu show,
    /// and the collapsible on its own.
    sidebar_group_open: bool,
    sidebar_sub_open: bool,
    collapsible_open: bool,
    /// The login questionnaire's chosen method.
    login_choice: Option<SharedString>,
    /// The edit tool row's content shows.
    tool_open: bool,
    /// The plan's items show, and whether it was dismissed.
    plan_open: bool,
    plan_dismissed: bool,
    permission: ConfirmationState,
    /// The permission's actions pressed, by label, in order.
    permission_log: Vec<String>,
    /// The loader's and the shimmer's step: moved 10 times a second by a
    /// gallery-local timer (as Brindle's motion clock does), never under
    /// `--check`, so the checks draw a still frame.
    motion_step: u32,
    /// The demo response's blocks, built once.
    response: Vec<Arc<RichBlock>>,
    /// What the responses and the code block told the gallery, in order:
    /// `link:TARGET:ctrl|plain` and `copy:TEXT`.
    response_log: Vec<String>,
    /// The demo response's selection within one text (OpenSpec change
    /// `agents-chat-selection`): the text, the anchor and head offsets, and
    /// whether a drag holds it.
    response_selection: Option<(usize, usize, usize)>,
    response_dragging: bool,
    /// The demo response's texts as last drawn, for the drag's hit tests.
    response_frame: brindle_ui::SelectionFrame<usize>,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

/// One item of the demo conversation.
#[derive(Clone)]
enum DemoItem {
    Message(MessageFrom, BubblePart, SharedString),
    Tool(Icon, &'static str, TraceStatus),
}

fn demo_conversation() -> Vec<DemoItem> {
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

fn render_demo_item(item: &DemoItem, ix: usize) -> gpui::AnyElement {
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
fn render_demo_top_row(cx: &App) -> gpui::AnyElement {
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
type Piece<'a> = (&'a str, RunStyle, Option<(&'a str, bool)>);

/// A text from pieces.
fn rich(pieces: &[Piece]) -> Inline {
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
fn table_pieces() -> Vec<(&'static str, Arc<RichBlock>)> {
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

fn demo_response() -> Vec<Arc<RichBlock>> {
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

impl Gallery {
    /// The names of the focusable controls the gallery owns handles for.
    fn handle_names() -> Vec<String> {
        let mut names: Vec<String> = ButtonVariant::ALL
            .iter()
            .flat_map(|variant| ButtonSize::ALL.iter().map(move |size| Self::button_name(*variant, *size)))
            .collect();
        names.extend(
            [
                "disabled", "icon-label", "behind", "open-dialog", "open-stubborn", "open-sticky", "open-command-dialog",
                "command-popover", "corner-0", "corner-1", "corner-2", "corner-3", "checkbox", "checkbox-off", "switch",
                "switch-off", "airplane", "theme", "toggle", "toggle-off", "dropdown-trigger", "long-dropdown-trigger", "tabs-default",
                "tabs-plain", "tabs-strip", "confirm-allow", "confirm-reject", "login-group", "login-submit",
                "alert-retry", "alert-new", "suggestion", "sidebar-group-action", "sidebar-item-a", "sidebar-item-a-action",
                "sidebar-item-b", "sidebar-item-sub", "sidebar-sub-a", "sidebar-sub-b", "sidebar-group-label",
                "sidebar-project", "sidebar-trigger", "collapsible-trigger",
            ]
            .map(String::from),
        );
        names
    }

    fn button_name(variant: ButtonVariant, size: ButtonSize) -> String {
        format!("button:{variant:?}:{size:?}")
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let code_font: SharedString = code_family(&cx.text_system().all_font_names()).into();
        let handles: HashMap<String, FocusHandle> =
            Self::handle_names().into_iter().map(|name| (name, cx.focus_handle())).collect();
        let context_menu = cx.new(|_| ContextMenu::new());
        // Triggers with a focus handle, for the keys, and no `on_click`:
        // the dropdown takes the press and the keys itself.
        let trigger = |id: &'static str, text: &'static str, handle: FocusHandle| {
            move |trigger: &DropdownTrigger, _: &mut Window, _: &mut App| {
                Button::new(id, text).dropdown(trigger).variant(ButtonVariant::Outline).icon(Icon::ChevronDown).focus(&handle)
            }
        };
        let dropdown = cx.new(|_| {
            DropdownMenu::new(trigger("dropdown-trigger", "Profiles", handles["dropdown-trigger"].clone()), dropdown_entries())
        });
        let long_dropdown = cx.new(|_| {
            DropdownMenu::new(
                trigger("long-dropdown-trigger", "Forty profiles", handles["long-dropdown-trigger"].clone()),
                long_entries(),
            )
        });
        let name = cx.new(|cx| TextInput::new("", cx).with_placeholder("Name").with_name("Name"));
        let email = cx.new(|cx| TextInput::new("not an address", cx).with_placeholder("Email").with_name("Email"));
        let shell = cx.new(|cx| Select::new(shells(), Some(0), cx).with_name("Shell"));
        let editor = cx.new(|cx| {
            Select::new(["vim", "emacs", "nano"], None, cx).with_placeholder("Pick an editor…").with_name("Editor")
        });
        let off = cx.new(|cx| Select::new(["unavailable"], Some(0), cx).with_name("Unavailable"));
        off.update(cx, |select, cx| select.set_disabled(true, window, cx));
        let family = cx.new(|cx| {
            Combobox::new(families(), Some(0), cx)
                .with_name("Font")
                .with_search_placeholder("Search fonts…")
                .with_empty_message("No font found.")
        });
        // Its items take a menu (G24): the tab menu's entries, logged as
        // the context menu's.
        let command = cx.new(|cx| {
            let mut command = Command::new(command_groups(), cx).with_name("Commands", cx);
            command.set_item_menus(true);
            command
        });
        let conversation_items = Rc::new(RefCell::new(demo_conversation()));
        let conversation = {
            let count = conversation_items.borrow().len();
            let items = conversation_items.clone();
            cx.new(|cx| {
                let mut scroller =
                    MessageScroller::new(count, move |ix, _, _| render_demo_item(&items.borrow()[ix], ix), cx)
                        .with_top_row(|_, cx| render_demo_top_row(cx));
                scroller.show_top_row(true, cx);
                scroller
            })
        };
        let prompt = cx.new(|cx| {
            let mut prompt = PromptInput::new(cx);
            prompt.set_placeholder("Ask anything…", cx);
            // An agent's options under the input, as an agent zone shows
            // them (OpenSpec change `agents-commands`).
            // Each a Model Selector button, its name muted before its value
            // (`agents-ui-reference-gaps`); a select opens a dropdown of
            // its grouped choices, the current one checked, and an on/off
            // one a menu of `On` and `Off`.
            let choice = |label: &str, current: bool| brindle_ui::MenuEntry::Item(brindle_ui::MenuItem::new(label.to_string()).checked(current));
            let item = |key: &str, label: &str, value: &str, choices: Vec<brindle_ui::MenuEntry>| brindle_ui::FooterItem::Select {
                key: key.to_string().into(),
                label: label.to_string().into(),
                value: value.to_string().into(),
                choices,
                pending: false,
                tone: brindle_ui::FooterTone::Default,
            };
            // A full access mode reads its value in the destructive colour
            // (G22); the model menu marks the recommended choice (G21).
            let mode = brindle_ui::FooterItem::Select {
                key: "mode".into(),
                label: "Mode".into(),
                value: "Full access".into(),
                choices: vec![choice("Ask", false), choice("Full access", true)],
                pending: false,
                tone: brindle_ui::FooterTone::Destructive,
            };
            let model = item(
                "model",
                "Model",
                "Opus",
                vec![
                    brindle_ui::MenuEntry::Label("Claude".into()),
                    choice("Opus", true),
                    brindle_ui::MenuEntry::Item(brindle_ui::MenuItem::new("Sonnet").checked(false).mark("Recommended")),
                    brindle_ui::MenuEntry::Label("Other".into()),
                    choice("Default", false),
                ],
            );
            let ultracode = brindle_ui::FooterItem::OnOff { key: "ultra".into(), label: "Ultracode".into(), on: true, pending: false };
            prompt.set_footer(vec![mode, model, item("effort", "Effort", "Medium", Vec::new()), ultracode], cx);
            // The next prompt's attachments (OpenSpec change
            // `agents-prompt-context`): a command's output and a file, and
            // an image with its picture (`agents-prompt-images`).
            let attached = |key: &str, icon, name: &str, detail: Option<&str>| brindle_ui::AttachmentItem {
                key: key.to_string().into(),
                icon,
                name: name.to_string().into(),
                detail: detail.map(|detail| detail.to_string().into()),
                picture: None,
            };
            let picture = std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, GALLERY_PNG.to_vec()));
            prompt.set_attachments(
                vec![
                    attached("0", brindle_ui::Icon::Terminal, "cargo test --workspace --locked", Some("12 KiB")),
                    attached("1", brindle_ui::Icon::FileText, "main.rs", None),
                    brindle_ui::AttachmentItem {
                        picture: Some(picture),
                        ..attached("2", brindle_ui::Icon::Image, "pasted image", Some("PNG · 166 B"))
                    },
                ],
                cx,
            );
            // How full the agent's context is, as a Context before the
            // submit (OpenSpec change `agents-ui-ai-elements`, decision 9),
            // its card holding the cost and the account's nearest limit
            // (G10); and the add button's menu.
            prompt.set_context(
                Some(ContextValues {
                    trigger: "7% context".into(),
                    warning: true,
                    counts: Some("29.8k / 400k".into()),
                    share: Some(0.07),
                    cost: Some("$0.20".into()),
                    limits: vec![ContextLimit { name: "Week".into(), label: "81% · resets 2d".into(), share: 0.81, warning: true }],
                }),
                cx,
            );
            prompt.set_add_items(vec![MenuItem::new("Attach File…"), MenuItem::new("Paste Image")], cx);
            prompt
        });
        // A prompt input whose Context is all its tools: a context nearly
        // full, with no options.
        let full_prompt = cx.new(|cx| {
            let mut prompt = PromptInput::new(cx);
            prompt.set_placeholder("Ask anything…", cx);
            prompt.set_context(
                Some(ContextValues {
                    trigger: "85% context".into(),
                    warning: true,
                    counts: Some("340k / 400k".into()),
                    share: Some(0.85),
                    cost: None,
                    limits: Vec::new(),
                }),
                cx,
            );
            prompt
        });
        // A narrow disabled prompt input with a reason (the layout section),
        // and one beside it with a one-letter reason to measure against.
        let mut reason_prompt = |reason: &'static str| {
            cx.new(move |cx| {
                let mut prompt = PromptInput::new(cx);
                prompt.set_status(PromptStatus::Disabled, cx);
                prompt.set_reason(Some(reason.into()), cx);
                prompt
            })
        };
        let narrow_prompts = [reason_prompt(LAYOUT_REASON), reason_prompt("x")];
        // Focus starts on the gallery itself, inside its focus scope, so the
        // first Tab reaches the first control.
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let subscriptions = vec![
            // The changes are logged by the option's index now, which the
            // checks compare.
            cx.subscribe(&shell, |this, shell, event: &SelectEvent, cx| {
                let SelectEvent::Changed(key) = event;
                if let Some(ix) = brindle_ui::option_keyed(shell.read(cx).options(), key) {
                    this.shell_changes.push(ix);
                }
                cx.notify();
            }),
            cx.subscribe(&family, |this, family, event: &ComboboxEvent, cx| {
                let ComboboxEvent::Changed(key) = event;
                if let Some(ix) = brindle_ui::item_keyed(family.read(cx).groups(), key) {
                    this.family_changes.push(ix);
                }
                cx.notify();
            }),
            cx.subscribe_in(&command, window, |this, command, event: &CommandEvent, window, cx| {
                let label = |ix: usize| command.read(cx).item(ix).map(|item| item.label.to_string()).unwrap_or_default();
                let entry = match event {
                    CommandEvent::Confirmed(ix) => format!("confirmed:{}", label(*ix)),
                    CommandEvent::Cancelled => "cancelled".to_string(),
                    CommandEvent::ItemMenu { item, via } => {
                        let (at, item_label) = (via.at(), label(*item));
                        let press = match via {
                            ItemMenuVia::Press(event) => Some(event.clone()),
                            ItemMenuVia::Key(_) => None,
                        };
                        this.context_menu.update(cx, |menu, cx| match &press {
                            Some(event) => menu.open_on_press(event, context_entries(), window, cx),
                            None => menu.open(at, context_entries(), window, cx),
                        });
                        format!("menu:{item_label}")
                    }
                };
                this.command_log.push(entry);
                cx.notify();
            }),
            cx.subscribe(&context_menu, |this, _, event: &MenuEvent, cx| {
                let MenuEvent::Selected(key) = event;
                this.menu_log.push(format!("context:{}", entry_label(&context_entries(), key)));
                cx.notify();
            }),
            cx.subscribe(&dropdown, |this, dropdown, event: &MenuEvent, cx| {
                let MenuEvent::Selected(key) = event;
                let label = entry_label(dropdown.read(cx).entries(), key);
                this.menu_log.push(format!("dropdown:{label}"));
                cx.notify();
            }),
            cx.subscribe(&long_dropdown, |this, dropdown, event: &MenuEvent, cx| {
                let MenuEvent::Selected(key) = event;
                let label = entry_label(dropdown.read(cx).entries(), key);
                this.menu_log.push(format!("long:{label}"));
                cx.notify();
            }),
            // The demo's owner: a submitted text joins the conversation and
            // leaves the draft, as an app would once the prompt is taken.
            cx.subscribe(&prompt, |this, prompt, event: &PromptInputEvent, cx| {
                let entry = match event {
                    PromptInputEvent::Submit(text) => {
                        let count = {
                            let mut items = this.conversation_items.borrow_mut();
                            items.push(DemoItem::Message(MessageFrom::User, BubblePart::Whole, text.clone().into()));
                            items.len()
                        };
                        this.conversation.update(cx, |scroller, cx| scroller.splice(count - 1..count - 1, 1, cx));
                        prompt.update(cx, |prompt, cx| prompt.set_text("", cx));
                        format!("submit:{text}")
                    }
                    PromptInputEvent::Stop => "stop".to_string(),
                    PromptInputEvent::RemoveQueued => "remove".to_string(),
                    PromptInputEvent::ResendQueued => "resend".to_string(),
                    PromptInputEvent::Action(_) => "action".to_string(),
                    PromptInputEvent::FooterChoice { item, choice } => format!("footer-choice:{item}={choice}"),
                    PromptInputEvent::SuggestionKey(key) => format!("suggestion-key:{key:?}"),
                    PromptInputEvent::SuggestionPressed(key) => format!("suggestion:{key}"),
                    PromptInputEvent::Footer(key) => format!("footer:{key}"),
                    PromptInputEvent::RemoveAttachment(key) => format!("remove-attachment:{key}"),
                    PromptInputEvent::Add(key) => format!("add:{key}"),
                    // The demo has no selection of its own to clear.
                    PromptInputEvent::Selected => return,
                };
                this.prompt_log.push(entry);
                cx.notify();
            }),
        ];
        Self {
            focus,
            code_font,
            dark: false,
            handles,
            clicks: Counts::default(),
            records: Records::default(),
            scope_readings: ScopeReadings::default(),
            checked: false,
            switched: true,
            airplane: false,
            pressed: HashMap::new(),
            name,
            email,
            shell,
            shell_changes: Vec::new(),
            editor,
            off,
            family,
            family_changes: Vec::new(),
            command,
            command_log: Vec::new(),
            dialog: Overlay::modal(),
            sticky_dialog: Overlay::modal().ignore_outside_press(),
            command_dialog: Overlay::modal(),
            confirmed: Confirmed::default(),
            context_menu,
            dropdown,
            long_dropdown,
            menu_log: Vec::new(),
            tabs: initial_tabs(),
            tab_log: Vec::new(),
            corners: Default::default(),
            conversation,
            conversation_items,
            prompt,
            full_prompt,
            narrow_prompts,
            prompt_log: Vec::new(),
            thought_open: false,
            sidebar: SidebarState::default(),
            sidebar_group_open: false,
            sidebar_sub_open: false,
            collapsible_open: false,
            login_choice: None,
            tool_open: false,
            plan_open: false,
            plan_dismissed: false,
            permission: ConfirmationState::Requested,
            permission_log: Vec::new(),
            motion_step: 0,
            response: demo_response(),
            response_log: Vec::new(),
            response_selection: None,
            response_dragging: false,
            response_frame: brindle_ui::SelectionFrame::new(),
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    /// Whether the demo prompt input is idle (ready, with no queue row), as
    /// an agent zone shows its suggestion and a failure's actions only
    /// while no turn runs.
    fn prompt_idle(&self, cx: &App) -> bool {
        let prompt = self.prompt.read(cx);
        prompt.status() == PromptStatus::Ready && prompt.queued().is_none()
    }

    /// The focus handle of the control called `name`.
    pub fn handle(&self, name: &str) -> FocusHandle {
        self.handles.get(name).unwrap_or_else(|| panic!("no control named {name:?}")).clone()
    }

    pub fn clicks(&self, name: &str) -> usize {
        self.clicks.borrow().get(name).copied().unwrap_or(0)
    }

    pub fn recorded(&self, name: &str) -> Option<Bounds<Pixels>> {
        self.records.borrow().get(name).copied()
    }

    /// A click handler that counts clicks on `name`.
    fn count(&self, name: &str) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let (name, clicks) = (name.to_string(), self.clicks.clone());
        move |_, _, _| *clicks.borrow_mut().entry(name.clone()).or_default() += 1
    }

    /// A toggle handler that counts the requests made of `name`.
    fn count_toggle(&self, name: &str) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let (name, clicks) = (name.to_string(), self.clicks.clone());
        move |_, _, _| *clicks.borrow_mut().entry(name.clone()).or_default() += 1
    }

    pub fn set_dark(&mut self, dark: bool, cx: &mut Context<Self>) {
        self.dark = dark;
        UiTheme::set(if dark { Tokens::neutral_dark() } else { Tokens::neutral_light() }, cx);
        cx.notify();
    }

    /// Opens the demo dialog: the plain one, or the one that refuses to be
    /// dismissed until its changes are discarded.
    pub fn open_dialog(&mut self, stubborn: bool, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| DemoDialog::new(stubborn, cx));
        self.dialog.open(view, |this| &mut this.dialog, window, cx);
    }

    /// Opens the plain demo dialog in the slot that ignores backdrop presses.
    pub fn open_sticky_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| DemoDialog::new(false, cx));
        self.sticky_dialog.open(view, |this| &mut this.sticky_dialog, window, cx);
    }

    pub fn open_command_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let confirmed = self.confirmed.clone();
        let view = cx.new(|cx| CommandHost::new(Chrome::Dialog, confirmed, cx));
        self.command_dialog.open(view, |this| &mut this.command_dialog, window, cx);
    }

    /// Closes what the gallery owns a slot for (the checks' reset).
    pub fn close_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog.close(window, cx);
        self.sticky_dialog.close(window, cx);
        self.command_dialog.close(window, cx);
        self.shell.update(cx, |select, cx| select.close(window, cx));
        self.editor.update(cx, |select, cx| select.close(window, cx));
        self.family.update(cx, |combobox, cx| combobox.close(window, cx));
        self.context_menu.update(cx, |menu, cx| menu.close(window, cx));
        self.dropdown.update(cx, |menu, cx| menu.close(window, cx));
        self.long_dropdown.update(cx, |menu, cx| menu.close(window, cx));
        cx.notify();
    }

    /// Opens the context menu with its corner at `at`, as a key or code
    /// would (no pointer gesture).
    pub fn open_context_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_context_menu_in(at, None, window, cx);
    }

    /// [`Gallery::open_context_menu`] with the menu drawn in `tokens`
    /// (`None`: the window's set).
    pub fn open_context_menu_in(
        &mut self,
        at: Point<Pixels>,
        tokens: Option<Tokens>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu.update(cx, |menu, cx| {
            menu.set_tokens(tokens);
            menu.open(at, context_entries(), window, cx);
        });
    }

    /// The context menu, both dropdowns and what they chose.
    fn menus_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let target = div()
            .id("context-target")
            .flex()
            .items_center()
            .justify_center()
            .w(px(240.))
            .h(px(64.))
            .rounded(t.radius_md())
            .border_1()
            .border_dashed()
            .border_color(t.border)
            .text_color(t.muted_foreground)
            .child("Right-click here")
            .on_context_menu(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.context_menu.update(cx, |menu, cx| {
                    menu.set_tokens(None);
                    menu.open_on_press(event, context_entries(), window, cx)
                });
            }));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("ContextMenu and DropdownMenu", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(recorded(target, "context-target", &self.records))
                    .child(recorded(self.dropdown.clone(), "dropdown", &self.records))
                    .child(recorded(self.long_dropdown.clone(), "long-dropdown", &self.records)),
            )
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(div().text_size(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).child("brindle-ui gallery"))
            .child(
                div().flex().items_center().gap_2().child(label("Dark", cx)).child(recorded(
                    Switch::new("theme", "Dark", self.dark)
                        .focus(&self.handle("theme"))
                        .on_click(cx.listener(|this, dark: &bool, _, cx| this.set_dark(*dark, cx))),
                    "theme",
                    &self.records,
                )),
            )
    }

    fn overlays_section(&mut self, cx: &mut Context<Self>) -> Div {
        let confirmed = self.confirmed.clone();
        let trigger_handle = self.handle("command-popover");
        let count = self.count("command-popover");
        let command_popover = Popover::new(
            "command-popover",
            move |trigger| {
                let toggle = trigger.on_click();
                Button::new("command-popover-trigger", "Command popover")
                    .variant(ButtonVariant::Outline)
                    .focus(&trigger_handle)
                    .on_click(move |event, window, cx| {
                        count(event, window, cx);
                        toggle(event, window, cx);
                    })
            },
            move |_, cx| cx.new(|cx| CommandHost::new(Chrome::Popover, confirmed.clone(), cx)),
        );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Overlays", cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(recorded(
                        Button::new("open-dialog", "Open dialog")
                            .focus(&self.handle("open-dialog"))
                            .on_click(cx.listener(|this, _, window, cx| this.open_dialog(false, window, cx))),
                        "open-dialog",
                        &self.records,
                    ))
                    .child(
                        Button::new("open-stubborn", "Open stubborn dialog")
                            .variant(ButtonVariant::Secondary)
                            .focus(&self.handle("open-stubborn"))
                            .on_click(cx.listener(|this, _, window, cx| this.open_dialog(true, window, cx))),
                    )
                    .child(
                        Button::new("open-sticky", "Open sticky dialog")
                            .variant(ButtonVariant::Secondary)
                            .focus(&self.handle("open-sticky"))
                            .on_click(cx.listener(|this, _, window, cx| this.open_sticky_dialog(window, cx))),
                    )
                    .child(
                        Button::new("open-command-dialog", "Command dialog")
                            .variant(ButtonVariant::Secondary)
                            .focus(&self.handle("open-command-dialog"))
                            .on_click(cx.listener(|this, _, window, cx| this.open_command_dialog(window, cx))),
                    )
                    .child(recorded(command_popover, "command-popover", &self.records))
                    .child(recorded(
                        Button::new("behind", "Behind the dialog")
                            .variant(ButtonVariant::Ghost)
                            .focus(&self.handle("behind"))
                            .on_click(self.count("behind")),
                        "behind",
                        &self.records,
                    )),
            )
    }

    fn selects_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Select", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().w(px(220.)).child(recorded(self.shell.clone(), "shell", &self.records)))
                    .child(div().w(px(220.)).child(self.editor.clone()))
                    .child(div().w(px(160.)).child(self.off.clone())),
            )
    }

    fn combobox_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Combobox", cx))
            .child(div().w(px(260.)).child(recorded(self.family.clone(), "family", &self.records)))
    }

    fn command_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        div().flex().flex_col().gap_3().child(heading("Command (inline)", cx)).child(recorded(
            div()
                .w(px(420.))
                .rounded(t.radius_md())
                .border_1()
                .border_color(t.border)
                .shadow_sm()
                .child(self.command.clone()),
            "command",
            &self.records,
        ))
    }

    fn buttons_section(&self, cx: &mut Context<Self>) -> Div {
        let mut section = div().flex().flex_col().gap_3().child(heading("Button", cx));
        for variant in ButtonVariant::ALL {
            let mut row = div().flex().items_center().gap_3().child(label(format!("{variant:?}"), cx));
            for size in ButtonSize::ALL {
                let name = Self::button_name(variant, size);
                let id: SharedString = name.clone().into();
                let button = match size {
                    ButtonSize::Icon | ButtonSize::IconSm | ButtonSize::IconXs => Button::icon_only(id, Icon::Check, "Confirm"),
                    _ => Button::new(id, format!("{size:?}")),
                };
                row = row.child(button.variant(variant).size(size).focus(&self.handle(&name)).on_click(self.count(&name)));
            }
            section = section.child(row);
        }
        section.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(label("States", cx))
                .child(recorded(
                    Button::new("disabled", "Disabled")
                        .disabled(true)
                        .focus(&self.handle("disabled"))
                        .on_click(self.count("disabled")),
                    "disabled",
                    &self.records,
                ))
                .child(
                    Button::new("icon-label", "Save")
                        .icon(Icon::Check)
                        .variant(ButtonVariant::Outline)
                        .focus(&self.handle("icon-label"))
                        .on_click(self.count("icon-label")),
                )
                .child(Button::icon_only("icon-x", Icon::X, "Close").variant(ButtonVariant::Ghost))
                .child(Button::new("link", "Learn more").variant(ButtonVariant::Link)),
        )
    }

    /// The icon sizes, every icon, `Separator` and `Kbd`.
    fn chrome_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let row = |name: &'static str| div().flex().items_center().gap_3().child(label(name, cx));
        let mut sizes = row("Icon sizes");
        for size in ICON_SIZES {
            let name = format!("size:{size:?}");
            sizes = sizes
                .child(recorded(
                    Button::icon_only(SharedString::from(name.clone()), Icon::Plus, "Add")
                        .variant(ButtonVariant::Outline)
                        .size(size),
                    &name,
                    &self.records,
                ))
                .child(
                    Button::icon_only(SharedString::from(format!("size-ghost:{size:?}")), Icon::ArrowDown, "Scroll down")
                        .variant(ButtonVariant::Ghost)
                        .size(size),
                );
        }
        let mut icons = row("Icons");
        for icon in Icon::ALL {
            icons = icons.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(icon.size(gpui::rems(1.5)))
                    .child(div().text_size(px(10.)).text_color(t.muted_foreground).child(format!("{icon:?}"))),
            );
        }
        let separators = row("Separator")
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .w(px(160.))
                    .child("Above")
                    .child(Separator::horizontal())
                    .child("Below"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(20.))
                    .child("Docs")
                    .child(Separator::vertical())
                    .child("Source")
                    .child(Separator::vertical())
                    .child("Releases"),
            );
        let keys = row("Kbd")
            .child(Kbd::new("enter"))
            .child(Kbd::new("ctrl-shift-t"))
            .child(Kbd::new("ctrl-k ctrl-c"))
            .child(Kbd::new("alt-1"))
            .child(Kbd::new("ctrl--"));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Icon buttons, icons, Separator and Kbd", cx))
            .child(sizes)
            .child(icons)
            .child(separators)
            .child(keys)
    }

    fn inputs_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Input", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(label("Name", cx))
                    .child(div().w(px(260.)).child(recorded(Input::new(&self.name), "name-input", &self.records))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(label("Invalid", cx))
                    .child(div().w(px(260.)).child(Input::new(&self.email).invalid(true))),
            )
            // shadcn's Field parts: a set under its legend, a required
            // field's label, description, input and error, and a checkbox's
            // field in a row.
            .child(
                div().w(px(320.)).child(
                    brindle_ui::FieldSet::new("demo-field-set")
                        .name("Account")
                        .child(brindle_ui::FieldLegend::new("Account"))
                        .child(
                            brindle_ui::Field::new()
                                .child(brindle_ui::FieldLabel::new("Email").required(true))
                                .child(brindle_ui::FieldDescription::new("Where the receipts go"))
                                .child(Input::new(&self.email).invalid(true))
                                .child(brindle_ui::FieldError::new("must be an email address")),
                        )
                        .child(
                            brindle_ui::Field::new()
                                .orientation(brindle_ui::FieldOrientation::Horizontal)
                                .child(brindle_ui::Checkbox::new("demo-field-check", "Send receipts", true))
                                .child(brindle_ui::FieldLabel::new("Send receipts")),
                        ),
                ),
            )
    }

    fn toggles_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Checkbox and Switch", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(label("Checkbox", cx))
                    .child(recorded(
                        Checkbox::new("checkbox", "Checkbox", self.checked)
                            .focus(&self.handle("checkbox"))
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.checked = *checked;
                                cx.notify();
                            })),
                        "checkbox",
                        &self.records,
                    ))
                    .child(recorded(
                        Checkbox::new("checkbox-off", "Disabled checkbox", true)
                            .disabled(true)
                            .focus(&self.handle("checkbox-off"))
                            .on_click(self.count_toggle("checkbox-off")),
                        "checkbox-off",
                        &self.records,
                    ))
                    .child(Checkbox::new("checkbox-off-unchecked", "Disabled unchecked checkbox", false).disabled(true)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(label("Switch", cx))
                    .child(
                        Switch::new("switch", "Switch", self.switched)
                            .focus(&self.handle("switch"))
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.switched = *on;
                                cx.notify();
                            })),
                    )
                    .child(Switch::new("switch-off", "Disabled switch", true).disabled(true).focus(&self.handle("switch-off")))
                    .child(Switch::new("switch-off-unchecked", "Disabled unchecked switch", false).disabled(true)),
            )
            .child(
                // shadcn's Label demo beside a Switch: `flex items-center
                // gap-2`, the label's click running the switch's.
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(label("Switch label", cx))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Switch::new("airplane", "Airplane Mode", self.airplane)
                                    .focus(&self.handle("airplane"))
                                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                                        this.airplane = *on;
                                        cx.notify();
                                    })),
                            )
                            .child(recorded(
                                Label::new("airplane-label", "Airplane Mode").on_click(cx.listener(|this, _, window, cx| {
                                    window.focus(&this.handle("airplane"), cx);
                                    this.airplane = !this.airplane;
                                    cx.notify();
                                })),
                                "airplane-label",
                                &self.records,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(Switch::new("airplane-off", "Disabled Airplane Mode", true).disabled(true))
                            .child(Label::new("airplane-off-label", "Disabled").disabled(true).on_click(|_, _, _| {})),
                    ),
            )
    }

    /// Whether the toggle called `name` is pressed.
    pub fn is_pressed(&self, name: &str) -> bool {
        self.pressed.get(name).copied().unwrap_or(false)
    }

    /// A toggle handler that stores the state asked for under `name` and
    /// counts the request.
    fn press_toggle(&self, name: &str, cx: &mut Context<Self>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let (name, clicks) = (name.to_string(), self.clicks.clone());
        cx.listener(move |this, pressed: &bool, _, cx| {
            *clicks.borrow_mut().entry(name.clone()).or_default() += 1;
            this.pressed.insert(name.clone(), *pressed);
            cx.notify();
        })
    }

    /// Every toggle variant and size, the states, and buttons and a plain
    /// element with tooltips (shown after a 500 ms hover), plus the
    /// tooltip's look drawn in place.
    fn toggle_tooltip_section(&self, cx: &mut Context<Self>) -> Div {
        let mut section = div().flex().flex_col().gap_3().child(heading("Toggle and Tooltip", cx));
        for variant in ToggleVariant::ALL {
            let mut row = div().flex().items_center().gap_3().child(label(format!("{variant:?}"), cx));
            for size in ToggleSize::ALL {
                // No focus handles here: a press flips them and moves focus
                // nowhere.
                let name = format!("toggle:{variant:?}:{size:?}");
                row = row
                    .child(recorded(
                        Toggle::new(SharedString::from(name.clone()), format!("{size:?}"))
                            .variant(variant)
                            .size(size)
                            .pressed(self.is_pressed(&name))
                            .on_click(self.press_toggle(&name, cx)),
                        &name,
                        &self.records,
                    ))
                    .child({
                        let name = format!("toggle-icon:{variant:?}:{size:?}");
                        Toggle::icon_only(SharedString::from(name.clone()), Icon::Check, "Done")
                            .variant(variant)
                            .size(size)
                            .pressed(self.is_pressed(&name))
                            .on_click(self.press_toggle(&name, cx))
                    });
            }
            section = section.child(row);
        }
        let states = div()
            .flex()
            .items_center()
            .gap_3()
            .child(label("States", cx))
            .child(recorded(
                Toggle::new("toggle", "Aa")
                    .size(ToggleSize::Sm)
                    .pressed(self.is_pressed("toggle"))
                    .focus(&self.handle("toggle"))
                    .on_click(self.press_toggle("toggle", cx))
                    .tooltip_for("Match case", Some("alt-c".into())),
                "toggle",
                &self.records,
            ))
            .child(recorded(
                Toggle::new("toggle-off", "Off")
                    .disabled(true)
                    .focus(&self.handle("toggle-off"))
                    .on_click(self.count_toggle("toggle-off"))
                    .tooltip_for("Never shown", None),
                "toggle-off",
                &self.records,
            ))
            .child(Toggle::new("toggle-off-pressed", "On").pressed(true).disabled(true))
            .child(Toggle::new("toggle-icon-label", "Bold").icon(Icon::Check).variant(ToggleVariant::Outline));
        let tooltips = div()
            .flex()
            .items_center()
            .gap_3()
            .child(label("Tooltips", cx))
            .child(recorded(
                // As a tab strip's new-tab button: a legible stroke.
                Button::icon_only("tip-new", Icon::Plus, "New tab")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::IconSm)
                    .icon_min_stroke(brindle_ui::LEGIBLE_ICON_STROKE)
                    .on_click(self.count("tip-new"))
                    .tooltip_for("New tab", Some("ctrl-shift-t".into())),
                "tip-new",
                &self.records,
            ))
            .child(recorded(
                // The text is worked out when the tooltip shows.
                Button::icon_only("tip-find", Icon::Search, "Find")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::IconSm)
                    .tooltip_with(|_, _| Tooltip::new("Find").shortcut("ctrl-shift-f")),
                "tip-find",
                &self.records,
            ))
            .child(Button::new("tip-save", "Save").variant(ButtonVariant::Outline).tooltip_for("Save the profile", None))
            .child(recorded(
                Button::new("tip-disabled", "Disabled")
                    .variant(ButtonVariant::Outline)
                    .disabled(true)
                    .tooltip_for("Never shown", None),
                "tip-disabled",
                &self.records,
            ))
            .child(
                div()
                    .id("tip-text")
                    .text_color(cx.ui_theme().muted_foreground)
                    .child("Hover me (a plain element)")
                    .tooltip_for("Any stateful element", None),
            );
        let look = div()
            .flex()
            .items_center()
            .gap_3()
            .child(label("Tooltip look", cx))
            .child(Tooltip::new("New tab").shortcut("ctrl-shift-t"))
            .child(Tooltip::new("Close tab"))
            .child(Tooltip::new("Split").shortcut("ctrl-k ctrl-v"));
        section.child(states).child(tooltips).child(look)
    }

    /// The tab list called `name`, as it is now.
    pub fn tabs_demo(&self, name: &str) -> &TabsDemo {
        self.tabs.get(name).unwrap_or_else(|| panic!("no tab list named {name:?}"))
    }

    /// Makes the trigger at `ix` of `name` the active one, as the checks'
    /// preconditions do.
    pub fn set_tab_active(&mut self, name: &str, ix: usize, cx: &mut Context<Self>) {
        if let Some(demo) = self.tabs.get_mut(name) {
            demo.active = ix;
        }
        cx.notify();
    }

    /// Puts every tab list back as it started (the checks' reset).
    pub fn reset_tabs(&mut self, cx: &mut Context<Self>) {
        self.tabs = initial_tabs();
        cx.notify();
    }

    fn activate_tab(&mut self, name: &str, request: &TabActivate, cx: &mut Context<Self>) {
        let by = match request.by {
            Modality::Pointer => "pointer",
            Modality::Keyboard => "keyboard",
        };
        self.tab_log.push(format!("{name}:activate:{}:{by}", request.index));
        self.set_tab_active(name, request.index, cx);
    }

    /// Closes the tab at `ix`; the active tab stays, or its right-hand
    /// neighbour takes over (the left one at the end).
    fn close_tab(&mut self, name: &str, ix: usize, cx: &mut Context<Self>) {
        self.tab_log.push(format!("{name}:close:{ix}"));
        if let Some(demo) = self.tabs.get_mut(name)
            && ix < demo.tabs.len()
        {
            demo.tabs.remove(ix);
            if ix < demo.active || demo.active >= demo.tabs.len() {
                demo.active = demo.active.saturating_sub(1);
            }
        }
        cx.notify();
    }

    /// Moves the tab at `from` to `to`'s place; the active tab stays active.
    fn move_tab(&mut self, name: &str, request: &TabMove, cx: &mut Context<Self>) {
        let to = request.to;
        // The dragged tab is named by its trigger's id; the log keeps its
        // index now.
        let from = self.tabs.get(name).and_then(|demo| {
            demo.tabs.iter().position(|tab| ElementId::from(("tab", tab.id)) == request.from)
        });
        let Some(from) = from else {
            self.tab_log.push(format!("{name}:move:?->{to}"));
            cx.notify();
            return;
        };
        self.tab_log.push(format!("{name}:move:{from}->{to}"));
        if let Some(demo) = self.tabs.get_mut(name) {
            let active = demo.tabs.get(demo.active).map(|tab| tab.id);
            let tab = demo.tabs.remove(from);
            demo.tabs.insert(to.min(demo.tabs.len()), tab);
            demo.active = demo.tabs.iter().position(|tab| Some(tab.id) == active).unwrap_or(0);
        }
        cx.notify();
    }

    /// The tab list called `name`. The strip and crowded lists' tabs close
    /// (with a tooltip on the button), move, show their title as a tooltip
    /// and keep between 5 and 15rem. Each trigger's bounds are recorded as
    /// `tab:NAME:IX`.
    fn tab_list(&self, name: &'static str, cx: &mut Context<Self>) -> TabList {
        let demo = self.tabs_demo(name);
        let closable = matches!(name, "strip" | "crowded" | "long");
        let primary = cx.ui_theme().primary;
        let triggers: Vec<TabTrigger> = demo
            .tabs
            .iter()
            .map(|tab| {
                let mut trigger = TabTrigger::new(("tab", tab.id), tab.label.clone()).disabled(tab.disabled);
                if closable {
                    trigger = trigger
                        .closable(true)
                        .tooltip_for(tab.label.clone(), None)
                        .close_tooltip(|_, _| Tooltip::new("Close tab").shortcut("ctrl-shift-w"));
                }
                if let Some((surface, text)) = tab.colors {
                    trigger = trigger.surface(rgb(surface)).text_color(rgb(text));
                }
                if tab.icon {
                    trigger = trigger.leading(Icon::AppWindow.size(rems(0.875)));
                }
                // The dots lead the label, as on a window's tab strip.
                if let Some(status) = tab.status {
                    trigger = trigger.leading(dot(rgb(status).into()));
                }
                if tab.bell {
                    trigger = trigger.leading(dot(primary));
                }
                if let Some((fraction, color)) = tab.bar {
                    trigger = trigger.edge_bar(EdgeBar::new(fraction, rgb(color)));
                }
                if let Some((user, color)) = tab.badge {
                    let badge = Badge::icon(Icon::TriangleAlert, rgb(color)).tooltip(format!("Running as {user}"));
                    trigger = trigger.badge(badge);
                }
                trigger
            })
            .collect();
        let (records, prefix) = (self.records.clone(), format!("tab:{name}:"));
        let list = TabList::new(SharedString::from(format!("tabs-{name}")))
            .active(demo.active)
            .children(triggers)
            .on_activate(cx.listener(move |this, request: &TabActivate, _, cx| this.activate_tab(name, request, cx)))
            .on_trigger_bounds(move |bounds, _, _| {
                let mut records = records.borrow_mut();
                records.retain(|key, _| !key.starts_with(&prefix));
                for (ix, bounds) in bounds.iter().enumerate() {
                    records.insert(format!("{prefix}{ix}"), *bounds);
                }
            });
        if !closable {
            return list;
        }
        list.trigger_width(demo_tab_width())
            .on_close(cx.listener(move |this, ix: &usize, _, cx| this.close_tab(name, *ix, cx)))
            .on_move(cx.listener(move |this, request: &TabMove, _, cx| this.move_tab(name, request, cx)))
            .on_context_menu(cx.listener(move |this, request: &TabContextMenu, window, cx| {
                this.tab_menu(name, request, window, cx)
            }))
    }

    /// A secondary press on a tab of `name`: the tab menu opens at the
    /// pointer, in the shared context menu (the gallery's demo menu is a tab
    /// menu already). The tab isn't activated, as a strip may choose to.
    fn tab_menu(&mut self, name: &str, request: &TabContextMenu, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_log.push(format!("{name}:menu:{}", request.index));
        self.context_menu.update(cx, |menu, cx| {
            menu.set_tokens(None);
            match &request.via {
                TabMenuVia::Press(event) => menu.open_on_press(event, context_entries(), window, cx),
                TabMenuVia::Assistive(face) => menu.open(face.bottom_left(), context_entries(), window, cx),
            }
        });
        cx.notify();
    }

    /// The tab lists, all shadcn's pill: one with a disabled trigger, a
    /// plain one, the strip above content in the active tab's colours, and
    /// a crowded one whose triggers shrink to their minimum.
    fn tabs_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let demo = self.tabs_demo("strip");
        let current = demo.tabs.get(demo.active);
        let (surface, text): (Hsla, Hsla) = current
            .and_then(|tab| tab.colors)
            .map_or((t.background, t.foreground), |(surface, text)| (rgb(surface).into(), rgb(text).into()));
        let content = current.map_or_else(|| "No tabs left".to_string(), |tab| format!("The content of {}", tab.label));
        let pill = self.tab_list("default", cx).focus(&self.handle("tabs-default"));
        let plain = self.tab_list("plain", cx).focus(&self.handle("tabs-plain"));
        let strip = self.tab_list("strip", cx).focus(&self.handle("tabs-strip"));
        let crowded = self.tab_list("crowded", cx);
        let long = self.tab_list("long", cx);
        let row = |name: &'static str| div().flex().items_center().gap_3().child(label(name, cx));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Tabs", cx))
            .child(row("Default").child(recorded(pill, "tabs:default", &self.records)))
            .child(row("Plain").child(recorded(plain, "tabs:plain", &self.records)))
            .child(
                div().flex().items_start().gap_3().child(label("Strip", cx)).child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .rounded(t.radius_md())
                        .border_1()
                        .border_color(t.border)
                        .overflow_hidden()
                        .child(strip)
                        .child(div().h(px(56.)).px_3().py_2().bg(surface).text_color(text).child(content)),
                ),
            )
            .child(
                row("Crowded").child(
                    div()
                        .w(px(320.))
                        .rounded(t.radius_md())
                        .border_1()
                        .border_color(t.border)
                        .overflow_hidden()
                        .child(crowded),
                ),
            )
            .child(row("Long").child(recorded(long, "tabs:long", &self.records)))
    }

    /// Cards: the default look with a header; the owner's colours (a
    /// terminal's) on a surround of their own; a headerless card whose
    /// content paints a square background to its corners; and the same
    /// card without and with the ring.
    fn cards_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let records = &self.records;
        let owner = owner_card_colors();
        let actions = |card: &'static str, muted: Hsla, header: CardHeader| {
            [("split-right", Icon::Columns2, "Split right"), ("split-down", Icon::Rows2, "Split down"), ("close", Icon::X, "Close zone")].into_iter().fold(
                header,
                |header, (name, icon, label)| {
                    let id = SharedString::from(format!("card-{card}-{name}"));
                    header.action(
                        Button::icon_only(id, icon, label).variant(ButtonVariant::Ghost).size(ButtonSize::IconXs).text_color(muted),
                    )
                },
            )
        };
        let sized = |card: Card| card.w(px(CARD_DEMO_WIDTH)).h(px(CARD_DEMO_HEIGHT));
        let header_record = |name: &'static str| {
            let records = records.clone();
            move |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| {
                records.borrow_mut().insert(name.to_string(), bounds);
            }
        };
        let body = |text: &'static str| div().size_full().px_2().py_1().text_size(px(12.)).child(text);

        let default = sized(Card::new("card-default"))
            .header(actions(
                "default",
                t.muted_foreground,
                CardHeader::new("card-default-header").leading(dot(rgb(0x22c55e).into())).title("A long card title cut by an ellipsis"),
            ))
            .on_header_bounds(header_record("card:default:header"))
            .child(body("The default tokens"));
        let owned = sized(Card::new("card-owner"))
            .colors(owner)
            .header(actions(
                "owner",
                owner.muted.unwrap_or(t.muted_foreground),
                CardHeader::new("card-owner-header")
                    .leading(dot(rgb(0xe0af68).into()))
                    .title("nvim")
                    .badge(Badge::new("web", owner.muted.unwrap_or(t.muted_foreground))),
            ))
            .on_header_bounds(header_record("card:owner:header"))
            .child(body("~ $ ls").text_color(owner.text.unwrap_or(t.foreground)));
        let inactive = sized(Card::new("card-owner-inactive"))
            .colors(owner)
            .header(actions(
                "owner-inactive",
                owner.muted.unwrap_or(t.muted_foreground),
                CardHeader::new("card-owner-inactive-header").title("bash (muted title)").title_muted(true),
            ))
            .child(body("~ $").text_color(owner.text.unwrap_or(t.foreground)));
        let square = sized(Card::new("card-plain")).child(
            recorded(div().size_full().bg(rgb(CARD_SQUARE)), "card:plain:content", records).size_full(),
        );
        let described = Card::new("card-described").w(px(CARD_DEMO_WIDTH)).header(
            CardHeader::new("card-described-header")
                .title("A titled card")
                .description(brindle_ui::CardDescription::new("Its description, under the title, wraps.")),
        );
        let ring_off = sized(Card::new("card-ring-off")).child(body("Ring off"));
        let ring_on = sized(Card::new("card-ring-on")).ring(true).child(body("Ring on"));
        let row = |name: &'static str| div().flex().items_start().gap_4().child(label(name, cx));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Card", cx))
            .child(row("Default").child(recorded(default, "card:default", records)))
            .child(
                row("Owner colours").child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .p(px(6.))
                        .bg(rgb(OWNER_CARD_SURROUND))
                        .child(recorded(owned, "card:owner", records))
                        .child(recorded(inactive, "card:owner-inactive", records)),
                ),
            )
            .child(row("No header").child(recorded(square, "card:plain", records)))
            .child(row("Description").child(described))
            .child(
                row("Ring")
                    .child(recorded(ring_off, "card:ring-off", records))
                    .child(recorded(ring_on, "card:ring-on", records)),
            )
    }

    /// A theme scope: the same panel drawn in the window's set and inside a
    /// `ThemeScope` of the other neutral set (dark on a light window, light
    /// on a dark one), each with a probe of the active set's three phases.
    /// The scoped card keeps the window's ring, as an agent zone's does.
    fn theme_scope_section(&self, cx: &mut Context<Self>) -> Div {
        let window = cx.ui_theme();
        let scoped = if self.dark { Tokens::neutral_light() } else { Tokens::neutral_dark() };
        let readings = &self.scope_readings;
        let panel = |name: &'static str, ring: Option<Hsla>| ScopePanel {
            name,
            ring,
            readings: readings.clone(),
            menu: self.context_menu.clone(),
        };
        let row = |name: &'static str| div().flex().items_start().gap_4().child(label(name, cx));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Theme scope", cx))
            .child(row("Window's set").child(panel("unscoped", None)))
            .child(row("Scoped").child(ThemeScope::new(scoped, panel("scoped", Some(brindle_ui::focus_ring(&window))))))
            .child(row("After the scope").child(ScopeProbe { name: "after", readings: readings.clone() }))
    }

    /// The AI elements: a conversation over a prompt input, and beside it a
    /// reasoning block, tool rows, a permission and two alerts.
    fn ai_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let gallery = cx.weak_entity();
        let toggled = gallery.clone();
        // A pending request is a risk (Brindle's permission rows): the
        // destructive tone while requested, the default tone once answered.
        let permission = Confirmation::new("demo-permission", "Run `cargo test --workspace`?", self.permission.clone())
            .tone(ConfirmationTone::Destructive)
            .action(
                ConfirmationAction::new("Allow once")
                    .key("allow-once")
                    .variant(ButtonVariant::Destructive)
                    .focus(&self.handle("confirm-allow")),
            )
            .action(ConfirmationAction::new("Reject").key("reject").focus(&self.handle("confirm-reject")))
            .on_action(move |key, _, cx| {
                let (label, state): (SharedString, fn(SharedString) -> ConfirmationState) = match key.as_str() {
                    "allow-once" => ("Allow once".into(), |label| ConfirmationState::Accepted { label }),
                    _ => ("Reject".into(), |label| ConfirmationState::Rejected { label }),
                };
                gallery
                    .update(cx, |gallery, cx| {
                        gallery.permission_log.push(label.to_string());
                        gallery.permission = state(label);
                        cx.notify();
                    })
                    .ok();
            });
        // A login questionnaire, as an agent zone's (G1): a radio group of
        // the methods, a disabled one with its reason, then `Log in`, a
        // press logged as `login:KEY`.
        let row = |key: &str, label: &str, description: Option<&str>, disabled: bool| RadioItem {
            key: key.to_string().into(),
            label: label.to_string().into(),
            description: description.map(|text| text.to_string().into()),
            disabled,
        };
        let chooser = cx.weak_entity();
        let group = RadioGroup::new(
            "demo-login-group",
            "Login method",
            &self.handle("login-group"),
            vec![
                row("google", "Log in with Google", None, false),
                row("key", "API Key", Some("Use an API key"), false),
                row("terminal", "Log in from the terminal", Some("the login can't be run through `cmd /c`"), true),
            ],
        )
        .chosen(self.login_choice.clone())
        .on_choose(move |key, _, cx| {
            let key = key.clone();
            chooser
                .update(cx, |gallery, cx| {
                    gallery.login_choice = Some(key);
                    cx.notify();
                })
                .ok();
        });
        let logged = cx.weak_entity();
        let chosen = self.login_choice.clone();
        let submit = Button::new("demo-login-submit", "Log in")
            .size(ButtonSize::Sm)
            .disabled(chosen.is_none())
            .focus(&self.handle("login-submit"))
            .on_click(move |_, _, cx| {
                let Some(key) = chosen.clone() else { return };
                logged
                    .update(cx, |gallery, cx| {
                        gallery.permission_log.push(format!("login:{key}"));
                        cx.notify();
                    })
                    .ok();
            });
        let login = Confirmation::new("demo-login", "Log in to continue", ConfirmationState::Requested)
            .child(group)
            .child(div().flex().child(submit));
        let thought = Reasoning::new("demo-thought", self.thought_open)
            .when(!self.thought_open, |thought| {
                thought.running(self.motion_step % SPINNER_STEPS, (self.motion_step % 40) as f32)
            })
            .on_toggle(move |open, _, cx| {
                toggled
                    .update(cx, |gallery, cx| {
                        gallery.thought_open = open;
                        cx.notify();
                    })
                    .ok();
            })
            .child("The workflow names fxc.exe; the SDK path moved with 10.0.26100.0.");
        // A tool row that opens its diff in a sheet over the box below it.
        let (opened, closed) = (cx.weak_entity(), cx.weak_entity());
        let set_open = |gallery: gpui::WeakEntity<Self>, open: bool, cx: &mut App| {
            gallery
                .update(cx, |gallery, cx| {
                    gallery.tool_open = open;
                    cx.notify();
                })
                .ok();
        };
        let edit = Tool::new(TraceIcon::Icon(Icon::Pencil), "Edit build-windows.yml", TraceStatus::Plain)
            .id("demo-tool-edit")
            .summary("+1 \u{2212}1")
            .opens_sheet(move |_, cx| set_open(opened.clone(), true, cx));
        let row = |variant, number, text: &str, hunk_start| CodeLine { variant, number: Some(number), text: text.to_string().into(), hunk_start };
        let diff = Diff::new(
            "demo-diff",
            [
                row(CodeLineVariant::Default, 12, "      - name: Build", false),
                row(CodeLineVariant::Removed, 13, "        run: cargo build", false),
                row(CodeLineVariant::Added, 13, "        run: cargo build --release --locked", false),
                row(CodeLineVariant::Added, 40, "        GPUI_FXC_PATH: ${{ steps.sdk.outputs.fxc }}", true),
            ],
        )
        .header("Modified", ".github/workflows/build-windows.yml", None);
        let tool_open = self.tool_open;
        let edit = div().flex().flex_col().gap_1().child(edit).when(tool_open, |d| {
            d.child(
                div().relative().h(px(240.)).overflow_hidden().child(
                    Sheet::new("demo-tool-sheet", "Edit build-windows.yml")
                        .description("+1 \u{2212}1")
                        .on_close({
                            let closed = closed.clone();
                            move |_, cx| set_open(closed.clone(), false, cx)
                        })
                        .child(diff)
                        // The reference's footer, as a background task's
                        // sheet holds its Stop.
                        .footer(
                            SheetFooter::new().child(
                                Button::new("demo-sheet-stop", "Stop")
                                    .variant(ButtonVariant::Outline)
                                    .size(ButtonSize::Sm)
                                    .on_click(move |_, _, cx| set_open(closed.clone(), false, cx)),
                            ),
                        ),
                ),
            )
        });
        // An agent's plan: one line until pressed, its dismiss mark at the
        // end.
        let (plan_flip, plan_gone) = (cx.weak_entity(), cx.weak_entity());
        let steps = [
            (PlanStatus::Completed, false, "Read build-windows.yml"),
            (PlanStatus::Completed, false, "Find where the SDK moved"),
            (PlanStatus::InProgress, true, "Point GPUI_FXC_PATH at fxc.exe"),
            (PlanStatus::Pending, false, "Run the Windows build"),
            (PlanStatus::Cancelled, false, "Pin the SDK version"),
        ];
        let plan = (!self.plan_dismissed).then(|| {
            Plan::new("demo-plan", self.plan_open)
                .progress("2 of 5 done")
                .title("Plan: Point GPUI_FXC_PATH at fxc.exe")
                .on_toggle(move |open, _, cx| {
                    plan_flip
                        .update(cx, |gallery, cx| {
                            gallery.plan_open = open;
                            cx.notify();
                        })
                        .ok();
                })
                .on_dismiss(move |_, cx| {
                    plan_gone
                        .update(cx, |gallery, cx| {
                            gallery.plan_dismissed = true;
                            cx.notify();
                        })
                        .ok();
                })
                .children(steps.map(|(status, high, text)| PlanItem::new(status).high(high).child(text)))
        });
        // An answered destructive request draws as a plain one.
        let answered = Confirmation::new(
            "demo-permission-answered",
            "Write `.github/workflows/build-windows.yml`?",
            ConfirmationState::Accepted { label: "Allow once".into() },
        )
        .tone(ConfirmationTone::Destructive);
        // A working agent's spinner and its working row, at the motion step.
        let working = "Read .github/workflows/build-windows.yml";
        let sweep = (self.motion_step % 20) as f32 / 19.;
        let position = -3. + sweep * (working.chars().count() as f32 + 6.);
        let motion = div()
            .flex()
            .items_center()
            .gap_2()
            .child(recorded(
                Spinner::new().step(self.motion_step % SPINNER_STEPS).color(t.primary),
                "loader",
                &self.records,
            ))
            .child(recorded(div().flex_1().min_w_0().child(Shimmer::new(working).position(position)), "shimmer", &self.records));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("AI elements", cx))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_6()
                    .child(
                        div()
                            .w(px(480.))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                div()
                                    .h(px(260.))
                                    .flex()
                                    .flex_col()
                                    .rounded(t.radius_lg())
                                    .border_1()
                                    .border_color(t.border)
                                    .overflow_hidden()
                                    .child(self.conversation.clone()),
                            )
                            .children({
                                // AI Elements' Suggestion above the prompt
                                // input, a press logged as `suggest:KEY`;
                                // as in the agent zone, shown only while the
                                // prompt input is idle.
                                let gallery = cx.weak_entity();
                                self.prompt_idle(cx).then(|| Suggestions::new("demo-suggestions")
                                    .suggestion(
                                        Suggestion::new("Run the tests and fix what fails")
                                            .key("tests")
                                            .focus(&self.handle("suggestion")),
                                    )
                                    .on_suggest(move |key, _, cx| {
                                        let key = key.as_str().to_string();
                                        gallery
                                            .update(cx, |gallery, cx| {
                                                gallery.prompt_log.push(format!("suggest:{key}"));
                                                cx.notify();
                                            })
                                            .ok();
                                    }))
                            })
                            .child(recorded(self.prompt.clone(), "prompt-input", &self.records))
                            .child(self.full_prompt.clone()),
                    )
                    .child(
                        div()
                            .w(px(380.))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(thought)
                            // Chains of thought (`agents-tool-steps`):
                            // running and open, done and open, and closed
                            // with a failed step.
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        ChainOfThought::new("demo-steps-running", "Working\u{2026}", true)
                                            .running(self.motion_step % SPINNER_STEPS, (self.motion_step % 40) as f32),
                                    )
                                    .child(StepInset::new(true, false).child(Tool::new(
                                        TraceIcon::Icon(Icon::FileText),
                                        "Read build-windows.yml",
                                        TraceStatus::Plain,
                                    )))
                                    .child(StepInset::new(false, true).child(Tool::new(
                                        TraceIcon::Icon(Icon::Search),
                                        "Search for fxc.exe",
                                        TraceStatus::Running,
                                    ))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(ChainOfThought::new("demo-steps-done", "Took 3 steps", true).description("+16 \u{2212}4"))
                                    .child(StepInset::new(true, false).child(Tool::new(
                                        TraceIcon::Icon(Icon::FileText),
                                        "Read build-windows.yml",
                                        TraceStatus::Plain,
                                    )))
                                    .child(StepInset::new(false, false).child(
                                        Tool::new(TraceIcon::Icon(Icon::Pencil), "Edit build-windows.yml", TraceStatus::Plain)
                                            .summary("+16 \u{2212}4"),
                                    ))
                                    .child(StepInset::new(false, true).child(Tool::new(
                                        TraceIcon::Icon(Icon::Terminal),
                                        "cargo build",
                                        TraceStatus::Plain,
                                    ))),
                            )
                            .child(ChainOfThought::new("demo-steps-closed", "Took 2 steps, 1 failed", false).failed(true))
                            .children(plan)
                            .child(Tool::new(TraceIcon::Icon(Icon::Search), "Search for fxc.exe", TraceStatus::Pending))
                            .child(Tool::new(TraceIcon::Icon(Icon::Globe), "Fetch the Windows SDK release notes", TraceStatus::Running))
                            .child(
                                Tool::new(TraceIcon::Icon(Icon::Pencil), "Edit .github/workflows/build-windows.yml", TraceStatus::Error)
                                    .summary("exit 1"),
                            )
                            .child(edit)
                            .child(motion)
                            // Markers (the working row, the history's
                            // separator, notices) and an untitled alert.
                            .child(Marker::new(working).shimmer(position))
                            .child(
                                Marker::new("Earlier messages")
                                    .variant(MarkerVariant::Separator)
                                    .spinner(self.motion_step % SPINNER_STEPS),
                            )
                            .child(Marker::new("The agent restarted.").icon(Icon::Info))
                            .child(
                                Marker::new("The agent's output was lost.").icon(Icon::CircleAlert).destructive(true),
                            )
                            .child(
                                Alert::untitled("demo-alert-note")
                                    .icon(Icon::Info)
                                    .description("Reconnecting to the terminal server…"),
                            )
                            // Breadcrumbs: an agent zone's directory alone, a
                            // link back and the current page, and a deep
                            // trail with an ellipsis.
                            // Straight in a flex column, as a zone's dock
                            // places one: each trail's bounds by its place.
                            .child({
                                let records = self.records.clone();
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_3()
                                    .child(Breadcrumb::new("trail-alone", [BreadcrumbItem::page("~/src/api")]))
                                    .child(Breadcrumb::new("trail-link", [
                                        BreadcrumbItem::link("~/src/api", |_, _| {}),
                                        BreadcrumbItem::page("code-reviewer"),
                                    ]))
                                    .child(Breadcrumb::new("trail-deep", [
                                        BreadcrumbItem::link("~/src/api", |_, _| {}),
                                        BreadcrumbItem::Ellipsis,
                                        BreadcrumbItem::link("code-reviewer", |_, _| {}),
                                        BreadcrumbItem::page("security-review"),
                                    ]))
                                    // A conversation that waits, its item
                                    // badged (G26).
                                    .child(
                                        Breadcrumb::new("trail-waiting", [
                                            BreadcrumbItem::link("~/src/api", |_, _| {}),
                                            BreadcrumbItem::page("code-reviewer"),
                                        ])
                                        .badge(0, Badge::destructive("waiting")),
                                    )
                                    .on_children_prepainted(move |bounds, _, _| {
                                        let mut records = records.borrow_mut();
                                        let names = ["breadcrumb:alone", "breadcrumb:link", "breadcrumb:deep", "breadcrumb:waiting"];
                                        for (name, bounds) in names.into_iter().zip(bounds) {
                                            records.insert(name.to_string(), bounds);
                                        }
                                    })
                            })
                            .child(
                                Item::new()
                                    .variant(ItemVariant::Muted)
                                    .size(ItemSize::Xs)
                                    .title("next")
                                    .description("queued"),
                            )
                            // Progress bars at 0, a third and past full
                            // (clamped), an empty state, and a Context
                            // whose card is drawn open.
                            .child(div().flex().flex_col().gap_2().children(
                                [0., 0.33, 1.5].into_iter().enumerate().map(|(ix, share)| {
                                    Progress::new(("progress", ix), "Progress", share)
                                }),
                            ))
                            // Attachments done, uploading and failed, and
                            // a small one; a sheet over its own box, as an
                            // agent zone's attachment sheet covers its zone.
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(Attachment::new("att-done", Icon::FileText, "notes.md").description("2 KiB"))
                                    .child(
                                        Attachment::new("att-up", Icon::Image, "shot.png")
                                            .state(AttachmentState::Uploading)
                                            .shimmer((self.motion_step % 40) as f32 / 40.),
                                    )
                                    .child(
                                        Attachment::new("att-error", Icon::Image, "big.png")
                                            .state(AttachmentState::Error)
                                            .description("too large"),
                                    )
                                    .child(
                                        Attachment::new("att-sm", Icon::FileText, "main.rs").size(AttachmentSize::Sm),
                                    ),
                            )
                            .child(
                                div()
                                    .relative()
                                    .h(px(200.))
                                    .overflow_hidden()
                                    .border_1()
                                    .border_color(t.border)
                                    .child("A zone under its sheet")
                                    .child(
                                        Sheet::new("demo-sheet", "shot.png")
                                            .description("PNG · 2 KiB")
                                            .child("The attachment, whole."),
                                    ),
                            )
                            // A table (G30): a header, two body rows
                            // (one with an outline badge, one short), a
                            // footer summing them, and a caption.
                            .child(
                                table::Table::new("demo-table", "Usage")
                                    .header(TableHeader::new().row(
                                        TableRow::new("head")
                                            .cell(TableHead::new("Profile"))
                                            .cell(TableHead::new("Model"))
                                            .cell(TableHead::new("Output").align(ColumnAlign::End))
                                            .cell(TableHead::new("Cost").align(ColumnAlign::End)),
                                    ))
                                    .body(TableBody::new().rows([
                                        TableRow::new("claude")
                                            .cell(TableCell::new("Claude"))
                                            .cell(TableCell::new("opus"))
                                            .cell(TableCell::new("12,400").align(ColumnAlign::End))
                                            .cell(TableCell::new("$1.20").align(ColumnAlign::End)),
                                        TableRow::new("work")
                                            .cell(
                                                TableCell::new("Work")
                                                    .name("Work, no current profile")
                                                    .child(Badge::outline("No current profile")),
                                            )
                                            .cell(TableCell::new("gpt-5")),
                                    ]))
                                    .footer(TableFooter::new().row(
                                        TableRow::new("sum")
                                            .cell(TableCell::new("Sum"))
                                            .cell(TableCell::new(""))
                                            .cell(TableCell::new("12,400").align(ColumnAlign::End))
                                            .cell(TableCell::new("$1.20").align(ColumnAlign::End)),
                                    ))
                                    .caption(TableCaption::new("Days are UTC days.")),
                            )
                            .child(
                                div().h(px(160.)).child(
                                    Empty::new("Choose a conversation")
                                        .icon(Icon::Brain)
                                        .description("The agent can resume one of its conversations.")
                                        .child(Button::new("empty-new", "New conversation").size(ButtonSize::Sm)),
                                ),
                            )
                            .child(
                                div().pt(px(180.)).flex().justify_end().child(
                                    ContextUsage::new(
                                        "demo-context",
                                        ContextValues {
                                            trigger: "7% context".into(),
                                            warning: false,
                                            counts: Some("29.8k / 400k".into()),
                                            share: Some(0.07),
                                            cost: Some("$0.20".into()),
                                            limits: vec![ContextLimit {
                                                name: "Week".into(),
                                                label: "81% · resets 2d".into(),
                                                share: 0.81,
                                                warning: true,
                                            }],
                                        },
                                    )
                                    .open(true),
                                ),
                            )
                            .child(permission)
                            .child(recorded(answered, "permission-answered", &self.records))
                            .child(recorded(login, "login-choices", &self.records))
                            .child(
                                Alert::new("demo-alert", "Heads up")
                                    .description("The agent edits files in this directory."),
                            )
                            .child(
                                Alert::new("demo-alert-failure", "Brindle could not start the agent")
                                    .variant(AlertVariant::Destructive)
                                    .description("npx: command not found"),
                            )
                            .child({
                                // A failure with its actions (`AlertAction`),
                                // a press logged as `alert:KEY`; as in the
                                // agent zone, the actions show only while
                                // the prompt input is idle.
                                let gallery = cx.weak_entity();
                                let mut alert = Alert::new("demo-alert-actions", "Rate limit reached")
                                    .variant(AlertVariant::Destructive)
                                    .description("The account's limit resets in 2 hours.");
                                if self.prompt_idle(cx) {
                                    alert = alert
                                        .action(AlertAction::new("Retry").key("retry").focus(&self.handle("alert-retry")))
                                        .action(
                                            AlertAction::new("New conversation").key("new").focus(&self.handle("alert-new")),
                                        );
                                }
                                alert.on_action(move |key, _, cx| {
                                        let key = key.as_str().to_string();
                                        gallery
                                            .update(cx, |gallery, cx| {
                                                gallery.permission_log.push(format!("alert:{key}"));
                                                cx.notify();
                                            })
                                            .ok();
                                    })
                            }),
                    ),
            )
            .child(div().text_size(px(12.)).text_color(t.muted_foreground).child(format!(
                "Prompt: {}  Permission: {}",
                self.prompt_log.last().map_or("—", String::as_str),
                self.permission_log.last().map_or("—", String::as_str)
            )))
    }

    /// Puts the sidebar demos back as they started (the checks' reset).
    pub fn reset_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar = SidebarState::default();
        self.sidebar_group_open = false;
        self.sidebar_sub_open = false;
        self.collapsible_open = false;
        cx.notify();
    }

    /// The Sidebar (`ui-sidebar`): an interactive one (toggled by its
    /// trigger and rail, collapsing to icons, with a labelled group and its
    /// action, items with an action, a badge and a sub-menu, a collapsible
    /// group, a collapsible sub-menu and skeletons, and the inset's header
    /// and content), the variants and modes beside it, and a Collapsible on
    /// its own after it.
    fn sidebar_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let gallery = cx.weak_entity();
        let frame = |height: f32| {
            div().relative().w(px(520.)).h(px(height)).flex_none().border_1().border_color(t.border).rounded_md().overflow_hidden()
        };
        let set = |gallery: &gpui::WeakEntity<Gallery>, f: fn(&mut Gallery, bool)| {
            let gallery = gallery.clone();
            move |open: &bool, _: &mut Window, cx: &mut App| {
                let open = *open;
                gallery
                    .update(cx, |gallery, cx| {
                        f(gallery, open);
                        cx.notify();
                    })
                    .ok();
            }
        };
        let on_change = {
            let gallery = gallery.clone();
            move |next: &SidebarState, _: &mut Window, cx: &mut App| {
                let next = *next;
                gallery
                    .update(cx, |gallery, cx| {
                        gallery.sidebar = next;
                        cx.notify();
                    })
                    .ok();
            }
        };
        let sub = Collapsible::new("sidebar-sub", self.sidebar_sub_open)
            .on_open_change(set(&gallery, |gallery, open| gallery.sidebar_sub_open = open))
            .child(
                SidebarMenuButton::new("settings", "Settings")
                    .icon(Icon::AppWindow)
                    .collapsible_trigger()
                    .tooltip("Settings")
                    .focus(&self.handle("sidebar-item-sub")),
            )
            .child(
                CollapsibleContent::new().child(
                    SidebarMenuSub::new("settings-sub")
                        .item(
                            SidebarMenuSubItem::new("general").child(
                                SidebarMenuSubButton::new("general-button", "General")
                                    .active(true)
                                    .focus(&self.handle("sidebar-sub-a"))
                                    .on_click(self.count("sidebar-sub-a")),
                            ),
                        )
                        .item(
                            SidebarMenuSubItem::new("appearance").child(
                                SidebarMenuSubButton::new("appearance-button", "Appearance")
                                    .size(brindle_ui::SidebarMenuSubButtonSize::Sm)
                                    .focus(&self.handle("sidebar-sub-b"))
                                    .on_click(self.count("sidebar-sub-b")),
                            ),
                        ),
                ),
            );
        let workspace = SidebarGroup::new()
            .child(SidebarGroupLabel::new("Workspace"))
            .child(SidebarGroupAction::new("workspace-add", Icon::Plus, "Add workspace").focus(&self.handle("sidebar-group-action")))
            .child(
                SidebarGroupContent::new().child(
                    SidebarMenu::new("workspace-menu")
                        .item(
                            SidebarMenuItem::new("sessions")
                                .focus_within(&self.handle("sidebar-item-a"))
                                .button(
                                    SidebarMenuButton::new("sessions-button", "Sessions")
                                        .icon(Icon::Terminal)
                                        .active(true)
                                        .tooltip("Sessions")
                                        .focus(&self.handle("sidebar-item-a"))
                                        .on_click(self.count("sidebar-item-a")),
                                )
                                .action(
                                    SidebarMenuAction::new("sessions-close", Icon::X, "Close sessions")
                                        .show_on_hover(true)
                                        .focus(&self.handle("sidebar-item-a-action"))
                                        .on_click(self.count("sidebar-item-a-action")),
                                ),
                        )
                        .item(
                            SidebarMenuItem::new("tabs")
                                .button(
                                    SidebarMenuButton::new("tabs-button", "Tabs")
                                        .icon(Icon::FileText)
                                        .tooltip("Tabs")
                                        .focus(&self.handle("sidebar-item-b"))
                                        .on_click(self.count("sidebar-item-b")),
                                )
                                .badge(SidebarMenuBadge::new("3")),
                        )
                        .item(SidebarMenuItem::new("settings-item").child(sub))
                        .item(SidebarMenuItem::new("loading").child(SidebarMenuSkeleton::new("loading-skeleton").show_icon(true))),
                ),
            );
        let projects = Collapsible::new("sidebar-projects", self.sidebar_group_open)
            .on_open_change(set(&gallery, |gallery, open| gallery.sidebar_group_open = open))
            .child(
                SidebarGroup::new()
                    .child(SidebarGroupLabel::new("Projects").collapsible_trigger().focus(&self.handle("sidebar-group-label")))
                    .child(
                        CollapsibleContent::new().child(
                            SidebarGroupContent::new().child(
                                SidebarMenu::new("projects-menu")
                                    .item(
                                        SidebarMenuItem::new("brindle").button(
                                            SidebarMenuButton::new("brindle-button", "Brindle")
                                                .variant(SidebarMenuButtonVariant::Outline)
                                                .size(SidebarMenuButtonSize::Sm)
                                                .focus(&self.handle("sidebar-project"))
                                                .on_click(self.count("sidebar-project")),
                                        ),
                                    )
                                    .item(
                                        SidebarMenuItem::new("docs").button(
                                            SidebarMenuButton::new("docs-button", "Docs").size(SidebarMenuButtonSize::Lg).disabled(true),
                                        ),
                                    ),
                            ),
                        ),
                    ),
            );
        let interactive = div().debug_selector(|| "sidebar-demo".into()).size_full().child(
            SidebarProvider::new("sidebar-demo", self.sidebar)
                .on_change(on_change)
                .child(
                    Sidebar::new()
                        .collapsible(SidebarCollapsible::Icon)
                        .child(SidebarContent::new().child(workspace).child(projects))
                        .child(SidebarSeparator::new())
                        .child(SidebarFooter::new().child(div().px_2().text_size(px(12.)).child("Footer")))
                        .child(SidebarRail::new()),
                )
                .child(
                    SidebarInset::new()
                        .child(
                            SidebarInsetHeader::new()
                                .trigger_focus(&self.handle("sidebar-trigger"))
                                .child(Breadcrumb::new("sidebar-crumb", [BreadcrumbItem::page("Sessions")])),
                        )
                        .child(SidebarInsetContent::new().child(Skeleton::new().h(px(48.)).w_full()).child(
                            Skeleton::new().h(px(48.)).w(px(240.)),
                        )),
                ),
        );
        let mut samples = div().flex().flex_wrap().gap_3();
        for (name, side, variant, collapsible, open) in [
            ("Floating", SidebarSide::Left, SidebarVariant::Floating, SidebarCollapsible::Offcanvas, true),
            ("Inset", SidebarSide::Left, SidebarVariant::Inset, SidebarCollapsible::Offcanvas, true),
            ("Right", SidebarSide::Right, SidebarVariant::Sidebar, SidebarCollapsible::Offcanvas, true),
            ("Icon, collapsed", SidebarSide::Left, SidebarVariant::Sidebar, SidebarCollapsible::Icon, false),
            ("Offcanvas, collapsed", SidebarSide::Left, SidebarVariant::Sidebar, SidebarCollapsible::Offcanvas, false),
            ("None, collapsed", SidebarSide::Left, SidebarVariant::Sidebar, SidebarCollapsible::None, false),
        ] {
            samples = samples.child(
                div().flex().flex_col().gap_1().child(label(name, cx)).child(frame(180.).child(sidebar_sample(
                    name, side, variant, collapsible, open,
                ))),
            );
        }
        let alone = Collapsible::new("collapsible-demo", self.collapsible_open)
            .on_open_change(set(&gallery, |gallery, open| gallery.collapsible_open = open))
            .child(
                div().flex().items_center().gap_2().child("3 starred repositories").child(
                    // The reference's `<CollapsibleTrigger asChild><Button …>`:
                    // the button is the trigger, not a button inside one.
                    Button::new("collapsible-demo-button", "Toggle")
                        .name("Toggle repositories")
                        .collapsible_trigger()
                        .focus(&self.handle("collapsible-trigger"))
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm),
                ),
            )
            .child(div().rounded_md().border_1().border_color(t.border).px_3().py_2().child("brindle-ui"))
            .child(
                CollapsibleContent::new()
                    .child(div().rounded_md().border_1().border_color(t.border).px_3().py_2().child("gpui"))
                    .child(div().rounded_md().border_1().border_color(t.border).px_3().py_2().child("alacritty_terminal")),
            )
            .w(px(320.));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Sidebar", cx))
            .child(recorded(frame(300.).child(interactive), "sidebar-frame", &self.records))
            .child(samples)
            .child(heading("Collapsible", cx))
            .child(alone)
    }

    /// Puts the AI elements back as they started (the checks' reset).
    pub fn reset_ai(&mut self, cx: &mut Context<Self>) {
        self.prompt.update(cx, |prompt, cx| {
            prompt.set_text("", cx);
            prompt.set_status(PromptStatus::Ready, cx);
            prompt.set_queued(None, cx);
            prompt.set_reason(None, cx);
            prompt.set_action(None, cx);
        });
        let count = {
            let mut items = self.conversation_items.borrow_mut();
            *items = demo_conversation();
            items.len()
        };
        self.conversation.update(cx, |scroller, cx| scroller.reset(count, cx));
        self.prompt_log.clear();
        self.thought_open = false;
        self.plan_open = false;
        self.plan_dismissed = false;
        self.permission = ConfirmationState::Requested;
        self.permission_log.clear();
        self.response_log.clear();
        cx.notify();
    }

    /// A response in an agent's bubble with every block kind, and a code
    /// block on its own.
    fn response_section(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let log = |gallery: &gpui::WeakEntity<Gallery>| {
            let gallery = gallery.clone();
            move |entry: String, cx: &mut App| {
                gallery
                    .update(cx, |gallery, cx| {
                        gallery.response_log.push(entry);
                        cx.notify();
                    })
                    .ok();
            }
        };
        let weak = cx.weak_entity();
        let (on_link, on_copy, on_block_copy) = (log(&weak), log(&weak), log(&weak));
        // Selectable within one text, as an agent zone's first step: a press
        // anchors, a double click takes the word, a drag moves the head.
        self.response_frame.clear();
        let selected = self.response_selection.map(|(text, anchor, head)| (text, anchor.min(head)..anchor.max(head)));
        let pressed = weak.clone();
        let response = Response::new("demo-response", self.response.iter().cloned())
            .code_font(self.code_font.clone())
            .link_modifiers(gpui::Modifiers::control())
            .on_link(move |link, modifiers, _, cx| {
                let held = if modifiers.control { "ctrl" } else { "plain" };
                on_link(format!("link:{}:{held}", link.target), cx);
            })
            .on_copy_code(move |text, _, cx| on_copy(format!("copy:{text}"), cx))
            .selectable(&self.response_frame, |n| n)
            .selected(selected)
            .on_select_press(move |press, _, cx| {
                pressed
                    .update(cx, |gallery, cx| {
                        let leaves = brindle_ui::text_leaves(gallery.response.iter().map(|block| block.as_ref()));
                        let text = leaves.get(press.text).map(|leaf| leaf.text.to_string()).unwrap_or_default();
                        let (anchor, head) = match brindle_ui::Granularity::from_clicks(press.clicks) {
                            brindle_ui::Granularity::Char => (press.offset, press.offset),
                            brindle_ui::Granularity::Word => {
                                let word = brindle_ui::primitives::text_selection::word_bounds(&text, press.offset);
                                (word.start, word.end)
                            }
                        };
                        gallery.response_selection = Some((press.text, anchor, head));
                        gallery.response_dragging = true;
                        cx.notify();
                    })
                    .ok();
            });
        let (moved, released) = (weak.clone(), weak.clone());
        let response = div()
            .on_mouse_move(move |event: &gpui::MouseMoveEvent, _, cx| {
                moved
                    .update(cx, |gallery, cx| {
                        let Some((text, anchor, head)) = gallery.response_selection.filter(|_| gallery.response_dragging) else {
                            return;
                        };
                        let hit = gallery.response_frame.hit(event.position, |key| *key == text);
                        if let Some((_, offset)) = hit.filter(|(_, offset)| *offset != head) {
                            gallery.response_selection = Some((text, anchor, offset));
                            cx.notify();
                        }
                    })
                    .ok();
            })
            .on_mouse_up(gpui::MouseButton::Left, move |_, _, cx| {
                released.update(cx, |gallery, _| gallery.response_dragging = false).ok();
            })
            .child(response);
        let block = CodeBlock::new(
            "demo-code-block",
            Code::new(Some("sh".into()), "cargo run -p brindle-ui --example gallery\n".into()),
        )
        .font(self.code_font.clone())
        .on_copy(move |text, _, cx| on_block_copy(format!("copy:{text}"), cx));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Responses", cx))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_6()
                    .child(recorded(
                        div().w(px(560.)).child(Message::new("demo-response-message", MessageFrom::Assistant).child(response)),
                        "response",
                        &self.records,
                    ))
                    .child(
                        div()
                            .w(px(320.))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(recorded(block, "code-block", &self.records))
                            .child(div().flex().flex_col().children(table_pieces().into_iter().map(|(name, piece)| {
                                recorded(Response::new(name, [piece]), name, &self.records)
                            }))),
                    ),
            )
            .child(div().text_size(px(12.)).text_color(t.muted_foreground).child(format!(
                "Response: {}",
                self.response_log.last().map_or("—", String::as_str)
            )))
    }

    /// What the width rules draw: an agent's message in two parts and a
    /// person's beside them, code blocks' labels in a message and in a
    /// narrow column, and narrow prompt inputs' reasons. The checks read
    /// the bounds painted with the platform's fonts.
    fn layout_section(&self, cx: &mut Context<Self>) -> Div {
        let records = &self.records;
        let code = |label: Option<&str>| Code::new(label.map(|l| l.to_string().into()), "let x = 1;\n".into());
        let block = |id: &'static str, label: Option<&str>| CodeBlock::new(id, code(label)).font(self.code_font.clone());
        let parts = div()
            .w(px(LAYOUT_ROW))
            .flex()
            .flex_col()
            .child(
                Message::new("layout-short", MessageFrom::Assistant)
                    .part(BubblePart::First)
                    .child(recorded(div().child("Short."), "parts:short", records)),
            )
            .child(
                Message::new("layout-long", MessageFrom::Assistant).part(BubblePart::Last).child(recorded(
                    div().child(
                        "A paragraph longer than the row is wide, which wraps inside the bubble rather than \
                         widening it, so both parts keep the row's width and their edges line up.",
                    ),
                    "parts:long",
                    records,
                )),
            )
            .child(Message::new("layout-user", MessageFrom::User).child(recorded(div().child("ok"), "parts:user", records)));
        let labels = div()
            .flex()
            .items_start()
            .gap_6()
            // As an agent zone draws a message's code block: a response of
            // one block in a part of an agent's message.
            .child(
                div().w(px(LAYOUT_ROW)).flex().flex_col().children([("rust", Some("rust")), ("none", None)].map(
                    |(name, label)| {
                        let response = Response::new(("layout-response", name.len()), [Arc::new(RichBlock::Code(code(label)))])
                            .code_font(self.code_font.clone());
                        Message::new(("layout-code", name.len()), MessageFrom::Assistant)
                            .child(recorded(response, &format!("label:{name}"), records))
                    },
                )),
            )
            .child(
                div()
                    .w(px(LAYOUT_NARROW))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(recorded(
                        block("layout-long-label", Some("a-language-label-much-too-long-for-this-column")),
                        "label:long",
                        records,
                    ))
                    .child(recorded(block("layout-none-narrow", None), "label:none-narrow", records)),
            );
        let [reason, reference] = &self.narrow_prompts;
        let reasons = div()
            .flex()
            .items_start()
            .gap_6()
            .child(div().w(px(LAYOUT_NARROW)).child(recorded(reason.clone(), "reason:long", records)))
            .child(div().w(px(LAYOUT_NARROW)).child(recorded(reference.clone(), "reason:x", records)))
            .child(recorded(div().text_size(rems(0.75)).child("x"), "line:xs", records));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Width rules", cx))
            .child(parts)
            .child(labels)
            .child(reasons)
    }

    fn status(&self, cx: &mut Context<Self>) -> Div {
        let t = cx.ui_theme();
        let shell = self.shell.read(cx);
        let clicks: Vec<String> = {
            let clicks = self.clicks.borrow();
            let mut entries: Vec<_> = clicks.iter().collect();
            entries.sort();
            entries.iter().map(|(name, count)| format!("{name} ×{count}")).collect()
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .text_size(px(12.))
            .text_color(t.muted_foreground)
            .child(format!(
                "Select: {} ({} change{})",
                shell.selected_label().map_or("—", |label| label.as_ref()),
                self.shell_changes.len(),
                if self.shell_changes.len() == 1 { "" } else { "s" }
            ))
            .child(format!(
                "Combobox: {} ({} change{})",
                self.family.read(cx).selected_label().map_or("—", |label| label.as_ref()),
                self.family_changes.len(),
                if self.family_changes.len() == 1 { "" } else { "s" }
            ))
            .child(format!("Command: {}", self.command_log.last().map_or("—", String::as_str)))
            .child(format!("Menu: {}", self.menu_log.last().map_or("—", String::as_str)))
            .child(format!("Tabs: {}", self.tab_log.last().map_or("—", String::as_str)))
            .child(format!("Hosts confirmed: {}", self.confirmed.borrow().join(", ")))
            .child(format!("Clicks: {}", if clicks.is_empty() { "—".to_string() } else { clicks.join(", ") }))
    }

    /// The four corner popovers, absolute in the window's corners, so each
    /// opens near two edges.
    fn corner_triggers(&self) -> Vec<Div> {
        (0..4)
            .map(|corner| {
                let name = format!("corner-{corner}");
                let bounds = self.corners[corner].clone();
                let handle = self.handle(&name);
                let popover = Popover::new(
                    ("corner", corner),
                    move |trigger| {
                        Button::new(("corner-trigger", corner), format!("Popover {corner}"))
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Sm)
                            .focus(&handle)
                            .on_click(trigger.on_click())
                    },
                    move |_, cx| cx.new(|cx| NotePopover::new(corner, bounds.clone(), cx)),
                );
                div()
                    .absolute()
                    .when(corner < 2, |d| d.top_2())
                    .when(corner >= 2, |d| d.bottom_2())
                    .when(corner % 2 == 0, |d| d.left_2())
                    .when(corner % 2 == 1, |d| d.right_2())
                    .child(recorded(popover, &name, &self.records))
            })
            .collect()
    }
}

impl Focusable for Gallery {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FocusStops for Gallery {
    /// The enabled controls, top to bottom and left to right, then the
    /// corner popovers' triggers.
    fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        let named = |names: &[&str]| names.iter().map(|name| self.handle(name)).collect::<Vec<_>>();
        let mut stops = named(&["theme", "open-dialog", "open-stubborn", "open-sticky", "open-command-dialog", "command-popover", "behind"]);
        stops.push(self.shell.focus_handle(cx));
        stops.push(self.editor.focus_handle(cx));
        stops.push(self.family.focus_handle(cx));
        stops.extend(named(&["dropdown-trigger", "long-dropdown-trigger"]));
        stops.push(self.command.focus_handle(cx));
        for variant in ButtonVariant::ALL {
            stops.extend(ButtonSize::ALL.iter().map(|size| self.handle(&Self::button_name(variant, *size))));
        }
        stops.extend(named(&["icon-label"]));
        stops.push(self.name.focus_handle(cx));
        stops.push(self.email.focus_handle(cx));
        stops.extend(named(&["checkbox", "switch", "airplane", "toggle", "tabs-default", "tabs-plain", "tabs-strip"]));
        // The interactive sidebar: its menu in reading order, the sub-menu
        // and the group's items only while open, then the page's trigger and
        // the collapsible on its own.
        // Collapsed to icons the sidebar draws its buttons alone: no group
        // action or label, item action or sub-menu.
        let expanded = self.sidebar.open;
        if expanded {
            stops.extend(named(&["sidebar-group-action"]));
        }
        stops.extend(named(&["sidebar-item-a"]));
        if expanded {
            stops.extend(named(&["sidebar-item-a-action"]));
        }
        stops.extend(named(&["sidebar-item-b", "sidebar-item-sub"]));
        if expanded {
            if self.sidebar_sub_open {
                stops.extend(named(&["sidebar-sub-a", "sidebar-sub-b"]));
            }
            stops.push(self.handle("sidebar-group-label"));
            if self.sidebar_group_open {
                stops.push(self.handle("sidebar-project"));
            }
        }
        stops.extend(named(&["sidebar-trigger", "collapsible-trigger"]));
        // The AI elements, as an agent's zone orders them: the prompt, the
        // reason line's action while it shows, its queue row's buttons, the
        // login choice's enabled actions (its disabled one is no stop), the
        // permission's while requested, and the stop button while
        // streaming.
        let prompt = self.prompt.read(cx);
        stops.push(prompt.focus_handle(cx));
        let idle = self.prompt_idle(cx);
        stops.extend(idle.then(|| self.handle("suggestion")));
        stops.extend(prompt.action_stop());
        stops.extend(prompt.row_stops());
        stops.extend(named(&["login-group"]).into_iter().chain(self.login_choice.is_some().then(|| self.handle("login-submit"))));
        if self.permission == ConfirmationState::Requested {
            stops.extend(named(&["confirm-allow", "confirm-reject"]));
        }
        if idle {
            stops.extend(named(&["alert-retry", "alert-new"]));
        }
        stops.extend(prompt.stop_button());
        stops.extend(named(&["corner-0", "corner-1", "corner-2", "corner-3"]));
        stops
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.ui_theme();
        let content = div()
            .id("gallery-content")
            .flex()
            .flex_col()
            .gap_6()
            .px_8()
            .py_12()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(self.header(cx))
            .child(self.overlays_section(cx))
            .child(self.selects_section(cx))
            .child(self.combobox_section(cx))
            .child(self.menus_section(cx))
            .child(self.command_section(cx))
            .child(self.buttons_section(cx))
            .child(self.chrome_section(cx))
            .child(self.inputs_section(cx))
            .child(self.toggles_section(cx))
            .child(self.toggle_tooltip_section(cx))
            .child(self.tabs_section(cx))
            .child(self.cards_section(cx))
            .child(self.theme_scope_section(cx))
            .child(self.sidebar_section(cx))
            .child(self.ai_section(cx))
            .child(self.response_section(cx))
            .child(self.layout_section(cx))
            .child(self.status(cx));
        // The scope's Tab binding is reached only from focus inside it, so
        // the gallery's own handle, focused at start and by the checks'
        // reset, sits inside, as a page's body does.
        FocusScope::new(&cx.entity()).size_full().child(
            div()
                .track_focus(&self.focus)
                .relative()
                .size_full()
                .bg(t.background)
                .text_color(t.foreground)
                .text_size(px(14.))
                .child(content)
                .children(self.corner_triggers())
                // Takes no room; its menu is drawn above the window.
                .child(self.context_menu.clone())
                // Modal layers render last in the root: tree order is their
                // z-order, and nothing lifts them.
                .children(self.dialog.render(window, cx))
                .children(self.sticky_dialog.render(window, cx))
                .children(self.command_dialog.render(window, cx)),
        )
    }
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
    fn new(stubborn: bool, cx: &mut Context<Self>) -> Self {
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
    fn new(chrome: Chrome, confirmed: Confirmed, cx: &mut Context<Self>) -> Self {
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
    fn new(corner: usize, bounds: Rc<Cell<Option<Bounds<Pixels>>>>, cx: &mut Context<Self>) -> Self {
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

// ---- --check ----------------------------------------------------------------------

/// The checks: the Verify clauses of tasks 4.x and 5.1–5.7, driven from
/// inside the app.
mod check {
    use std::time::Duration;

    use brindle_ui::{ActiveTheme, Menu, MenuAnchor, Modality, modality, primitives::layer};
    use gpui::{
        App, AppContext, AsyncApp, Bounds, Context, Entity, FocusHandle, Focusable, Keystroke, MouseButton, Pixels,
        Point, SharedString, Window, WindowHandle, point, px,
    };

    use super::Gallery;

    /// The window messages the checks post, and the user32 calls for them.
    /// Declared here so the example adds no dependency.
    #[cfg(windows)]
    mod win {
        pub const WM_MOUSEMOVE: u32 = 0x0200;
        pub const WM_LBUTTONDOWN: u32 = 0x0201;
        pub const WM_LBUTTONUP: u32 = 0x0202;
        pub const WM_RBUTTONDOWN: u32 = 0x0204;
        pub const WM_RBUTTONUP: u32 = 0x0205;
        pub const WM_MBUTTONDOWN: u32 = 0x0207;
        pub const WM_MBUTTONUP: u32 = 0x0208;
        pub const WM_KEYUP: u32 = 0x0101;
        pub const MK_LBUTTON: usize = 0x0001;
        pub const MK_RBUTTON: usize = 0x0002;
        pub const MK_MBUTTON: usize = 0x0010;
        /// A key-up's lparam: repeat count 1, previous state down, transition up.
        pub const KEYUP_LPARAM: isize = 0xC000_0001u32 as isize;

        #[link(name = "user32")]
        unsafe extern "system" {
            pub fn FindWindowW(class_name: *const u16, window_name: *const u16) -> isize;
            pub fn GetActiveWindow() -> isize;
            pub fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
        }

        /// The top-level window titled `title`, else this thread's active
        /// window, else 0.
        pub fn find_window(title: &str) -> isize {
            let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
            match unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) } {
                0 => unsafe { GetActiveWindow() },
                hwnd => hwnd,
            }
        }

        pub fn post(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> bool {
            unsafe { PostMessageW(hwnd, msg, wparam, lparam) != 0 }
        }

        /// What the window shows, as `PrintWindow` renders it: its client
        /// area in physical pixels, BGRA, top row first.
        pub struct Capture {
            pub width: usize,
            pub height: usize,
            bgra: Vec<u8>,
        }

        impl Capture {
            /// The colour at `(x, y)`, as RGB.
            pub fn rgb(&self, x: usize, y: usize) -> Option<[u8; 3]> {
                if x >= self.width || y >= self.height {
                    return None;
                }
                let at = (y * self.width + x) * 4;
                Some([self.bgra[at + 2], self.bgra[at + 1], self.bgra[at]])
            }
        }

        #[repr(C)]
        struct Rect {
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
        }

        /// A `BITMAPINFO` for 32-bit pixels, with room for the colour masks
        /// `GetDIBits` may write after the header.
        #[repr(C)]
        struct BitmapInfo {
            size: u32,
            width: i32,
            height: i32,
            planes: u16,
            bit_count: u16,
            compression: u32,
            size_image: u32,
            x_pels_per_meter: i32,
            y_pels_per_meter: i32,
            clr_used: u32,
            clr_important: u32,
            colors: [u32; 3],
        }

        /// `PW_CLIENTONLY | PW_RENDERFULLCONTENT`: the client area, with
        /// what DirectComposition shows (gpui's swap chain) included.
        const PRINT_FLAGS: u32 = 0x1 | 0x2;

        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetClientRect(hwnd: isize, rect: *mut Rect) -> i32;
            fn GetDC(hwnd: isize) -> isize;
            fn ReleaseDC(hwnd: isize, dc: isize) -> i32;
            fn PrintWindow(hwnd: isize, dc: isize, flags: u32) -> i32;
        }

        #[link(name = "gdi32")]
        unsafe extern "system" {
            fn CreateCompatibleDC(dc: isize) -> isize;
            fn CreateCompatibleBitmap(dc: isize, width: i32, height: i32) -> isize;
            fn SelectObject(dc: isize, object: isize) -> isize;
            fn GetDIBits(dc: isize, bitmap: isize, start: u32, lines: u32, bits: *mut u8, info: *mut BitmapInfo, usage: u32) -> i32;
            fn DeleteObject(object: isize) -> i32;
            fn DeleteDC(dc: isize) -> i32;
        }

        /// Renders the window `hwnd` into memory: the gallery reading its
        /// own pixels. Call it off the window's thread, which must keep
        /// handling messages meanwhile.
        pub fn capture(hwnd: isize) -> Option<Capture> {
            let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
            if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
                return None;
            }
            let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
            if width <= 0 || height <= 0 {
                return None;
            }
            unsafe {
                let screen = GetDC(0);
                let dc = CreateCompatibleDC(screen);
                let bitmap = CreateCompatibleBitmap(screen, width, height);
                let previous = SelectObject(dc, bitmap);
                let printed = PrintWindow(hwnd, dc, PRINT_FLAGS) != 0;
                SelectObject(dc, previous);
                let mut info = BitmapInfo {
                    size: 40,
                    width,
                    // Negative: top row first.
                    height: -height,
                    planes: 1,
                    bit_count: 32,
                    compression: 0,
                    size_image: 0,
                    x_pels_per_meter: 0,
                    y_pels_per_meter: 0,
                    clr_used: 0,
                    clr_important: 0,
                    colors: [0; 3],
                };
                let mut bgra = vec![0u8; width as usize * height as usize * 4];
                let lines = GetDIBits(dc, bitmap, 0, height as u32, bgra.as_mut_ptr(), &mut info, 0);
                DeleteObject(bitmap);
                DeleteDC(dc);
                ReleaseDC(0, screen);
                (printed && lines == height).then_some(Capture { width: width as usize, height: height as usize, bgra })
            }
        }

        /// The virtual-key code of a key the checks release.
        pub fn virtual_key(key: &str) -> Option<usize> {
            Some(match key {
                "enter" => 0x0D,
                "space" => 0x20,
                "escape" => 0x1B,
                "tab" => 0x09,
                _ => return None,
            })
        }
    }

    /// A mouse button's down and up messages, and its flag in a message's
    /// wparam while it is held.
    #[cfg(windows)]
    fn button_messages(button: MouseButton) -> (u32, u32, usize) {
        match button {
            MouseButton::Right => (win::WM_RBUTTONDOWN, win::WM_RBUTTONUP, win::MK_RBUTTON),
            MouseButton::Middle => (win::WM_MBUTTONDOWN, win::WM_MBUTTONUP, win::MK_MBUTTON),
            _ => (win::WM_LBUTTONDOWN, win::WM_LBUTTONUP, win::MK_LBUTTON),
        }
    }

    /// Why the pointer checks can't run on this platform.
    #[cfg(not(windows))]
    const NO_MESSAGES: &str = "needs a real pointer: the gallery posts presses as window messages on Windows only";

    /// Why a check of what the window shows can't run on this platform.
    #[cfg(not(windows))]
    const NO_PIXELS: &str = "reads the window's pixels, which the gallery does on Windows only";

    /// Why a check about a key's release can't run on this platform.
    const NO_KEY_UP: &str = "needs a real key release: the gallery posts those as window messages on Windows only";

    /// Why a check didn't pass.
    pub enum Failure {
        Fail(String),
        Skip(String),
    }

    type Check = Result<(), Failure>;

    macro_rules! fail {
        ($($arg:tt)*) => { return Err(Failure::Fail(format!($($arg)*))) };
    }

    macro_rules! ensure {
        ($cond:expr, $($arg:tt)*) => { if !$cond { fail!($($arg)*) } };
    }

    /// A frame's worth of waiting: gpui draws dirty windows on the next
    /// vsync, and deferred effects run between.
    const TICK: Duration = Duration::from_millis(60);

    /// Long enough for a posted mouse move to be handled.
    const HOVER_TICK: Duration = Duration::from_millis(12);

    /// Longer than the typeahead's accumulation window.
    const TYPEAHEAD_GAP: Duration = Duration::from_millis(1200);

    /// The run can't hang: the process dies after this.
    const DEADLINE: Duration = Duration::from_secs(150);

    /// A panic anywhere ends the run as a failure, and a hung run ends.
    pub fn install_guards() {
        std::panic::set_hook(Box::new(|info| {
            println!("FAIL panic: {info}");
            println!("{}", std::backtrace::Backtrace::force_capture());
            let _ = std::io::stdout().flush();
            std::process::exit(2);
        }));
        std::thread::spawn(|| {
            std::thread::sleep(DEADLINE);
            println!("FAIL timeout: the checks didn't finish within {}s", DEADLINE.as_secs());
            let _ = std::io::stdout().flush();
            std::process::exit(3);
        });
    }

    use std::io::Write as _;

    pub struct Checker {
        window: WindowHandle<Gallery>,
        cx: AsyncApp,
        /// The platform window the messages go to (Windows), else 0.
        #[cfg_attr(not(windows), allow(dead_code))]
        hwnd: isize,
        /// Physical pixels per logical pixel, for the messages' coordinates.
        scale: f32,
        ok: usize,
        skipped: usize,
        failed: usize,
    }

    impl Checker {
        async fn tick(&self) {
            self.cx.background_executor().timer(TICK).await;
        }

        /// Posts a message to the gallery's window. The platform handles it
        /// on the main thread before the next tick's continuation runs.
        #[cfg(windows)]
        fn post(&mut self, msg: u32, wparam: usize, lparam: isize) -> Result<(), Failure> {
            if self.hwnd == 0 {
                return Err(Failure::Skip("the gallery window wasn't found by its title".to_string()));
            }
            if win::post(self.hwnd, msg, wparam, lparam) { Ok(()) } else { fail!("PostMessageW failed") }
        }

        #[cfg(not(windows))]
        fn post(&mut self, _msg: u32, _wparam: usize, _lparam: isize) -> Result<(), Failure> {
            Err(Failure::Skip(NO_MESSAGES.to_string()))
        }

        /// A point in the window as a mouse message's lparam: client
        /// coordinates in physical pixels, y in the high word.
        fn mouse_lparam(&self, at: Point<Pixels>) -> isize {
            let x = (f32::from(at.x) * self.scale).round() as i32;
            let y = (f32::from(at.y) * self.scale).round() as i32;
            (((y as u32) << 16) | (x as u32 & 0xffff)) as i32 as isize
        }

        /// Reads or changes the gallery. Events are never dispatched from
        /// here: a key the gallery itself handles would re-enter it.
        fn with<R>(
            &mut self,
            f: impl FnOnce(&mut Gallery, &mut Window, &mut Context<Gallery>) -> R,
        ) -> Result<R, Failure> {
            self.window.update(&mut self.cx, f).map_err(|err| Failure::Fail(format!("the window is gone: {err}")))
        }

        /// Reads an entity.
        fn read<T: 'static, R>(&mut self, entity: &Entity<T>, f: impl FnOnce(&T, &App) -> R) -> Result<R, Failure> {
            let entity = entity.clone();
            self.with(move |_, _, cx| f(entity.read(cx), cx))
        }

        /// Dispatches an event through the window, holding no entity.
        fn dispatch(&mut self, f: impl FnOnce(&mut Window, &mut App)) -> Result<(), Failure> {
            self.cx
                .update_window(self.window.into(), |_, window, cx| f(window, cx))
                .map_err(|err| Failure::Fail(format!("the window is gone: {err}")))
        }

        /// A key press, through gpui's own key dispatch (bindings, key
        /// listeners, then the input handler for a character), then a frame.
        async fn key(&mut self, key: &str) -> Result<(), Failure> {
            let os = self.cx.update(|cx| cx.platform_info().os);
            let keystroke = Keystroke::parse_with_os(key, os).map_err(|err| Failure::Fail(format!("bad keystroke {key:?}: {err:?}")))?;
            self.dispatch(|window, cx| {
                window.dispatch_keystroke(keystroke, cx);
            })?;
            self.tick().await;
            Ok(())
        }

        /// The release of `key`, which gpui turns into a keyboard click on
        /// the focused control: a `WM_KEYUP` to the window. Returns whether
        /// a release could be sent at all: where it can't, a check that
        /// needs the release itself skips, and the others go on without it
        /// (the controls act on the key-down).
        async fn key_up(&mut self, key: &str) -> Result<bool, Failure> {
            #[cfg(windows)]
            {
                let Some(vk) = win::virtual_key(key) else { fail!("no virtual key for {key:?}") };
                self.post(win::WM_KEYUP, vk, win::KEYUP_LPARAM)?;
                self.tick().await;
                Ok(true)
            }
            #[cfg(not(windows))]
            {
                let _ = key;
                Ok(false)
            }
        }

        /// A press and release of the primary button at `at`, a frame apart.
        async fn press(&mut self, at: Point<Pixels>) -> Result<(), Failure> {
            let lparam = self.mouse_lparam(at);
            #[cfg(windows)]
            {
                self.post(win::WM_LBUTTONDOWN, win::MK_LBUTTON, lparam)?;
                self.tick().await;
                self.post(win::WM_LBUTTONUP, 0, lparam)?;
            }
            #[cfg(not(windows))]
            self.post(0, 0, lparam)?;
            self.tick().await;
            Ok(())
        }

        /// One press-drag-release gesture: the primary button goes down at
        /// `from`, the pointer moves to `to` with it held, and it comes up
        /// there, a frame (and a hover tick) apart.
        async fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) -> Result<(), Failure> {
            let (down, up) = (self.mouse_lparam(from), self.mouse_lparam(to));
            #[cfg(windows)]
            {
                self.post(win::WM_LBUTTONDOWN, win::MK_LBUTTON, down)?;
                self.tick().await;
                self.post(win::WM_MOUSEMOVE, win::MK_LBUTTON, up)?;
                self.cx.background_executor().timer(HOVER_TICK).await;
                self.tick().await;
                self.post(win::WM_LBUTTONUP, 0, up)?;
            }
            #[cfg(not(windows))]
            {
                let _ = up;
                self.post(0, 0, down)?;
            }
            self.tick().await;
            Ok(())
        }

        /// Moves the pointer to `at`, and gives the message a moment.
        async fn hover(&mut self, at: Point<Pixels>) -> Result<(), Failure> {
            let lparam = self.mouse_lparam(at);
            #[cfg(windows)]
            self.post(win::WM_MOUSEMOVE, 0, lparam)?;
            #[cfg(not(windows))]
            self.post(0, 0, lparam)?;
            self.cx.background_executor().timer(HOVER_TICK).await;
            Ok(())
        }

        /// `button` goes down at `at` (and stays down), then a frame.
        async fn button_down(&mut self, button: MouseButton, at: Point<Pixels>) -> Result<(), Failure> {
            let lparam = self.mouse_lparam(at);
            #[cfg(windows)]
            {
                let (down, _, held) = button_messages(button);
                self.post(down, held, lparam)?;
            }
            #[cfg(not(windows))]
            {
                let _ = button;
                self.post(0, 0, lparam)?;
            }
            self.tick().await;
            Ok(())
        }

        /// The pointer moves to `at` with `button` held, then a frame.
        async fn button_move(&mut self, button: MouseButton, at: Point<Pixels>) -> Result<(), Failure> {
            let lparam = self.mouse_lparam(at);
            #[cfg(windows)]
            {
                let (_, _, held) = button_messages(button);
                self.post(win::WM_MOUSEMOVE, held, lparam)?;
            }
            #[cfg(not(windows))]
            {
                let _ = button;
                self.post(0, 0, lparam)?;
            }
            self.cx.background_executor().timer(HOVER_TICK).await;
            self.tick().await;
            Ok(())
        }

        /// `button` comes up at `at`, then a frame.
        async fn button_up(&mut self, button: MouseButton, at: Point<Pixels>) -> Result<(), Failure> {
            let lparam = self.mouse_lparam(at);
            #[cfg(windows)]
            {
                let (_, up, _) = button_messages(button);
                self.post(up, 0, lparam)?;
            }
            #[cfg(not(windows))]
            {
                let _ = button;
                self.post(0, 0, lparam)?;
            }
            self.tick().await;
            Ok(())
        }

        /// Focuses the control called `name`, as Tab would land on it.
        async fn focus(&mut self, name: &str) -> Result<(), Failure> {
            self.with(|gallery, window, cx| window.focus(&gallery.handle(name), cx))?;
            self.tick().await;
            Ok(())
        }

        async fn focus_handle(&mut self, handle: &FocusHandle) -> Result<(), Failure> {
            let handle = handle.clone();
            self.with(move |_, window, cx| window.focus(&handle, cx))?;
            self.tick().await;
            Ok(())
        }

        fn focused(&mut self, handle: &FocusHandle) -> Result<bool, Failure> {
            let handle = handle.clone();
            self.with(move |_, window, _| handle.is_focused(window))
        }

        fn focused_name(&mut self, name: &str) -> Result<bool, Failure> {
            let name = name.to_string();
            self.with(move |gallery, window, _| gallery.handle(&name).is_focused(window))
        }

        fn layers(&mut self) -> Result<usize, Failure> {
            self.with(|_, window, cx| layer::stack(window, cx).map_or(0, |stack| stack.len()))
        }

        fn modality(&mut self) -> Result<Modality, Failure> {
            self.with(|_, window, cx| modality(window, cx))
        }

        fn clicks(&mut self, name: &str) -> Result<usize, Failure> {
            let name = name.to_string();
            self.with(move |gallery, _, _| gallery.clicks(&name))
        }

        fn recorded(&mut self, name: &str) -> Result<Bounds<Pixels>, Failure> {
            let key = name.to_string();
            self.with(move |gallery, _, _| gallery.recorded(&key))?
                .ok_or_else(|| Failure::Fail(format!("no painted bounds recorded for {name:?}")))
        }

        /// The bounds of the control called `name` once it is in view: the
        /// gallery is taller than the window, so a control below the fold
        /// is scrolled to first. A press needs the control on screen; a
        /// press below the window would hit nothing and pass for nothing.
        async fn reveal(&mut self, name: &str) -> Result<Bounds<Pixels>, Failure> {
            let in_view = |bounds: Bounds<Pixels>, viewport: gpui::Size<Pixels>| {
                bounds.top() >= px(0.) && bounds.bottom() <= viewport.height
            };
            let bounds = self.recorded(name)?;
            let viewport = self.viewport()?;
            if in_view(bounds, viewport) {
                return Ok(bounds);
            }
            self.with(move |gallery, window, _| {
                let offset = gallery.scroll.offset();
                gallery.scroll.set_offset(point(offset.x, offset.y - (bounds.top() - px(120.))));
                window.refresh();
            })?;
            self.tick().await;
            self.tick().await;
            let bounds = self.recorded(name)?;
            ensure!(in_view(bounds, viewport), "{name} is still out of view at {bounds:?} after scrolling");
            Ok(bounds)
        }

        /// The colour the window shows at `at`, once the next frame is
        /// drawn: the gallery renders its own window with `PrintWindow`, off
        /// the main thread, which keeps handling messages meanwhile.
        async fn pixel(&mut self, at: Point<Pixels>) -> Result<[u8; 3], Failure> {
            Ok(self.pixels(&[at]).await?[0])
        }

        /// The colours at each of `points`, from one rendering of the window.
        #[cfg(windows)]
        async fn pixels(&mut self, points: &[Point<Pixels>]) -> Result<Vec<[u8; 3]>, Failure> {
            if self.hwnd == 0 {
                return Err(Failure::Skip("the gallery window wasn't found by its title".to_string()));
            }
            self.tick().await;
            let hwnd = self.hwnd;
            let capture = self
                .cx
                .background_executor()
                .spawn(async move { win::capture(hwnd) })
                .await
                .ok_or_else(|| Failure::Skip("PrintWindow couldn't render the window".to_string()))?;
            let scale = self.scale;
            points
                .iter()
                .map(|at| {
                    let x = (f32::from(at.x) * scale).floor() as usize;
                    let y = (f32::from(at.y) * scale).floor() as usize;
                    capture.rgb(x, y).ok_or_else(|| Failure::Fail(format!("{at:?} is outside the window")))
                })
                .collect()
        }

        #[cfg(not(windows))]
        async fn pixels(&mut self, _points: &[Point<Pixels>]) -> Result<Vec<[u8; 3]>, Failure> {
            Err(Failure::Skip(NO_PIXELS.to_string()))
        }

        fn viewport(&mut self) -> Result<gpui::Size<Pixels>, Failure> {
            self.with(|_, window, _| window.viewport_size())
        }

        fn handle(&mut self, name: &str) -> Result<FocusHandle, Failure> {
            let name = name.to_string();
            self.with(move |gallery, _, _| gallery.handle(&name))
        }

        /// Finds a point on the row of option `target` in `select`'s open
        /// menu by moving the pointer down the menu (and up above the
        /// trigger, for a flipped menu) until the highlight lands on it.
        /// The highlight is first moved off the target with the keys, so
        /// only the pointer can bring it there.
        async fn option_row(
            &mut self,
            select: &Entity<Select>,
            trigger: Bounds<Pixels>,
            target: usize,
        ) -> Result<Point<Pixels>, Failure> {
            let highlighted = self.read(select, |select, cx| select.highlighted(cx))?;
            if highlighted == Some(target) {
                self.key(if target == 0 { "end" } else { "home" }).await?;
            }
            let x = trigger.left() + px(24.);
            let below = (0..70).map(|step| trigger.bottom() + px(6. + 6. * step as f32));
            let above = (0..70).map(|step| trigger.top() - px(6. + 6. * step as f32));
            for y in below.chain(above) {
                let at = point(x, y);
                self.hover(at).await?;
                let select = select.clone();
                if self.with(move |_, _, cx| select.read(cx).highlighted(cx))? == Some(target) {
                    return Ok(at);
                }
            }
            Err(Failure::Skip(format!("the pointer found no menu row for option {target}")))
        }

        /// Closes whatever a check left open and puts focus back on the
        /// gallery itself, on no control.
        async fn reset(&mut self) -> Result<(), Failure> {
            for _ in 0..4 {
                if self.layers()? == 0 {
                    break;
                }
                self.key("escape").await?;
            }
            self.with(|gallery, window, cx| {
                gallery.close_all(window, cx);
                gallery.reset_tabs(cx);
                gallery.reset_sidebar(cx);
                gallery.reset_ai(cx);
                gallery.scroll.set_offset(point(px(0.), px(0.)));
                // Back to the gallery itself, as a page's body.
                window.focus(&gallery.focus, cx);
                window.refresh();
            })?;
            self.tick().await;
            self.tick().await;
            Ok(())
        }

        async fn run_check(&mut self, name: &str, check: Check) {
            match check {
                Ok(()) => {
                    self.ok += 1;
                    println!("ok {name}");
                }
                Err(Failure::Skip(why)) => {
                    self.skipped += 1;
                    println!("SKIP {name}: {why}");
                }
                Err(Failure::Fail(why)) => {
                    self.failed += 1;
                    println!("FAIL {name}: {why}");
                }
            }
            let _ = std::io::stdout().flush();
            if let Err(Failure::Fail(why)) = self.reset().await {
                println!("FAIL reset after {name}: {why}");
                self.failed += 1;
            }
        }
    }

    use brindle_ui::Select;

    /// Runs every check and exits with 0 when all passed or were skipped.
    pub async fn run(window: WindowHandle<Gallery>, title: SharedString, cx: AsyncApp) {
        let mut c = Checker { window, cx, hwnd: 0, scale: 1., ok: 0, skipped: 0, failed: 0 };
        // Let the first frames paint, so every control has recorded bounds.
        for _ in 0..5 {
            c.tick().await;
        }
        #[cfg(windows)]
        {
            c.hwnd = win::find_window(&title);
            if c.hwnd == 0 {
                println!("FAIL setup: no window titled {title:?}");
                std::process::exit(1);
            }
        }
        #[cfg(not(windows))]
        let _ = title;
        c.scale = match c.with(|_, window, _| window.scale_factor()) {
            Ok(scale) => scale,
            Err(_) => {
                println!("FAIL setup: the window is gone");
                std::process::exit(1);
            }
        };
        // First, as the window opened: Tab must work from the start.
        let check = tab_moves_focus(&mut c).await;
        c.run_check("tab-moves-focus-through-the-gallery-and-wraps", check).await;
        let check = theme_switch(&mut c).await;
        c.run_check("theme-switch-redraws-in-dark-tokens", check).await;
        let check = theme_scope_phases(&mut c).await;
        c.run_check("theme-scope-phases", check).await;
        let check = theme_scope_menu(&mut c).await;
        c.run_check("theme-scope-menu-drawn-in-the-set-it-was-opened-with", check).await;
        let check = button_mouse_click(&mut c).await;
        c.run_check("button-click-counts-focuses-without-ring", check).await;
        let check = button_space_activates_once(&mut c).await;
        c.run_check("button-space-and-enter-activate-once", check).await;
        let check = button_disabled_inert(&mut c).await;
        c.run_check("button-disabled-runs-nothing-keeps-focus", check).await;
        let check = icon_button_sizes(&mut c).await;
        c.run_check("icon-button-sizes-are-two-and-a-quarter-two-and-one-and-a-half-rem", check).await;
        let check = focus_visible(&mut c).await;
        c.run_check("focus-visible-pointer-then-keyboard", check).await;
        let check = ring_paints(&mut c).await;
        c.run_check("focus-ring-paints-outside-each-tabbed-control", check).await;
        let check = input_frame_press(&mut c).await;
        c.run_check("input-press-in-frame-focuses-text-input", check).await;
        let check = checkbox_space(&mut c).await;
        c.run_check("checkbox-space-toggles-enter-does-not", check).await;
        let check = switch_space_and_enter(&mut c).await;
        c.run_check("switch-space-and-enter-toggle", check).await;
        let check = label_click_runs_the_switch(&mut c).await;
        c.run_check("label-press-runs-its-switch", check).await;
        let check = checkbox_disabled(&mut c).await;
        c.run_check("checkbox-disabled-asks-nothing", check).await;
        let check = toggle_space_and_enter(&mut c).await;
        c.run_check("toggle-space-and-enter-flip-it", check).await;
        let check = toggle_click(&mut c).await;
        c.run_check("toggle-click-flips-it-and-a-handleless-press-keeps-focus", check).await;
        let check = toggle_disabled_keys(&mut c).await;
        c.run_check("toggle-disabled-space-asks-nothing", check).await;
        let check = toggle_disabled_press(&mut c).await;
        c.run_check("toggle-disabled-press-asks-nothing-keeps-focus", check).await;
        // Each moves the pointer away after, passed or not, so no tooltip
        // stays up for the later checks' pixel samples.
        let check = tooltip_hover_and_press(&mut c).await;
        let check = pointer_away_after(&mut c, check).await;
        c.run_check("tooltip-hover-shows-it-press-hides-it-and-clicks", check).await;
        let check = tooltip_escape(&mut c).await;
        let check = pointer_away_after(&mut c, check).await;
        c.run_check("tooltip-escape-hides-it", check).await;
        let check = sidebar_trigger_toggles(&mut c).await;
        c.run_check("sidebar-trigger-asks-for-the-toggled-state-on-space-and-enter", check).await;
        let check = sidebar_tab_walks_the_menu(&mut c).await;
        c.run_check("sidebar-tab-walks-the-menu-and-activates-nothing", check).await;
        let check = sidebar_collapsibles_open_by_keyboard(&mut c).await;
        c.run_check("sidebar-group-label-and-menu-button-open-their-collapsibles-by-keyboard", check).await;
        let check = sidebar_rail_tooltip(&mut c).await;
        let check = pointer_away_after(&mut c, check).await;
        c.run_check("sidebar-rail-shows-its-tooltip-and-a-press-under-it-still-toggles", check).await;
        let check = sidebar_icon_tooltip(&mut c).await;
        let check = pointer_away_after(&mut c, check).await;
        c.run_check("sidebar-collapsed-to-icons-shows-a-menu-buttons-tooltip", check).await;
        let check = tooltip_disabled(&mut c).await;
        let check = pointer_away_after(&mut c, check).await;
        c.run_check("tooltip-not-shown-on-a-disabled-control", check).await;
        let check = dialog_opens_focusing_input(&mut c).await;
        c.run_check("dialog-opens-with-input-focused-and-typing-goes-there", check).await;
        let check = dialog_tab_cycles(&mut c).await;
        c.run_check("dialog-tab-cycles-every-stop-and-wraps", check).await;
        let check = dialog_escape_returns_focus(&mut c).await;
        c.run_check("dialog-escape-closes-and-focus-returns", check).await;
        let check = dialog_backdrop_returns_focus(&mut c).await;
        c.run_check("dialog-backdrop-press-closes-and-focus-returns", check).await;
        let check = dialog_blocks_press_beneath(&mut c).await;
        c.run_check("dialog-blocks-the-button-beneath-and-asks-to-dismiss", check).await;
        let check = dialog_stubborn(&mut c).await;
        c.run_check("dialog-handling-dismiss-stays-open-until-discard", check).await;
        let check = sticky_backdrop_press_keeps_it_open(&mut c).await;
        c.run_check("sticky-dialog-backdrop-press-keeps-it-open-and-blocks-beneath", check).await;
        let check = sticky_escape_still_closes(&mut c).await;
        c.run_check("sticky-dialog-escape-still-closes", check).await;
        let check = sticky_menu_outside_press_closes_menu_only(&mut c).await;
        c.run_check("sticky-dialog-menu-outside-press-closes-menu-only", check).await;
        let check = select_opens_on_down(&mut c).await;
        c.run_check("select-down-opens-highlighting-the-selection", check).await;
        let check = select_closed_trigger_keys(&mut c).await;
        c.run_check("select-closed-trigger-keys-match-radix", check).await;
        let check = select_press_opens_and_release_on_trigger_stays(&mut c).await;
        c.run_check("select-press-opens-release-on-trigger-stays-open", check).await;
        let check = select_press_drag_release_picks(&mut c).await;
        c.run_check("select-press-drag-release-picks-foot", check).await;
        let check = select_drag_off_and_release_closes(&mut c).await;
        c.run_check("select-dragged-release-outside-or-on-trigger-closes", check).await;
        let check = select_outside_press_reaches_nothing(&mut c).await;
        c.run_check("select-outside-press-closes-menu-only-reaches-nothing", check).await;
        let check = select_nav_skips_disabled(&mut c).await;
        c.run_check("select-nav-skips-disabled-and-does-not-wrap", check).await;
        let check = select_enter_picks(&mut c).await;
        c.run_check("select-enter-picks-fish-tells-owner-refocuses-trigger", check).await;
        let check = select_enter_keyup(&mut c).await;
        c.run_check("select-enter-key-up-does-not-reopen", check).await;
        let check = select_rechoose_same(&mut c).await;
        c.run_check("select-clicking-the-selected-option-tells-nobody", check).await;
        let check = select_escape(&mut c).await;
        c.run_check("select-escape-closes-without-change-refocuses-trigger", check).await;
        let check = select_space_keyboard_modality(&mut c).await;
        c.run_check("select-space-opens-and-picks-as-keyboard-input", check).await;
        let check = select_typeahead_open(&mut c).await;
        c.run_check("select-open-typeahead-f-f-cycles-to-foot", check).await;
        let check = select_typeahead_closed(&mut c).await;
        c.run_check("select-closed-typeahead-moves-the-selection", check).await;
        let check = select_in_dialog_escape(&mut c).await;
        c.run_check("select-in-dialog-escape-closes-menu-only", check).await;
        let check = select_in_dialog_backdrop(&mut c).await;
        c.run_check("select-in-dialog-backdrop-closes-menu-only", check).await;
        let check = select_in_dialog_option_press(&mut c).await;
        c.run_check("select-in-dialog-option-press-picks-and-dialog-stays", check).await;
        for corner in 0..4 {
            let check = popover_corner(&mut c, corner).await;
            c.run_check(&format!("popover-corner-{corner}-fits-and-focus-returns"), check).await;
        }
        let check = popover_outside_press(&mut c).await;
        c.run_check("popover-outside-press-closes-clicks-run-focus-stays", check).await;
        let check = popover_trigger_toggles(&mut c).await;
        c.run_check("popover-trigger-press-toggles", check).await;
        let check = popover_close_button(&mut c).await;
        c.run_check("popover-content-closes-itself", check).await;
        let check = command_filter(&mut c).await;
        c.run_check("command-spr-lists-split-right-highlighted", check).await;
        let check = command_nothing_matches(&mut c).await;
        c.run_check("command-nothing-matches-hides-headings", check).await;
        let check = command_wraps(&mut c).await;
        c.run_check("command-navigation-skips-disabled-and-wraps", check).await;
        let check = command_items_replaced(&mut c).await;
        c.run_check("command-items-replaced-keeps-the-named-highlight", check).await;
        let check = command_named_item_filtered_out(&mut c).await;
        c.run_check("command-named-item-filtered-out-falls-back-to-the-first-match", check).await;
        let check = command_rows_fill_the_width(&mut c).await;
        c.run_check("command-rows-fill-the-group-width-under-a-filter-border", check).await;
        let check = command_separator_spans_the_list(&mut c).await;
        c.run_check("command-separator-spans-the-list-between-groups", check).await;
        let check = command_enter_and_escape_inline(&mut c).await;
        c.run_check("command-inline-enter-confirms-escape-cancels", check).await;
        let check = command_item_menu_by_key(&mut c).await;
        c.run_check("command-shift-f10-opens-the-highlighted-items-menu-and-escape-gives-focus-back", check).await;
        let check = command_dialog(&mut c).await;
        c.run_check("command-in-dialog-escape-and-enter", check).await;
        let check = command_popover_hazard(&mut c).await;
        c.run_check("command-in-popover-enter-key-up-does-not-reopen", check).await;
        // Menus: everywhere, opened by key or from code.
        let check = context_menu_corner(&mut c).await;
        c.run_check("context-menu-opens-with-its-corner-at-200-40-highlighting-nothing", check).await;
        let check = context_menu_edges(&mut c).await;
        c.run_check("context-menu-near-the-edges-opens-left-of-the-pointer-and-stays-inside", check).await;
        let check = context_menu_keys(&mut c).await;
        c.run_check("context-menu-keys-skip-disabled-and-separators-without-wrapping", check).await;
        let check = context_menu_enter_selects(&mut c).await;
        c.run_check("context-menu-down-down-enter-selects-the-second-enabled-item", check).await;
        let check = context_menu_space_selects(&mut c).await;
        c.run_check("context-menu-space-selects-and-continues-a-typeahead-search", check).await;
        let check = context_menu_escape(&mut c).await;
        c.run_check("context-menu-escape-closes-and-focus-returns", check).await;
        let check = dropdown_keys(&mut c).await;
        c.run_check("dropdown-enter-space-down-open-below-the-trigger-other-keys-do-not", check).await;
        let check = dropdown_description(&mut c).await;
        c.run_check("dropdown-description-under-the-label-and-t-highlights-toolbox", check).await;
        let check = dropdown_long_menu(&mut c).await;
        c.run_check("dropdown-long-menu-fits-the-window-scrolls-and-keeps-the-highlight-in-view", check).await;
        // Menus: the pointer (Windows only).
        let check = context_menu_press_and_near_release(&mut c).await;
        c.run_check("context-menu-secondary-press-opens-at-the-pointer-release-within-10px-stays", check).await;
        let check = context_menu_one_gesture(&mut c).await;
        c.run_check("context-menu-press-drag-release-selects-the-item", check).await;
        let check = context_menu_hover_and_click(&mut c).await;
        c.run_check("context-menu-hover-highlights-click-selects", check).await;
        let check = context_menu_disabled_click(&mut c).await;
        c.run_check("context-menu-disabled-item-click-selects-nothing-stays-open", check).await;
        let check = context_menu_outside_press(&mut c).await;
        c.run_check("context-menu-outside-press-closes-reaches-nothing-focus-returns", check).await;
        let check = dropdown_trigger_toggles(&mut c).await;
        c.run_check("dropdown-trigger-press-opens-second-press-closes", check).await;
        let check = dropdown_drag_selects(&mut c).await;
        c.run_check("dropdown-press-drag-release-selects-the-third-item", check).await;
        let check = dropdown_enter_keyup(&mut c).await;
        c.run_check("dropdown-enter-key-up-does-not-reopen", check).await;
        // Tabs: the keys, everywhere.
        let check = tabs_arrow_activates(&mut c).await;
        c.run_check("tabs-right-on-the-second-of-four-activates-the-third-and-focus-follows", check).await;
        let check = tabs_wrap(&mut c).await;
        c.run_check("tabs-right-on-the-last-wraps-to-the-first-and-left-back", check).await;
        let check = tabs_disabled_skipped(&mut c).await;
        c.run_check("tabs-right-skips-a-disabled-trigger", check).await;
        let check = tabs_home_end(&mut c).await;
        c.run_check("tabs-home-end-pageup-pagedown-go-to-the-ends-other-keys-do-nothing", check).await;
        let check = tabs_one_stop(&mut c).await;
        c.run_check("tabs-each-list-is-one-tab-stop", check).await;
        let check = tabs_widths(&mut c).await;
        c.run_check("tabs-triggers-keep-between-their-min-and-max-width", check).await;
        let check = tabs_badge(&mut c).await;
        c.run_check("tabs-a-badge-keeps-the-trigger-height", check).await;
        // Tabs: what is drawn and the pointer (Windows only).
        let check = tabs_ring(&mut c).await;
        c.run_check("tabs-ring-paints-around-the-active-trigger-only", check).await;
        let check = tabs_owner_colours(&mut c).await;
        let check = pointer_away_after(&mut c, check).await;
        c.run_check("tabs-owner-colours-apply-to-active-and-inactive-triggers", check).await;
        let check = tabs_press_activates(&mut c).await;
        c.run_check("tabs-press-activates-and-moves-no-focus", check).await;
        let check = tabs_disabled_press(&mut c).await;
        c.run_check("tabs-press-on-a-disabled-trigger-does-nothing", check).await;
        let check = tabs_close_button(&mut c).await;
        let check = pointer_away_after(&mut c, check).await;
        c.run_check("tabs-close-button-closes-without-activating", check).await;
        let check = tabs_middle_click(&mut c).await;
        c.run_check("tabs-middle-press-asks-to-close-a-closable-trigger", check).await;
        let check = tabs_context_menu(&mut c).await;
        c.run_check("tabs-secondary-press-asks-for-the-trigger-menu", check).await;
        let check = tabs_drag(&mut c).await;
        let check = pointer_away_after(&mut c, check).await;
        c.run_check("tabs-drag-first-onto-third-moves-it-with-a-drop-bar", check).await;
        let check = tabs_tooltip(&mut c).await;
        let check = pointer_away_after(&mut c, check).await;
        c.run_check("tabs-trigger-tooltip-shows-on-hover", check).await;
        // Cards: the layout everywhere, what is drawn on Windows only.
        let check = card_headerless_fills(&mut c).await;
        c.run_check("card-without-a-header-content-fills-inside-the-border", check).await;
        let check = card_header_above_content(&mut c).await;
        c.run_check("card-header-row-along-the-top-inside-the-border", check).await;
        let check = card_default_colours(&mut c).await;
        c.run_check("card-default-colours-are-the-card-foreground-and-border-tokens", check).await;
        let check = card_owner_colours(&mut c).await;
        c.run_check("card-owner-colours-draw-card-and-header-whatever-the-tokens", check).await;
        let check = card_ring(&mut c).await;
        c.run_check("card-ring-is-a-band-outside-the-border-taking-no-room", check).await;
        let check = card_corners(&mut c).await;
        c.run_check("card-corners-show-the-surround-over-square-content", check).await;
        let check = textarea_line_keys(&mut c).await;
        c.run_check("textarea-shift-enter-breaks-the-line-and-up-down-keep-the-column", check).await;
        let check = prompt_enter_submits_and_blank_asks_nothing(&mut c).await;
        c.run_check("prompt-input-blank-enter-asks-nothing-then-enter-submits", check).await;
        let check = prompt_stop_while_streaming(&mut c).await;
        c.run_check("prompt-input-escape-and-the-stop-button-stop-while-streaming", check).await;
        let check = prompt_queue_row(&mut c).await;
        c.run_check("prompt-input-queue-row-buttons-are-stops-asking-the-owner", check).await;
        let check = prompt_reason_action(&mut c).await;
        c.run_check("prompt-input-reason-action-is-a-stop-asking-the-owner", check).await;
        let check = prompt_suggestions_and_footer(&mut c).await;
        c.run_check("prompt-input-suggestions-take-their-keys-and-the-footer-is-no-stop", check).await;
        let check = prompt_attachments_add_no_stops(&mut c).await;
        c.run_check("prompt-input-attachments-add-no-stops", check).await;
        let check = confirmation_space_on_reject(&mut c).await;
        c.run_check("confirmation-space-on-reject-asks-for-it-then-shows-the-outcome", check).await;
        let check = radio_group_login(&mut c).await;
        c.run_check("confirmation-described-actions-stack-and-a-disabled-one-is-no-stop", check).await;
        let check = confirmation_destructive_answered(&mut c).await;
        c.run_check("confirmation-destructive-answered-draws-in-the-default-tone", check).await;
        let check = alert_actions_ask_by_key(&mut c).await;
        c.run_check("alert-action-enter-asks-the-owner-by-key", check).await;
        let check = suggestion_after_the_prompt_input(&mut c).await;
        c.run_check("suggestion-is-the-stop-after-the-prompt-input-and-enter-asks-the-owner", check).await;
        let check = scroller_keeps_the_view_while_away(&mut c).await;
        c.run_check("message-scroller-item-added-while-away-keeps-the-view", check).await;
        let check = scroller_top_item_grows(&mut c).await;
        c.run_check("message-scroller-top-item-that-grows-keeps-the-view", check).await;
        let check = scroller_pages_up_to_the_top_row(&mut c).await;
        c.run_check("message-scroller-page-up-reaches-the-top-row", check).await;
        let check = response_paints(&mut c).await;
        c.run_check("response-and-code-block-paint-every-block-kind", check).await;
        let check = response_selects(&mut c).await;
        c.run_check("response-texts-record-for-selection-and-a-drag-selects", check).await;
        let check = code_block_copy_press(&mut c).await;
        c.run_check("code-block-copy-press-reports-the-text-and-keeps-focus", check).await;
        let check = table_pieces_join(&mut c).await;
        c.run_check("table-pieces-join-as-one-table", check).await;
        let check = message_parts_line_up(&mut c).await;
        c.run_check("message-parts-line-up", check).await;
        let check = code_block_label_one_line(&mut c).await;
        c.run_check("code-block-label-one-line", check).await;
        let check = text_paints_inside_its_box(&mut c).await;
        c.run_check("text-paints-inside-its-box", check).await;
        let check = prompt_reason_wraps(&mut c).await;
        c.run_check("prompt-reason-wraps", check).await;
        let check = tab_trigger_long_label_at_maximum_width(&mut c).await;
        c.run_check("tab-trigger-long-label-at-maximum-width", check).await;

        println!("--- {} ok, {} skipped, {} failed", c.ok, c.skipped, c.failed);
        let _ = std::io::stdout().flush();
        std::process::exit(if c.failed > 0 { 1 } else { 0 });
    }

    fn center(bounds: Bounds<Pixels>) -> Point<Pixels> {
        bounds.center()
    }

    /// A point on the backdrop above the centred dialog.
    fn backdrop_point(viewport: gpui::Size<Pixels>) -> Point<Pixels> {
        point(viewport.width / 2., px(24.))
    }

    // ---- tokens and controls ----

    async fn theme_switch(c: &mut Checker) -> Check {
        c.focus("theme").await?;
        c.key("space").await?;
        c.key_up("space").await?;
        let dark = c.with(|_, _, cx| cx.ui_theme().dark)?;
        ensure!(dark, "space on the Dark switch didn't make the dark set active");
        let primary = c.with(|_, _, cx| cx.ui_theme().primary)?;
        ensure!(primary == Tokens::neutral_dark().primary, "the dark set's primary isn't active");
        c.key("space").await?;
        c.key_up("space").await?;
        let dark = c.with(|_, _, cx| cx.ui_theme().dark)?;
        ensure!(!dark, "space again didn't bring the light set back");
        Ok(())
    }

    use brindle_ui::Tokens;
    use crate::Phase;

    /// The theme scope section's probes: inside the scope every phase reads
    /// the scope's set, beside and after it the window's, and no scope is
    /// left set once the frame is drawn.
    async fn theme_scope_phases(c: &mut Checker) -> Check {
        c.tick().await;
        let (window, left, readings) =
            c.with(|gallery, _, cx| (cx.window_theme(), cx.scoped_theme(), gallery.scope_readings.borrow().clone()))?;
        ensure!(left.is_none(), "a scope's set was left active after the frame: {left:?}");
        let scoped = if window.dark { Tokens::neutral_light() } else { Tokens::neutral_dark() };
        for (name, bg) in [("unscoped", window.background), ("scoped", scoped.background), ("after", window.background)] {
            let expected = vec![(Phase::Layout, bg), (Phase::Prepaint, bg), (Phase::Paint, bg)];
            let read = readings.get(name).cloned().unwrap_or_default();
            ensure!(read == expected, "the {name} probe read {read:?}, not {expected:?}");
        }
        Ok(())
    }

    /// The spec's "Menu with a token set": the context menu opened with the
    /// other neutral set is drawn on that set's popover surface, and opened
    /// without one on the window's.
    async fn theme_scope_menu(c: &mut Checker) -> Check {
        let check = theme_scope_menu_open(c).await;
        // Closed whatever the outcome (a skipped pixel read leaves it open).
        c.with(|gallery, window, cx| gallery.close_all(window, cx))?;
        c.tick().await;
        check
    }

    async fn theme_scope_menu_open(c: &mut Checker) -> Check {
        let window = c.with(|_, _, cx| cx.window_theme())?;
        let scoped = if window.dark { Tokens::neutral_light() } else { Tokens::neutral_dark() };
        let at = point(px(200.), px(40.));
        for (tokens, surface) in [(Some(scoped), scoped.popover), (None, window.popover)] {
            c.with(move |gallery, window, cx| gallery.open_context_menu_in(at, tokens, window, cx))?;
            c.tick().await;
            c.tick().await;
            let set = c.with(|gallery, _, cx| gallery.context_menu.read(cx).token_set().copied())?;
            ensure!(set == tokens, "the context menu holds {set:?}, not {tokens:?}");
            let bounds = menu_bounds(c, Which::Context)?;
            // Inside the border, in the padding beside the first item.
            let sample = point(bounds.left() + px(2.5), bounds.top() + px(8.));
            let shown = c.pixel(sample).await?;
            let expected = over(surface, surface);
            ensure!(near(shown, expected), "the menu's surface at {sample:?} is {shown:?}, not {expected:?}");
            c.with(|gallery, window, cx| gallery.close_all(window, cx))?;
            c.tick().await;
        }
        Ok(())
    }

    async fn button_mouse_click(c: &mut Checker) -> Check {
        let before = c.clicks("behind")?;
        let at = center(c.recorded("behind")?);
        c.press(at).await?;
        let after = c.clicks("behind")?;
        ensure!(after == before + 1, "a press and release ran the click {} times", after - before);
        ensure!(c.focused_name("behind")?, "the clicked button isn't focused");
        ensure!(c.modality()? == Modality::Pointer, "a pointer press left the modality on the keyboard (a ring would show)");
        Ok(())
    }

    async fn button_space_activates_once(c: &mut Checker) -> Check {
        // A pointer press first, so the key has a modality to change.
        let at = center(c.recorded("behind")?);
        c.press(at).await?;
        ensure!(c.modality()? == Modality::Pointer, "the press didn't set the pointer modality");
        let name = Gallery::button_name(ButtonVariant::Default, ButtonSize::Default);
        c.focus(&name).await?;
        let before = c.clicks(&name)?;
        c.key("space").await?;
        c.key_up("space").await?;
        let after = c.clicks(&name)?;
        ensure!(after == before + 1, "space ran the action {} times", after - before);
        ensure!(c.modality()? == Modality::Keyboard, "space on a button didn't count as keyboard input (no ring would show)");
        c.key("enter").await?;
        c.key_up("enter").await?;
        let after_enter = c.clicks(&name)?;
        ensure!(after_enter == after + 1, "enter ran the action {} times", after_enter - after);
        Ok(())
    }

    /// Space on a select's trigger and in its menu goes through the
    /// select's own key handling, which must count as keyboard input too.
    async fn select_space_keyboard_modality(c: &mut Checker) -> Check {
        let at = center(c.recorded("behind")?);
        c.press(at).await?;
        let shell = shell_focused(c).await?;
        c.key("space").await?;
        c.key_up("space").await?;
        ensure!(is_open(c, &shell)?, "space didn't open the menu");
        ensure!(c.modality()? == Modality::Keyboard, "space on the trigger didn't count as keyboard input");
        c.press(at).await?;
        ensure!(!is_open(c, &shell)?, "the outside press didn't close the menu");
        let trigger = trigger_handle(c, &shell)?;
        ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
        ensure!(c.modality()? == Modality::Pointer, "the outside press didn't set the pointer modality");
        c.key("down").await?;
        c.press(at).await?;
        // Opened by key, closed by the pointer; now a pick by space.
        c.key("space").await?;
        c.key_up("space").await?;
        c.key("down").await?;
        c.key("space").await?;
        c.key_up("space").await?;
        ensure!(!is_open(c, &shell)?, "space in the menu didn't pick");
        ensure!(selected(c, &shell)? == Some(1), "space didn't pick fish");
        ensure!(c.modality()? == Modality::Keyboard, "a pick by space didn't count as keyboard input");
        Ok(())
    }

    use brindle_ui::{ButtonSize, ButtonVariant};

    async fn button_disabled_inert(c: &mut Checker) -> Check {
        c.focus("behind").await?;
        let at = center(c.reveal("disabled").await?);
        c.press(at).await?;
        ensure!(c.clicks("disabled")? == 0, "a disabled button ran its action");
        ensure!(c.focused_name("behind")?, "pressing a disabled button moved focus");
        Ok(())
    }

    /// The icon-only sizes paint as shadcn's `size-9`, `size-8` and `size-6`
    /// squares: 2.25, 2 and 1.5 rem.
    async fn icon_button_sizes(c: &mut Checker) -> Check {
        let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
        for (size, rems) in [(ButtonSize::Icon, 2.25), (ButtonSize::IconSm, 2.), (ButtonSize::IconXs, 1.5)] {
            let bounds = c.reveal(&format!("size:{size:?}")).await?;
            let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let side = rems * rem;
            ensure!(
                (width - side).abs() < 0.5 && (height - side).abs() < 0.5,
                "{size:?} paints {width}x{height}, not {side}x{side} ({rems}rem)"
            );
        }
        Ok(())
    }

    async fn focus_visible(c: &mut Checker) -> Check {
        let at = center(c.recorded("behind")?);
        c.press(at).await?;
        ensure!(c.modality()? == Modality::Pointer, "a press didn't set the pointer modality");
        c.key("tab").await?;
        ensure!(c.modality()? == Modality::Keyboard, "a key didn't set the keyboard modality");
        // Tab moved on, to the control after the pressed button.
        let shell = c.with(|gallery, _, cx| gallery.shell.focus_handle(cx))?;
        ensure!(c.focused(&shell)?, "Tab after pressing a button didn't move focus to the next control");
        Ok(())
    }

    /// Tab from nothing focused reaches the first control and goes on;
    /// shift-Tab goes back and wraps from the first to the last. Without a
    /// focus scope over the gallery Tab moved nothing, so no control could
    /// show a ring for it.
    async fn tab_moves_focus(c: &mut Checker) -> Check {
        c.key("tab").await?;
        ensure!(c.focused_name("theme")?, "Tab with no control focused didn't focus the first control (the Dark switch)");
        c.key("tab").await?;
        ensure!(c.focused_name("open-dialog")?, "a second Tab didn't reach the Open dialog button");
        ensure!(c.modality()? == Modality::Keyboard, "tabbing didn't leave the keyboard modality (no ring would show)");
        c.key("shift-tab").await?;
        ensure!(c.focused_name("theme")?, "shift-Tab didn't go back to the Dark switch");
        c.key("shift-tab").await?;
        ensure!(c.focused_name("corner-3")?, "shift-Tab from the first control didn't wrap to the last");
        Ok(())
    }

    /// The controls whose ring [`ring_paints`] reads, by recorded name, in
    /// Tab order.
    const RING_CONTROLS: [(&str, &str); 6] = [
        ("theme", "a switch"),
        ("open-dialog", "a button"),
        ("command-popover", "a popover trigger"),
        ("shell", "a select trigger"),
        ("name-input", "an input"),
        ("checkbox", "a checkbox"),
    ];

    /// `fg` drawn over `bg`, as 8-bit RGB.
    fn over(fg: gpui::Hsla, bg: gpui::Hsla) -> [u8; 3] {
        let (fg, bg): (gpui::Rgba, gpui::Rgba) = (fg.into(), bg.into());
        let mix = |f: f32, b: f32| ((f * fg.a + b * (1. - fg.a)) * 255.).round() as u8;
        [mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b)]
    }

    fn near(a: [u8; 3], b: [u8; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 12)
    }

    /// Tab to each kind of control and read the window just outside its top
    /// edge: the ring's colour while it has focus, the background once Tab
    /// moves on. A ring the platform's renderer doesn't draw (as a box
    /// shadow with no blur wasn't, on Windows) fails here, where reading
    /// the modality alone passed.
    async fn ring_paints(c: &mut Checker) -> Check {
        let (background, ring) = c.with(|_, _, cx| {
            let t = &cx.ui_theme();
            (t.background, brindle_ui::focus_ring(t))
        })?;
        let (background, ring) = (over(background, background), over(ring, background));
        for (name, what) in RING_CONTROLS {
            let handle = c.with(move |gallery, _, cx| match name {
                "shell" => gallery.shell.focus_handle(cx),
                "name-input" => gallery.name.focus_handle(cx),
                _ => gallery.handle(name),
            })?;
            let mut tabs = 0;
            while !c.focused(&handle)? {
                ensure!(tabs < 80, "Tab never reached {what} ({name})");
                c.key("tab").await?;
                tabs += 1;
            }
            ensure!(c.modality()? == Modality::Keyboard, "tabbing to {what} left the pointer modality");
            let bounds = c.reveal(name).await?;
            let at = point(bounds.center().x, bounds.top() - px(1.5));
            let shown = c.pixel(at).await?;
            ensure!(
                near(shown, ring),
                "{what} ({name}) focused by Tab shows {shown:?} just above it at {at:?}, not the ring {ring:?} (background {background:?})"
            );
            c.key("tab").await?;
            let after = c.pixel(at).await?;
            ensure!(near(after, background), "the ring stayed on {what} ({name}) after Tab moved on: {after:?}");
        }
        Ok(())
    }

    async fn input_frame_press(c: &mut Checker) -> Check {
        let frame = c.reveal("name-input").await?;
        let input_focused =
            |c: &mut Checker| c.with(|gallery, window, cx| gallery.name.read(cx).focus_handle(cx).is_focused(window));
        // On the text input itself first.
        c.press(frame.center()).await?;
        if !input_focused(c)? {
            let focused = c.with(|_, window, cx| window.focused(cx).map(|handle| format!("{handle:?}")))?;
            fail!("a press on the text input at {:?} in {frame:?} didn't focus it (focused: {focused:?})", frame.center());
        }
        c.with(|_, window, cx| window.blur(cx))?;
        c.tick().await;
        // Then in the frame's right padding, past the text input.
        let at = point(frame.right() - px(6.), frame.center().y);
        c.press(at).await?;
        if !input_focused(c)? {
            let focused = c.with(|_, window, cx| window.focused(cx).map(|handle| format!("{handle:?}")))?;
            fail!("a press in the frame's padding at {at:?} in {frame:?} didn't focus the text input (focused: {focused:?})");
        }
        c.key("a").await?;
        let text = c.with(|gallery, _, cx| gallery.name.read(cx).text().to_string())?;
        ensure!(text == "a", "typing after the press gave {text:?}");
        c.with(|gallery, _, cx| gallery.name.update(cx, |input, cx| input.set_text("", cx)))?;
        Ok(())
    }

    async fn checkbox_space(c: &mut Checker) -> Check {
        c.focus("checkbox").await?;
        let before = c.with(|gallery, _, _| gallery.checked)?;
        c.key("space").await?;
        c.key_up("space").await?;
        let after = c.with(|gallery, _, _| gallery.checked)?;
        ensure!(after == !before, "space didn't ask the owner to flip the checkbox");
        c.key("enter").await?;
        c.key_up("enter").await?;
        let after_enter = c.with(|gallery, _, _| gallery.checked)?;
        ensure!(after_enter == after, "enter toggled the checkbox");
        c.key("space").await?;
        c.key_up("space").await?;
        let back = c.with(|gallery, _, _| gallery.checked)?;
        ensure!(back == before, "space again didn't flip it back");
        Ok(())
    }

    async fn switch_space_and_enter(c: &mut Checker) -> Check {
        c.focus("switch").await?;
        let before = c.with(|gallery, _, _| gallery.switched)?;
        c.key("space").await?;
        c.key_up("space").await?;
        let after = c.with(|gallery, _, _| gallery.switched)?;
        ensure!(after == !before, "space didn't ask the owner to flip the switch");
        c.key("space").await?;
        c.key_up("space").await?;
        ensure!(c.with(|gallery, _, _| gallery.switched)? == before, "space again didn't flip it back");
        // Enter too, as Radix's switch (a plain button) takes it, unlike a
        // checkbox.
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.with(|gallery, _, _| gallery.switched)? == !before, "enter didn't ask the owner to flip the switch");
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.with(|gallery, _, _| gallery.switched)? == before, "enter again didn't flip it back (or flipped twice)");
        Ok(())
    }

    async fn label_click_runs_the_switch(c: &mut Checker) -> Check {
        let before = c.with(|gallery, _, _| gallery.airplane)?;
        let at = center(c.reveal("airplane-label").await?);
        c.press(at).await?;
        ensure!(c.with(|gallery, _, _| gallery.airplane)? == !before, "a press on the label didn't run the switch's toggle");
        ensure!(c.focused_name("airplane")?, "a press on the label didn't focus its switch");
        c.press(at).await?;
        ensure!(c.with(|gallery, _, _| gallery.airplane)? == before, "a second press on the label didn't flip it back");
        Ok(())
    }

    async fn checkbox_disabled(c: &mut Checker) -> Check {
        c.focus("behind").await?;
        let at = center(c.reveal("checkbox-off").await?);
        c.press(at).await?;
        ensure!(c.clicks("checkbox-off")? == 0, "a disabled checkbox asked for a change");
        ensure!(c.focused_name("behind")?, "pressing a disabled checkbox moved focus");
        Ok(())
    }

    // ---- toggle and tooltip ----

    fn pressed(c: &mut Checker, name: &str) -> Result<bool, Failure> {
        let name = name.to_string();
        c.with(move |gallery, _, _| gallery.is_pressed(&name))
    }

    /// Space and enter on a focused toggle each ask the owner to flip it
    /// (Radix's toggle is a button), once per key, as keyboard input.
    async fn toggle_space_and_enter(c: &mut Checker) -> Check {
        c.focus("toggle").await?;
        let before = pressed(c, "toggle")?;
        let asked = c.clicks("toggle")?;
        c.key("space").await?;
        c.key_up("space").await?;
        ensure!(pressed(c, "toggle")? == !before, "space didn't ask the owner to flip the toggle");
        ensure!(c.modality()? == Modality::Keyboard, "space on a toggle didn't count as keyboard input");
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(pressed(c, "toggle")? == before, "enter didn't flip it back (or flipped it twice)");
        let asked = c.clicks("toggle")? - asked;
        ensure!(asked == 2, "two keys asked {asked} times");
        Ok(())
    }

    /// A click flips the toggle and focuses it as a pointer does. A click on
    /// a toggle without a focus handle flips it and leaves focus where it
    /// was, not on the gallery around it.
    async fn toggle_click(c: &mut Checker) -> Check {
        let at = center(c.reveal("toggle").await?);
        let before = pressed(c, "toggle")?;
        c.press(at).await?;
        ensure!(pressed(c, "toggle")? == !before, "a click didn't flip the toggle");
        ensure!(c.focused_name("toggle")?, "the clicked toggle isn't focused");
        ensure!(c.modality()? == Modality::Pointer, "a click left the keyboard modality (a ring would show)");
        let name = format!("toggle:{:?}:{:?}", ToggleVariant::Outline, ToggleSize::Sm);
        let at = center(c.reveal(&name).await?);
        let before = pressed(c, &name)?;
        c.press(at).await?;
        ensure!(pressed(c, &name)? == !before, "a click didn't flip the toggle without a focus handle");
        ensure!(c.focused_name("toggle")?, "a press on a toggle without a focus handle moved focus");
        Ok(())
    }

    /// A disabled toggle tracks no focus and has no key handler: space with
    /// its handle focused asks nothing.
    async fn toggle_disabled_keys(c: &mut Checker) -> Check {
        c.focus("toggle-off").await?;
        c.key("space").await?;
        c.key_up("space").await?;
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.clicks("toggle-off")? == 0, "a disabled toggle asked for a change from a key");
        Ok(())
    }

    async fn toggle_disabled_press(c: &mut Checker) -> Check {
        c.focus("behind").await?;
        let at = center(c.reveal("toggle-off").await?);
        c.press(at).await?;
        ensure!(c.clicks("toggle-off")? == 0, "a disabled toggle asked for a change");
        ensure!(c.focused_name("behind")?, "pressing a disabled toggle moved focus");
        Ok(())
    }

    /// Longer than gpui's 500 ms hover delay.
    const TOOLTIP_WAIT: Duration = Duration::from_millis(800);

    /// Where a tooltip shown for a pointer at `at` is sure to paint its
    /// background: gpui places it 1px below and right of the pointer, and
    /// this is inside its padding.
    fn tooltip_point(at: Point<Pixels>) -> Point<Pixels> {
        point(at.x + px(6.), at.y + px(4.))
    }

    /// The tooltip's background as the window shows it.
    fn tooltip_colour(c: &mut Checker) -> Result<[u8; 3], Failure> {
        c.with(|_, _, cx| {
            let t = &cx.ui_theme();
            over(brindle_ui::tooltip_style(t).background, t.background)
        })
    }

    /// Rests the pointer at `at` past the hover delay.
    async fn rest(c: &mut Checker, at: Point<Pixels>) -> Result<(), Failure> {
        c.hover(at).await?;
        c.cx.background_executor().timer(TOOLTIP_WAIT).await;
        c.tick().await;
        Ok(())
    }

    /// Moves the pointer to blank space, so no tooltip stays up for the
    /// next check's samples.
    async fn pointer_away(c: &mut Checker) -> Result<(), Failure> {
        let viewport = c.viewport()?;
        c.hover(point(viewport.width - px(40.), viewport.height / 2.)).await?;
        c.tick().await;
        Ok(())
    }

    /// [`pointer_away`] after a tooltip check, whatever its result; the
    /// check's own failure or skip wins over the move's.
    async fn pointer_away_after(c: &mut Checker, check: Check) -> Check {
        let away = pointer_away(c).await;
        check.and(away)
    }

    async fn tooltip_hover_and_press(c: &mut Checker) -> Check {
        let at = center(c.reveal("tip-new").await?);
        let tooltip = tooltip_colour(c)?;
        let sample = tooltip_point(at);
        let before = c.pixel(sample).await?;
        ensure!(!near(before, tooltip), "the tooltip's colour {tooltip:?} shows at {sample:?} before any hover");
        rest(c, at).await?;
        let shown = c.pixel(sample).await?;
        ensure!(near(shown, tooltip), "resting on the button showed {shown:?} at {sample:?}, not the tooltip {tooltip:?}");
        let clicks = c.clicks("tip-new")?;
        c.press(at).await?;
        ensure!(c.clicks("tip-new")? == clicks + 1, "the press under the tooltip didn't click the button");
        let after = c.pixel(sample).await?;
        ensure!(!near(after, tooltip), "the tooltip stayed up after a press ({after:?})");
        Ok(())
    }

    /// The trigger asks the owner for the toggled state on space and on
    /// enter, and the owner's state is what the sidebar draws.
    async fn sidebar_trigger_toggles(c: &mut Checker) -> Check {
        ensure!(c.with(|gallery, _, _| gallery.sidebar.open)?, "the sidebar doesn't start open");
        c.reveal("sidebar-frame").await?;
        c.focus("sidebar-trigger").await?;
        c.key("space").await?;
        c.key_up("space").await?;
        ensure!(!c.with(|gallery, _, _| gallery.sidebar.open)?, "space on the trigger didn't ask to collapse the sidebar");
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.with(|gallery, _, _| gallery.sidebar.open)?, "enter on the trigger didn't ask to open it again");
        Ok(())
    }

    /// Tab walks the menu's buttons and the action beside the first, and
    /// activates none; the arrow keys do nothing on a button.
    async fn sidebar_tab_walks_the_menu(c: &mut Checker) -> Check {
        c.reveal("sidebar-frame").await?;
        c.focus("sidebar-item-a").await?;
        for next in ["sidebar-item-a-action", "sidebar-item-b", "sidebar-item-sub"] {
            c.key("tab").await?;
            ensure!(c.focused_name(next)?, "Tab didn't reach {next}");
        }
        c.key("down").await?;
        ensure!(c.focused_name("sidebar-item-sub")?, "down moved focus off a menu button");
        for name in ["sidebar-item-a", "sidebar-item-a-action", "sidebar-item-b"] {
            ensure!(c.clicks(name)? == 0, "tabbing activated {name}");
        }
        c.key("shift-tab").await?;
        ensure!(c.focused_name("sidebar-item-b")?, "shift-Tab didn't go back to the second item");
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.clicks("sidebar-item-b")? == 1, "enter on a menu button didn't activate it once");
        Ok(())
    }

    /// Enter and space on the group's label and on the settings menu
    /// button ask their collapsibles to open and close, and the stops
    /// follow what the owner shows.
    async fn sidebar_collapsibles_open_by_keyboard(c: &mut Checker) -> Check {
        c.reveal("sidebar-frame").await?;
        c.focus("sidebar-group-label").await?;
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.with(|gallery, _, _| gallery.sidebar_group_open)?, "enter on the group label didn't open its group");
        c.key("tab").await?;
        ensure!(c.focused_name("sidebar-project")?, "Tab didn't reach the opened group's first item");
        c.focus("sidebar-group-label").await?;
        c.key("space").await?;
        c.key_up("space").await?;
        ensure!(!c.with(|gallery, _, _| gallery.sidebar_group_open)?, "space on the group label didn't close its group");
        c.focus("sidebar-item-sub").await?;
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.with(|gallery, _, _| gallery.sidebar_sub_open)?, "enter on the menu button didn't open its sub-menu");
        c.key("tab").await?;
        ensure!(c.focused_name("sidebar-sub-a")?, "Tab didn't reach the opened sub-menu's first link");
        c.focus("sidebar-item-sub").await?;
        c.key("space").await?;
        c.key_up("space").await?;
        ensure!(!c.with(|gallery, _, _| gallery.sidebar_sub_open)?, "space on the menu button didn't close its sub-menu");
        Ok(())
    }

    /// Resting on the expanded sidebar's rail shows the `Toggle Sidebar`
    /// tooltip (drawn, so read from the window's pixels), and a press under
    /// it hides it and still asks to collapse the sidebar.
    async fn sidebar_rail_tooltip(c: &mut Checker) -> Check {
        c.with(|gallery, _, cx| {
            gallery.sidebar.open = true;
            cx.notify();
        })?;
        c.tick().await;
        let frame = c.reveal("sidebar-frame").await?;
        // The frame's border, then the sidebar's 16rem: the rail is centred on that edge.
        let at = point(frame.left() + px(1. + 256.), frame.center().y);
        let tooltip = tooltip_colour(c)?;
        let sample = tooltip_point(at);
        let before = c.pixel(sample).await?;
        ensure!(!near(before, tooltip), "the tooltip's colour shows at {sample:?} before any hover");
        rest(c, at).await?;
        let shown = c.pixel(sample).await?;
        ensure!(near(shown, tooltip), "resting on the rail showed {shown:?} at {sample:?}, not the tooltip {tooltip:?}");
        c.press(at).await?;
        let collapsed = c.with(|gallery, _, _| !gallery.sidebar.open)?;
        let after = c.pixel(sample).await?;
        c.with(|gallery, _, cx| {
            gallery.sidebar.open = true;
            cx.notify();
        })?;
        ensure!(collapsed, "the press under the tooltip didn't ask to collapse the sidebar");
        ensure!(!near(after, tooltip), "the tooltip stayed up after a press ({after:?})");
        Ok(())
    }

    /// Collapsed to icons, resting on a menu button shows its tooltip
    /// (drawn, so read from the window's pixels).
    async fn sidebar_icon_tooltip(c: &mut Checker) -> Check {
        c.reveal("sidebar-frame").await?;
        c.with(|gallery, _, cx| {
            gallery.sidebar.open = false;
            cx.notify();
        })?;
        c.tick().await;
        let frame = c.reveal("sidebar-frame").await?;
        // The frame's border, the group's padding, then the middle of the
        // first 2rem button (the label and the action are hidden collapsed).
        let at = point(frame.left() + px(1. + 8. + 16.), frame.top() + px(1. + 8. + 16.));
        let tooltip = tooltip_colour(c)?;
        let sample = tooltip_point(at);
        let before = c.pixel(sample).await?;
        ensure!(!near(before, tooltip), "the tooltip's colour shows at {sample:?} before any hover");
        rest(c, at).await?;
        let shown = c.pixel(sample).await?;
        ensure!(near(shown, tooltip), "resting on the icon button showed {shown:?}, not the tooltip {tooltip:?}");
        Ok(())
    }

    async fn tooltip_escape(c: &mut Checker) -> Check {
        let at = center(c.reveal("tip-find").await?);
        let tooltip = tooltip_colour(c)?;
        let sample = tooltip_point(at);
        rest(c, at).await?;
        let shown = c.pixel(sample).await?;
        ensure!(near(shown, tooltip), "resting on the button showed {shown:?}, not the tooltip {tooltip:?}");
        c.key("escape").await?;
        let after = c.pixel(sample).await?;
        ensure!(!near(after, tooltip), "the tooltip stayed up after Escape ({after:?})");
        Ok(())
    }

    async fn tooltip_disabled(c: &mut Checker) -> Check {
        let at = center(c.reveal("tip-disabled").await?);
        let tooltip = tooltip_colour(c)?;
        let sample = tooltip_point(at);
        rest(c, at).await?;
        let shown = c.pixel(sample).await?;
        ensure!(!near(shown, tooltip), "a disabled button showed a tooltip ({shown:?})");
        Ok(())
    }

    use brindle_ui::{ToggleSize, ToggleVariant};

    // ---- dialog ----

    /// Opens the demo dialog from its button with the keyboard and returns
    /// the view.
    async fn open_dialog(c: &mut Checker, stubborn: bool) -> Result<Entity<super::DemoDialog>, Failure> {
        let opener = if stubborn { "open-stubborn" } else { "open-dialog" };
        c.focus(opener).await?;
        c.key("enter").await?;
        c.key_up("enter").await?;
        let view = c.with(|gallery, _, _| gallery.dialog.view().cloned())?;
        let Some(view) = view else { fail!("enter on {opener} didn't open the dialog") };
        ensure!(c.layers()? == 1, "the dialog isn't the one open layer ({} open)", c.layers()?);
        Ok(view)
    }

    async fn dialog_opens_focusing_input(c: &mut Checker) -> Check {
        let dialog = open_dialog(c, false).await?;
        let name = c.read(&dialog, |dialog, _| dialog.name.clone())?;
        let input = c.read(&name, |input, cx| input.focus_handle(cx))?;
        ensure!(c.focused(&input)?, "the dialog's input isn't focused on open");
        c.key("a").await?;
        c.key("b").await?;
        let text = c.with(move |_, _, cx| name.read(cx).text().to_string())?;
        ensure!(text == "ab", "typing into the opened dialog gave {text:?}");
        Ok(())
    }

    async fn dialog_tab_cycles(c: &mut Checker) -> Check {
        let dialog = open_dialog(c, false).await?;
        let stops = c.with({
            let dialog = dialog.clone();
            move |_, _, cx| {
                let d = dialog.read(cx);
                vec![
                    ("name", d.name.focus_handle(cx)),
                    ("shell", d.shell.focus_handle(cx)),
                    ("cancel", d.cancel.clone()),
                    ("save", d.save.clone()),
                    ("close", d.close.clone()),
                ]
            }
        })?;
        ensure!(c.focused(&stops[0].1)?, "focus doesn't start on the input");
        for (ix, (name, handle)) in stops.iter().enumerate().skip(1) {
            c.key("tab").await?;
            ensure!(c.focused(handle)?, "tab {ix} didn't reach {name}");
        }
        c.key("tab").await?;
        ensure!(c.focused(&stops[0].1)?, "tab from the last stop didn't wrap to the input");
        c.key("shift-tab").await?;
        ensure!(c.focused(&stops[4].1)?, "shift-tab from the first stop didn't wrap to the close button");
        c.key("shift-tab").await?;
        ensure!(c.focused(&stops[3].1)?, "shift-tab didn't move back to save");
        ensure!(c.modality()? == Modality::Keyboard, "tabbing didn't leave the keyboard modality (no ring)");
        Ok(())
    }

    async fn dialog_escape_returns_focus(c: &mut Checker) -> Check {
        open_dialog(c, false).await?;
        c.key("escape").await?;
        ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "escape didn't close the dialog");
        ensure!(c.layers()? == 0, "a layer is still open");
        ensure!(c.focused_name("open-dialog")?, "focus didn't return to the opener");
        Ok(())
    }

    async fn dialog_backdrop_returns_focus(c: &mut Checker) -> Check {
        open_dialog(c, false).await?;
        let viewport = c.viewport()?;
        c.press(backdrop_point(viewport)).await?;
        ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "a backdrop press didn't close the dialog");
        ensure!(c.focused_name("open-dialog")?, "focus didn't return to the opener");
        Ok(())
    }

    async fn dialog_blocks_press_beneath(c: &mut Checker) -> Check {
        let behind = c.recorded("behind")?;
        let before = c.clicks("behind")?;
        let dialog = open_dialog(c, true).await?;
        c.press(center(behind)).await?;
        ensure!(c.clicks("behind")? == before, "the button beneath the backdrop ran its action");
        let (open, requests) = c.with({
            let dialog = dialog.clone();
            move |gallery, _, cx| (gallery.dialog.is_open(), dialog.read(cx).dismiss_requests)
        })?;
        ensure!(open, "the stubborn dialog closed on a backdrop press");
        ensure!(requests == 1, "the dialog was asked to dismiss {requests} times, not once");
        Ok(())
    }

    /// Opens the sticky dialog (its slot ignores backdrop presses) from its
    /// button with the keyboard and returns the view.
    async fn open_sticky(c: &mut Checker) -> Result<Entity<super::DemoDialog>, Failure> {
        c.focus("open-sticky").await?;
        c.key("enter").await?;
        c.key_up("enter").await?;
        let view = c.with(|gallery, _, _| gallery.sticky_dialog.view().cloned())?;
        let Some(view) = view else { fail!("enter on open-sticky didn't open the dialog") };
        ensure!(c.layers()? == 1, "the dialog isn't the one open layer ({} open)", c.layers()?);
        Ok(view)
    }

    async fn sticky_backdrop_press_keeps_it_open(c: &mut Checker) -> Check {
        let behind = c.recorded("behind")?;
        let before = c.clicks("behind")?;
        open_sticky(c).await?;
        let focus = c.with(|_, window, cx| window.focused(cx))?;
        ensure!(focus.is_some(), "nothing has focus in the open dialog");
        let viewport = c.viewport()?;
        c.press(backdrop_point(viewport)).await?;
        ensure!(c.with(|gallery, _, _| gallery.sticky_dialog.is_open())?, "a backdrop press closed the dialog");
        ensure!(c.layers()? == 1, "{} layers open, expected the dialog alone", c.layers()?);
        // Focus stays where it was.
        ensure!(c.with(|_, window, cx| window.focused(cx))? == focus, "the backdrop press moved focus");
        // The backdrop still blocks the pointer.
        c.press(center(behind)).await?;
        ensure!(c.clicks("behind")? == before, "the button beneath the backdrop ran its action");
        ensure!(c.with(|gallery, _, _| gallery.sticky_dialog.is_open())?, "the dialog closed");
        Ok(())
    }

    async fn sticky_escape_still_closes(c: &mut Checker) -> Check {
        open_sticky(c).await?;
        c.key("escape").await?;
        ensure!(!c.with(|gallery, _, _| gallery.sticky_dialog.is_open())?, "escape didn't close the dialog");
        ensure!(c.layers()? == 0, "a layer is still open");
        ensure!(c.focused_name("open-sticky")?, "focus didn't return to the opener");
        Ok(())
    }

    async fn sticky_menu_outside_press_closes_menu_only(c: &mut Checker) -> Check {
        let dialog = open_sticky(c).await?;
        let (shell, bounds) = c.read(&dialog, |dialog, _| (dialog.shell.clone(), dialog.shell_bounds.get()))?;
        let Some(trigger) = bounds else { fail!("the dialog's select recorded no painted bounds") };
        c.key("tab").await?;
        c.key("down").await?;
        ensure!(c.layers()? == 2, "the menu didn't open over the dialog");
        // The dialog's own body, in the name row above the select.
        let in_body = Point { x: trigger.origin.x + px(8.), y: trigger.origin.y - px(30.) };
        c.press(in_body).await?;
        ensure!(!is_open(c, &shell)?, "the press in the dialog's body didn't close the menu");
        ensure!(c.with(|gallery, _, _| gallery.sticky_dialog.is_open())?, "the dialog closed with the menu");
        ensure!(c.layers()? == 1, "{} layers open, expected the dialog alone", c.layers()?);
        Ok(())
    }

    async fn dialog_stubborn(c: &mut Checker) -> Check {
        let dialog = open_dialog(c, true).await?;
        c.key("escape").await?;
        let (open, warned) = c.with({
            let dialog = dialog.clone();
            move |gallery, _, cx| (gallery.dialog.is_open(), dialog.read(cx).warned)
        })?;
        ensure!(open, "escape closed a dialog that handles Dismiss itself");
        ensure!(warned, "the dialog didn't show its warning");
        // Discard is now a stop; it closes the dialog.
        let discard = c.with({
            let dialog = dialog.clone();
            move |_, _, cx| dialog.read(cx).discard.clone()
        })?;
        c.focus_handle(&discard).await?;
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "Discard didn't close the dialog");
        ensure!(c.focused_name("open-stubborn")?, "focus didn't return to the opener");
        Ok(())
    }

    // ---- select ----

    /// Focuses the gallery's shell select, with `bash` selected.
    async fn shell_focused(c: &mut Checker) -> Result<Entity<Select>, Failure> {
        let shell = c.with(|gallery, _, cx| {
            gallery.shell.update(cx, |select, cx| select.set_selected(Some(0), cx));
            gallery.shell.clone()
        })?;
        let handle = trigger_handle(c, &shell)?;
        c.focus_handle(&handle).await?;
        Ok(shell)
    }

    fn trigger_handle(c: &mut Checker, select: &Entity<Select>) -> Result<FocusHandle, Failure> {
        c.read(select, |select, cx| select.focus_handle(cx))
    }

    fn highlighted(c: &mut Checker, select: &Entity<Select>) -> Result<Option<usize>, Failure> {
        let select = select.clone();
        c.with(move |_, _, cx| select.read(cx).highlighted(cx))
    }

    fn selected(c: &mut Checker, select: &Entity<Select>) -> Result<Option<usize>, Failure> {
        let select = select.clone();
        c.with(move |_, _, cx| select.read(cx).selected())
    }

    fn is_open(c: &mut Checker, select: &Entity<Select>) -> Result<bool, Failure> {
        let select = select.clone();
        c.with(move |_, _, cx| select.read(cx).is_open())
    }

    fn changes(c: &mut Checker) -> Result<Vec<usize>, Failure> {
        c.with(|gallery, _, _| gallery.shell_changes.clone())
    }

    async fn select_opens_on_down(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        c.key("down").await?;
        ensure!(is_open(c, &shell)?, "down didn't open the menu");
        ensure!(c.layers()? == 1, "the menu isn't a layer");
        ensure!(highlighted(c, &shell)? == Some(0), "the selection (bash) isn't highlighted");
        Ok(())
    }

    /// The closed trigger's key table, as in Radix: enter, space, up and
    /// down open the menu on the selected option; left, right, home and end
    /// do nothing (no menu, no change, focus stays on the trigger). The
    /// selection is fish, so "on the selected option" isn't the first one.
    async fn select_closed_trigger_keys(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        c.with(|gallery, _, cx| gallery.shell.update(cx, |select, cx| select.set_selected(Some(1), cx)))?;
        let trigger = trigger_handle(c, &shell)?;
        let before = changes(c)?;
        for (key, opens) in [
            ("enter", true),
            ("space", true),
            ("up", true),
            ("down", true),
            ("left", false),
            ("right", false),
            ("home", false),
            ("end", false),
        ] {
            c.focus_handle(&trigger).await?;
            c.key(key).await?;
            let open = is_open(c, &shell)?;
            ensure!(open == opens, "{key}: the menu is {}", if open { "open" } else { "closed" });
            if opens {
                let highlight = highlighted(c, &shell)?;
                ensure!(highlight == Some(1), "{key}: the menu highlights {highlight:?}, not the selection (fish)");
                c.key("escape").await?;
                ensure!(!is_open(c, &shell)?, "escape after {key} didn't close the menu");
            } else {
                ensure!(c.focused(&trigger)?, "{key} moved focus off the trigger");
            }
            ensure!(selected(c, &shell)? == Some(1), "{key} changed the selection");
            ensure!(changes(c)? == before, "{key}: the owner heard {:?}", &changes(c)?[before.len()..]);
        }
        Ok(())
    }

    /// Radix's pointer: the trigger opens on the press, and a release that
    /// didn't move (over the trigger) leaves the menu open on the selection.
    /// A second press, on the trigger the menu's layer now covers, is an
    /// outside press: it closes the menu and doesn't reopen it.
    async fn select_press_opens_and_release_on_trigger_stays(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        let before = changes(c)?;
        let at = center(c.recorded("shell")?);
        c.press(at).await?;
        ensure!(is_open(c, &shell)?, "a press and release on the trigger didn't leave the menu open");
        ensure!(highlighted(c, &shell)? == Some(0), "the menu doesn't highlight the selection (bash)");
        c.press(at).await?;
        ensure!(!is_open(c, &shell)?, "a press on the trigger of an open menu didn't close it");
        ensure!(c.layers()? == 0, "{} layers open after the second press", c.layers()?);
        ensure!(selected(c, &shell)? == Some(0) && changes(c)? == before, "the presses changed the selection");
        let trigger = trigger_handle(c, &shell)?;
        ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
        Ok(())
    }

    /// One gesture: press on the trigger, drag onto foot, release. The
    /// row is found first with the menu opened by key, since a search by
    /// hovering would need the button up.
    async fn select_press_drag_release_picks(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        let before = changes(c)?.len();
        let trigger = c.recorded("shell")?;
        c.key("down").await?;
        let row = c.option_row(&shell, trigger, 2).await?;
        c.key("escape").await?;
        ensure!(!is_open(c, &shell)?, "escape didn't close the menu opened to find the row");
        c.drag(center(trigger), row).await?;
        ensure!(!is_open(c, &shell)?, "the release over foot didn't close the menu");
        ensure!(selected(c, &shell)? == Some(2), "the gesture didn't pick foot");
        let changes = changes(c)?;
        ensure!(changes[before..] == [2], "the owner heard {:?}", &changes[before..]);
        let handle = trigger_handle(c, &shell)?;
        ensure!(c.focused(&handle)?, "focus didn't return to the trigger");
        Ok(())
    }

    /// The gesture dragged off the menu onto a button and released there:
    /// the menu closes without a change, and the button isn't clicked. As
    /// in Radix, the same goes for a release over the trigger itself once
    /// the pointer moved more than 10px.
    async fn select_drag_off_and_release_closes(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        let before = changes(c)?;
        let clicks = c.clicks("behind")?;
        let bounds = c.recorded("shell")?;
        let behind = center(c.recorded("behind")?);
        c.drag(center(bounds), behind).await?;
        ensure!(!is_open(c, &shell)?, "the release away from the menu didn't close it");
        ensure!(selected(c, &shell)? == Some(0) && changes(c)? == before, "the release changed the selection");
        ensure!(c.clicks("behind")? == clicks, "the release clicked the button under it");
        // Along the trigger, well past 10px, and released on it.
        let y = bounds.center().y;
        let (from, to) = (point(bounds.left() + px(8.), y), point(bounds.right() - px(8.), y));
        ensure!(to.x - from.x > px(20.), "the trigger is too narrow to drag along");
        c.drag(from, to).await?;
        ensure!(!is_open(c, &shell)?, "a dragged release over the trigger didn't close the menu");
        ensure!(selected(c, &shell)? == Some(0) && changes(c)? == before, "the release changed the selection");
        Ok(())
    }

    /// While the menu is open its layer blocks the pointer outside it: a
    /// press on a button only closes the menu (Radix's
    /// `disableOutsidePointerEvents`).
    async fn select_outside_press_reaches_nothing(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        c.key("down").await?;
        ensure!(is_open(c, &shell)?, "down didn't open the menu");
        let before = c.clicks("behind")?;
        let at = center(c.recorded("behind")?);
        c.press(at).await?;
        ensure!(!is_open(c, &shell)?, "the outside press didn't close the menu");
        ensure!(c.clicks("behind")? == before, "the outside press clicked the button beneath");
        let trigger = trigger_handle(c, &shell)?;
        ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
        ensure!(!c.focused_name("behind")?, "the button beneath took focus");
        Ok(())
    }

    async fn select_nav_skips_disabled(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        c.key("down").await?;
        // bash, fish, foot, zsh (disabled), nu
        for (key, expected) in [("down", 1), ("down", 2), ("down", 4), ("down", 4), ("home", 0), ("end", 4), ("up", 2)] {
            c.key(key).await?;
            let highlight = highlighted(c, &shell)?;
            ensure!(highlight == Some(expected), "{key} highlighted {highlight:?}, expected {expected}");
        }
        Ok(())
    }

    async fn select_enter_picks(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        let before = changes(c)?.len();
        c.key("down").await?;
        c.key("down").await?;
        ensure!(highlighted(c, &shell)? == Some(1), "down didn't highlight fish");
        c.key("enter").await?;
        ensure!(!is_open(c, &shell)?, "enter didn't close the menu");
        ensure!(selected(c, &shell)? == Some(1), "fish isn't selected");
        let changes = changes(c)?;
        ensure!(changes.len() == before + 1 && changes.last() == Some(&1), "the owner heard {:?}", &changes[before..]);
        let trigger = trigger_handle(c, &shell)?;
        ensure!(c.focused(&trigger)?, "the trigger isn't focused after the pick");
        Ok(())
    }

    async fn select_enter_keyup(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        c.key("down").await?;
        c.key("enter").await?;
        ensure!(!is_open(c, &shell)?, "enter didn't close the menu");
        if !c.key_up("enter").await? {
            return Err(Failure::Skip(NO_KEY_UP.to_string()));
        }
        ensure!(!is_open(c, &shell)?, "the enter key-up reopened the menu through a keyboard click");
        ensure!(c.layers()? == 0, "a layer is open after the key-up");
        Ok(())
    }

    async fn select_rechoose_same(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        let before = changes(c)?;
        c.key("down").await?;
        let trigger = c.recorded("shell")?;
        let at = c.option_row(&shell, trigger, 0).await?;
        c.press(at).await?;
        ensure!(!is_open(c, &shell)?, "clicking the selected option didn't close the menu");
        ensure!(selected(c, &shell)? == Some(0), "the selection changed");
        ensure!(changes(c)? == before, "the owner was told of a change");
        Ok(())
    }

    async fn select_escape(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        let before = changes(c)?;
        c.key("down").await?;
        c.key("down").await?;
        c.key("escape").await?;
        ensure!(!is_open(c, &shell)?, "escape didn't close the menu");
        ensure!(selected(c, &shell)? == Some(0), "escape changed the selection");
        ensure!(changes(c)? == before, "the owner was told of a change");
        let trigger = trigger_handle(c, &shell)?;
        ensure!(c.focused(&trigger)?, "the trigger isn't focused after escape");
        Ok(())
    }

    async fn select_typeahead_open(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        c.key("down").await?;
        c.key("f").await?;
        ensure!(highlighted(c, &shell)? == Some(1), "f didn't highlight fish");
        c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
        c.key("f").await?;
        ensure!(highlighted(c, &shell)? == Some(2), "f again, later, didn't cycle to foot");
        c.key("escape").await?;
        Ok(())
    }

    async fn select_typeahead_closed(c: &mut Checker) -> Check {
        let shell = shell_focused(c).await?;
        let before = changes(c)?.len();
        c.key("f").await?;
        ensure!(!is_open(c, &shell)?, "typing opened the menu");
        ensure!(selected(c, &shell)? == Some(1), "f didn't select fish");
        c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
        c.key("f").await?;
        ensure!(selected(c, &shell)? == Some(2), "f again, later, didn't select foot");
        let changes = changes(c)?;
        ensure!(changes[before..] == [1, 2], "the owner heard {:?}", &changes[before..]);
        Ok(())
    }

    async fn select_in_dialog_escape(c: &mut Checker) -> Check {
        let dialog = open_dialog(c, false).await?;
        let shell = c.read(&dialog, |dialog, _| dialog.shell.clone())?;
        c.key("tab").await?;
        let trigger = trigger_handle(c, &shell)?;
        ensure!(c.focused(&trigger)?, "tab didn't reach the dialog's select");
        c.key("down").await?;
        ensure!(is_open(c, &shell)?, "down didn't open the menu in the dialog");
        ensure!(c.layers()? == 2, "the menu isn't a second layer ({} open)", c.layers()?);
        c.key("escape").await?;
        ensure!(!is_open(c, &shell)?, "escape didn't close the menu");
        ensure!(c.with(|gallery, _, _| gallery.dialog.is_open())?, "escape closed the dialog too");
        ensure!(c.layers()? == 1, "the dialog isn't the one layer left");
        ensure!(c.focused(&trigger)?, "focus didn't return to the select's trigger");
        c.key("escape").await?;
        ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "a second escape didn't close the dialog");
        Ok(())
    }

    async fn select_in_dialog_backdrop(c: &mut Checker) -> Check {
        let dialog = open_dialog(c, false).await?;
        let shell = c.read(&dialog, |dialog, _| dialog.shell.clone())?;
        c.key("tab").await?;
        c.key("down").await?;
        ensure!(c.layers()? == 2, "the menu didn't open over the dialog");
        let viewport = c.viewport()?;
        c.press(backdrop_point(viewport)).await?;
        ensure!(!is_open(c, &shell)?, "the backdrop press didn't close the menu");
        ensure!(c.with(|gallery, _, _| gallery.dialog.is_open())?, "the backdrop press closed the dialog too");
        ensure!(c.layers()? == 1, "{} layers open, expected the dialog alone", c.layers()?);
        Ok(())
    }

    async fn select_in_dialog_option_press(c: &mut Checker) -> Check {
        let dialog = open_dialog(c, false).await?;
        let (shell, bounds) = c.read(&dialog, |dialog, _| (dialog.shell.clone(), dialog.shell_bounds.get()))?;
        let Some(trigger_bounds) = bounds else { fail!("the dialog's select recorded no painted bounds") };
        c.key("tab").await?;
        c.key("down").await?;
        let trigger = trigger_handle(c, &shell)?;
        let at = c.option_row(&shell, trigger_bounds, 2).await?;
        c.press(at).await?;
        ensure!(!is_open(c, &shell)?, "the press didn't close the menu");
        ensure!(selected(c, &shell)? == Some(2), "foot wasn't chosen");
        ensure!(c.with(|gallery, _, _| gallery.dialog.is_open())?, "the dialog closed");
        ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
        Ok(())
    }

    // ---- popover ----

    async fn popover_corner(c: &mut Checker, corner: usize) -> Check {
        let name = format!("corner-{corner}");
        c.focus(&name).await?;
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.layers()? == 1, "enter on the trigger didn't open the popover ({} layers)", c.layers()?);
        let panel = c.with(move |gallery, _, _| gallery.corners[corner].get())?;
        let Some(panel) = panel else { fail!("the popover's panel recorded no bounds") };
        let trigger = c.recorded(&name)?;
        let viewport = c.viewport()?;
        let margin = px(8.);
        ensure!(
            panel.left() >= margin
                && panel.top() >= margin
                && panel.right() <= viewport.width - margin
                && panel.bottom() <= viewport.height - margin,
            "the panel {panel:?} leaves the window less its margin ({viewport:?})"
        );
        if corner < 2 {
            ensure!(panel.top() >= trigger.bottom(), "a top-edge popover {panel:?} isn't below its trigger {trigger:?}");
        } else {
            ensure!(panel.bottom() <= trigger.top(), "a bottom-edge popover {panel:?} didn't flip above its trigger {trigger:?}");
        }
        ensure!(c.modality()? == Modality::Keyboard, "opening by key didn't keep the keyboard modality");
        c.key("escape").await?;
        ensure!(c.layers()? == 0, "escape didn't close the popover");
        ensure!(c.focused_name(&name)?, "focus didn't return to the trigger");
        Ok(())
    }

    async fn popover_outside_press(c: &mut Checker) -> Check {
        c.focus("corner-0").await?;
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.layers()? == 1, "the popover didn't open");
        let before = c.clicks("behind")?;
        let at = center(c.recorded("behind")?);
        c.press(at).await?;
        ensure!(c.layers()? == 0, "an outside press didn't close the popover");
        ensure!(c.clicks("behind")? == before + 1, "the pressed control didn't run its click");
        ensure!(c.focused_name("corner-0")?, "focus didn't return to the trigger (design.md: the restore is unconditional)");
        Ok(())
    }

    async fn popover_trigger_toggles(c: &mut Checker) -> Check {
        let at = center(c.recorded("corner-1")?);
        c.press(at).await?;
        ensure!(c.layers()? == 1, "a press on the trigger didn't open the popover");
        c.press(at).await?;
        ensure!(c.layers()? == 0, "a press on the trigger didn't close the open popover (or reopened it on release)");
        c.tick().await;
        ensure!(c.layers()? == 0, "the popover reopened after the release");
        c.press(at).await?;
        ensure!(c.layers()? == 1, "a third press didn't open it again");
        Ok(())
    }

    async fn popover_close_button(c: &mut Checker) -> Check {
        c.focus("corner-2").await?;
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.layers()? == 1, "the popover didn't open");
        // The content's first stop, its Close button, has focus.
        let trigger = c.handle("corner-2")?;
        ensure!(!c.focused(&trigger)?, "focus stayed on the trigger instead of moving into the popover");
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.layers()? == 0, "enter on the content's Close didn't close the popover, or the key-up reopened it");
        ensure!(c.focused(&trigger)?, "focus didn't return to the trigger");
        Ok(())
    }

    // ---- command ----

    async fn command_focused(c: &mut Checker) -> Result<Entity<brindle_ui::Command>, Failure> {
        let command = c.with(|gallery, _, cx| {
            gallery.command.update(cx, |command, cx| command.set_query("", cx));
            gallery.command.clone()
        })?;
        let handle = c.read(&command, |command, cx| command.focus_handle(cx))?;
        c.focus_handle(&handle).await?;
        Ok(command)
    }

    async fn command_filter(c: &mut Checker) -> Check {
        let command = command_focused(c).await?;
        for key in ["s", "p", "r"] {
            c.key(key).await?;
        }
        let (query, matches, highlighted) = c.with(move |_, _, cx| {
            let command = command.read(cx);
            (command.query(cx), command.rows().matches().to_vec(), command.highlighted())
        })?;
        ensure!(query == "spr", "the filter reads {query:?}");
        ensure!(matches == [2], "the matches are {matches:?}, expected Split Right alone");
        ensure!(highlighted == Some(2), "Split Right isn't highlighted");
        Ok(())
    }

    async fn command_nothing_matches(c: &mut Checker) -> Check {
        let command = command_focused(c).await?;
        for key in ["z", "z", "z"] {
            c.key(key).await?;
        }
        let (empty, rows) = c.with(move |_, _, cx| {
            let rows = command.read(cx).rows();
            (rows.is_empty(), rows.rows().len())
        })?;
        ensure!(empty && rows == 0, "nothing should match, but {rows} rows are listed");
        Ok(())
    }

    async fn command_wraps(c: &mut Checker) -> Check {
        let command = command_focused(c).await?;
        let read = |c: &mut Checker| {
            let command = command.clone();
            c.with(move |_, _, cx| command.read(cx).highlighted())
        };
        ensure!(read(c)? == Some(0), "the first item isn't highlighted at the start");
        // 0 New Tab, 1 Close Tab, 2 Split Right, 3 Split Down, 4 Attach (disabled), 5 Reload Config.
        for (key, expected) in [("down", 1), ("down", 2), ("down", 3), ("down", 5), ("down", 0), ("up", 5), ("ctrl-p", 3), ("ctrl-n", 5)] {
            c.key(key).await?;
            let highlight = read(c)?;
            ensure!(highlight == Some(expected), "{key} highlighted {highlight:?}, expected {expected}");
        }
        Ok(())
    }

    /// Replaces the inline command list's items, naming the item to keep
    /// highlighted by its key (its label), and reads back the filter text
    /// and the highlighted item.
    fn command_replace(
        c: &mut Checker,
        command: &Entity<brindle_ui::Command>,
        items: &[&str],
        keep: Option<&str>,
    ) -> Result<(String, Option<usize>), Failure> {
        let groups = vec![brindle_ui::CommandGroup::unnamed(items.iter().copied())];
        let keep = keep.map(brindle_ui::ItemKey::from);
        let command = command.clone();
        c.with(move |_, _, cx| {
            command.update(cx, |command, cx| command.set_groups(groups, keep, cx));
            (command.read(cx).query(cx), command.read(cx).highlighted())
        })
    }

    /// The spec's "Items replaced": `alpha`, `beta` and `gamma` with `beta`
    /// highlighted, replaced by `alpha`, `beta`, `delta` and `gamma` naming
    /// `beta`: it is still highlighted and the filter text is unchanged.
    async fn command_items_replaced(c: &mut Checker) -> Check {
        let command = command_focused(c).await?;
        let result = command_items_replaced_in(c, &command).await;
        let groups = super::command_groups();
        c.with(move |_, _, cx| command.update(cx, |command, cx| command.set_groups(groups, None, cx)))?;
        result
    }

    async fn command_items_replaced_in(c: &mut Checker, command: &Entity<brindle_ui::Command>) -> Check {
        command_replace(c, command, &["alpha", "beta", "gamma"], None)?;
        c.key("down").await?;
        let highlighted = c.read(command, |command, _| command.highlighted())?;
        ensure!(highlighted == Some(1), "down highlighted {highlighted:?}, expected beta (1)");
        let (query, highlighted) = command_replace(c, command, &["alpha", "beta", "delta", "gamma"], Some("beta"))?;
        ensure!(highlighted == Some(1), "beta isn't highlighted after the items were replaced: {highlighted:?}");
        ensure!(query.is_empty(), "the filter text changed to {query:?}");
        Ok(())
    }

    /// The spec's "Named item filtered out": with the filter `ga`, replacing
    /// the items and naming `beta`, which doesn't match, highlights the
    /// first item matching `ga`.
    async fn command_named_item_filtered_out(c: &mut Checker) -> Check {
        let command = command_focused(c).await?;
        let result = command_named_item_filtered_out_in(c, &command).await;
        let groups = super::command_groups();
        c.with(move |_, _, cx| {
            command.update(cx, |command, cx| {
                command.set_groups(groups, None, cx);
                command.set_query("", cx);
            })
        })?;
        result
    }

    async fn command_named_item_filtered_out_in(c: &mut Checker, command: &Entity<brindle_ui::Command>) -> Check {
        command_replace(c, command, &["alpha", "beta", "gamma"], None)?;
        for key in ["g", "a"] {
            c.key(key).await?;
        }
        let (query, highlighted) = command_replace(c, command, &["alpha", "beta", "delta", "gamma"], Some("beta"))?;
        ensure!(query == "ga", "the filter text changed to {query:?}");
        ensure!(highlighted == Some(3), "gamma (3) isn't highlighted under `ga`: {highlighted:?}");
        Ok(())
    }

    /// Reads the inline command list's pixels: the line under the filter
    /// is drawn, and the highlighted row's background reaches across the
    /// list to the group's padding at the right, not just past its text,
    /// while the padding at the left stays clear.
    async fn command_rows_fill_the_width(c: &mut Checker) -> Check {
        let command = c.with(|gallery, _, cx| {
            gallery.command.update(cx, |command, cx| command.set_query("", cx));
            gallery.command.clone()
        })?;
        ensure!(c.read(&command, |command, _| command.highlighted())? == Some(0), "New Tab isn't highlighted");
        let (popover, accent, border) = c.with(|_, _, cx| {
            let t = cx.ui_theme();
            (t.popover, t.accent, t.border)
        })?;
        let (accent, border, panel) = (over(accent, popover), over(border, popover), over(popover, popover));
        let close = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
        let frame = c.reveal("command").await?;
        // The frame's 1px border, then the filter row: h-9 with a 1px
        // border at its bottom.
        let under_filter = point(frame.center().x, frame.top() + px(1. + 35.5));
        let line = c.pixel(under_filter).await?;
        ensure!(close(line, border), "no border under the filter: {line:?} at {under_filter:?}, the border is {border:?}");
        // Down the list, near the right edge and inside the left padding.
        let (right, left) = (frame.right() - px(10.), frame.left() + px(3.));
        let ys: Vec<Pixels> = (0..40).map(|step| frame.top() + px(40. + 2. * step as f32)).collect();
        let points: Vec<_> = ys.iter().flat_map(|&y| [point(right, y), point(left, y)]).collect();
        let shown = c.pixels(&points).await?;
        for (at, colour) in points.iter().zip(&shown).skip(1).step_by(2) {
            ensure!(!close(*colour, accent) || accent == panel, "the highlight reaches into the group's padding at {at:?}");
        }
        let highlight_right = shown.iter().step_by(2).any(|colour| close(*colour, accent));
        ensure!(highlight_right, "the highlighted row's background doesn't reach the list's right side (x = {right:?})");
        Ok(())
    }

    /// Reads the inline command list's pixels: below the highlighted New
    /// Tab, the separator between Tabs and Panes is a thin line in the
    /// border colour that reaches into the groups' padding at both sides
    /// (shadcn's `-mx-1`), where the highlight stops short.
    async fn command_separator_spans_the_list(c: &mut Checker) -> Check {
        let command = c.with(|gallery, _, cx| {
            gallery.command.update(cx, |command, cx| command.set_query("", cx));
            gallery.command.clone()
        })?;
        let rows = c.read(&command, |command, _| command.rows().rows().to_vec())?;
        ensure!(rows.contains(&brindle_ui::CommandRow::Separator(1)), "no separator is listed above Panes: {rows:?}");
        ensure!(c.read(&command, |command, _| command.highlighted())? == Some(0), "New Tab isn't highlighted");
        let (popover, accent, border) = c.with(|_, _, cx| {
            let t = cx.ui_theme();
            (t.popover, t.accent, t.border)
        })?;
        let (accent, border, panel) = (over(accent, popover), over(border, popover), over(popover, popover));
        let close = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
        let frame = c.reveal("command").await?;
        // Every device row from below the filter's line (the frame's 1px
        // border, then h-9 with its own border at the bottom), at the
        // list's centre and 3px in from each side of the frame: 2px into
        // the groups' 4px p-1.
        let scale = c.scale;
        let top = frame.top() + px(1. + 36. + 1.);
        let ys: Vec<Pixels> = (0..(200. * scale) as usize).map(|step| top + px(step as f32 / scale)).collect();
        let (left, centre, right) = (frame.left() + px(3.), frame.center().x, frame.right() - px(3.));
        let points: Vec<_> = ys.iter().flat_map(|&y| [point(left, y), point(centre, y), point(right, y)]).collect();
        let shown = c.pixels(&points).await?;
        let lines: Vec<&[[u8; 3]]> = shown.chunks(3).collect();
        let Some(highlight) = lines.iter().position(|line| close(line[1], accent)) else {
            fail!("the highlighted New Tab wasn't found at x = {centre:?} below {top:?}")
        };
        let border_across = |line: &&[[u8; 3]]| line.iter().all(|&colour| close(colour, border));
        let found = lines.iter().enumerate().skip(highlight).find(|(_, line)| border_across(line));
        let Some((at, _)) = found else {
            let seen: Vec<_> = lines[highlight..]
                .iter()
                .map(|line| line[1])
                .filter(|&colour| !close(colour, panel) && !close(colour, accent))
                .take(8)
                .collect();
            fail!(
                "below New Tab no device row is the border colour {border:?} at both sides and the centre; colours at the centre other than the panel's: {seen:?}"
            )
        };
        // A line, not a box: 2px above and below it, the groups' padding
        // shows the panel.
        let margin = (2. * scale).round() as usize;
        let (above, below) = (at.checked_sub(margin).and_then(|row| lines.get(row)), lines.get(at + margin));
        for (side, line) in [("above", above), ("below", below)] {
            let colour = line.map(|line| line[1]);
            ensure!(
                colour.is_some_and(|colour| close(colour, panel)),
                "2px {side} the separator at {:?} the centre is {colour:?}, not the panel {panel:?}",
                ys[at]
            );
        }
        Ok(())
    }

    async fn command_enter_and_escape_inline(c: &mut Checker) -> Check {
        command_focused(c).await?;
        for key in ["s", "p", "r"] {
            c.key(key).await?;
        }
        c.key("enter").await?;
        let log = c.with(|gallery, _, _| gallery.command_log.clone())?;
        ensure!(log.last().map(String::as_str) == Some("confirmed:Split Right"), "enter reported {:?}", log.last());
        c.key("escape").await?;
        let log = c.with(|gallery, _, _| gallery.command_log.clone())?;
        ensure!(log.last().map(String::as_str) == Some("cancelled"), "escape reported {:?}", log.last());
        ensure!(c.layers()? == 0, "an inline command list opened a layer");
        Ok(())
    }

    /// G24: shift-F10 on the inline list's highlighted item (Close Tab,
    /// one down) tells the gallery, which opens its context menu for it,
    /// focused and highlighting nothing; escape closes it, and focus goes
    /// back to the filter.
    async fn command_item_menu_by_key(c: &mut Checker) -> Check {
        let command = command_focused(c).await?;
        c.key("down").await?;
        c.key("shift-f10").await?;
        let log = c.with(|gallery, _, _| gallery.command_log.clone())?;
        ensure!(log.last().map(String::as_str) == Some("menu:Close Tab"), "shift-f10 reported {:?}", log.last());
        let open = c.with(|gallery, _, cx| gallery.context_menu.read(cx).is_open())?;
        ensure!(open, "the item's menu didn't open");
        c.key("escape").await?;
        let open = c.with(|gallery, _, cx| gallery.context_menu.read(cx).is_open())?;
        ensure!(!open, "escape didn't close the item's menu");
        let filter = c.read(&command, |command, cx| command.focus_handle(cx))?;
        ensure!(c.focused(&filter)?, "focus didn't go back to the filter");
        Ok(())
    }

    async fn command_dialog(c: &mut Checker) -> Check {
        c.focus("open-command-dialog").await?;
        c.key("enter").await?;
        c.key_up("enter").await?;
        let host = c.with(|gallery, _, _| gallery.command_dialog.view().cloned())?;
        let Some(host) = host else { fail!("enter didn't open the command dialog") };
        let command = c.read(&host, |host, _| host.command.clone())?;
        let filter = c.read(&command, |command, cx| command.focus_handle(cx))?;
        ensure!(c.focused(&filter)?, "the command's filter isn't focused in the dialog");
        c.key("c").await?;
        c.key("l").await?;
        let query = c.with({
            let command = command.clone();
            move |_, _, cx| command.read(cx).query(cx)
        })?;
        ensure!(query == "cl", "typing gave {query:?}");
        c.key("escape").await?;
        ensure!(!c.with(|gallery, _, _| gallery.command_dialog.is_open())?, "escape (Cancelled) didn't close the dialog");
        ensure!(c.focused_name("open-command-dialog")?, "focus didn't return to the opener");
        // Again, confirming this time.
        let before = c.with(|gallery, _, _| gallery.confirmed.borrow().len())?;
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.with(|gallery, _, _| gallery.command_dialog.is_open())?, "enter didn't reopen the command dialog");
        for key in ["s", "p", "r"] {
            c.key(key).await?;
        }
        c.key("enter").await?;
        ensure!(!c.with(|gallery, _, _| gallery.command_dialog.is_open())?, "enter didn't close the dialog");
        let confirmed = c.with(|gallery, _, _| gallery.confirmed.borrow().clone())?;
        ensure!(confirmed.len() == before + 1 && confirmed.last().map(String::as_str) == Some("Split Right"), "the host recorded {confirmed:?}");
        if c.key_up("enter").await? {
            ensure!(!c.with(|gallery, _, _| gallery.command_dialog.is_open())?, "the enter key-up reopened the dialog");
        }
        Ok(())
    }

    /// gpui's keyboard click fires on key-up for whatever is focused then.
    /// Enter in the command (key-down) confirms, the host closes and focus
    /// returns to the opener button; the key-up must not click it open again.
    async fn command_popover_hazard(c: &mut Checker) -> Check {
        c.focus("command-popover").await?;
        c.key("enter").await?;
        c.key_up("enter").await?;
        ensure!(c.layers()? == 1, "enter on the trigger didn't open the command popover ({} layers)", c.layers()?);
        ensure!(!c.focused_name("command-popover")?, "focus stayed on the trigger instead of the filter");
        for key in ["s", "p", "r"] {
            c.key(key).await?;
        }
        let before = c.with(|gallery, _, _| gallery.confirmed.borrow().len())?;
        c.key("enter").await?;
        let confirmed = c.with(|gallery, _, _| gallery.confirmed.borrow().clone())?;
        ensure!(confirmed.len() == before + 1, "enter didn't confirm ({confirmed:?})");
        ensure!(c.layers()? == 0, "the host didn't close on Confirmed");
        ensure!(c.focused_name("command-popover")?, "focus didn't return to the trigger");
        if !c.key_up("enter").await? {
            return Err(Failure::Skip(NO_KEY_UP.to_string()));
        }
        c.tick().await;
        ensure!(c.layers()? == 0, "the enter key-up clicked the trigger and reopened the popover");
        Ok(())
    }

    // ---- menus ----

    /// The gallery's menus.
    #[derive(Clone, Copy, Debug)]
    enum Which {
        Context,
        Dropdown,
        Long,
    }

    /// The open menu of `which`, if one is open.
    fn open_menu(c: &mut Checker, which: Which) -> Result<Option<Entity<Menu>>, Failure> {
        c.with(move |gallery, _, cx| match which {
            Which::Context => gallery.context_menu.read(cx).menu().cloned(),
            Which::Dropdown => gallery.dropdown.read(cx).menu().cloned(),
            Which::Long => gallery.long_dropdown.read(cx).menu().cloned(),
        })
    }

    fn the_menu(c: &mut Checker, which: Which) -> Result<Entity<Menu>, Failure> {
        open_menu(c, which)?.ok_or_else(|| Failure::Fail(format!("the {which:?} menu isn't open")))
    }

    fn menu_highlight(c: &mut Checker, which: Which) -> Result<Option<usize>, Failure> {
        let menu = the_menu(c, which)?;
        c.read(&menu, |menu, _| menu.highlighted())
    }

    /// The open menu's panel, as last painted.
    fn menu_bounds(c: &mut Checker, which: Which) -> Result<Bounds<Pixels>, Failure> {
        let menu = the_menu(c, which)?;
        c.read(&menu, |menu, _| menu.bounds())?
            .ok_or_else(|| Failure::Fail(format!("the {which:?} menu painted no bounds")))
    }

    /// Where entry `ix` of the open menu was painted, scrolled as shown.
    fn entry_bounds(c: &mut Checker, which: Which, ix: usize) -> Result<Bounds<Pixels>, Failure> {
        let menu = the_menu(c, which)?;
        c.read(&menu, move |menu, _| menu.entry_bounds(ix))?
            .ok_or_else(|| Failure::Fail(format!("entry {ix} of the {which:?} menu painted no bounds")))
    }

    fn menu_log(c: &mut Checker) -> Result<Vec<String>, Failure> {
        c.with(|gallery, _, _| gallery.menu_log.clone())
    }

    /// The trigger bounds a dropdown places its menu against.
    fn dropdown_trigger(c: &mut Checker, which: Which) -> Result<Bounds<Pixels>, Failure> {
        c.with(move |gallery, _, cx| match which {
            Which::Long => gallery.long_dropdown.read(cx).trigger_bounds(),
            _ => gallery.dropdown.read(cx).trigger_bounds(),
        })?
        .ok_or_else(|| Failure::Fail(format!("the {which:?} dropdown's trigger painted no bounds")))
    }

    /// Within a pixel, for positions that went through a message's whole
    /// physical pixels.
    fn close_to(a: Pixels, b: Pixels) -> bool {
        (a - b).abs() <= px(1.)
    }

    fn inside(bounds: Bounds<Pixels>, viewport: gpui::Size<Pixels>, margin: Pixels) -> bool {
        bounds.left() >= margin - px(0.5)
            && bounds.top() >= margin - px(0.5)
            && bounds.right() <= viewport.width - margin + px(0.5)
            && bounds.bottom() <= viewport.height - margin + px(0.5)
    }

    /// Whether `inner` lies within `outer` vertically: a row in a menu's view.
    fn in_view(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
        inner.top() >= outer.top() - px(0.5) && inner.bottom() <= outer.bottom() + px(0.5)
    }

    /// Opens the context menu at `at` from code, and lets it paint.
    async fn open_context_at(c: &mut Checker, at: Point<Pixels>) -> Check {
        c.with(move |gallery, window, cx| gallery.open_context_menu(at, window, cx))?;
        c.tick().await;
        c.tick().await;
        ensure!(c.layers()? == 1, "the context menu isn't the one layer ({} open)", c.layers()?);
        Ok(())
    }

    /// The spec's scenario, with the press stood in for by code: the corner
    /// lands on (200, 40), the menu has focus and highlights nothing, and
    /// the first down highlights the first enabled item.
    async fn context_menu_corner(c: &mut Checker) -> Check {
        let at = point(px(200.), px(40.));
        open_context_at(c, at).await?;
        let bounds = menu_bounds(c, Which::Context)?;
        ensure!(
            close_to(bounds.left(), at.x) && close_to(bounds.top(), at.y),
            "the menu's corner is at {:?}, not {at:?}",
            bounds.origin
        );
        let highlight = menu_highlight(c, Which::Context)?;
        ensure!(highlight.is_none(), "the menu opened highlighting {highlight:?}");
        let menu = the_menu(c, Which::Context)?;
        let own = c.read(&menu, |menu, cx| menu.focus_handle(cx))?;
        ensure!(c.focused(&own)?, "the open menu doesn't have focus");
        c.key("down").await?;
        let highlight = menu_highlight(c, Which::Context)?;
        ensure!(highlight == Some(0), "the first down highlighted {highlight:?}, not Rename Tab");
        Ok(())
    }

    /// Near the right edge the menu opens to the left of the pointer; near
    /// the bottom it is shifted up; it stays inside the window less its
    /// margin either way.
    async fn context_menu_edges(c: &mut Checker) -> Check {
        let viewport = c.viewport()?;
        let margin = px(8.);
        let right = point(viewport.width - px(20.), px(100.));
        let bottom = point(px(100.), viewport.height - px(20.));
        let corner = point(viewport.width - px(20.), viewport.height - px(20.));
        for at in [right, bottom, corner] {
            open_context_at(c, at).await?;
            let bounds = menu_bounds(c, Which::Context)?;
            ensure!(inside(bounds, viewport, margin), "the menu opened at {at:?} leaves the window: {bounds:?} in {viewport:?}");
            if at.x == right.x {
                ensure!(
                    close_to(bounds.right(), at.x),
                    "near the right edge the menu {bounds:?} isn't just to the left of the pointer at {at:?}"
                );
            } else {
                ensure!(close_to(bounds.left(), at.x), "the menu {bounds:?} isn't at the pointer's x ({at:?})");
            }
            if at.y == right.y {
                ensure!(close_to(bounds.top(), at.y), "the menu {bounds:?} isn't at the pointer's y ({at:?})");
            } else {
                ensure!(bounds.top() < at.y, "near the bottom the menu {bounds:?} wasn't shifted up from {at:?}");
            }
            c.key("escape").await?;
            ensure!(c.layers()? == 0, "escape didn't close the menu opened at {at:?}");
        }
        Ok(())
    }

    /// Up and down skip the disabled item and the separator and stop at
    /// the ends; home, end, PageUp and PageDown go to the first and last;
    /// typing goes by the labels and passes the disabled item. Nothing is
    /// selected and the menu stays open.
    async fn context_menu_keys(c: &mut Checker) -> Check {
        let before = menu_log(c)?;
        open_context_at(c, point(px(200.), px(40.))).await?;
        // Rename Tab 0, Move Tab Left 1 (disabled), Move Tab Right 2,
        // separator 3, Close Tab 4.
        let keys = [
            ("down", 0),
            ("down", 2),
            ("down", 4),
            ("down", 4),
            ("up", 2),
            ("up", 0),
            ("up", 0),
            ("end", 4),
            ("home", 0),
            ("pagedown", 4),
            ("pageup", 0),
            ("ctrl-n", 2),
            ("ctrl-p", 0),
        ];
        for (key, expected) in keys {
            c.key(key).await?;
            let highlight = menu_highlight(c, Which::Context)?;
            ensure!(highlight == Some(expected), "{key} highlighted {highlight:?}, expected {expected}");
        }
        for (key, expected) in [("m", 2), ("c", 4), ("r", 0)] {
            c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
            c.key(key).await?;
            let highlight = menu_highlight(c, Which::Context)?;
            ensure!(highlight == Some(expected), "typing {key} highlighted {highlight:?}, expected {expected}");
        }
        ensure!(c.layers()? == 1, "a key closed the menu");
        ensure!(menu_log(c)? == before, "a key selected {:?}", &menu_log(c)?[before.len()..]);
        Ok(())
    }

    /// The spec's scenario: down twice and enter select the second enabled
    /// item, tell the owner and close the menu; focus goes back to the
    /// button that had it, which the enter doesn't reach.
    async fn context_menu_enter_selects(c: &mut Checker) -> Check {
        c.focus("open-dialog").await?;
        let before = menu_log(c)?.len();
        open_context_at(c, point(px(200.), px(40.))).await?;
        c.key("down").await?;
        c.key("down").await?;
        c.key("enter").await?;
        ensure!(c.layers()? == 0 && open_menu(c, Which::Context)?.is_none(), "enter didn't close the menu");
        let log = menu_log(c)?;
        ensure!(log[before..] == ["context:Move Tab Right"], "the owner heard {:?}", &log[before..]);
        ensure!(c.focused_name("open-dialog")?, "focus didn't return to the button that had it");
        ensure!(!c.with(|gallery, _, _| gallery.dialog.is_open())?, "the enter reached the button and opened the dialog");
        Ok(())
    }

    /// Space selects the highlighted item, except while a typeahead search
    /// is under way, when it is part of the search (Radix's rule).
    async fn context_menu_space_selects(c: &mut Checker) -> Check {
        let before = menu_log(c)?.len();
        open_context_at(c, point(px(200.), px(40.))).await?;
        c.key("m").await?;
        ensure!(menu_highlight(c, Which::Context)? == Some(2), "m didn't highlight Move Tab Right");
        c.key("space").await?;
        ensure!(c.layers()? == 1, "a space during the search closed the menu");
        ensure!(menu_log(c)?.len() == before, "a space during the search selected");
        ensure!(menu_highlight(c, Which::Context)? == Some(2), "a space during the search moved the highlight");
        c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
        c.key("space").await?;
        ensure!(c.layers()? == 0, "space didn't select and close the menu");
        let log = menu_log(c)?;
        ensure!(log[before..] == ["context:Move Tab Right"], "the owner heard {:?}", &log[before..]);
        Ok(())
    }

    /// The spec's scenario: Escape closes the menu and focus is where it
    /// was before; nothing is selected.
    async fn context_menu_escape(c: &mut Checker) -> Check {
        c.focus("open-dialog").await?;
        let before = menu_log(c)?;
        open_context_at(c, point(px(200.), px(40.))).await?;
        c.key("down").await?;
        c.key("escape").await?;
        ensure!(c.layers()? == 0 && open_menu(c, Which::Context)?.is_none(), "escape didn't close the menu");
        ensure!(c.focused_name("open-dialog")?, "focus isn't back on the button that had it");
        ensure!(menu_log(c)? == before, "escape selected {:?}", &menu_log(c)?[before.len()..]);
        Ok(())
    }

    /// Radix's trigger keys: enter, space and down open the menu below the
    /// trigger, start-aligned and 4px away, highlighting nothing; Escape
    /// gives focus back to the trigger. Up, left, right, home, end and
    /// ctrl-n don't open it.
    async fn dropdown_keys(c: &mut Checker) -> Check {
        // Room below the trigger for the whole menu: the sections above it
        // put it low enough in the window that the menu would flip above.
        let low = dropdown_trigger(c, Which::Dropdown)?;
        c.with(move |gallery, window, _| {
            let offset = gallery.scroll.offset();
            gallery.scroll.set_offset(point(offset.x, offset.y - (low.top() - px(120.))));
            window.refresh();
        })?;
        c.tick().await;
        c.tick().await;
        let trigger = dropdown_trigger(c, Which::Dropdown)?;
        let handle = c.handle("dropdown-trigger")?;
        for key in ["enter", "space", "down"] {
            c.focus("dropdown-trigger").await?;
            c.key(key).await?;
            ensure!(c.layers()? == 1 && open_menu(c, Which::Dropdown)?.is_some(), "{key} on the trigger didn't open the menu");
            c.tick().await;
            let highlight = menu_highlight(c, Which::Dropdown)?;
            ensure!(highlight.is_none(), "{key}: the menu opened highlighting {highlight:?}");
            let bounds = menu_bounds(c, Which::Dropdown)?;
            ensure!(
                close_to(bounds.left(), trigger.left()) && close_to(bounds.top(), trigger.bottom() + px(4.)),
                "{key}: the menu {bounds:?} isn't 4px below the trigger {trigger:?}, aligned to its start"
            );
            ensure!(c.modality()? == Modality::Keyboard, "{key} didn't count as keyboard input");
            c.key("escape").await?;
            ensure!(c.layers()? == 0, "escape after {key} didn't close the menu");
            ensure!(c.focused(&handle)?, "escape after {key} didn't give focus back to the trigger");
        }
        for key in ["up", "left", "right", "home", "end", "ctrl-n"] {
            c.focus("dropdown-trigger").await?;
            c.key(key).await?;
            ensure!(c.layers()? == 0, "{key} on the trigger opened the menu");
            ensure!(c.focused(&handle)?, "{key} moved focus off the trigger");
        }
        Ok(())
    }

    /// The spec's scenario: the toolbox item shows its description on a
    /// second line, and `t` highlights it (bash's description starts with
    /// `t`, its label doesn't). Typing passes the disabled zsh, and a letter
    /// only a description starts with matches nothing.
    async fn dropdown_description(c: &mut Checker) -> Check {
        c.focus("dropdown-trigger").await?;
        c.key("down").await?;
        c.key("t").await?;
        let highlight = menu_highlight(c, Which::Dropdown)?;
        ensure!(highlight == Some(2), "t highlighted {highlight:?}, not toolbox");
        let (bash, fish, toolbox) =
            (entry_bounds(c, Which::Dropdown, 0)?, entry_bounds(c, Which::Dropdown, 1)?, entry_bounds(c, Which::Dropdown, 2)?);
        ensure!(
            toolbox.size.height > fish.size.height + px(8.),
            "the toolbox row ({:?} tall) holds no second line beside fish's ({:?})",
            toolbox.size.height,
            fish.size.height
        );
        ensure!(close_to(bash.size.height, toolbox.size.height), "the described rows differ in height");
        c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
        c.key("s").await?;
        let highlight = menu_highlight(c, Which::Dropdown)?;
        ensure!(highlight == Some(5), "s highlighted {highlight:?}, not Settings… past the disabled zsh");
        c.cx.background_executor().timer(TYPEAHEAD_GAP).await;
        // "not installed", zsh's description: no label starts with n.
        c.key("n").await?;
        let highlight = menu_highlight(c, Which::Dropdown)?;
        ensure!(highlight == Some(5), "n, which only a description starts with, moved the highlight to {highlight:?}");
        Ok(())
    }

    /// The spec's scenario: a menu with more items than fit is as tall as
    /// the window allows below its trigger, and scrolls so the highlight
    /// stays in view.
    async fn dropdown_long_menu(c: &mut Checker) -> Check {
        c.reveal("long-dropdown").await?;
        let trigger = dropdown_trigger(c, Which::Long)?;
        let viewport = c.viewport()?;
        c.focus("long-dropdown-trigger").await?;
        c.key("down").await?;
        c.tick().await;
        let bounds = menu_bounds(c, Which::Long)?;
        let limit = MenuAnchor::below(trigger).max_height(viewport);
        ensure!(
            (bounds.size.height - limit).abs() <= px(1.),
            "the menu is {:?} tall, not the {limit:?} the window allows",
            bounds.size.height
        );
        ensure!(inside(bounds, viewport, px(8.)), "the menu {bounds:?} leaves the window {viewport:?}");
        c.key("down").await?;
        ensure!(menu_highlight(c, Which::Long)? == Some(0), "down didn't highlight the first profile");
        let last = entry_bounds(c, Which::Long, 39)?;
        ensure!(!in_view(last, bounds), "the last profile {last:?} is in view at the start: nothing to scroll");
        for (key, ix) in [("end", 39), ("home", 0), ("pagedown", 39), ("up", 38)] {
            c.key(key).await?;
            c.tick().await;
            let highlight = menu_highlight(c, Which::Long)?;
            ensure!(highlight == Some(ix), "{key} highlighted {highlight:?}, not {ix}");
            let row = entry_bounds(c, Which::Long, ix)?;
            ensure!(in_view(row, bounds), "after {key} the highlighted row {row:?} is outside the menu's view {bounds:?}");
        }
        Ok(())
    }

    /// The spec's scenarios: a secondary press on the target opens the menu
    /// with its corner at the pointer, and its release 8px away, over the
    /// first item, selects nothing and leaves the menu open.
    async fn context_menu_press_and_near_release(c: &mut Checker) -> Check {
        let at = center(c.reveal("context-target").await?);
        let before = menu_log(c)?;
        c.button_down(MouseButton::Right, at).await?;
        c.tick().await;
        let bounds = menu_bounds(c, Which::Context)?;
        ensure!(
            close_to(bounds.left(), at.x) && close_to(bounds.top(), at.y),
            "the menu's corner is at {:?}, not the pointer's {at:?}",
            bounds.origin
        );
        let release = point(at.x + px(8.), at.y + px(8.));
        c.button_up(MouseButton::Right, release).await?;
        ensure!(open_menu(c, Which::Context)?.is_some(), "the release within 10px closed the menu");
        ensure!(menu_log(c)? == before, "the release within 10px selected {:?}", &menu_log(c)?[before.len()..]);
        Ok(())
    }

    /// The spec's scenario: secondary press, a move of more than 10px onto
    /// an enabled item, and the release there select it.
    async fn context_menu_one_gesture(c: &mut Checker) -> Check {
        let at = center(c.reveal("context-target").await?);
        let before = menu_log(c)?.len();
        c.button_down(MouseButton::Right, at).await?;
        c.tick().await;
        let row = center(entry_bounds(c, Which::Context, 2)?);
        ensure!(row.y - at.y > px(10.), "Move Tab Right at {row:?} is within 10px of the press at {at:?}");
        c.button_move(MouseButton::Right, row).await?;
        let highlight = menu_highlight(c, Which::Context)?;
        ensure!(highlight == Some(2), "moving onto Move Tab Right with the button held highlighted {highlight:?}");
        c.button_up(MouseButton::Right, row).await?;
        ensure!(c.layers()? == 0, "the release on Move Tab Right didn't close the menu");
        let log = menu_log(c)?;
        ensure!(log[before..] == ["context:Move Tab Right"], "the owner heard {:?}", &log[before..]);
        Ok(())
    }

    /// Moving over an enabled item highlights it, over the disabled one
    /// clears the highlight, and a primary click selects.
    async fn context_menu_hover_and_click(c: &mut Checker) -> Check {
        open_context_at(c, point(px(200.), px(40.))).await?;
        let before = menu_log(c)?.len();
        let rows = [
            center(entry_bounds(c, Which::Context, 0)?),
            center(entry_bounds(c, Which::Context, 1)?),
            center(entry_bounds(c, Which::Context, 2)?),
        ];
        for (row, expected) in [(rows[0], Some(0)), (rows[1], None), (rows[2], Some(2))] {
            c.hover(row).await?;
            c.tick().await;
            let highlight = menu_highlight(c, Which::Context)?;
            ensure!(highlight == expected, "the pointer at {row:?} highlighted {highlight:?}, expected {expected:?}");
        }
        c.press(rows[2]).await?;
        ensure!(c.layers()? == 0, "the click on Move Tab Right didn't close the menu");
        let log = menu_log(c)?;
        ensure!(log[before..] == ["context:Move Tab Right"], "the owner heard {:?}", &log[before..]);
        Ok(())
    }

    /// The spec's scenario: a click on the disabled item (or the
    /// separator) selects nothing and the menu stays open.
    async fn context_menu_disabled_click(c: &mut Checker) -> Check {
        open_context_at(c, point(px(200.), px(40.))).await?;
        let before = menu_log(c)?;
        for (ix, what) in [(1, "the disabled Move Tab Left"), (3, "the separator")] {
            let at = center(entry_bounds(c, Which::Context, ix)?);
            c.press(at).await?;
            ensure!(open_menu(c, Which::Context)?.is_some(), "a click on {what} closed the menu");
            ensure!(menu_log(c)? == before, "a click on {what} selected {:?}", &menu_log(c)?[before.len()..]);
        }
        Ok(())
    }

    /// The spec's scenario: a press outside closes the menu and the button
    /// pressed isn't activated; focus goes back. A secondary press outside,
    /// on the menu's own target, closes it and opens nothing.
    async fn context_menu_outside_press(c: &mut Checker) -> Check {
        let target = center(c.reveal("context-target").await?);
        let behind = center(c.recorded("behind")?);
        c.focus("open-dialog").await?;
        open_context_at(c, point(px(200.), px(40.))).await?;
        let clicks = c.clicks("behind")?;
        c.press(behind).await?;
        ensure!(c.layers()? == 0, "the outside press didn't close the menu");
        ensure!(c.clicks("behind")? == clicks, "the outside press clicked the button beneath");
        ensure!(c.focused_name("open-dialog")?, "focus didn't return to the button that had it");
        open_context_at(c, point(px(200.), px(40.))).await?;
        c.button_down(MouseButton::Right, target).await?;
        c.button_up(MouseButton::Right, target).await?;
        ensure!(c.layers()? == 0, "the secondary press outside left {} layers open (it reached the target)", c.layers()?);
        ensure!(c.focused_name("open-dialog")?, "focus didn't return after the secondary press");
        Ok(())
    }

    /// The spec's scenario: a press on the trigger opens the menu (its
    /// release, where it began, leaves it open), and a second press closes
    /// it without reopening it on the release.
    async fn dropdown_trigger_toggles(c: &mut Checker) -> Check {
        c.reveal("dropdown").await?;
        let at = center(dropdown_trigger(c, Which::Dropdown)?);
        let before = menu_log(c)?;
        c.press(at).await?;
        ensure!(c.layers()? == 1 && open_menu(c, Which::Dropdown)?.is_some(), "the first press didn't leave the menu open");
        let highlight = menu_highlight(c, Which::Dropdown)?;
        ensure!(highlight.is_none(), "the press opened the menu highlighting {highlight:?}");
        c.press(at).await?;
        ensure!(c.layers()? == 0, "the second press didn't close the menu");
        c.tick().await;
        ensure!(c.layers()? == 0, "the menu reopened after the second press");
        ensure!(c.focused_name("dropdown-trigger")?, "focus isn't on the trigger after the menu closed");
        ensure!(menu_log(c)? == before, "the presses selected {:?}", &menu_log(c)?[before.len()..]);
        Ok(())
    }

    /// The spec's scenario: press the trigger, move onto the third item and
    /// release. The row is found first with the menu opened by key.
    async fn dropdown_drag_selects(c: &mut Checker) -> Check {
        c.reveal("dropdown").await?;
        let trigger = dropdown_trigger(c, Which::Dropdown)?;
        c.focus("dropdown-trigger").await?;
        c.key("down").await?;
        let row = center(entry_bounds(c, Which::Dropdown, 2)?);
        c.key("escape").await?;
        ensure!(c.layers()? == 0, "escape didn't close the menu opened to find the row");
        let before = menu_log(c)?.len();
        c.drag(center(trigger), row).await?;
        ensure!(c.layers()? == 0, "the release on toolbox didn't close the menu");
        let log = menu_log(c)?;
        ensure!(log[before..] == ["dropdown:toolbox"], "the owner heard {:?}", &log[before..]);
        ensure!(c.focused_name("dropdown-trigger")?, "focus didn't return to the trigger");
        Ok(())
    }

    /// Enter opens the menu and enter selects; the key-up that follows,
    /// with focus back on the trigger, doesn't open it again.
    async fn dropdown_enter_keyup(c: &mut Checker) -> Check {
        let before = menu_log(c)?.len();
        c.focus("dropdown-trigger").await?;
        c.key("enter").await?;
        ensure!(c.layers()? == 1, "enter didn't open the menu");
        c.key("down").await?;
        c.key("enter").await?;
        ensure!(c.layers()? == 0, "enter didn't select and close");
        let log = menu_log(c)?;
        ensure!(log[before..] == ["dropdown:bash"], "the owner heard {:?}", &log[before..]);
        ensure!(c.focused_name("dropdown-trigger")?, "focus didn't return to the trigger");
        if !c.key_up("enter").await? {
            return Err(Failure::Skip(NO_KEY_UP.to_string()));
        }
        ensure!(c.layers()? == 0, "the enter key-up reopened the menu");
        Ok(())
    }

    // ---- tabs ----

    use brindle_ui::set_modality;

    fn tabs_of(c: &mut Checker, name: &'static str) -> Result<super::TabsDemo, Failure> {
        c.with(move |gallery, _, _| gallery.tabs_demo(name).clone())
    }

    fn tab_active(c: &mut Checker, name: &'static str) -> Result<usize, Failure> {
        Ok(tabs_of(c, name)?.active)
    }

    fn tab_labels(c: &mut Checker, name: &'static str) -> Result<Vec<String>, Failure> {
        Ok(tabs_of(c, name)?.tabs.iter().map(|tab| tab.label.to_string()).collect())
    }

    fn tab_log(c: &mut Checker) -> Result<Vec<String>, Failure> {
        c.with(|gallery, _, _| gallery.tab_log.clone())
    }

    /// The check's precondition: trigger `ix` of `name` is the active one.
    async fn set_tab_active(c: &mut Checker, name: &'static str, ix: usize) -> Check {
        c.with(move |gallery, _, cx| gallery.set_tab_active(name, ix, cx))?;
        c.tick().await;
        Ok(())
    }

    /// Where trigger `ix` of `name` is laid out, scrolled into view.
    async fn trigger(c: &mut Checker, name: &str, ix: usize) -> Result<Bounds<Pixels>, Failure> {
        c.reveal(&format!("tab:{name}:{ix}")).await
    }

    /// The spec's scenario: focus on the second of four triggers, right
    /// makes the third active, and focus stays on the list, which is focus
    /// on the active trigger. The key counts as keyboard input, so the ring
    /// shows.
    async fn tabs_arrow_activates(c: &mut Checker) -> Check {
        set_tab_active(c, "plain", 1).await?;
        c.focus("tabs-plain").await?;
        c.with(|_, window, cx| set_modality(window, Modality::Pointer, cx))?;
        let before = tab_log(c)?.len();
        c.key("right").await?;
        let active = tab_active(c, "plain")?;
        ensure!(active == 2, "right on the second of four made trigger {active} active, not the third");
        ensure!(c.focused_name("tabs-plain")?, "focus left the list");
        ensure!(c.modality()? == Modality::Keyboard, "right didn't count as keyboard input (no ring would show)");
        let log = tab_log(c)?;
        ensure!(log[before..] == ["plain:activate:2:keyboard"], "the owner heard {:?}", &log[before..]);
        Ok(())
    }

    /// The spec's scenario: right on the last trigger comes round to the
    /// first, and left goes back round to the last.
    async fn tabs_wrap(c: &mut Checker) -> Check {
        set_tab_active(c, "plain", 3).await?;
        c.focus("tabs-plain").await?;
        c.key("right").await?;
        let active = tab_active(c, "plain")?;
        ensure!(active == 0, "right on the last trigger made {active} active, not the first");
        ensure!(c.focused_name("tabs-plain")?, "focus left the list");
        c.key("left").await?;
        let active = tab_active(c, "plain")?;
        ensure!(active == 3, "left on the first trigger made {active} active, not the last");
        Ok(())
    }

    /// The spec's scenario: the next trigger (Billing) is disabled, so
    /// right makes the one after it active; left skips it on the way back.
    async fn tabs_disabled_skipped(c: &mut Checker) -> Check {
        set_tab_active(c, "default", 1).await?;
        c.focus("tabs-default").await?;
        let before = tab_log(c)?.len();
        c.key("right").await?;
        let active = tab_active(c, "default")?;
        ensure!(active == 3, "right past the disabled Billing made {active} active, not Settings");
        c.key("left").await?;
        let active = tab_active(c, "default")?;
        ensure!(active == 1, "left past the disabled Billing made {active} active, not Password");
        let log = tab_log(c)?;
        ensure!(
            log[before..] == ["default:activate:3:keyboard", "default:activate:1:keyboard"],
            "the owner heard {:?}",
            &log[before..]
        );
        Ok(())
    }

    /// Home and PageUp go to the first trigger, end and PageDown to the
    /// last (Radix's roving focus); up, down, modified arrows, enter, space
    /// and escape change nothing and leave focus on the list.
    async fn tabs_home_end(c: &mut Checker) -> Check {
        set_tab_active(c, "plain", 1).await?;
        c.focus("tabs-plain").await?;
        for (key, expected) in [("end", 3), ("home", 0), ("pagedown", 3), ("pageup", 0)] {
            c.key(key).await?;
            let active = tab_active(c, "plain")?;
            ensure!(active == expected, "{key} made {active} active, not {expected}");
        }
        let before = tab_log(c)?.len();
        for key in ["up", "down", "shift-right", "ctrl-right", "alt-left", "shift-end", "enter", "space", "escape"] {
            c.key(key).await?;
            let active = tab_active(c, "plain")?;
            ensure!(active == 0, "{key} made {active} active");
            ensure!(c.focused_name("tabs-plain")?, "{key} moved focus off the list");
        }
        let log = tab_log(c)?;
        ensure!(log.len() == before, "the other keys asked for {:?}", &log[before..]);
        Ok(())
    }

    /// Each list is one keyboard stop: Tab goes from list to list (not from
    /// trigger to trigger) and on past the last; shift-Tab comes back.
    async fn tabs_one_stop(c: &mut Checker) -> Check {
        c.focus("toggle").await?;
        for name in ["tabs-default", "tabs-plain", "tabs-strip"] {
            c.key("tab").await?;
            ensure!(c.focused_name(name)?, "Tab didn't move on to {name}");
        }
        // Past the last list, on to the next stop: the sidebar demo's first.
        c.key("tab").await?;
        ensure!(c.focused_name("sidebar-group-action")?, "Tab didn't move on past the strip list to the sidebar demo");
        c.key("shift-tab").await?;
        ensure!(c.focused_name("tabs-strip")?, "shift-Tab didn't come back to the strip list");
        Ok(())
    }

    /// The build tab's badge keeps its trigger as tall as the others, and
    /// within the maximum width.
    async fn tabs_badge(c: &mut Checker) -> Check {
        let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
        let max = super::demo_tab_width().max().0 * rem;
        let (bash, build) = (trigger(c, "strip", 0).await?, trigger(c, "strip", 3).await?);
        let (plain, badged) = (f32::from(bash.size.height), f32::from(build.size.height));
        let close = |a: f32, b: f32| (a - b).abs() < 0.5;
        let within = |a: f32, limit: f32| a < limit + 0.5;
        ensure!(close(plain, badged), "the badged trigger is {badged}px tall, the others {plain}px");
        let width = f32::from(build.size.width);
        ensure!(within(width, max), "the badged trigger is {width}px wide, past the {max}px maximum");
        Ok(())
    }

    /// The long nvim title is cut at the 15rem maximum, the ssh tab keeps
    /// its own width between the limits, and the crowded list's triggers
    /// shrink to the 5rem minimum.
    async fn tabs_widths(c: &mut Checker) -> Check {
        let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
        let limits = super::demo_tab_width();
        let (min, max) = (limits.min().0 * rem, limits.max().0 * rem);
        let close = |a: f32, b: f32| (a - b).abs() < 0.5;
        let long = f32::from(trigger(c, "strip", 1).await?.size.width);
        ensure!(close(long, max), "the long title's trigger is {long}px wide, not the {max}px maximum");
        let ssh = f32::from(trigger(c, "strip", 2).await?.size.width);
        ensure!(ssh > min + 0.5 && ssh < max - 0.5, "the ssh trigger is {ssh}px wide, not its own width within {min}..{max}");
        for ix in 0..6 {
            let width = f32::from(trigger(c, "crowded", ix).await?.size.width);
            ensure!(close(width, min), "crowded trigger {ix} is {width}px wide, not the {min}px minimum");
        }
        Ok(())
    }

    /// Tabbed to, the list rings its active trigger, and nothing else; the
    /// ring goes when Tab moves on. Round the triggers is the pill's muted
    /// padding.
    async fn tabs_ring(c: &mut Checker) -> Check {
        set_tab_active(c, "plain", 1).await?;
        c.focus("tabs-default").await?;
        c.key("tab").await?;
        ensure!(c.focused_name("tabs-plain")?, "Tab didn't reach the plain list");
        let (background, ring) = c.with(|_, _, cx| {
            // The muted token is opaque.
            let t = &cx.ui_theme();
            (over(t.muted, t.background), over(brindle_ui::focus_ring(t), t.muted))
        })?;
        let (active, other) = (trigger(c, "plain", 1).await?, trigger(c, "plain", 0).await?);
        let above = |bounds: Bounds<Pixels>| point(bounds.center().x, bounds.top() - px(1.5));
        let shown = c.pixels(&[above(active), above(other)]).await?;
        ensure!(near(shown[0], ring), "above the active trigger shows {:?}, not the ring {ring:?}", shown[0]);
        ensure!(near(shown[1], background), "an inactive trigger shows a ring ({:?})", shown[1]);
        c.key("tab").await?;
        let after = c.pixel(above(active)).await?;
        ensure!(near(after, background), "the ring stayed after Tab moved on ({after:?})");
        Ok(())
    }

    /// The spec's scenarios: a trigger given owner colours is drawn on its
    /// surface in its text colour whether active or not (bash `#c0caf5` on
    /// `#1a1b26`), with no line along its top; a trigger without colours of
    /// its own is active on the pill's raised background and inactive on
    /// the muted list; the first, no longer active, keeps its surface and
    /// its text colour (at 60%).
    async fn tabs_owner_colours(c: &mut Checker) -> Check {
        pointer_away(c).await?;
        set_tab_active(c, "strip", 0).await?;
        let (raised, muted, primary) = c.with(|_, _, cx| {
            let t = &cx.ui_theme();
            let tab = brindle_ui::tab_style(true, Default::default(), t);
            let raised = tab.background.map_or(over(t.muted, t.background), |b| over(b, t.muted));
            (raised, over(t.muted, t.background), over(t.primary, t.background))
        })?;
        let (bash_surface, bash_text, nvim_surface) = ([0x1a, 0x1b, 0x26], [0xc0, 0xca, 0xf5], [0xfd, 0xf6, 0xe3]);
        // How light a pixel is, and the lightest a label's glyphs get: the
        // text colour where they cover a pixel, 60% of it over the surface
        // while inactive. Edges blend towards the surface, so the label is
        // judged by its lightest pixel.
        let light = |p: [u8; 3]| p.iter().map(|&c| c as u32).sum::<u32>();
        let dim = (light(bash_text) as f32 * 0.6 + light(bash_surface) as f32 * 0.4) as u32;
        let lightest = |row: &[[u8; 3]]| row.iter().copied().map(light).max().unwrap_or(0);
        let inside = |bounds: Bounds<Pixels>| point(bounds.left() + px(6.), bounds.bottom() - px(4.));
        let top = |bounds: Bounds<Pixels>| point(bounds.center().x, bounds.top() + px(1.5));
        // The label's pixels: a row through the text's middle, from the left
        // padding to the trigger's middle.
        let label_row = |bounds: Bounds<Pixels>| -> Vec<Point<Pixels>> {
            let (left, right) = (f32::from(bounds.left()) + 8., f32::from(bounds.center().x));
            (0..((right - left) as usize)).map(|dx| point(px(left + dx as f32), bounds.center().y)).collect()
        };
        let (bash, nvim) = (trigger(c, "strip", 0).await?, trigger(c, "strip", 1).await?);
        let shown = c.pixels(&[inside(bash), top(bash), inside(nvim), top(nvim)]).await?;
        ensure!(near(shown[0], bash_surface), "the active trigger's surface is {:?}, not #1a1b26", shown[0]);
        ensure!(near(shown[1], bash_surface), "the active trigger's top edge is {:?}, not its surface (a line?)", shown[1]);
        ensure!(near(shown[2], nvim_surface), "an inactive trigger with a surface is drawn on {:?}, not #fdf6e3", shown[2]);
        ensure!(!near(shown[3], primary) && near(shown[3], nvim_surface), "an inactive trigger's top edge is {:?}", shown[3]);
        let text = lightest(&c.pixels(&label_row(bash)).await?);
        ensure!(text > dim + 24, "the active bash label is at most {text} light, not #c0caf5 at full opacity (60% is {dim})");
        // The close button's X crosses at its centre, in the text colour:
        // judged by the lightest pixel of the 3x3 round the centre, since
        // where the centre falls on the pixel grid depends on the display
        // scale and the strokes' edges blend towards the surface (Windows
        // measured a 75% blend on the one pixel this used to read).
        let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
        let centre = close_button(bash, rem);
        let around: Vec<Point<Pixels>> =
            (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| point(centre.x + px(dx as f32), centre.y + px(dy as f32)))).collect();
        let x = lightest(&c.pixels(&around).await?);
        ensure!(
            x > dim + 24,
            "the active bash close button's X is at most {x} light, not #c0caf5 at full opacity (60% is {dim})"
        );
        set_tab_active(c, "strip", 2).await?;
        let (bash, ssh) = (trigger(c, "strip", 0).await?, trigger(c, "strip", 2).await?);
        let shown = c.pixels(&[inside(ssh), top(ssh), inside(bash), top(bash)]).await?;
        ensure!(near(shown[0], raised), "a trigger without colours is active on {:?}, not the raised pill {raised:?}", shown[0]);
        ensure!(near(shown[1], raised), "its top edge is {:?}, not the raised pill (a line?)", shown[1]);
        ensure!(near(shown[2], bash_surface), "the inactive bash trigger lost its surface ({:?})", shown[2]);
        ensure!(near(shown[3], bash_surface), "the inactive bash trigger's top edge is {:?}", shown[3]);
        let text = lightest(&c.pixels(&label_row(bash)).await?);
        ensure!(
            text <= dim + 12 && text > light(bash_surface) + 120,
            "the inactive bash label is at most {text} light, not #c0caf5 at 60% ({dim})"
        );
        let below = c.pixel(point(bash.center().x, bash.bottom() + px(1.5))).await?;
        ensure!(near(below, muted), "the list round the triggers is {below:?}, not the muted pill {muted:?}");
        Ok(())
    }

    /// A primary press activates the trigger (and tells the owner it was the
    /// pointer) without moving focus: not to the list, not to the gallery
    /// around it. A press in the list's padding does nothing.
    async fn tabs_press_activates(c: &mut Checker) -> Check {
        set_tab_active(c, "plain", 1).await?;
        let at = center(trigger(c, "plain", 3).await?);
        c.focus("toggle").await?;
        let before = tab_log(c)?.len();
        c.press(at).await?;
        let active = tab_active(c, "plain")?;
        ensure!(active == 3, "a press on Notifications made {active} active");
        let log = tab_log(c)?;
        ensure!(log[before..] == ["plain:activate:3:pointer"], "the owner heard {:?}", &log[before..]);
        ensure!(c.focused_name("toggle")?, "the press moved focus off the toggle");
        ensure!(!c.focused_name("tabs-plain")?, "the press focused the list");
        ensure!(c.modality()? == Modality::Pointer, "the press didn't set the pointer modality");
        let list = c.recorded("tabs:plain")?;
        c.press(point(list.left() + px(1.5), list.center().y)).await?;
        ensure!(tab_active(c, "plain")? == 3, "a press in the list's padding changed the active trigger");
        ensure!(tab_log(c)?.len() == before + 1, "a press in the list's padding asked for something");
        ensure!(c.focused_name("toggle")?, "a press in the list's padding moved focus");
        Ok(())
    }

    async fn tabs_disabled_press(c: &mut Checker) -> Check {
        set_tab_active(c, "default", 1).await?;
        let at = center(trigger(c, "default", 2).await?);
        c.focus("toggle").await?;
        let before = tab_log(c)?.len();
        c.press(at).await?;
        ensure!(tab_active(c, "default")? == 1, "a press on the disabled Billing activated it");
        ensure!(tab_log(c)?.len() == before, "a press on a disabled trigger asked for something");
        ensure!(c.focused_name("toggle")?, "a press on a disabled trigger moved focus");
        Ok(())
    }

    /// The centre of the close button of trigger `bounds`: an `IconXs`
    /// button (1.5rem) against the trigger's 0.25rem right padding.
    fn close_button(bounds: Bounds<Pixels>, rem: f32) -> Point<Pixels> {
        point(bounds.right() - px(rem), bounds.center().y)
    }

    /// The spec's scenario: a press on an inactive trigger's close button
    /// (shown under the pointer) asks to close it and doesn't activate it;
    /// the active trigger's button closes it too.
    async fn tabs_close_button(c: &mut Checker) -> Check {
        set_tab_active(c, "strip", 0).await?;
        let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
        let labels = tab_labels(c, "strip")?;
        let at = close_button(trigger(c, "strip", 1).await?, rem);
        c.hover(at).await?;
        c.tick().await;
        let before = tab_log(c)?.len();
        c.press(at).await?;
        let log = tab_log(c)?;
        ensure!(log[before..] == ["strip:close:1"], "the close button's press made the owner hear {:?}", &log[before..]);
        let mut expected = labels.clone();
        expected.remove(1);
        ensure!(tab_labels(c, "strip")? == expected, "the tabs are {:?} after closing the second", tab_labels(c, "strip")?);
        ensure!(tab_active(c, "strip")? == 0, "closing the second tab changed the active one");
        let at = close_button(trigger(c, "strip", 0).await?, rem);
        c.press(at).await?;
        let log = tab_log(c)?;
        ensure!(log[before + 1..] == ["strip:close:0"], "the active trigger's close button made the owner hear {:?}", &log[before + 1..]);
        Ok(())
    }

    /// The spec's scenario: a middle press on a closable trigger asks to
    /// close it; on a trigger that doesn't close it does nothing, and
    /// neither moves focus.
    async fn tabs_middle_click(c: &mut Checker) -> Check {
        set_tab_active(c, "strip", 0).await?;
        let labels = tab_labels(c, "strip")?;
        let at = center(trigger(c, "strip", 2).await?);
        c.focus("toggle").await?;
        let before = tab_log(c)?.len();
        c.button_down(MouseButton::Middle, at).await?;
        c.button_up(MouseButton::Middle, at).await?;
        let log = tab_log(c)?;
        ensure!(log[before..] == ["strip:close:2"], "the middle press made the owner hear {:?}", &log[before..]);
        let mut expected = labels.clone();
        expected.remove(2);
        ensure!(tab_labels(c, "strip")? == expected, "the tabs are {:?} after the middle press", tab_labels(c, "strip")?);
        ensure!(c.focused_name("toggle")?, "the middle press moved focus");
        let at = center(trigger(c, "plain", 0).await?);
        c.button_down(MouseButton::Middle, at).await?;
        c.button_up(MouseButton::Middle, at).await?;
        ensure!(tab_log(c)?.len() == before + 1, "a middle press on a trigger that doesn't close asked for something");
        ensure!(tabs_of(c, "plain")?.tabs.len() == 4, "a middle press closed a trigger that doesn't close");
        ensure!(c.focused_name("toggle")?, "the middle press on the plain list moved focus");
        Ok(())
    }

    /// A secondary press on a trigger of a list with `on_context_menu` asks
    /// its owner for that trigger's menu, which the gallery opens at the
    /// pointer: nothing is activated or closed, the release within 10px
    /// leaves the menu open, and escape gives focus back. On a list without
    /// the handler the press asks for nothing.
    async fn tabs_context_menu(c: &mut Checker) -> Check {
        set_tab_active(c, "strip", 0).await?;
        let at = center(trigger(c, "strip", 2).await?);
        c.focus("toggle").await?;
        let before = tab_log(c)?.len();
        c.button_down(MouseButton::Right, at).await?;
        c.tick().await;
        let log = tab_log(c)?;
        ensure!(log[before..] == ["strip:menu:2"], "the secondary press made the owner hear {:?}", &log[before..]);
        ensure!(open_menu(c, Which::Context)?.is_some(), "the secondary press opened no menu");
        let bounds = menu_bounds(c, Which::Context)?;
        ensure!(
            close_to(bounds.left(), at.x) && close_to(bounds.top(), at.y),
            "the menu's corner is at {:?}, not the pointer's {at:?}",
            bounds.origin
        );
        c.button_up(MouseButton::Right, at).await?;
        ensure!(open_menu(c, Which::Context)?.is_some(), "the release of the opening press closed the menu");
        ensure!(tab_active(c, "strip")? == 0, "the secondary press activated a trigger");
        c.key("escape").await?;
        ensure!(open_menu(c, Which::Context)?.is_none(), "escape left the menu open");
        ensure!(c.focused_name("toggle")?, "escape didn't give focus back to the toggle");
        let at = center(trigger(c, "plain", 0).await?);
        c.button_down(MouseButton::Right, at).await?;
        c.button_up(MouseButton::Right, at).await?;
        ensure!(tab_log(c)?.len() == before + 1, "a secondary press on a list without a menu asked for something");
        ensure!(open_menu(c, Which::Context)?.is_none(), "a secondary press on a list without a menu opened one");
        Ok(())
    }

    /// The spec's scenario: the first trigger dragged onto the third asks
    /// to move it to the third place, and while it is over the third a
    /// primary bar on that trigger's right marks where it will land.
    async fn tabs_drag(c: &mut Checker) -> Check {
        set_tab_active(c, "strip", 0).await?;
        let labels = tab_labels(c, "strip")?;
        let from = center(trigger(c, "strip", 0).await?);
        // Near the third trigger's left edge, so the preview, which keeps the
        // pointer where it pressed the first trigger, is clear of the bar on
        // its right.
        let target = trigger(c, "strip", 2).await?;
        let to = point(target.left() + px(12.), target.center().y);
        let primary = c.with(|_, _, cx| over(cx.ui_theme().primary, cx.ui_theme().primary))?;
        let before = tab_log(c)?.len();
        c.button_down(MouseButton::Left, from).await?;
        c.button_move(MouseButton::Left, point(from.x + px(8.), from.y)).await?;
        c.button_move(MouseButton::Left, to).await?;
        let dragging = c.with(|_, _, cx| cx.has_active_drag())?;
        // As the target is drawn now, with the bar.
        let target = c.recorded("tab:strip:2")?;
        let bar = c.pixel(point(target.right() - px(1.), target.center().y)).await;
        c.button_up(MouseButton::Left, to).await?;
        ensure!(dragging, "pressing the first trigger and moving onto the third started no drag");
        let bar = bar?;
        ensure!(near(bar, primary), "the third trigger's right edge shows {bar:?} while dragged over, not the primary bar");
        let log = tab_log(c)?;
        ensure!(
            log[before..] == ["strip:activate:0:pointer", "strip:move:0->2"],
            "the owner heard {:?}",
            &log[before..]
        );
        let expected = vec![labels[1].clone(), labels[2].clone(), labels[0].clone(), labels[3].clone()];
        ensure!(tab_labels(c, "strip")? == expected, "the tabs are {:?} after the drop", tab_labels(c, "strip")?);
        ensure!(tab_active(c, "strip")? == 2, "the moved tab didn't stay active");
        Ok(())
    }

    /// A trigger's tooltip shows after the pointer rests on it.
    async fn tabs_tooltip(c: &mut Checker) -> Check {
        set_tab_active(c, "strip", 0).await?;
        let at = center(trigger(c, "strip", 1).await?);
        let tooltip = tooltip_colour(c)?;
        let sample = tooltip_point(at);
        rest(c, at).await?;
        let shown = c.pixel(sample).await?;
        ensure!(near(shown, tooltip), "resting on a trigger showed {shown:?} at {sample:?}, not the tooltip {tooltip:?}");
        Ok(())
    }

    // ---- cards ----

    use brindle_ui::{CARD_BORDER, CARD_HEADER_HEIGHT, CardColors, card_style};

    /// Whether two laid-out boxes match, within a pixel on each edge.
    fn same_box(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
        close_to(a.left(), b.left()) && close_to(a.top(), b.top()) && close_to(a.right(), b.right()) && close_to(a.bottom(), b.bottom())
    }

    /// `bounds` less `inset` on every side.
    fn inset(bounds: Bounds<Pixels>, inset: Pixels) -> Bounds<Pixels> {
        Bounds {
            origin: point(bounds.left() + inset, bounds.top() + inset),
            size: gpui::size(bounds.size.width - inset * 2., bounds.size.height - inset * 2.),
        }
    }

    /// Within `tolerance` on every channel.
    fn within(a: [u8; 3], b: [u8; 3], tolerance: u8) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
    }

    /// The colour of the text drawn across `row` over `surface`: per
    /// channel, the value farthest from the surface's, as
    /// `tests/e2e/capture.rs`'s `Image::ink` reads it. Subpixel
    /// antialiasing gives each channel its own coverage, so few pixels have
    /// the text's colour on all three at once, but each channel reaches it
    /// where a stroke covers its subpixel.
    fn ink(row: &[[u8; 3]], surface: [u8; 3]) -> [u8; 3] {
        std::array::from_fn(|i| row.iter().map(|p| p[i]).max_by_key(|v| v.abs_diff(surface[i])).unwrap_or(surface[i]))
    }

    /// The points across a header's title, through its middle: from past
    /// the leading dot to the header's middle.
    fn title_row(header: Bounds<Pixels>) -> Vec<Point<Pixels>> {
        let (left, right) = (f32::from(header.left()) + 24., f32::from(header.center().x));
        (0..((right - left) as usize)).map(|dx| point(px(left + dx as f32), header.center().y)).collect()
    }

    /// The spec's "Header optional": a card drawn without a header has its
    /// content fill the whole card inside its border.
    async fn card_headerless_fills(c: &mut Checker) -> Check {
        let card = c.reveal("card:plain").await?;
        let content = c.recorded("card:plain:content")?;
        let inner = inset(card, CARD_BORDER);
        ensure!(same_box(content, inner), "the headerless card's content is laid out at {content:?}, not {inner:?} (inside the border)");
        Ok(())
    }

    /// The card's header row: inside the border at the card's top, the
    /// header's height, and the content below it.
    async fn card_header_above_content(c: &mut Checker) -> Check {
        let card = c.reveal("card:default").await?;
        let header = c.recorded("card:default:header")?;
        let inner = inset(card, CARD_BORDER);
        ensure!(
            close_to(header.top(), inner.top()) && close_to(header.left(), inner.left()) && close_to(header.right(), inner.right()),
            "the header is at {header:?}, not along the top of {inner:?}"
        );
        ensure!(
            close_to(header.size.height, CARD_HEADER_HEIGHT),
            "the header is {:?} tall, not {CARD_HEADER_HEIGHT:?}",
            header.size.height
        );
        Ok(())
    }

    /// The spec's "Default colours" (surface, title and border from the
    /// card, foreground and border tokens, the line under the header in the
    /// border token), and the corners on the background.
    async fn card_default_colours(c: &mut Checker) -> Check {
        let card = c.reveal("card:default").await?;
        let header = c.recorded("card:default:header")?;
        let s = c.with(|_, _, cx| card_style(&cx.ui_theme()))?;
        card_colours(c, card, header, s, "default").await
    }

    /// The spec's "Owner colours": a card given a terminal's colours is
    /// drawn in them, header included, whichever token set is active; an
    /// inactive header's title is in the owner's muted colour.
    async fn card_owner_colours(c: &mut Checker) -> Check {
        let owner = super::owner_card_colors();
        let result = card_owner_colours_in_both_sets(c, owner).await;
        c.with(|gallery, _, cx| gallery.set_dark(false, cx))?;
        c.tick().await;
        result
    }

    async fn card_owner_colours_in_both_sets(c: &mut Checker, owner: CardColors) -> Check {
        for dark in [false, true] {
            c.with(move |gallery, _, cx| gallery.set_dark(dark, cx))?;
            c.tick().await;
            let card = c.reveal("card:owner").await?;
            let header = c.recorded("card:owner:header")?;
            let s = c.with(move |_, _, cx| card_style(&cx.ui_theme()).with_colors(owner))?;
            card_colours(c, card, header, s, if dark { "owner (dark set)" } else { "owner (light set)" }).await?;
            // The inactive card's title is muted, not in the text colour.
            let inactive = c.recorded("card:owner-inactive")?;
            let inactive_header = Bounds {
                origin: point(inactive.left() + CARD_BORDER, inactive.top() + CARD_BORDER),
                size: gpui::size(inactive.size.width - CARD_BORDER * 2., CARD_HEADER_HEIGHT),
            };
            let (surface, text, muted) = (over(s.surface, s.surface), over(s.text, s.surface), over(s.muted, s.surface));
            let shown = ink(&c.pixels(&title_row(inactive_header)).await?, surface);
            ensure!(
                within(shown, muted, 32) && !within(shown, text, 32),
                "the muted title's ink is {shown:?}, not the muted {muted:?} (text {text:?})"
            );
        }
        Ok(())
    }

    /// Reads one card's surface, title, border, header line and corner.
    async fn card_colours(
        c: &mut Checker,
        card: Bounds<Pixels>,
        header: Bounds<Pixels>,
        s: brindle_ui::CardStyle,
        which: &str,
    ) -> Check {
        // The surfaces are opaque, in the tokens and the owner's colours.
        let surface = over(s.surface, s.surround);
        let (text, border, surround) = (over(s.text, s.surface), over(s.border, s.surface), over(s.surround, s.surround));
        let samples = [
            // The content's empty bottom middle.
            point(card.center().x, card.bottom() - px(8.)),
            // The left border, half way down.
            point(card.left() + px(0.5), card.center().y),
            // The line under the header.
            point(card.center().x, header.bottom() - px(0.5)),
            // Just inside the top left corner's square, outside its arc.
            point(card.left() + px(1.5), card.top() + px(1.5)),
        ];
        let shown = c.pixels(&samples).await?;
        ensure!(near(shown[0], surface), "the {which} card's surface is {:?}, not {surface:?}", shown[0]);
        ensure!(near(shown[1], border), "the {which} card's border is {:?}, not {border:?}", shown[1]);
        ensure!(near(shown[2], border), "the {which} card's header line is {:?}, not {border:?}", shown[2]);
        ensure!(near(shown[3], surround), "the {which} card's corner is {:?}, not the surround {surround:?}", shown[3]);
        let title = ink(&c.pixels(&title_row(header)).await?, surface);
        ensure!(within(title, text, 32), "the {which} card's title ink is {title:?}, not the text {text:?}");
        Ok(())
    }

    /// The spec's "Ring outside the border": the ringed card is laid out as
    /// the plain one is, and a band in the ring colour shows just above its
    /// border, where the plain card shows the background.
    async fn card_ring(c: &mut Checker) -> Check {
        let off = c.reveal("card:ring-off").await?;
        let on = c.recorded("card:ring-on")?;
        ensure!(
            close_to(on.size.width, off.size.width) && close_to(on.size.height, off.size.height) && close_to(on.top(), off.top()),
            "the ringed card is laid out at {on:?}, the plain one at {off:?}: the ring took room"
        );
        let (background, ring) = c.with(|_, _, cx| {
            let t = &cx.ui_theme();
            (over(t.background, t.background), over(brindle_ui::focus_ring(t), t.background))
        })?;
        let above = |bounds: Bounds<Pixels>| point(bounds.center().x, bounds.top() - px(1.5));
        let shown = c.pixels(&[above(on), above(off)]).await?;
        ensure!(near(shown[0], ring), "above the ringed card shows {:?}, not the ring {ring:?}", shown[0]);
        ensure!(near(shown[1], background), "above the plain card shows {:?}, not the background {background:?}", shown[1]);
        Ok(())
    }

    /// The spec's "Content with a square background": each corner of the
    /// headerless card, whose content paints a square to its box, shows the
    /// surround outside the rounded border, and the content shows inside.
    async fn card_corners(c: &mut Checker) -> Check {
        let card = c.reveal("card:plain").await?;
        let (surround, border) = c.with(|_, _, cx| {
            let s = card_style(&cx.ui_theme());
            (over(s.surround, s.surround), over(s.border, s.surround))
        })?;
        let square = {
            let rgb = gpui::rgb(super::CARD_SQUARE);
            [(rgb.r * 255.).round() as u8, (rgb.g * 255.).round() as u8, (rgb.b * 255.).round() as u8]
        };
        let d = px(1.5);
        let corners = [
            point(card.left() + d, card.top() + d),
            point(card.right() - d, card.top() + d),
            point(card.right() - d, card.bottom() - d),
            point(card.left() + d, card.bottom() - d),
        ];
        let mut samples = corners.to_vec();
        samples.push(card.center());
        samples.push(point(card.left() + px(0.5), card.center().y));
        let shown = c.pixels(&samples).await?;
        for (ix, at) in corners.iter().enumerate() {
            ensure!(
                near(shown[ix], surround),
                "corner {ix} at {at:?} shows {:?}, not the surround {surround:?} (the content is {square:?})",
                shown[ix]
            );
        }
        ensure!(near(shown[4], square), "the content shows {:?}, not its square {square:?}", shown[4]);
        ensure!(near(shown[5], border), "the border over the content is {:?}, not {border:?}", shown[5]);
        Ok(())
    }

    // ---- the AI elements ----------------------------------------------------

    use brindle_ui::{ConfirmationState, Follow, PageDirection, PromptStatus, Queued, Resend};

    /// The prompt input's text, cursor and what it asked the gallery.
    fn prompt_state(c: &mut Checker) -> Result<(String, usize, Vec<String>), Failure> {
        c.with(|gallery, _, cx| {
            let area = gallery.prompt.read(cx).area().read(cx);
            (area.text().to_string(), area.cursor(), gallery.prompt_log.clone())
        })
    }

    async fn focus_prompt(c: &mut Checker) -> Result<(), Failure> {
        let handle = c.with(|gallery, _, cx| gallery.prompt.focus_handle(cx))?;
        c.focus_handle(&handle).await
    }

    async fn type_text(c: &mut Checker, text: &str) -> Result<(), Failure> {
        for ch in text.chars() {
            c.key(&ch.to_string()).await?;
        }
        Ok(())
    }

    /// The `text-input` scenarios keys drive in a text area, through the
    /// app's keymap: shift-enter breaks the line, up and down keep the
    /// column, and enter goes on to the owner.
    async fn textarea_line_keys(c: &mut Checker) -> Check {
        focus_prompt(c).await?;
        type_text(c, "abc").await?;
        c.key("shift-enter").await?;
        type_text(c, "d").await?;
        let (text, cursor, _) = prompt_state(c)?;
        ensure!(text == "abc\nd" && cursor == 5, "shift-enter and d gave {text:?} at {cursor}");
        c.key("up").await?;
        let (_, cursor, _) = prompt_state(c)?;
        ensure!(cursor == 1, "up from the second line's column 1 went to {cursor}, not 1");
        c.key("end").await?;
        c.key("down").await?;
        let (_, cursor, _) = prompt_state(c)?;
        ensure!(cursor == 5, "down from the end of `abc` went to {cursor}, not the end of `d` (5)");
        Ok(())
    }

    /// The spec's "Blank text", then enter with text submits it, and the
    /// gallery, as owner, clears the draft.
    async fn prompt_enter_submits_and_blank_asks_nothing(c: &mut Checker) -> Check {
        focus_prompt(c).await?;
        c.key("enter").await?;
        c.key("space").await?;
        c.key("enter").await?;
        let (text, _, log) = prompt_state(c)?;
        ensure!(log.is_empty(), "enter in a blank prompt asked {log:?}");
        ensure!(text == " ", "the blank prompt's text is {text:?}");
        let items = c.with(|gallery, _, _| gallery.conversation_items.borrow().len())?;
        type_text(c, "hi").await?;
        c.key("enter").await?;
        let (text, _, log) = prompt_state(c)?;
        ensure!(log == [" hi"].map(|t| format!("submit:{t}")), "enter with text asked {log:?}");
        ensure!(text.is_empty(), "the owner's clear left {text:?}");
        let after = c.with(|gallery, _, cx| (gallery.conversation_items.borrow().len(), gallery.conversation.read(cx).follow()))?;
        ensure!(after == (items + 1, Follow::AtEnd), "the conversation is {after:?}, not one longer and at its end");
        Ok(())
    }

    /// The spec's "Stop while streaming", by its keys: escape in the text
    /// area and enter on the stop button ask to stop; ready, escape asks
    /// nothing.
    async fn prompt_stop_while_streaming(c: &mut Checker) -> Check {
        c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_status(PromptStatus::Streaming, cx)))?;
        focus_prompt(c).await?;
        c.key("escape").await?;
        let stop = c.with(|gallery, _, cx| gallery.prompt.read(cx).stop_button())?;
        let Some(stop) = stop else { fail!("streaming, the prompt input has no stop button") };
        // The stop button is the last stop before the corners: Tab from the
        // permission's last button lands on it.
        c.focus("confirm-reject").await?;
        c.key("tab").await?;
        ensure!(c.focused(&stop)?, "Tab from the permission's last button didn't reach the stop button");
        c.key("enter").await?;
        let (_, _, log) = prompt_state(c)?;
        ensure!(log == ["stop", "stop"], "escape and enter on the stop button asked {log:?}");
        c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_status(PromptStatus::Ready, cx)))?;
        focus_prompt(c).await?;
        c.key("escape").await?;
        let (_, _, log) = prompt_state(c)?;
        ensure!(log.len() == 2, "escape while ready asked {log:?}");
        Ok(())
    }

    /// The spec's "Queued row" and "Held row", by keys: the row's buttons
    /// follow the text area in Tab order, each asks the owner, and the
    /// draft is untouched.
    async fn prompt_queue_row(c: &mut Checker) -> Check {
        focus_prompt(c).await?;
        type_text(c, "draft").await?;
        let held = Queued::Held { text: "next".into(), reason: "the turn was stopped".into(), resend: Resend::Available };
        c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_queued(Some(held), cx)))?;
        c.tick().await;
        let stops = c.with(|gallery, _, cx| gallery.prompt.read(cx).row_stops())?;
        ensure!(stops.len() == 2, "a held row has {} stops, not send again and discard", stops.len());
        c.key("tab").await?;
        ensure!(c.focused(&stops[0])?, "Tab from the text area didn't reach send again");
        c.key("space").await?;
        c.key("tab").await?;
        ensure!(c.focused(&stops[1])?, "Tab from send again didn't reach discard");
        c.key("enter").await?;
        let waiting = Queued::waiting("next");
        c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_queued(Some(waiting), cx)))?;
        c.tick().await;
        let stops = c.with(|gallery, _, cx| gallery.prompt.read(cx).row_stops())?;
        ensure!(stops.len() == 1, "a waiting row has {} stops, not its remove button", stops.len());
        c.focus_handle(&stops[0]).await?;
        c.key("space").await?;
        let (text, _, log) = prompt_state(c)?;
        ensure!(log == ["resend", "remove", "remove"], "the row's buttons asked {log:?}");
        ensure!(text == "draft", "the row changed the draft to {text:?}");
        Ok(())
    }

    /// The spec's "Action after the reason", by keys: disabled with a reason
    /// and an action, Tab from the text area reaches the action, enter and
    /// space on it ask the owner, and the draft is untouched; taken away,
    /// it is no stop.
    async fn prompt_reason_action(c: &mut Checker) -> Check {
        focus_prompt(c).await?;
        type_text(c, "draft").await?;
        c.with(|gallery, _, cx| {
            gallery.prompt.update(cx, |prompt, cx| {
                prompt.set_status(PromptStatus::Disabled, cx);
                prompt.set_reason(Some("the agent has exited".into()), cx);
                prompt.set_action(Some("Continue conversation".into()), cx);
            })
        })?;
        c.tick().await;
        let stop = c.with(|gallery, _, cx| gallery.prompt.read(cx).action_stop())?;
        let Some(stop) = stop else { fail!("with an action, the prompt input has no action stop") };
        c.key("tab").await?;
        ensure!(c.focused(&stop)?, "Tab from the text area didn't reach the action");
        c.key("enter").await?;
        c.key("space").await?;
        let (text, _, log) = prompt_state(c)?;
        ensure!(log == ["action", "action"], "enter and space on the action asked {log:?}");
        ensure!(text == "draft", "the action changed the draft to {text:?}");
        c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_action(None, cx)))?;
        c.tick().await;
        let stop = c.with(|gallery, _, cx| gallery.prompt.read(cx).action_stop())?;
        ensure!(stop.is_none(), "the action taken away is still a stop");
        Ok(())
    }

    /// The spec's "Prompt input suggestions" and "Prompt input footer
    /// items", by keys: while suggestions show, down, tab, enter and escape
    /// ask the owner and leave the text and focus alone; taken away, Tab
    /// from the text area passes the footer by.
    async fn prompt_suggestions_and_footer(c: &mut Checker) -> Check {
        focus_prompt(c).await?;
        type_text(c, "/co").await?;
        let row = |key: &str| brindle_ui::Suggestion {
            key: key.to_string().into(),
            label: format!("/{key}").into(),
            hint: None,
            description: Some("a command".into()),
            badge: (key == "context").then(|| "Brindle".into()),
        };
        // Grouped under headings (Command's `CommandGroup`), the
        // highlight moving across them by the owner's keys.
        let rows = brindle_ui::Suggestions {
            rows: vec![row("compact"), row("context")],
            highlighted: 0,
            headings: vec![("Commands".into(), 0), ("Skills".into(), 1)],
        };
        c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_suggestions(Some(rows), cx)))?;
        c.tick().await;
        for key in ["down", "tab", "enter", "escape"] {
            c.key(key).await?;
        }
        let (text, _, log) = prompt_state(c)?;
        let asked = ["Down", "Tab", "Enter", "Escape"].map(|key| format!("suggestion-key:{key}"));
        ensure!(log == asked, "the keys asked {log:?}");
        ensure!(text == "/co", "the keys changed the text to {text:?}");
        let area = c.with(|gallery, _, cx| gallery.prompt.focus_handle(cx))?;
        ensure!(c.focused(&area)?, "the text area lost focus to the suggestions");
        c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_suggestions(None, cx)))?;
        c.tick().await;
        let stops = c.with(|gallery, _, cx| {
            let prompt = gallery.prompt.read(cx);
            (prompt.row_stops().len(), prompt.action_stops().len(), prompt.footer().len())
        })?;
        ensure!(stops == (0, 0, 4), "the footer's items are {stops:?}, not four items and no stops");
        Ok(())
    }

    /// The spec's "Prompt input attachments", "Tab skips them": the
    /// gallery's prompt shows its three attachments (a command's output, a
    /// file and a pasted image with its picture), and the window's focus
    /// stops are the same with them as without.
    async fn prompt_attachments_add_no_stops(c: &mut Checker) -> Check {
        use brindle_ui::FocusStops as _;
        let (shown, with) = c.with(|gallery, _, cx| (gallery.prompt.read(cx).attachments().to_vec(), gallery.stops(cx)))?;
        ensure!(shown.len() == 3, "the prompt shows {} attachments, not 3", shown.len());
        let pictures = shown.iter().filter(|item| item.picture.is_some()).count();
        ensure!(pictures == 1, "the prompt's attachments carry {pictures} pictures, not the pasted image's one");
        let restore = shown.clone();
        c.with(|gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_attachments(Vec::new(), cx)))?;
        c.tick().await;
        let without = c.with(|gallery, _, cx| gallery.stops(cx))?;
        c.with(move |gallery, _, cx| gallery.prompt.update(cx, |prompt, cx| prompt.set_attachments(restore, cx)))?;
        c.tick().await;
        ensure!(with == without, "the attachments changed the stops: {} with, {} without", with.len(), without.len());
        Ok(())
    }

    /// The spec's "Requested" and "Answered": space on the focused Reject
    /// asks for it; answered, the outcome shows and the buttons are no
    /// stops.
    async fn confirmation_space_on_reject(c: &mut Checker) -> Check {
        c.focus("confirm-reject").await?;
        c.key("space").await?;
        let (log, state) = c.with(|gallery, _, _| (gallery.permission_log.clone(), gallery.permission.clone()))?;
        ensure!(log == ["Reject"], "space on Reject asked {log:?}");
        ensure!(
            state == ConfirmationState::Rejected { label: "Reject".into() },
            "the permission is {state:?}, not rejected with Reject"
        );
        let reject = c.handle("confirm-reject")?;
        let listed = c.with(move |gallery, _, cx| {
            use brindle_ui::FocusStops as _;
            gallery.stops(cx).contains(&reject)
        })?;
        ensure!(!listed, "an answered permission's button is still a stop");
        Ok(())
    }

    /// The spec's "Alert actions": enter on the focused Retry asks the
    /// owner for `retry`, and it is a stop of the gallery's.
    async fn alert_actions_ask_by_key(c: &mut Checker) -> Check {
        c.with(|gallery, _, _| gallery.permission_log.clear())?;
        c.focus("alert-retry").await?;
        c.key("enter").await?;
        let log = c.with(|gallery, _, _| gallery.permission_log.clone())?;
        ensure!(log == ["alert:retry"], "enter on Retry asked {log:?}");
        let retry = c.handle("alert-retry")?;
        let listed = c.with(move |gallery, _, cx| {
            use brindle_ui::FocusStops as _;
            gallery.stops(cx).contains(&retry)
        })?;
        ensure!(listed, "the alert's Retry is no stop");
        Ok(())
    }

    /// The spec's "Suggestion": the button is the stop right after the
    /// prompt input, and enter on it asks the owner with its key.
    async fn suggestion_after_the_prompt_input(c: &mut Checker) -> Check {
        let suggestion = c.handle("suggestion")?;
        let after = c.with(move |gallery, _, cx| {
            use brindle_ui::FocusStops as _;
            let stops = gallery.stops(cx);
            let prompt = gallery.prompt.read(cx).focus_handle(cx);
            stops.iter().position(|stop| *stop == prompt).map(|at| stops.get(at + 1) == Some(&suggestion))
        })?;
        ensure!(after == Some(true), "the suggestion isn't the stop after the prompt input ({after:?})");
        c.focus("suggestion").await?;
        c.key("enter").await?;
        let log = c.with(|gallery, _, _| gallery.prompt_log.clone())?;
        ensure!(log.last().map(String::as_str) == Some("suggest:tests"), "enter on the suggestion asked {log:?}");
        Ok(())
    }

    /// The spec's "Destructive tone": requested, the frame is the tint with
    /// the destructive border and the warning icon; answered, it is the
    /// default tone's, and the answered demo row reads the card colour
    /// inside its border (a pixel read, on Windows).
    async fn confirmation_destructive_answered(c: &mut Checker) -> Check {
        use brindle_ui::{ConfirmationState, ConfirmationTone, confirmation_frame};
        let tokens = c.with(|_, _, cx| cx.window_theme())?;
        let requested = confirmation_frame(ConfirmationTone::Destructive, &ConfirmationState::Requested, &tokens);
        ensure!(
            requested.warning && requested.background == tokens.destructive_tint && requested.border == tokens.destructive,
            "a requested destructive confirmation draws {requested:?}"
        );
        let answered = ConfirmationState::Accepted { label: "Allow once".into() };
        let frame = confirmation_frame(ConfirmationTone::Destructive, &answered, &tokens);
        let plain = confirmation_frame(ConfirmationTone::Default, &answered, &tokens);
        ensure!(frame == plain, "an answered destructive confirmation draws {frame:?}, not the default {plain:?}");
        let bounds = c.reveal("permission-answered").await?;
        // Inside the border, in the padding left of the title.
        let sample = point(bounds.left() + px(4.), bounds.top() + bounds.size.height / 2.);
        match c.pixel(sample).await {
            Ok(shown) => {
                let expected = over(tokens.card, tokens.background);
                ensure!(near(shown, expected), "the answered row at {sample:?} is {shown:?}, not the card {expected:?}");
                Ok(())
            }
            // No pixel reads on Linux: the frame's decision is checked.
            Err(Failure::Skip(_)) => Ok(()),
            Err(failure) => Err(failure),
        }
    }

    /// The spec's "Radio groups": the login questionnaire's group is one
    /// stop; down chooses API Key, up wraps past the disabled row to Log in
    /// with Google, down again to API Key; tab reaches `Log in`, and enter
    /// asks for the chosen method.
    async fn radio_group_login(c: &mut Checker) -> Check {
        c.focus("login-group").await?;
        c.key("down").await?;
        let chosen = c.with(|gallery, _, _| gallery.login_choice.clone())?;
        ensure!(chosen.as_ref().map(|key| key.as_ref()) == Some("key"), "down chose {chosen:?}");
        c.key("up").await?;
        c.key("up").await?;
        let chosen = c.with(|gallery, _, _| gallery.login_choice.clone())?;
        ensure!(chosen.as_ref().map(|key| key.as_ref()) == Some("key"), "up twice wrapped past the disabled row to {chosen:?}");
        c.key("tab").await?;
        let submit = c.handle("login-submit")?;
        let focused = c.with(move |_, window, _| submit.is_focused(window))?;
        ensure!(focused, "tab from the group didn't reach Log in");
        c.key("enter").await?;
        let log = c.with(|gallery, _, _| gallery.permission_log.clone())?;
        ensure!(log == ["login:key"], "enter on Log in asked {log:?}");
        Ok(())
    }

    /// The spec's "Scrolled away": paged up, an item added at the end
    /// leaves the list's position alone; the end follows again after.
    async fn scroller_keeps_the_view_while_away(c: &mut Checker) -> Check {
        c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)))?;
        c.tick().await;
        let top = |c: &mut Checker| {
            c.with(|gallery, _, cx| {
                let s = gallery.conversation.read(cx);
                let top = s.scroll_top();
                (s.follow(), top.item_ix, top.offset_in_item)
            })
        };
        let before = top(c)?;
        ensure!(before.0 == Follow::Away, "a page up left the scroller following its end");
        c.with(|gallery, _, cx| {
            let count = {
                let mut items = gallery.conversation_items.borrow_mut();
                items.push(super::DemoItem::Message(
                    brindle_ui::MessageFrom::Assistant,
                    brindle_ui::BubblePart::Whole,
                    "A late answer.".into(),
                ));
                items.len()
            };
            gallery.conversation.update(cx, |s, cx| s.splice(count - 1..count - 1, 1, cx));
        })?;
        c.tick().await;
        let after = top(c)?;
        ensure!(after == before, "an item added while away moved the list from {before:?} to {after:?}");
        c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_to_end(cx)))?;
        c.tick().await;
        let end = top(c)?;
        ensure!(end.0 == Follow::AtEnd, "scrolling to the end didn't follow it ({end:?})");
        Ok(())
    }

    /// The spec's "The item at the top grows": scrolled away with an item's
    /// middle at the view's top, that item replaced by a longer one keeps
    /// the view where it was (the same item, the same offset into it).
    async fn scroller_top_item_grows(c: &mut Checker) -> Check {
        let top = |c: &mut Checker| {
            c.with(|gallery, _, cx| {
                let s = gallery.conversation.read(cx);
                let top = s.scroll_top();
                (s.follow(), top.item_ix, top.offset_in_item)
            })
        };
        let mut before = top(c)?;
        for _ in 0..20 {
            if before.0 == Follow::Away && before.2 > px(0.) && before.1 > 0 {
                break;
            }
            c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)))?;
            c.tick().await;
            before = top(c)?;
        }
        ensure!(before.0 == Follow::Away && before.2 > px(0.) && before.1 > 0, "no item's middle at the top: {before:?}");
        c.with(|gallery, _, cx| {
            // The list's item 0 is the top row: the owner's index is one less.
            let ix = before.1 - 1;
            gallery.conversation_items.borrow_mut()[ix] = super::DemoItem::Message(
                brindle_ui::MessageFrom::Assistant,
                brindle_ui::BubblePart::Whole,
                "A message that grew while it was read, ".repeat(40).into(),
            );
            gallery.conversation.update(cx, |s, cx| s.splice(ix..ix + 1, 1, cx));
        })?;
        c.tick().await;
        c.tick().await;
        let after = top(c)?;
        ensure!(after == before, "the item at the top grew and the view moved from {before:?} to {after:?}");
        c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_to_end(cx)))?;
        c.tick().await;
        Ok(())
    }

    /// Paging up from the end reaches the top row ("Earlier messages"),
    /// which says so; scrolling to the end takes it out of view again.
    async fn scroller_pages_up_to_the_top_row(c: &mut Checker) -> Check {
        let in_view = |c: &mut Checker| c.with(|gallery, _, cx| gallery.conversation.read(cx).top_row_in_view());
        ensure!(!in_view(c)?, "the top row is in view at the conversation's end");
        for _ in 0..20 {
            if in_view(c)? {
                break;
            }
            c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)))?;
            c.tick().await;
        }
        ensure!(in_view(c)?, "paging up never brought the top row into view");
        c.with(|gallery, _, cx| gallery.conversation.update(cx, |s, cx| s.scroll_to_end(cx)))?;
        c.tick().await;
        c.tick().await;
        ensure!(!in_view(c)?, "the top row stayed in view at the end");
        Ok(())
    }

    /// The response with every block kind paints in its bubble (the
    /// components' own tests check the layout of each), taller than the
    /// lone code block beside it, which keeps its width.
    async fn response_paints(c: &mut Checker) -> Check {
        // Taller than the window, so not revealed: painted is enough.
        let response = c.recorded("response")?;
        let block = c.recorded("code-block")?;
        ensure!(response.size.width > px(500.), "the response's bubble is {response:?}, narrower than its row");
        ensure!(
            response.size.height > block.size.height * 4.,
            "the response ({response:?}) isn't much taller than one code block ({block:?})"
        );
        ensure!(block.size.width <= px(320.), "the code block ({block:?}) outgrew its 320px column");
        Ok(())
    }

    /// OpenSpec change `agents-chat-selection`: the demo response records
    /// every text it draws for its owner's hit tests, a point over a text
    /// lands in it, and a drag over the first paragraph (where the platform
    /// lets the checks post a pointer) selects within it.
    async fn response_selects(c: &mut Checker) -> Check {
        // Taller than the window: scrolled until its top shows, which is
        // as far as a reveal goes.
        let _ = c.reveal("response").await;
        c.with(|gallery, _, cx| {
            gallery.response_selection = Some((1, 0, 3));
            cx.notify();
        })?;
        c.tick().await;
        let texts = c.with(|gallery, _, _| gallery.response_frame.texts())?;
        let leaves = c.with(|gallery, _, _| brindle_ui::text_leaves(gallery.response.iter().map(|block| block.as_ref())).len())?;
        ensure!(!texts.is_empty() && texts.len() <= leaves, "{} texts recorded of {leaves}", texts.len());
        let Some((_, first)) = texts.iter().find(|(key, _)| *key == 1).copied() else { fail!("the first paragraph wasn't drawn") };
        let hit = c.with(move |gallery, _, _| gallery.response_frame.hit(first.center(), |_| true))?;
        ensure!(hit.map(|(key, _)| key) == Some(1), "a point over the first paragraph landed at {hit:?}");
        c.with(|gallery, _, cx| {
            gallery.response_selection = None;
            cx.notify();
        })?;
        c.tick().await;
        let from = point(first.left() + px(1.), first.top() + px(4.));
        let to = point(first.left() + px(60.), first.top() + px(4.));
        c.drag(from, to).await?;
        let selection = c.with(|gallery, _, _| gallery.response_selection)?;
        ensure!(
            matches!(selection, Some((1, 0, head)) if head > 0),
            "a drag over the first paragraph selected {selection:?}"
        );
        Ok(())
    }

    /// The spec's "Copy button": a press on the lone code block's copy
    /// button reports its text, and focus stays where it was.
    async fn code_block_copy_press(c: &mut Checker) -> Check {
        c.focus("behind").await?;
        let block = c.reveal("code-block").await?;
        let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
        // The ghost IconXs button (1.5rem) at the header's end, inside the
        // 1px border, `pr-1` and `py-1`.
        let at = point(block.right() - px(1. + rem), block.top() + px(1. + rem));
        c.press(at).await?;
        let log = c.with(|gallery, _, _| gallery.response_log.clone())?;
        ensure!(
            log == ["copy:cargo run -p brindle-ui --example gallery\n"],
            "the copy button told the gallery {log:?}"
        );
        ensure!(c.focused_name("behind")?, "the press on the copy button moved focus");
        Ok(())
    }

    /// A long table's pieces, each its own block, one under another: they
    /// meet with no gap, at the same edges, the first (with the head)
    /// taller than the last, which has as many rows and no head.
    async fn table_pieces_join(c: &mut Checker) -> Check {
        c.reveal("table-piece:last").await?;
        let first = c.recorded("table-piece:first")?;
        let middle = c.recorded("table-piece:middle")?;
        let last = c.recorded("table-piece:last")?;
        for (above, below) in [(first, middle), (middle, last)] {
            // Snapped where the reveal leaves them, two pieces can meet a
            // pixel apart.
            ensure!((below.top() - above.bottom()).abs() <= SNAPPED, "a gap between pieces: {above:?} {below:?}");
            ensure!((below.left() - above.left()).abs() <= HALF, "the pieces' edges differ: {above:?} {below:?}");
            ensure!((below.size.width - above.size.width).abs() <= HALF, "the pieces' widths differ: {above:?} {below:?}");
        }
        ensure!(first.size.height > last.size.height, "the first piece ({first:?}) has no head over the last's ({last:?}) rows");
        Ok(())
    }

    /// Half a pixel, for bounds laid out to the half pixel.
    const HALF: Pixels = px(0.5);

    /// A pixel: two boxes of one layout at different places can paint a
    /// pixel apart once snapped. A label's wrapped line adds far more.
    const SNAPPED: Pixels = px(1.);

    /// The spec's "Parts of different lengths", "The other side fills the
    /// row" and "The person's bubble fits its text", with the platform's
    /// fonts: an agent's two parts (`Short.` and a paragraph wider than the
    /// row) have the row's width and the same edges; the person's `ok` is
    /// narrower than half the row, at its end.
    async fn message_parts_line_up(c: &mut Checker) -> Check {
        let short = c.recorded("parts:short")?;
        let long = c.recorded("parts:long")?;
        let user = c.recorded("parts:user")?;
        // An agent's ghost bubble has no border and no padding: its text
        // is as wide as the row.
        let inside = px(super::LAYOUT_ROW);
        ensure!((short.size.width - inside).abs() <= HALF, "the short part is {short:?}, not the row's width");
        ensure!(
            (short.left() - long.left()).abs() <= HALF && (short.right() - long.right()).abs() <= HALF,
            "the parts' edges don't line up: {short:?} over {long:?}"
        );
        ensure!(long.size.height > short.size.height, "the long part ({long:?}) didn't wrap");
        ensure!(user.size.width < px(super::LAYOUT_ROW / 2.), "the person's ok is {user:?}, wider than half the row");
        // The person's muted bubble pads its text px-3, at the row's end.
        ensure!(
            (user.right() - (short.right() - px(12.))).abs() <= HALF,
            "the person's ok ({user:?}) isn't at the row's end ({short:?}) inside its bubble's px-3"
        );
        Ok(())
    }

    /// Short trails placed straight in a flex column, and the login
    /// choices: their text is painted where their boxes are, on one line,
    /// not a letter a line spilling below. Reads painted pixels: a box can
    /// be right while its text was laid out at another width.
    async fn text_paints_inside_its_box(c: &mut Checker) -> Check {
        for name in ["breadcrumb:alone", "breadcrumb:link", "breadcrumb:deep", "breadcrumb:waiting", "login-choices"] {
            c.reveal(name).await?;
            let bounds = c.recorded(name)?;
            // The row just below the box, in the column's 12px gap: ink
            // there is text that spilled out of the box.
            let below = bounds.bottom() + px(6.);
            let bg = c.pixel(point(bounds.right() - px(2.), below)).await?;
            let row: Vec<_> = (0..100).map(|i| point(bounds.left() + px(2. + i as f32 * 3.), below)).collect();
            let spilled = c.pixels(&row).await?.into_iter().filter(|p| *p != bg).count();
            ensure!(spilled == 0, "{name} {bounds:?}: {spilled} inked pixels just below its box, its text spilled out");
            if name.starts_with("breadcrumb") {
                // Its first item's text reaches across, not down: ink 40px
                // in from its start on the middle line.
                let middle = bounds.top() + bounds.size.height / 2.;
                let across: Vec<_> = (0..12).map(|i| point(bounds.left() + px(28. + i as f32 * 2.), middle)).collect();
                let inked = c.pixels(&across).await?.into_iter().filter(|p| *p != bg).count();
                ensure!(inked > 0, "{name} {bounds:?}: no ink 28-50px along its middle line, its text isn't across");
            }
        }
        Ok(())
    }

    /// The spec's "A short label inside a message" and "A label too long
    /// for its row": a block labelled `rust` in an agent's message, and one
    /// whose label is wider than its 240px column, are each as tall as a
    /// block of the same code with no label beside them (whose header is the
    /// copy button's row), so each label is one line; the long one stays in
    /// its column.
    async fn code_block_label_one_line(c: &mut Checker) -> Check {
        let rust = c.recorded("label:rust")?;
        let none = c.recorded("label:none")?;
        let long = c.recorded("label:long")?;
        let none_narrow = c.recorded("label:none-narrow")?;
        ensure!(
            (rust.size.height - none.size.height).abs() <= SNAPPED,
            "labelled rust it is {rust:?}, unlabelled {none:?}: the label wrapped"
        );
        ensure!(
            (long.size.height - none_narrow.size.height).abs() <= SNAPPED,
            "with a long label it is {long:?}, unlabelled {none_narrow:?}: the label wrapped"
        );
        ensure!(long.size.width <= px(super::LAYOUT_NARROW) + HALF, "the long label pushed the block to {long:?}");
        Ok(())
    }

    /// The spec's "Reason line in a narrow input", with the platform's
    /// fonts: a 240px prompt input's `connecting to the terminal server` is
    /// at most a line taller than a one-letter reason's input (so on at
    /// most two lines), and the input stays in its column.
    async fn prompt_reason_wraps(c: &mut Checker) -> Check {
        let long = c.recorded("reason:long")?;
        let short = c.recorded("reason:x")?;
        let line = c.recorded("line:xs")?;
        ensure!(
            long.size.height <= short.size.height + line.size.height + HALF,
            "the reason's input is {long:?}, more than a line ({line:?}) taller than a one-letter reason's ({short:?})"
        );
        ensure!(long.size.width <= px(super::LAYOUT_NARROW) + HALF, "the reason pushed its input to {long:?}");
        Ok(())
    }

    /// The spec's "Label longer than the maximum", in real fonts: the long
    /// nvim title's trigger, alone in its list, holds the list at exactly
    /// the 15rem maximum and the list's padding on each side.
    async fn tab_trigger_long_label_at_maximum_width(c: &mut Checker) -> Check {
        let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
        let padding = brindle_ui::style::TAB_LIST_PADDING * 2.;
        let expected = px(super::demo_tab_width().max().0 * rem) + padding;
        let list = c.recorded("tabs:long")?;
        ensure!(
            (list.size.width - expected).abs() <= HALF,
            "the long title's list is {list:?}, not the {expected:?} of the maximum and the padding"
        );
        Ok(())
    }
}
