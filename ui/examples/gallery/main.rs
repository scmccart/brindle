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

#[macro_use]
mod check;
mod state;

use state::*;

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

