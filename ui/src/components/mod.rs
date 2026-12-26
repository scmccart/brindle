//! The components: stateless `RenderOnce` builders over the tokens and the
//! primitives, after shadcn/ui.
//!
//! The owner holds every value (a checkbox's state, an input's `TextInput`),
//! passes it in on each render and gets changes back through the `on_click`
//! handlers. A focusable control takes its `FocusHandle` from the owner
//! (`.focus(&handle)`), since a `RenderOnce` value keeps nothing between
//! frames; without one it can't take keyboard focus, and pressing it moves
//! focus nowhere.
//!
//! Enter and space activate a focused control on **key-down**, through
//! [`activates`], which hands the control's `on_click` a
//! `ClickEvent::Keyboard`; gpui's own keyboard click is ignored. gpui fires
//! that click on the key-*up*, for whatever has focus then, unpaired with
//! the key-down: enter in a command list or a select's menu (key-down)
//! confirms, the overlay closes and focus goes back to the button that
//! opened it, and the key-up would then click that button and open the
//! overlay again. Acting on the key-down each control sees itself, and on
//! that alone, keeps one key to one effect ([`key_activation`],
//! [`accepts_click`]). A key an ancestor binds to an action goes to that
//! binding and never reaches the control (gpui matches bindings before key
//! listeners); one the control takes stops there, so a typed space or
//! newline reaches no input handler, and a held key activates once. The
//! activation counts as keyboard input for the focus ring, since the
//! keystroke observer behind that doesn't run for a key that was stopped.
//!
//! What every control shares is here: [`interaction`], the rule that a
//! disabled control tracks no focus and gets no click handler, the half
//! opacity it is drawn at, and the focus ring (`FocusRing`), a 3px band in
//! the ring colour just outside the control (shadcn's `ring-[3px]
//! ring-ring/50`) that takes no room, so focusing moves no layout.
//!
//! So is [`ItemKey`], the identity of an item of a list the owner can
//! replace (a command item, a select's option, a menu item): what a
//! component keeps across a refresh and what its events name the chosen
//! item by, never a position.

pub mod alert;
pub mod attachment;
pub mod badge;
pub mod breadcrumb;
pub mod button;
pub mod card;
pub mod chain_of_thought;
pub mod checkbox;
pub mod choice_preview;
pub mod code_block;
pub mod collapsible;
pub mod combobox;
pub mod command;
pub mod confirmation;
pub mod context;
pub mod context_menu;
pub mod dialog;
pub mod diff;
pub mod dropdown_menu;
pub mod edge_bar;
pub mod empty;
pub mod field;
pub mod hover_card;
pub mod image_view;
pub mod input;
pub mod input_group;
pub mod item;
pub mod kbd;
pub mod label;
pub mod marker;
pub mod menu;
pub mod message;
pub mod message_scroller;
pub mod plan;
pub mod popover;
pub mod progress;
pub mod radio_group;
pub mod prompt_input;
pub mod reasoning;
pub mod response;
pub mod scroll_area;
pub mod scroll_bar;
pub mod select;
pub mod separator;
pub mod sheet;
pub mod shimmer;
pub mod sidebar;
pub mod sidebar_menu;
pub mod skeleton;
pub mod spinner;
/// AI Elements' Suggestion row, named by its module
/// (`suggestion::{Suggestion, Suggestions}`), as the prompt input's
/// completion list holds the flat names.
pub mod suggestion;
pub mod switch;
pub mod table;
pub mod tabs;
pub mod textarea;
pub mod thumbnail;
pub mod toggle;
pub mod tool;
pub mod tooltip;
pub mod trace;

use std::rc::Rc;

use gpui::{
    App, Bounds, ClickEvent, Hsla, InteractiveElement, KeyboardButton, KeyboardClickEvent, Modifiers, MouseButton,
    ParentElement, Pixels, Refineable, SharedString, StatefulInteractiveElement, Style, Styled, Window, div, px,
};

use crate::a11y::{Assistive, Semantic as _};
use crate::primitives::focus_visible::{Modality, set_modality};
use crate::style::ring_geometry;

