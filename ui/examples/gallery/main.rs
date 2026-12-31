//! The gallery: every component in every variant and size, light or dark,
//! with the dialog, popover, select and command cases of the spec.
//!
//! ```sh
//! cargo run -p brindle-ui --example gallery              # for a person
//! cargo run -p brindle-ui --example gallery -- --page button   # on a page, by its slug
//! cargo run -p brindle-ui --example gallery -- --check   # drives the checks
//! cargo run -p brindle-ui --example gallery -- --check --page button   # one page's
//! ```
//!
//! `--check` runs the scenarios of the `ui-components` spec from inside the
//! app, the way Brindle's `--action` and `--dump-screen-after` hooks do:
//! key presses go through `Window::dispatch_keystroke` (gpui's own key
//! dispatch, bindings and all), and the state is read back from the
//! components' entities and focus handles. Key releases and pointer events
//! go through `Window::dispatch_event`, which hands a `PlatformInput` to
//! this window's own handlers, at the bounds the components painted: input
//! to one window of this process, never to the desktop (the rule Brindle's
//! e2e probes follow). Where a check is about what is drawn (the focus
//! ring), the gallery reads its own window's pixels: `PrintWindow` on
//! Windows, the X server on Linux (`x11.rs`, so run under
//! `scripts/with-xvfb`). Where there is nothing to read from (a Wayland
//! session, no `DISPLAY`) those checks skip, or fail when
//! `BRINDLE_TEST_REQUIRE` lists `gallery-pixels`. It prints one `ok NAME`,
//! `FAIL NAME: why` or `SKIP NAME: why` line per check and exits non-zero
//! when any check failed or the app panicked.

mod catalogue;
#[macro_use]
mod check;
mod cli;
mod nav;
mod pages;
mod registry;
mod state;
#[cfg(target_os = "linux")]
mod x11;

use catalogue::*;
use nav::*;
use pages::*;
use state::*;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use brindle_ui::{
    ActiveTheme, Button, ButtonSize, ButtonVariant, Card, CardColors, CardHeader, Checkbox, Combobox, ComboboxEvent, Command,
    CommandEvent, CommandGroup, CommandItem, ItemMenuVia,
    Badge, ContextMenu, ContextMenuTarget, Dialog, Dismiss, DropdownMenu, DropdownTrigger, EdgeBar, FocusScope, FocusStops, Icon, Input, ItemKey, Kbd,
    Label,
    MenuEntry, MenuEvent, MenuItem, Overlay, Popover, PopoverContent, Select, SelectEvent, SelectOption,
    Separator,
    Switch, TabActivate, TabContextMenu, TabList, TabMenuVia, TabMove, TabTrigger, TabWidth, TextInput, Toggle, ToggleSize,
    ThemeScope, ToggleVariant, Tokens, Tooltip, TooltipFor, UiTheme,
};
use brindle_ui::{
    Alert, AlertAction, AlertVariant, BubblePart, Confirmation, ConfirmationAction, ConfirmationState, ConfirmationTone,
    Item, ItemSize, ItemVariant, Marker, MarkerVariant, Message, MessageFrom, MessageScroller, Plan, PlanItem, PlanStatus,
    PromptInput, PromptInputEvent, PromptStatus, Reasoning, SPINNER_STEPS, Shimmer, Spinner, Tool, TraceIcon, TraceStatus,
};
use brindle_ui::{CodeHighlight, CodeToken};
use std::ops::Range;
use brindle_ui::{CodeLine, CodeLineVariant, ContextLimit, ContextUsage, ContextValues, Diff, Empty, Progress, RadioGroup, RadioItem};
use brindle_ui::{Attachment, AttachmentSize, AttachmentState, Sheet, SheetFooter};
use brindle_ui::{ChainOfThought, ScrollAreaState, StepInset};
use brindle_ui::{
    Collapsible, CollapsibleContent, Sidebar, SidebarCollapsible, SidebarContent, SidebarFooter, SidebarGroup,
    SidebarGroupAction, SidebarGroupContent, SidebarGroupLabel, SidebarHeader, SidebarInput, SidebarInset, SidebarInsetContent,
    SidebarInsetHeader, SidebarMenu, SidebarMenuAction, SidebarMenuBadge, SidebarMenuButton, SidebarMenuButtonSize,
    SidebarMenuButtonVariant, SidebarMenuItem, SidebarMenuSkeleton, SidebarMenuSub, SidebarMenuSubButton, SidebarMenuSubItem,
    SidebarProvider, SidebarRail, SidebarSeparator, SidebarSide, SidebarState, SidebarVariant, Skeleton,
};
use brindle_ui::{
    ChoicePreview, HoverCard, HoverCardState, InputGroup, InputGroupAddon, InputGroupAlign, InputGroupText, InputGroupTextarea,
    ChipText, InlineToken, PreviewPlacement, SKELETON_STEPS, TextArea, TextAreaEvent, Textarea, TraceContent, TraceLine, TraceText, input_group_button,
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
    Pixels, Point, ScrollHandle, SharedString, Subscription, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, rems, rgb, size,
};

