//! Every check with the page it belongs to, in the order they run. A check
//! opens its page first, as a press on the page's sidebar item does, so it
//! finds its controls drawn, and `--page` runs just one page's.

use std::future::Future;
use std::pin::Pin;

use crate::catalogue::Page;
use crate::check::*;
use crate::nav::{crumb_name, page_handle};
use crate::pages::*;

/// A check's body: borrows the checker for as long as its future runs.
pub(crate) type CheckFn = for<'a> fn(&'a mut Checker) -> Pin<Box<dyn Future<Output = Check> + 'a>>;

/// One check, registered with the page whose controls it drives. A check
/// about the whole gallery has no page: it opens the pages it needs itself,
/// and `--page` leaves it out.
pub(crate) struct CheckCase {
    pub(crate) name: &'static str,
    pub(crate) page: Option<Page>,
    pub(crate) run: CheckFn,
}

/// `case!("name", Page, check_fn)`, or with `away` after: the check, then
/// the pointer moved away whether it passed or not, so no tooltip stays up
/// for the later checks' pixel samples.
macro_rules! case {
    ($name:literal, $page:ident, $f:path) => {
        CheckCase { name: $name, page: Some(Page::$page), run: |c| Box::pin($f(c)) }
    };
    ($name:literal, $page:ident, $f:path, away) => {
        CheckCase {
            name: $name,
            page: Some(Page::$page),
            run: |c| {
                Box::pin(async move {
                    let check = $f(c).await;
                    pointer_away_after(c, check).await
                })
            },
        }
    };
}

/// A popover corner's check, one case per corner.
macro_rules! corner {
    ($name:literal, $corner:literal) => {
        CheckCase { name: $name, page: Some(Page::Popover), run: |c| Box::pin(popover_corner(c, $corner)) }
    };
}