pub use alert::{Alert, AlertAction, AlertStyle, AlertVariant, alert_style};
pub use attachment::{Attachment, AttachmentSize, AttachmentState};
pub use breadcrumb::{Breadcrumb, BreadcrumbItem, join_width as breadcrumb_join_width, text_width as breadcrumb_text_width};
pub use badge::{Badge, BadgeContent, TITLE_KEEPS, kept_title};
pub use confirmation::{
    ACTION_LINES, Confirmation, ConfirmationAction, ConfirmationFrame, ConfirmationState, ConfirmationTone, confirmation_frame,
};
pub use shimmer::Shimmer;
pub use spinner::{SPINNER_STEPS, Spinner};
pub use reasoning::{Reasoning, THINKING, THOUGHT};
pub use chain_of_thought::{ChainOfThought, StepInset};
pub use response::{
    Code, ColumnAlign, HeadingLevel, CitationKey, Inline, InlineCitation, InlineError, InlineLink, ItemPlace, LeafKind, LinkKey, ListItem,
    ListKind, Piece, PieceEdges, Response, ResponseTarget, RichBlock, RunBase, RunStyle, Span, Table, TableCopy, TableFormat, Task, TextLeaf,
    code_blocks, holds_modifiers,
    leaf_copy_text, list_marker, spans, text_leaves, text_runs, tooltip_at,
};
pub use scroll_area::{ScrollArea, ScrollAreaState, WheelStep, key_offset, wheel_step};
pub use scroll_bar::{ScrollBar, ScrollBarEvent, ScrollMetrics, Thumb, dragged_offset, thumb_of};
pub use code_block::{
    COPY_CODE, CodeBlock, CodeBlockSize, CodeHighlight, CodeLine, CodeLineVariant, CodeSpan, CodeToken, SHOW_ALL, code_line_background,
    code_runs, whole_pixel_line_height,
};
pub use tool::Tool;
pub use plan::{DISMISS_PLAN, Plan, PlanItem, PlanStatus};
pub use button::{Button, Cut};
pub use card::{Card, CardContent, CardDescription, CardFooter, CardHeader, CornerCutout, corner_cutouts};
pub use checkbox::{Checkbox, CheckboxOther, toggle_request, toggles};
pub use choice_preview::{ChoicePreview, PreviewPlacement};
pub use collapsible::{Collapsible, CollapsibleContent, CollapsibleTrigger, collapsible_trigger_semantics};
pub use combobox::{
    Combobox, ComboboxEvent, TriggerKey, checked_groups, key_at, option_at, panel_width, trigger_key,
};
pub use command::{
    Command, CommandEvent, CommandGroup, CommandItem, CommandRow, CommandRows, CommandTargets, ItemMenuVia, Scroll,
    item_keyed,
};
pub use context_menu::{ContextMenu, ContextMenuTarget};
pub use dialog::{Dialog, dialog_width};
pub use diff::{COPY_DIFF, Diff};
pub use dropdown_menu::{DropdownMenu, DropdownTrigger, trigger_key_opens};
pub use empty::Empty;
pub use field::{
    CheckboxKey, Field, FieldDescription, FieldError, FieldGroup, FieldLabel, FieldLegend, FieldLegendVariant, FieldOrientation, FieldSet,
    checkbox_key, field_set_semantics, label_text,
};
pub use context::{CONTEXT_TITLE, COST, ContextLimit, ContextUsage, ContextValues};
pub use hover_card::{HOVER_CLOSE_DELAY, HOVER_OPEN_DELAY, HoverAlign, HoverCard, HoverCardState, Pointer as HoverPointer};
pub use edge_bar::{EDGE_BAR_HEIGHT, EdgeBar};
pub use input::Input;
pub use input_group::{InputGroup, InputGroupAddon, InputGroupAlign, InputGroupText, InputGroupTextarea, input_group_button};
pub use item::{
    GroupRole, Item, ItemButton, ItemGroup, ItemMedia, ItemOption, ItemRole, ItemSize, ItemVariant, item_button_semantics, item_list_semantics,
    item_listbox_semantics, item_option_semantics, list_item_semantics,
};
pub use kbd::{Kbd, KbdStyle, kbd_style, keycaps};
pub use label::{Label, LabelStyle, label_style};
pub use marker::{Marker, MarkerVariant};
pub use menu::{
    Menu, MenuAnchor, MenuEntry, MenuEvent, MenuItem, MenuJump, MenuNav, MenuPress, MenuTargets, chosen, entry_keyed, highlight_of, indent_padding,
    keeps_open, menu_item_release, menu_overlay, page_key, release_over, render_menu,
};
pub use message::{
    Bubble, BubbleEdges, BubblePart, BubbleStyle, BubbleVariant, From as MessageFrom, Message, bubble_style,
    default_author, message_semantics,
};
pub use message_scroller::{Follow, MessageScroller, PageDirection, PageScroll, page_scroll};
pub use prompt_input::{
    ADD, AttachmentItem, FOOTER_OFF, FOOTER_ON, FooterItem, FooterMark, FooterTone, HeldWhy, LineEdit, LineKey, PromptAction, PromptFocus, PromptInput, PromptInputEvent, PromptRequest,
    PromptStatus, PromptTarget, Queued, Resend,
    Suggestion, SuggestionKey, SuggestionLine, Suggestions, button_request, enter_submits, suggestion_lines,
    escape_stops, first_line, is_blank,
};
pub use progress::{Progress, progress_share};
pub use radio_group::{RadioGroup, RadioItem, RadioOther, radio_focused, radio_step};
pub use popover::{Popover, PopoverContent, PopoverTrigger, TriggerAction, follows_trigger, trigger_action};
pub use select::{
    Activation, DRAG_THRESHOLD, ListKey, MenuRelease, ReleaseOver, Select, SelectEvent, SelectOption, Selection,
    TypedKey, closed_trigger_key, initial_highlight, menu_release, moved_off, option_keyed, trigger_activation, typed_key,
};
pub use separator::{Separator, SeparatorStyle, separator_style};
pub use sheet::{CLOSE_SHEET, SHEET_CONTEXT, Sheet, SheetFooter, SheetSide};
pub use sidebar::{
    Collapse, SIDEBAR_SHEET_DESCRIPTION, SIDEBAR_SHEET_TITLE, Sidebar, SidebarChange, SidebarCollapsible, SidebarContent,
    SidebarFooter, SidebarHeader, SidebarInput, SidebarInset, SidebarInsetContent, SidebarInsetHeader, SidebarPresentation,
    SidebarProvider, SidebarRail, SidebarSeparator, SidebarSide, SidebarState, SidebarTrigger, SidebarVariant, TOGGLE_SIDEBAR,
    WindowWidth, presentation, rail_cursor, sidebar_inset_semantics, sidebar_trigger_semantics, window_width,
};
pub use sidebar_menu::{
    SidebarGroup, SidebarGroupAction, SidebarGroupContent, SidebarGroupLabel, SidebarMenu, SidebarMenuAction, SidebarMenuBadge,
    SidebarMenuButton, SidebarMenuButtonSize, SidebarMenuButtonVariant, SidebarMenuItem, SidebarMenuSkeleton, SidebarMenuSub,
    SidebarMenuSubButton, SidebarMenuSubButtonSize, SidebarMenuSubItem, skeleton_width,
};
pub use skeleton::{SKELETON_STEPS, Skeleton};
pub use image_view::{
    CLOSE_IMAGE_VIEW, IMAGE_VIEW_CONTEXT, ImageView, ImageViewFocus, ImageViewState, NEXT_IMAGE, PREVIOUS_IMAGE, SHOW_IN_FOLDER,
    loaded_share, place_words,
};
pub use thumbnail::{
    TILE_PICTURE_LEAST, TILE_PICTURE_MOST, TILE_WIDTH, Thumbnail, ThumbnailState, thumbnail_name, thumbnail_picture_height,
    thumbnail_semantics,
};
pub use switch::Switch;
pub use tabs::{
    Closes, DraggedTab, DropSide, TabActivate, TabContextMenu, TabKey, TabList, TabMenuVia, TabMove, TabPart, TabTrigger, TriggerPress,
    close_name, tab_list_semantics, tab_semantics,
    drop_side, drop_target,
    one_line, tab_key, tab_target, trigger_press,
};
pub use textarea::Textarea;
pub use toggle::Toggle;
pub use tooltip::{Tooltip, TooltipFor, TooltipView};
pub use trace::{TraceColors, TraceContent, TraceIcon, TraceLine, TraceStatus, TraceText, trace_colors};

