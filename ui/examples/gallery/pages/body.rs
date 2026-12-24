//! What each page draws and the Tab stops it adds.

use crate::*;

impl Gallery {
    /// The selected page's sections.
    pub(crate) fn page_body(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let viewport_height = window.viewport_size().height;
        let body = div().flex().flex_col().gap_6();
        match self.page {
            Page::Alert => body.child(self.alert_section(cx)),
            Page::Attachment => body.child(self.attachment_section(cx)),
            Page::Badge => body.child(self.badge_section(cx)),
            Page::Breadcrumb => body.child(self.breadcrumb_section(cx)),
            Page::Button => {
                self.with_behind(body.child(self.buttons_section(cx)).child(self.icon_buttons_section(cx)))
            }
            Page::Card => body.child(self.cards_section(cx)),
            Page::Checkbox => self.with_behind(body.child(self.checkbox_section(cx))),
            Page::CodeBlock => self.with_behind(body.child(self.code_block_section(cx))),
            Page::Collapsible => body.child(self.collapsible_section(cx)),
            Page::Combobox => body.child(self.combobox_section(cx)),
            Page::Command => body.child(self.command_section(cx)).child(self.command_hosts_section(cx)),
            Page::ContextMenu => self.with_behind(body.child(self.context_menu_section(cx))),
            Page::Dialog => body.child(self.dialog_section(cx)),
            Page::DropdownMenu => body.child(self.dropdown_menu_section(cx)),
            Page::Empty => body.child(self.empty_section(cx)),
            Page::Field => body.child(self.field_section(cx)),
            Page::HoverCard => body.child(self.hover_card_section(cx)),
            Page::Input => body.child(self.input_section(cx)),
            Page::InputGroup => body.child(self.input_group_section(window, cx)),
            Page::Item => body.child(self.item_section(cx)),
            Page::Kbd => body.child(self.kbd_section(cx)),
            Page::Label => body.child(self.label_section(cx)),
            Page::Message => body.child(self.message_section(cx)),
            Page::MessageScroller => body.child(self.message_scroller_section(cx)),
            // The corners are the page's own, so the popovers open near the
            // edges of the window's content.
            Page::Popover => body.relative().h(viewport_height - px(150.)).child(self.popover_section(cx)),
            Page::Progress => body.child(self.progress_section(cx)),
            Page::RadioGroup => body.child(self.radio_group_section(cx)),
            Page::Select => self.with_behind(body.child(self.selects_section(cx))),
            Page::Separator => body.child(self.separator_section(cx)),
            Page::Sheet => body.child(self.sheet_section(cx)),
            Page::Sidebar => body.child(self.sidebar_section(cx)),
            Page::Skeleton => body.child(self.skeleton_section(cx)),
            Page::Spinner => body.child(self.spinner_section(cx)),
            Page::Switch => body.child(self.switch_section(cx)),
            Page::Textarea => body.child(self.textarea_section(cx)),
            Page::Trace => body.child(self.trace_section(cx)),
            Page::Tabs => self.with_behind(body.child(self.tabs_section(cx))),
            Page::Toggle => self.with_behind(body.child(self.toggle_section(cx))),
            Page::Tooltip => body.child(self.tooltip_section(cx)),
            Page::ChainOfThought => body.child(self.chain_of_thought_section(cx)),
            Page::Conversation => body.child(self.conversation_section(cx)),
            Page::Marker => body.child(self.marker_section(cx)),
            Page::Response => body.child(self.response_section(cx)),
            Page::Confirmation => body.child(self.confirmation_section(cx)),
            Page::Context => body.child(self.context_section(cx)),
            Page::Plan => body.child(self.plan_section(cx)),
            Page::PromptInput => body.child(self.prompt_input_section(cx)),
            Page::Reasoning => body.child(self.reasoning_section(cx)),
            Page::Suggestion => body.child(self.suggestion_section(cx)),
            Page::Tool => body.child(self.tool_section(cx)),
            Page::ChoicePreview => body.child(self.choice_preview_section(cx)),
            Page::Icons => body.child(self.icons_section(cx)),
            Page::ImageView => body.child(self.image_view_section(cx)),
            Page::Table => body.child(self.table_section(cx)),
            Page::ThemeScope => body.child(self.theme_scope_section(cx)),
            Page::Thumbnail => body.child(self.thumbnail_section(cx)),
        }
    }

    /// `body` and a plain button after it: what the pointer checks press to
    /// test that an overlay's outside press reaches nothing, and where focus
    /// goes while another control is under test. Each page whose checks need
    /// it draws it, so one that doesn't fails by finding no bounds.
    fn with_behind(&self, body: Div) -> Div {
        body.child(div().flex().child(self.behind_button("A plain button")))
    }