/// Every check, in the order they run. The first is the Tab check, which
/// wants the window as it opened.
pub(crate) fn cases() -> Vec<CheckCase> {
    vec![
        case!("tab-moves-focus-through-the-gallery-and-wraps", Button, tab_moves_focus),
        case!("theme-switch-redraws-in-dark-tokens", Button, theme_switch),
        case!("theme-scope-phases", ThemeScope, theme_scope_phases),
        case!("theme-scope-menu-drawn-in-the-set-it-was-opened-with", ThemeScope, theme_scope_menu),
        case!("button-click-counts-focuses-without-ring", Button, button_mouse_click),
        case!("button-space-and-enter-activate-once", Button, button_space_activates_once),
        case!("button-disabled-runs-nothing-keeps-focus", Button, button_disabled_inert),
        case!("icon-button-sizes-are-two-and-a-quarter-two-and-one-and-a-half-rem", Button, icon_button_sizes),
        case!("focus-visible-pointer-then-keyboard", Button, focus_visible),
        case!("focus-ring-paints-outside-each-tabbed-control", Button, ring_paints),
        case!("input-press-in-frame-focuses-text-input", Input, input_frame_press),
        case!("checkbox-space-toggles-enter-does-not", Checkbox, checkbox_space),
        case!("switch-space-and-enter-toggle", Switch, switch_space_and_enter),
        case!("label-press-runs-its-switch", Label, label_click_runs_the_switch),
        case!("checkbox-disabled-asks-nothing", Checkbox, checkbox_disabled),
        case!("toggle-space-and-enter-flip-it", Toggle, toggle_space_and_enter),
        case!("toggle-click-flips-it-and-a-handleless-press-keeps-focus", Toggle, toggle_click),
        case!("toggle-disabled-space-asks-nothing", Toggle, toggle_disabled_keys),
        case!("toggle-disabled-press-asks-nothing-keeps-focus", Toggle, toggle_disabled_press),
        case!("tooltip-hover-shows-it-press-hides-it-and-clicks", Tooltip, tooltip_hover_and_press, away),
        case!("tooltip-escape-hides-it", Tooltip, tooltip_escape, away),
        case!("sidebar-variants-and-sides-draw-in-their-frames", Sidebar, sidebar_variants_and_sides_draw),
        case!("sidebar-trigger-asks-for-the-toggled-state-on-space-and-enter", Sidebar, sidebar_trigger_toggles),
        case!("sidebar-tab-walks-the-menu-and-activates-nothing", Sidebar, sidebar_tab_walks_the_menu),
        case!(
            "sidebar-group-label-and-menu-button-open-their-collapsibles-by-keyboard",
            Sidebar,
            sidebar_collapsibles_open_by_keyboard
        ),
        case!("sidebar-rail-shows-its-tooltip-and-a-press-under-it-still-toggles", Sidebar, sidebar_rail_tooltip, away),
        case!("sidebar-collapsed-to-icons-shows-a-menu-buttons-tooltip", Sidebar, sidebar_icon_tooltip, away),
        case!("tooltip-not-shown-on-a-disabled-control", Tooltip, tooltip_disabled, away),
        case!("dialog-opens-with-input-focused-and-typing-goes-there", Dialog, dialog_opens_focusing_input),
        case!("dialog-tab-cycles-every-stop-and-wraps", Dialog, dialog_tab_cycles),
        case!("dialog-escape-closes-and-focus-returns", Dialog, dialog_escape_returns_focus),
        case!("dialog-backdrop-press-closes-and-focus-returns", Dialog, dialog_backdrop_returns_focus),
        case!("dialog-blocks-the-button-beneath-and-asks-to-dismiss", Dialog, dialog_blocks_press_beneath),
        case!("dialog-handling-dismiss-stays-open-until-discard", Dialog, dialog_stubborn),
        case!(
            "sticky-dialog-backdrop-press-keeps-it-open-and-blocks-beneath",
            Dialog,
            sticky_backdrop_press_keeps_it_open
        ),
        case!("sticky-dialog-escape-still-closes", Dialog, sticky_escape_still_closes),
        case!("sticky-dialog-menu-outside-press-closes-menu-only", Dialog, sticky_menu_outside_press_closes_menu_only),
        case!("select-down-opens-highlighting-the-selection", Select, select_opens_on_down),
        case!("select-closed-trigger-keys-match-radix", Select, select_closed_trigger_keys),
        case!("select-press-opens-release-on-trigger-stays-open", Select, select_press_opens_and_release_on_trigger_stays),
        case!("select-press-drag-release-picks-foot", Select, select_press_drag_release_picks),
        case!("select-dragged-release-outside-or-on-trigger-closes", Select, select_drag_off_and_release_closes),
        case!("select-outside-press-closes-menu-only-reaches-nothing", Select, select_outside_press_reaches_nothing),
        case!("select-nav-skips-disabled-and-does-not-wrap", Select, select_nav_skips_disabled),
        case!("select-enter-picks-fish-tells-owner-refocuses-trigger", Select, select_enter_picks),
        case!("select-enter-key-up-does-not-reopen", Select, select_enter_keyup),
        case!("select-clicking-the-selected-option-tells-nobody", Select, select_rechoose_same),
        case!("select-escape-closes-without-change-refocuses-trigger", Select, select_escape),
        case!("select-space-opens-and-picks-as-keyboard-input", Select, select_space_keyboard_modality),
        case!("select-open-typeahead-f-f-cycles-to-foot", Select, select_typeahead_open),
        case!("select-closed-typeahead-moves-the-selection", Select, select_typeahead_closed),
        case!("select-in-dialog-escape-closes-menu-only", Dialog, select_in_dialog_escape),
        case!("select-in-dialog-backdrop-closes-menu-only", Dialog, select_in_dialog_backdrop),
        case!("select-in-dialog-option-press-picks-and-dialog-stays", Dialog, select_in_dialog_option_press),
        corner!("popover-corner-0-fits-and-focus-returns", 0),
        corner!("popover-corner-1-fits-and-focus-returns", 1),
        corner!("popover-corner-2-fits-and-focus-returns", 2),
        corner!("popover-corner-3-fits-and-focus-returns", 3),
        case!("popover-outside-press-closes-clicks-run-focus-stays", Popover, popover_outside_press),
        case!("popover-trigger-press-toggles", Popover, popover_trigger_toggles),
        case!("popover-content-closes-itself", Popover, popover_close_button),
        case!("command-spr-lists-split-right-highlighted", Command, command_filter),
        case!("command-nothing-matches-hides-headings", Command, command_nothing_matches),
        case!("command-navigation-skips-disabled-and-wraps", Command, command_wraps),
        case!("command-items-replaced-keeps-the-named-highlight", Command, command_items_replaced),
        case!(
            "command-named-item-filtered-out-falls-back-to-the-first-match",
            Command,
            command_named_item_filtered_out
        ),
        case!("command-rows-fill-the-group-width-under-a-filter-border", Command, command_rows_fill_the_width),
        case!("command-separator-spans-the-list-between-groups", Command, command_separator_spans_the_list),
        case!("command-inline-enter-confirms-escape-cancels", Command, command_enter_and_escape_inline),
        case!(
            "command-shift-f10-opens-the-highlighted-items-menu-and-escape-gives-focus-back",
            Command,
            command_item_menu_by_key
        ),
        case!("command-in-dialog-escape-and-enter", Command, command_dialog),
        case!("command-in-popover-enter-key-up-does-not-reopen", Command, command_popover_hazard),
        case!("context-menu-opens-with-its-corner-at-200-40-highlighting-nothing", ContextMenu, context_menu_corner),
        case!(
            "context-menu-near-the-edges-opens-left-of-the-pointer-and-stays-inside",
            ContextMenu,
            context_menu_edges
        ),
        case!("context-menu-keys-skip-disabled-and-separators-without-wrapping", ContextMenu, context_menu_keys),
        case!("context-menu-down-down-enter-selects-the-second-enabled-item", ContextMenu, context_menu_enter_selects),
        case!("context-menu-space-selects-and-continues-a-typeahead-search", ContextMenu, context_menu_space_selects),
        case!("context-menu-escape-closes-and-focus-returns", ContextMenu, context_menu_escape),
        case!("dropdown-enter-space-down-open-below-the-trigger-other-keys-do-not", DropdownMenu, dropdown_keys),
        case!("dropdown-description-under-the-label-and-t-highlights-toolbox", DropdownMenu, dropdown_description),
        case!(
            "dropdown-long-menu-fits-the-window-scrolls-and-keeps-the-highlight-in-view",
            DropdownMenu,
            dropdown_long_menu
        ),
        case!(
            "context-menu-secondary-press-opens-at-the-pointer-release-within-10px-stays",
            ContextMenu,
            context_menu_press_and_near_release
        ),
        case!("context-menu-press-drag-release-selects-the-item", ContextMenu, context_menu_one_gesture),
        case!("context-menu-hover-highlights-click-selects", ContextMenu, context_menu_hover_and_click),
        case!("context-menu-disabled-item-click-selects-nothing-stays-open", ContextMenu, context_menu_disabled_click),
        case!(
            "context-menu-outside-press-closes-reaches-nothing-focus-returns",
            ContextMenu,
            context_menu_outside_press
        ),
        case!("dropdown-trigger-press-opens-second-press-closes", DropdownMenu, dropdown_trigger_toggles),
        case!("dropdown-press-drag-release-selects-the-third-item", DropdownMenu, dropdown_drag_selects),
        case!("dropdown-enter-key-up-does-not-reopen", DropdownMenu, dropdown_enter_keyup),
        case!("tabs-right-on-the-second-of-four-activates-the-third-and-focus-follows", Tabs, tabs_arrow_activates),
        case!("tabs-right-on-the-last-wraps-to-the-first-and-left-back", Tabs, tabs_wrap),
        case!("tabs-right-skips-a-disabled-trigger", Tabs, tabs_disabled_skipped),
        case!("tabs-home-end-pageup-pagedown-go-to-the-ends-other-keys-do-nothing", Tabs, tabs_home_end),
        case!("tabs-each-list-is-one-tab-stop", Tabs, tabs_one_stop),
        case!("tabs-triggers-keep-between-their-min-and-max-width", Tabs, tabs_widths),
        case!("tabs-a-badge-keeps-the-trigger-height", Tabs, tabs_badge),
        case!("tabs-ring-paints-around-the-active-trigger-only", Tabs, tabs_ring),
        case!("tabs-owner-colours-apply-to-active-and-inactive-triggers", Tabs, tabs_owner_colours, away),
        case!("tabs-press-activates-and-moves-no-focus", Tabs, tabs_press_activates),
        case!("tabs-press-on-a-disabled-trigger-does-nothing", Tabs, tabs_disabled_press),
        case!("tabs-close-button-closes-without-activating", Tabs, tabs_close_button, away),
        case!("tabs-middle-press-asks-to-close-a-closable-trigger", Tabs, tabs_middle_click),
        case!("tabs-secondary-press-asks-for-the-trigger-menu", Tabs, tabs_context_menu),
        case!("tabs-drag-first-onto-third-moves-it-with-a-drop-bar", Tabs, tabs_drag, away),
        case!("tabs-trigger-tooltip-shows-on-hover", Tabs, tabs_tooltip, away),
        case!("card-without-a-header-content-fills-inside-the-border", Card, card_headerless_fills),
        case!("card-header-row-along-the-top-inside-the-border", Card, card_header_above_content),
        case!("card-default-colours-are-the-card-foreground-and-border-tokens", Card, card_default_colours),
        case!("card-owner-colours-draw-card-and-header-whatever-the-tokens", Card, card_owner_colours),
        case!("card-ring-is-a-band-outside-the-border-taking-no-room", Card, card_ring),
        case!("card-corners-show-the-surround-over-square-content", Card, card_corners),
        case!("textarea-shift-enter-breaks-the-line-and-up-down-keep-the-column", Textarea, textarea_line_keys),
        case!("textarea-a-press-in-the-frame-focuses-the-area-with-the-cursor-at-the-end", Textarea, textarea_frame_press_focuses),
        case!("textarea-backspace-over-a-token-removes-it-and-tells-the-owner", Textarea, textarea_backspace_over_a_token),
        case!(
            "prompt-input-blank-enter-asks-nothing-then-enter-submits",
            Conversation,
            prompt_enter_submits_and_blank_asks_nothing
        ),
        case!("prompt-input-escape-and-the-stop-button-stop-while-streaming", PromptInput, prompt_stop_while_streaming),
        case!("prompt-input-ghost-text-is-filled-by-tab-and-sent-by-nothing", PromptInput, prompt_ghost_text_tab_fills),
        case!("prompt-input-queue-row-buttons-are-stops-asking-the-owner", PromptInput, prompt_queue_row),
        case!("prompt-input-reason-action-is-a-stop-asking-the-owner", PromptInput, prompt_reason_action),
        case!(
            "prompt-input-suggestions-take-their-keys-and-the-footer-is-no-stop",
            PromptInput,
            prompt_suggestions_and_footer
        ),
        case!("prompt-input-attachments-add-no-stops", PromptInput, prompt_attachments_add_no_stops),
        case!("confirmation-space-on-reject-asks-for-it-then-shows-the-outcome", Confirmation, confirmation_space_on_reject),
        case!("confirmation-a-double-clicks-second-click-asks-nothing", Confirmation, confirmation_second_click),
        case!("confirmation-described-actions-stack-and-a-disabled-one-is-no-stop", RadioGroup, radio_group_login),
        case!(
            "confirmation-destructive-answered-draws-in-the-default-tone",
            Confirmation,
            confirmation_destructive_answered
        ),
        case!("confirmation-long-options-wrap-inside-their-row-and-are-cut-at-six-lines", Confirmation, confirmation_long_options_wrap),
        case!("alert-action-enter-asks-the-owner-by-key", Alert, alert_actions_ask_by_key),
        case!(
            "suggestion-is-the-stop-after-the-prompt-input-and-enter-asks-the-owner",
            Suggestion,
            suggestion_after_the_prompt_input
        ),
        case!("message-scroller-item-added-while-away-keeps-the-view", MessageScroller, scroller_keeps_the_view_while_away),
        case!("message-scroller-top-item-that-grows-keeps-the-view", MessageScroller, scroller_top_item_grows),
        case!("message-scroller-page-up-reaches-the-top-row", MessageScroller, scroller_pages_up_to_the_top_row),
        case!("response-and-code-block-paint-every-block-kind", Response, response_paints),
        case!("response-texts-record-for-selection-and-a-drag-selects", Response, response_selects),
        case!("code-block-copy-press-reports-the-text-and-keeps-focus", CodeBlock, code_block_copy_press),
        case!("table-pieces-join-as-one-table", Response, table_pieces_join),
        case!("table-copy-buttons-sit-below-the-table", Response, table_copy_buttons_sit_below_the_table),
        case!("table-copy-buttons-are-muted-text-brighter-under-the-pointer", Response, table_copy_buttons_are_muted_text_brighter_under_the_pointer, away),
        case!("a-split-tables-copy-buttons-show-once-at-its-end", Response, a_split_tables_buttons_show_once_at_its_end),
        case!("table-copy-press-asks-the-owner-and-keeps-focus", Response, table_copy_press),
        case!("table-columns-fit-their-content-and-line-up", Table, table_columns_fit),
        case!("message-parts-line-up", Message, message_parts_line_up),
        case!("message-a-chip-in-the-text-keeps-the-line-one-row-high", Message, message_chip_sits_in_the_line),
        case!("code-block-label-one-line", CodeBlock, code_block_label_one_line),
        case!("code-block-scroll-area-shows-its-bar-and-takes-the-wheel-to-its-end", CodeBlock, code_block_scroll_area, away),
        case!("code-block-highlight-keeps-the-layout", CodeBlock, code_block_highlight_keeps_layout),
        case!("code-block-highlight-draws-the-roles-colours", CodeBlock, code_block_highlight_ink),
        case!("thumbnail-draws-its-picture-over-the-muted-square", Thumbnail, thumbnail_draws_its_picture),
        case!("image-view-draws-its-picture-over-its-background", ImageView, image_view_draws_its_picture),
        case!("text-paints-inside-its-box", Breadcrumb, text_paints_inside_its_box),
        case!("breadcrumb-element-after-an-items-text-follows-it-and-a-slot-starts-the-trail", Breadcrumb, crumb_after_follows_the_text),
        case!("breadcrumb-menu-button-is-as-wide-as-its-measure-in-the-font-in-use", Breadcrumb, crumb_button_width_is_measured),
        case!("breadcrumb-menu-enter-space-down-open-it-and-escape-returns-focus", Breadcrumb, crumb_menu_keys),
        case!("breadcrumb-menu-items-start-further-in-by-their-depth", Breadcrumb, crumb_menu_indents_by_depth),
        case!("breadcrumb-menu-keep-open-item-leaves-it-open-and-stays-highlighted", Breadcrumb, crumb_menu_keeps_open),
        case!("prompt-reason-wraps", PromptInput, prompt_reason_wraps),
        case!("hover-card-opens-after-its-delay-and-closes-after-the-pointer-leaves", HoverCard, hover_card_opens_and_closes, away),
        case!("hover-card-takes-the-pointer-from-what-is-under-it", HoverCard, hover_card_takes_the_pointer, away),
        case!("tab-trigger-long-label-at-maximum-width", Tabs, tab_trigger_long_label_at_maximum_width),
        CheckCase { name: "every-page-draws", page: None, run: |c| Box::pin(every_page_draws(c)) },
        CheckCase { name: "sidebar-item-opens-its-page", page: None, run: |c| Box::pin(sidebar_item_opens_its_page(c)) },
    ]
}