/// The layout section's widths: a conversation's row, and a narrow column
/// (a split zone's prompt input, a code block's label without room).
const LAYOUT_ROW: f32 = 360.;
const LAYOUT_NARROW: f32 = 240.;

/// The narrow prompt input's reason, an agent zone's while it connects.
const LAYOUT_REASON: &str = "connecting to the terminal server";
/// The prediction the page's second prompt input shows as ghost text.
const GHOST_DEMO: &str = "Run the tests and commit";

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
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match cli::parse(&args) {
        Ok(options) => options,
        Err(usage) => {
            eprintln!("{}", usage.message());
            std::process::exit(2);
        }
    };
    let (check, only) = (options.check, options.page);
    let start = only.unwrap_or(Page::ALL[0]);
    if check {
        check::install_guards();
    }
    // A title of its own per check run, which is how the checks find the
    // window to read the pixels of.
    let title: SharedString =
        if check { format!("brindle-ui gallery --check {}", std::process::id()).into() } else { "brindle-ui gallery".into() };
    gpui_platform::application().run(move |cx: &mut App| {
        brindle_ui::init(cx);
        // The sidebar's items are pressed by name in the checks.
        brindle_ui::primitives::enable_hit_targets(cx);
        cx.bind_keys(brindle_ui::default_bindings());
        cx.bind_keys(nav::bindings());
        UiTheme::set(Tokens::neutral_light(), cx);
        let bounds = Bounds::centered(None, WINDOW_SIZE, cx);
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions { title: Some(title.clone()), ..Default::default() }),
                // The checks know where the edges are; to browse, the window
                // may narrow below the sidebar's 768px, where it is a sheet.
                window_min_size: Some(if check { WINDOW_SIZE } else { size(px(360.), px(480.)) }),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| Gallery::new(start, window, cx)),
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
                check::run(window, title, only, cx.clone()).await;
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
                "disabled", "icon-label", "behind", "open-dialog", "open-stubborn", "open-sticky", "open-command-dialog", "context-opener", "choice-beside", "choice-below",
                "command-popover", "corner-0", "corner-1", "corner-2", "corner-3", "checkbox", "checkbox-off", "switch",
                "switch-off", "airplane", "theme", "toggle", "toggle-off", "dropdown-trigger", "long-dropdown-trigger", "crumb-menu-trigger","tabs-default",
                "tabs-plain", "tabs-strip", "confirm-allow", "confirm-reject", "login-group", "login-submit",
                "alert-retry", "alert-new", "suggestion", "sidebar-group-action", "sidebar-item-a", "sidebar-item-a-action",
                "sidebar-item-b", "sidebar-item-sub", "sidebar-sub-a", "sidebar-sub-b", "sidebar-group-label",
                "sidebar-project", "sidebar-trigger", "collapsible-trigger",
            ]
            .map(String::from),
        );
        names.extend(nav::handle_names());
        names
    }

    fn button_name(variant: ButtonVariant, size: ButtonSize) -> String {
        format!("button:{variant:?}:{size:?}")
    }

    pub fn new(page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
        // The breadcrumb's menu item (G41): a ghost `sm` button with a
        // trailing chevron, as an agent zone's line draws it.
        let crumb_handle = handles["crumb-menu-trigger"].clone();
        let crumb_menu = cx.new(|_| {
            DropdownMenu::new(
                move |trigger: &DropdownTrigger, _: &mut Window, _: &mut App| {
                    Button::new("crumb-menu-trigger", CRUMB_MENU_LABEL)
                        .dropdown(trigger)
                        .trailing_icon(Icon::ChevronDown)
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .focus(&crumb_handle)
                },
                crumb_entries(),
            )
        });
        let name = cx.new(|cx| TextInput::new("", cx).with_placeholder("Name").with_name("Name"));
        let email = cx.new(|cx| TextInput::new("not an address", cx).with_placeholder("Email").with_name("Email"));
        let search = cx.new(|cx| TextInput::new("", cx).with_placeholder("Search the docs…").with_name("Search"));
        let password = cx.new(|cx| TextInput::new("hunter2", cx).masked().with_placeholder("Password").with_name("Password"));
        let area = cx.new(|cx| TextArea::new("", cx).with_placeholder("Type your message here.").with_name("Message"));
        let area_invalid = cx.new(|cx| TextArea::new("a message too short", cx).with_name("Invalid message"));
        let area_read_only = cx.new(|cx| {
            let mut area = TextArea::new("A read-only message,\nin two lines.", cx).with_name("Read-only message");
            area.set_read_only(true, cx);
            area
        });
        // Two inline tokens (G37), the second where it wraps whole.
        let area_tokens = cx.new(|cx| {
            let mut area = TextArea::new("", cx).with_name("Message with tokens");
            put_demo_tokens(&mut area, cx);
            area
        });
        let area_code = cx.new(|cx| TextArea::new("runs(\"cargo test\")\n  and .cwd == \"/w\"", cx).with_name("Filter"));
        let group_area = cx.new(|cx| TextArea::new("", cx).with_placeholder("Ask, search or chat…").with_name("Ask"));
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
            // A status after the options, in each of its states (G48): on
            // with its dot, off, and changing.
            let status = |key: &str, mark, heading: &str, choices: Vec<brindle_ui::MenuEntry>| brindle_ui::FooterItem::Status {
                key: key.to_string().into(),
                label: "Remote".into(),
                name: heading.to_string().into(),
                heading: heading.to_string().into(),
                mark,
                choices,
            };
            let act = |label: &str| brindle_ui::MenuEntry::Item(brindle_ui::MenuItem::new(label.to_string()));
            let on = status(
                "remote-on",
                brindle_ui::FooterMark::On,
                "Remote Control connected",
                vec![act("Open Session Link"), act("Copy Session Link"), act("Turn Off")],
            );
            let off = status("remote-off", brindle_ui::FooterMark::Off, "Remote Control", vec![act("Turn On")]);
            let busy = status("remote-busy", brindle_ui::FooterMark::Busy, "Remote Control", Vec::new());
            prompt.set_footer(vec![mode, model, item("effort", "Effort", "Medium", Vec::new()), ultracode, on, off, busy], cx);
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
            // The agent's predicted next prompt, as faded text with its key
            // (G39).
            prompt.set_ghost(Some(GHOST_DEMO.into()), cx);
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
        // One with a pasted text's attachment, and its token in the text
        // (G37), as an agent zone shows a large paste.
        let token_prompt = cx.new(|cx| {
            let mut prompt = PromptInput::new(cx);
            let item = brindle_ui::AttachmentItem {
                key: "0".into(),
                icon: Icon::FileText,
                name: "pasted text".into(),
                detail: Some("412 lines · 21 KiB".into()),
                picture: None,
            };
            prompt.set_attachments(vec![item], cx);
            prompt.area().clone().update(cx, |area, cx| {
                area.insert("look at ", cx);
                area.insert_token(InlineToken { id: 1, label: DEMO_TOKEN.into() }, cx);
                area.insert(" and fix it", cx);
            });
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
            cx.subscribe(&area_tokens, |this, _, event: &TextAreaEvent, _| match event {
                TextAreaEvent::Changed => {}
                TextAreaEvent::TokensRemoved(ids) => this.removed_tokens.extend(ids),
            }),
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
            // The demo's owner of the breadcrumb menu: its last row keeps the
            // menu open (G47), so it swaps the open menu's entries and names
            // the row to highlight, as the agent zone does.
            cx.subscribe_in(&crumb_menu, window, |this, dropdown, event: &MenuEvent, _, cx| {
                let MenuEvent::Selected(key) = event;
                let label = entry_label(dropdown.read(cx).entries(), key);
                this.menu_log.push(format!("crumb:{label}"));
                if key.as_str() == CRUMB_FINISHED {
                    let open = dropdown.read(cx).menu().cloned();
                    if let Some(open) = open {
                        let all = open.read(cx).entries().len() == crumb_entries().len();
                        open.update(cx, |menu, cx| menu.replace_entries(crumb_entries_with(all), Some(key), cx));
                    }
                }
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
                    PromptInputEvent::SendNow => "send-now".to_string(),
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
            search,
            password,
            area,
            area_invalid,
            area_read_only,
            area_tokens,
            removed_tokens: Vec::new(),
            area_code,
            group_area,
            hover: HoverCardState::closed(Instant::now()),
            hover_timer: None,
            preview_choice: Some("compact".into()),
            trace_open: false,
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
            crumb_menu,
            menu_log: Vec::new(),
            tabs: initial_tabs(),
            tab_log: Vec::new(),
            corners: Default::default(),
            conversation,
            conversation_items,
            prompt,
            full_prompt,
            token_prompt,
            narrow_prompts,
            table_narrow: pages::TABLE_NARROW,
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
            code_scroll: ScrollAreaState::new(cx),
            response_selection: None,
            response_dragging: false,
            response_frame: brindle_ui::SelectionFrame::new(),
            scroll: ScrollHandle::new(),
            page,
            nav: SidebarState::default(),
            closed_groups: HashSet::new(),
            viewport_width: window.viewport_size().width,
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
        self.crumb_menu.update(cx, |menu, cx| menu.close(window, cx));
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
            .child(format!(
                "Prompt: {}  Permission: {}",
                self.prompt_log.last().map_or("—", String::as_str),
                self.permission_log.last().map_or("—", String::as_str)
            ))
            .child(format!("Hosts confirmed: {}", self.confirmed.borrow().join(", ")))
            .child(format!("Clicks: {}", if clicks.is_empty() { "—".to_string() } else { clicks.join(", ") }))
    }
}

impl Focusable for Gallery {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FocusStops for Gallery {
    /// The enabled controls, top to bottom and left to right: the sidebar's
    /// (its groups and pages, the dark toggle, the inset's trigger), then
    /// the selected page's.
    fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        let mut stops = self.nav_stops();
        // An open sheet is modal: the page behind it has no stops.
        if !self.nav_presentation().traps_focus() {
            stops.extend(self.page_stops(self.page, cx));
        }
        stops
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.ui_theme();
        self.viewport_width = window.viewport_size().width;
        brindle_ui::primitives::clear_hit_targets(window, cx);
        let content = self.nav_layout(window, cx);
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
                .on_action(cx.listener(|this, open: &OpenPage, _, cx| this.open_page(open.0, cx)))
                .on_action(cx.listener(|this, _: &ToggleSidebar, window, cx| this.toggle_nav(window, cx)))
                .child(content)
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