/// shadcn's `disabled:opacity-50`.
pub const DISABLED_OPACITY: f32 = 0.5;

/// The ring's width, shadcn's `ring-[3px]`. In pixels, as shadcn's is.
pub const RING_WIDTH: Pixels = px(3.);

/// The identity of an item in a list its owner can replace: a command
/// item ([`CommandItem`]), a select's option ([`SelectOption`]) or a menu
/// item ([`MenuItem`]), as shadcn's `value` names one. It is the owner's,
/// opaque to the crate, and defaults to the item's label; an owner whose
/// labels can repeat gives each item a key of its own.
///
/// A component keeps an item by its key across a refresh of the list (a
/// select's selection, a command list's kept highlight), and its events
/// name the chosen item by it, so an item replaced or moved since is never
/// mistaken for the one the user chose. An index into a list is valid only
/// within the call that computed it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ItemKey(SharedString);

impl ItemKey {
    pub fn new(key: impl Into<SharedString>) -> Self {
        Self(key.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ItemKey {
    fn from(key: &str) -> Self {
        Self::new(key.to_string())
    }
}

impl From<String> for ItemKey {
    fn from(key: String) -> Self {
        Self::new(key)
    }
}

impl From<SharedString> for ItemKey {
    fn from(key: SharedString) -> Self {
        Self::new(key)
    }
}

/// A disabled control takes no part: it tracks no focus, so neither a press
/// nor Tab can focus it, and it gets no click handler, so nothing runs.
/// Enabled, it keeps what the owner gave it.
pub fn interaction<F, C>(disabled: bool, focus: Option<F>, on_click: Option<C>) -> (Option<F>, Option<C>) {
    if disabled { (None, None) } else { (focus, on_click) }
}

/// Makes a press on a disabled control move focus nowhere. Without a
/// listener it would bubble to an ancestor that tracks focus (a dialog's
/// view, an app's root), which gpui focuses on a press nothing inside
/// prevented.
pub(crate) fn inert_press<E: InteractiveElement>(element: E) -> E {
    element.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

/// Draws the focus ring around a control: shadcn's `ring-[3px]`.
///
/// The ring is an absolutely positioned child with a [`RING_WIDTH`] border
/// in `color` (`style::focus_ring`, or an invalid input's destructive ring),
/// placed by [`ring_geometry`] from the border widths and corner radii the
/// control has set so far, so call it after those. It takes no room, has no
/// hitbox, and only draws outside the control's border box.
///
/// It isn't a box shadow, which is how CSS draws it: gpui 0.2.2's DirectX
/// (Windows) and Blade (Linux) shadow shaders divide by the blur radius,
/// so a shadow with none comes out with a NaN alpha and isn't seen; only
/// the Metal one draws a sharp shadow. And a gpui shadow fills the whole
/// dilated box, under the control too, where CSS clips it to the outside,
/// so a transparent control (ghost, link, an input) would be tinted.
///
/// Public so an app can ring a focusable element of its own (a list, say)
/// the way the components ring theirs, deciding `shown` with
/// [`shows_ring`](crate::shows_ring).
pub trait FocusRing: ParentElement + Styled + Sized {
    fn focus_ring(self, shown: bool, color: Hsla, window: &Window) -> Self {
        self.focus_ring_of(RING_WIDTH, shown, color, window)
    }

    /// The ring `width` wide: the sidebar's controls' `ring-2`.
    fn focus_ring_of(mut self, width: Pixels, shown: bool, color: Hsla, window: &Window) -> Self {
        if !shown {
            return self;
        }
        let rem_size = window.rem_size();
        let mut style = Style::default();
        style.refine(self.style());
        let ring = ring_geometry(style.border_widths.to_pixels(rem_size), style.corner_radii.to_pixels(rem_size), width);
        let mut frame = div()
            .absolute()
            .top(-ring.outset.top)
            .right(-ring.outset.right)
            .bottom(-ring.outset.bottom)
            .left(-ring.outset.left)
            .border(ring.width)
            .border_color(color);
        let corners = &mut frame.style().corner_radii;
        corners.top_left = Some(ring.radii.top_left.into());
        corners.top_right = Some(ring.radii.top_right.into());
        corners.bottom_right = Some(ring.radii.bottom_right.into());
        corners.bottom_left = Some(ring.radii.bottom_left.into());
        self.child(frame)
    }
}

impl<E: ParentElement + Styled + Sized> FocusRing for E {}

/// The keys that activate a button: enter and space, as in a browser.
pub const ACTIVATION_KEYS: [KeyboardButton; 2] = [KeyboardButton::Enter, KeyboardButton::Space];

/// The key that toggles a checkbox: space alone. Enter passes to what is
/// around it, as in Radix, whose checkbox blocks enter (WAI-ARIA's checkbox
/// pattern has no enter).
pub const CHECKBOX_KEYS: [KeyboardButton; 1] = [KeyboardButton::Space];

/// The keys that toggle a switch: enter and space, as for a button, since
/// Radix's switch is a plain `<button>` and takes both.
pub const SWITCH_KEYS: [KeyboardButton; 2] = ACTIVATION_KEYS;

/// The key-down that activates a control, as the button it stands for:
/// `key` is the keystroke's key, pressed with `modifiers`, `is_held` for a
/// key repeat. Only a first press of a bare key in `keys` activates; a
/// repeat, a modified key or any other key gives `None`, and the key goes
/// on to whatever else handles it.
pub fn key_activation(key: &str, modifiers: Modifiers, is_held: bool, keys: &[KeyboardButton]) -> Option<KeyboardButton> {
    if is_held || modifiers.modified() {
        return None;
    }
    let button = match key {
        "enter" => KeyboardButton::Enter,
        "space" => KeyboardButton::Space,
        _ => return None,
    };
    keys.contains(&button).then_some(button)
}

/// Whether a control acts on a click gpui delivered: a mouse click, yes; a
/// keyboard click, no. gpui raises that one on the key-up for whatever has
/// focus then, and the control acted on the key-down it saw itself
/// ([`key_activation`]), or saw nothing, because the key went to the
/// control that had focus before.
pub fn accepts_click(event: &ClickEvent) -> bool {
    matches!(event, ClickEvent::Mouse(_))
}

/// A click handler, as the controls box theirs.
pub(crate) type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Makes `element` run `on_click` on a mouse click, and on the key-down of
/// one of `keys` while it has focus, as a `ClickEvent::Keyboard` for that
/// key (its bounds are empty: the key, not the pointer, placed it). The
/// key-down counts as keyboard input for the ring and stops there. gpui's
/// own keyboard click, on the key-up, is ignored (see the module doc).
///
/// An assistive technology's click ([`Assistive::Click`]) runs the same
/// path as the first of `keys`, once, with the keyboard modality: not
/// gpui's fallback, a synthetic pointer press at the node's centre, which
/// presses whatever is on top there. A disabled control has no handler
/// ([`interaction`]), so this isn't called and the request does nothing.
pub(crate) fn activates<E: StatefulInteractiveElement>(
    element: E,
    keys: &'static [KeyboardButton],
    on_click: ClickHandler,
) -> E {
    let on_click = Rc::new(on_click);
    let on_key = on_click.clone();
    let on_assistive = on_click.clone();
    let assistive_key = keys.first().copied().unwrap_or(KeyboardButton::Enter);
    element
        .on_assistive(Assistive::Click, move |window, cx| {
            set_modality(window, Modality::Keyboard, cx);
            let click = ClickEvent::Keyboard(KeyboardClickEvent { button: assistive_key, bounds: Bounds::default() });
            on_assistive(&click, window, cx);
        })
        .on_click(move |event, window, cx| {
            if accepts_click(event) {
                on_click(event, window, cx);
            }
        })
        .on_key_down(move |event, window, cx| {
            let keystroke = &event.keystroke;
            if let Some(button) = key_activation(&keystroke.key, keystroke.modifiers, event.is_held, keys) {
                // The observer that would record this doesn't run for a
                // stopped key, and what the activation focuses (an opened
                // overlay's first control) shows its ring for a key.
                set_modality(window, Modality::Keyboard, cx);
                let click = ClickEvent::Keyboard(KeyboardClickEvent { button, bounds: Bounds::default() });
                on_key(&click, window, cx);
                cx.stop_propagation();
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::MouseClickEvent;

    /// A first press of bare enter or space activates a button and a
    /// switch; a checkbox takes space alone. Repeats, modified keys and other keys pass.
    #[test]
    fn enter_and_space_key_downs_activate_once() {
        let none = Modifiers::default();
        assert_eq!(key_activation("enter", none, false, &ACTIVATION_KEYS), Some(KeyboardButton::Enter));
        assert_eq!(key_activation("space", none, false, &ACTIVATION_KEYS), Some(KeyboardButton::Space));
        // A held key repeats the key-down; it activated on the first.
        assert_eq!(key_activation("enter", none, true, &ACTIVATION_KEYS), None);
        // Modified keys are shortcuts.
        for modifiers in [
            Modifiers { shift: true, ..none },
            Modifiers { control: true, ..none },
            Modifiers { alt: true, ..none },
            Modifiers { platform: true, ..none },
        ] {
            assert_eq!(key_activation("enter", modifiers, false, &ACTIVATION_KEYS), None);
            assert_eq!(key_activation("space", modifiers, false, &ACTIVATION_KEYS), None);
        }
        // Other keys, and a key the control doesn't take.
        assert_eq!(key_activation("a", none, false, &ACTIVATION_KEYS), None);
        assert_eq!(key_activation("tab", none, false, &ACTIVATION_KEYS), None);
        // A checkbox takes space alone; a switch takes enter too.
        assert_eq!(key_activation("enter", none, false, &CHECKBOX_KEYS), None);
        assert_eq!(key_activation("space", none, false, &CHECKBOX_KEYS), Some(KeyboardButton::Space));
        assert_eq!(key_activation("enter", none, false, &SWITCH_KEYS), Some(KeyboardButton::Enter));
        assert_eq!(key_activation("space", none, false, &SWITCH_KEYS), Some(KeyboardButton::Space));
        assert_eq!(key_activation("enter", none, true, &SWITCH_KEYS), None);
    }

    /// The scenario: enter (key-down) in a command popover confirms, the
    /// host closes and focus returns to the opener; gpui's keyboard click on
    /// the key-up reaches the opener, which ignores it. Mouse clicks count.
    #[test]
    fn gpui_keyboard_clicks_are_ignored_and_mouse_clicks_taken() {
        let key_up = ClickEvent::Keyboard(KeyboardClickEvent { button: KeyboardButton::Enter, bounds: Bounds::default() });
        assert!(!accepts_click(&key_up));
        let space_up = ClickEvent::Keyboard(KeyboardClickEvent { button: KeyboardButton::Space, bounds: Bounds::default() });
        assert!(!accepts_click(&space_up));
        assert!(accepts_click(&ClickEvent::Mouse(MouseClickEvent::default())));
    }

    /// A disabled control gets neither the owner's focus handle nor its
    /// click handler; an enabled one keeps what it was given, none included.
    #[test]
    fn a_disabled_control_takes_no_focus_and_no_clicks() {
        assert_eq!(interaction(true, Some("focus"), Some("click")), (None, None));
        assert_eq!(interaction(false, Some("focus"), Some("click")), (Some("focus"), Some("click")));
        assert_eq!(interaction(false, None::<&str>, Some("click")), (None, Some("click")));
        assert_eq!(interaction(false, Some("focus"), None::<&str>), (Some("focus"), None));
        assert_eq!(interaction(true, None::<&str>, None::<&str>), (None, None));
    }

    /// An item made from its label is keyed by the label, and `key`
    /// replaces that, for each kind of item.
    #[test]
    fn items_are_keyed_by_their_label_unless_given_a_key() {
        let key = ItemKey::from;
        assert_eq!(CommandItem::new("New Tab").key, key("New Tab"));
        assert_eq!(CommandItem::new("bash").key("session-7").key, key("session-7"));
        assert_eq!(SelectOption::new("fish").key, key("fish"));
        let option = SelectOption::new("fish").key("shell-2");
        assert_eq!((option.key.as_str(), option.label.as_ref()), ("shell-2", "fish"));
        assert_eq!(MenuItem::new("Close Tab").key, key("Close Tab"));
        let item = MenuItem::new("Shell").key("profile-1");
        assert_eq!((item.key.as_str(), item.label.as_ref()), ("profile-1", "Shell"));
        // The conversions agree.
        assert_eq!(key("a"), ItemKey::from(String::from("a")));
        assert_eq!(key("a"), ItemKey::from(SharedString::from("a")));
        assert_eq!(key("a"), ItemKey::new("a"));
    }
}