/// Every page opens and draws something in the inset: no panic, and the
/// page's body takes room.
pub(crate) async fn every_page_draws(c: &mut Checker) -> Check {
    for page in Page::ALL {
        c.open_page(page).await?;
        let body = c.recorded("page-body")?;
        ensure!(
            body.size.width > px(0.) && body.size.height > px(0.),
            "the {} page drew nothing in the inset ({body:?})",
            page.title()
        );
    }
    Ok(())
}

/// Choosing a sidebar item shows its page and puts it in the breadcrumb:
/// by Enter on the focused item everywhere, and by a press on the item on
/// Windows.
pub(crate) async fn sidebar_item_opens_its_page(c: &mut Checker) -> Check {
    c.open_page(Page::Alert).await?;
    c.focus(&page_handle(Page::Kbd)).await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.with(|gallery, _, _| gallery.page)? == Page::Kbd, "Enter on the Kbd item didn't open its page");
    ensure!(c.recorded(&crumb_name(Page::Kbd)).is_ok(), "the Kbd page's breadcrumb wasn't drawn after Enter");
    let at = center(c.hit_target("nav-item-button")?);
    c.press(at).await?;
    ensure!(c.with(|gallery, _, _| gallery.page)? == Page::Button, "a press on the Button item didn't open its page");
    ensure!(c.recorded(&crumb_name(Page::Button)).is_ok(), "the Button page's breadcrumb wasn't drawn after the press");
    ensure!(c.recorded(&crumb_name(Page::Kbd)).is_err(), "the Kbd page's breadcrumb is still drawn after the press");
    Ok(())
}