    /// The enabled controls `page` draws, top to bottom and left to right.
    pub(crate) fn page_stops(&self, page: Page, cx: &App) -> Vec<FocusHandle> {
        let named = |names: &[&str]| names.iter().map(|name| self.handle(name)).collect::<Vec<_>>();
        match page {
            Page::Alert => {
                if self.prompt_idle(cx) {
                    named(&["alert-retry", "alert-new"])
                } else {
                    Vec::new()
                }
            }
            Page::Button => {
                let mut stops = Vec::new();
                for variant in ButtonVariant::ALL {
                    stops.extend(ButtonSize::ALL.iter().map(|size| self.handle(&Self::button_name(variant, *size))));
                }
                stops.extend(named(&["icon-label", "behind"]));
                stops
            }
            Page::Checkbox => named(&["checkbox", "behind"]),
            Page::CodeBlock => named(&["behind"]),
            Page::Collapsible => named(&["collapsible-trigger"]),
            Page::Combobox => vec![self.family.focus_handle(cx)],
            Page::Command => {
                let mut stops = vec![self.command.focus_handle(cx)];
                stops.extend(named(&["open-command-dialog", "command-popover"]));
                stops
            }
            Page::Dialog => named(&["open-dialog", "open-stubborn", "open-sticky", "behind"]),
            Page::DropdownMenu => named(&["dropdown-trigger", "long-dropdown-trigger"]),
            Page::Input => vec![self.name.focus_handle(cx), self.email.focus_handle(cx), self.password.focus_handle(cx)],
            Page::InputGroup => vec![self.group_area.focus_handle(cx)],
            Page::Textarea => vec![
                self.area.focus_handle(cx),
                self.area_invalid.focus_handle(cx),
                self.area_read_only.focus_handle(cx),
                self.area_tokens.focus_handle(cx),
            ],
            Page::ChoicePreview => named(&["choice-beside", "choice-below"]),
            Page::Label => named(&["airplane"]),
            Page::Popover => named(&["corner-0", "corner-1", "corner-2", "corner-3", "behind"]),
            Page::RadioGroup => {
                let mut stops = named(&["login-group"]);
                stops.extend(self.login_choice.is_some().then(|| self.handle("login-submit")));
                stops
            }
            Page::Select => vec![self.shell.focus_handle(cx), self.editor.focus_handle(cx), self.handle("behind")],
            Page::ContextMenu => named(&["context-opener", "behind"]),
            Page::Sidebar => {
                // The interactive sidebar: its menu in reading order, the
                // sub-menu and the group's items only while open, then its
                // trigger. Collapsed to icons it draws its buttons alone: no
                // group action or label, item action or sub-menu.
                let expanded = self.sidebar.open;
                let mut stops = Vec::new();
                if expanded {
                    // Its search input, in the header, is drawn expanded only.
                    stops.push(self.search.focus_handle(cx));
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
                stops.extend(named(&["sidebar-trigger"]));
                stops
            }
            Page::Switch => named(&["switch"]),
            Page::Tabs => named(&["tabs-default", "tabs-plain", "tabs-strip", "behind"]),
            Page::Toggle => named(&["toggle", "behind"]),
            Page::Conversation | Page::PromptInput | Page::Suggestion => {
                // The prompt, the suggestion while idle (on the pages that
                // draw it), the reason line's action while it shows, the
                // queue row's buttons, and the stop button while streaming,
                // as an agent's zone orders them.
                let prompt = self.prompt.read(cx);
                let mut stops = vec![prompt.focus_handle(cx)];
                if page != Page::PromptInput {
                    stops.extend(self.prompt_idle(cx).then(|| self.handle("suggestion")));
                }
                stops.extend(prompt.action_stop());
                stops.extend(prompt.row_stops());
                stops.extend(prompt.stop_button());
                // The page's second prompt input, with its ghost text, comes
                // after the first's stops, then its third, with a token.
                if page == Page::PromptInput {
                    stops.push(self.full_prompt.focus_handle(cx));
                    stops.push(self.token_prompt.focus_handle(cx));
                }
                stops
            }
            Page::Confirmation => {
                if self.permission == ConfirmationState::Requested {
                    named(&["confirm-allow", "confirm-reject"])
                } else {
                    Vec::new()
                }
            }
            Page::Attachment
            | Page::Badge
            | Page::Breadcrumb
            | Page::Card
            | Page::Empty
            | Page::Field
            | Page::HoverCard
            | Page::Item
            | Page::Kbd
            | Page::Message
            | Page::MessageScroller
            | Page::Progress
            | Page::Separator
            | Page::Sheet
            | Page::Skeleton
            | Page::Spinner
            | Page::Tooltip
            | Page::Trace
            | Page::ChainOfThought
            | Page::Marker
            | Page::Response
            | Page::Context
            | Page::Plan
            | Page::Reasoning
            | Page::Tool
            | Page::Icons
            | Page::ImageView
            | Page::Table
            | Page::ThemeScope
            | Page::Thumbnail => Vec::new(),
        }
    }
}
