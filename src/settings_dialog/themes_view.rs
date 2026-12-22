//! The settings dialog's Theme section, the view half, and the frames and
//! footers the other lists share: the theme list and its swatches, the
//! editor's colour rows, the list frame (one Tab stop) and the delete
//! question's footer.
//!
//! It is the Theme section's drawing as `settings_dialog.rs` had it, moved
//! unchanged (OpenSpec change `ui-sidebar`, design D12) so that the dialog's
//! own file composes `brindle-ui` components and sets no styling
//! (`design R5`). Its swatches are drawn in a theme's own colours and have
//! no shadcn/ui counterpart, so it stays on `docs/architecture/README.md`'s
//! `design R5` row until the Theme section next changes.
//!
//! The state and every rule are in [`super::themes`].

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, Focusable as _, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, rems,
};

use brindle_ui::{
    ActiveTheme as _, ButtonVariant, FocusRing as _, HitTarget, HitTargetExt as _, Icon, Input, Tokens, TooltipFor as _,
};

use super::themes::{Editor, FieldId, SLOTS};
use super::{ACTIVE_MARK, Btn, ListMode, ListOp, SettingsDialog, field_name};
use crate::pointer_hook::HitName;
use crate::theme::Color;

impl SettingsDialog {
    /// The frame around the theme or profile list: one Tab stop
    /// (`list_handle`) in the `SettingsList` key context, whose keys move
    /// the selection, with the focus ring when it got focus from the
    /// keyboard. A press in it focuses it, as a pointer press on a control
    /// does. The ring is on this frame, not on the scrolling list inside,
    /// which would clip it.
    pub(super) fn list_frame(&self, list: impl IntoElement, window: &Window, cx: &App) -> HitTarget {
        let ring = brindle_ui::focus_ring(&cx.ui_theme());
        let shown = brindle_ui::shows_ring(self.list_handle.is_focused(window), brindle_ui::modality(window, cx), false);
        let handle = self.list_handle.clone();
        div()
            .key_context("SettingsList")
            .track_focus(&self.list_handle)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| brindle_ui::focus_from_pointer(&handle, window, cx))
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .rounded_md()
            .focus_ring(shown, ring, window)
            .child(list)
            .hit_target(field_name("list"))
    }

    fn swatch(color: Option<Color>, size: f32, t: &Tokens) -> impl IntoElement {
        div()
            .flex_none()
            .size(px(size))
            .rounded_sm()
            .border_1()
            .border_color(t.input)
            .when_some(color, |d, c| d.bg(c.hsla()))
    }

    pub(super) fn render_list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.ui_theme();
        let fg = t.foreground;
        let muted = t.muted_foreground;
        let themes = &self.model.themes;
        let (selected_row, active_row) = (themes.selected_index(), self.model.active_row());

        let rows = themes.entries().iter().enumerate().map(|(ix, entry)| {
            let selected = selected_row == Some(ix);
            let active = active_row == Some(ix);
            let readable = entry.theme.is_ok();
            let mut row = div()
                .id(("theme", ix))
                .flex()
                .flex_none()
                .items_center()
                .gap_3()
                .px_3()
                .py_1p5()
                .rounded_md()
                .when(selected, |d| d.bg(t.accent))
                .when(readable, |d| {
                    d.when(!selected, |d| d.hover(|d| d.bg(t.accent.opacity(0.5)))).on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                        this.model.select(ix);
                        if e.click_count() >= 2 {
                            let step = this.model.confirm();
                            this.step(step, window, cx);
                        } else {
                            this.changed(window, cx);
                        }
                    }))
                });
            row = match &entry.theme {
                Ok(theme) => row.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_0p5()
                        .p_1()
                        .rounded_sm()
                        .bg(theme.background.hsla())
                        .child(div().px_1().text_xs().text_color(theme.foreground.hsla()).child("Aa"))
                        .children((1..7).map(|i| div().size(px(8.0)).rounded_full().bg(theme.ansi[i].hsla()))),
                ),
                Err(_) => row.child(div().w(px(84.0)).flex_none().text_xs().text_color(t.destructive).child("unreadable")),
            };
            row.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_color(if readable { fg } else { muted }).child(SharedString::from(entry.name.clone())))
                    .when_some(entry.theme.as_ref().err(), |d, err| {
                        d.child(div().text_xs().text_color(muted).child(SharedString::from(err.clone())))
                    }),
            )
            .when(entry.custom, |d| d.child(div().flex_none().text_xs().text_color(muted).child("custom")))
            .when(!entry.custom, |d| {
                d.child(
                    div()
                        .id(("theme-lock", ix))
                        .flex_none()
                        .child(Icon::Lock.size(rems(0.875)).color(muted))
                        .tooltip_for("Built in: New makes an editable copy", None),
                )
            })
            .when(active, |d| d.child(div().flex_none().text_xs().text_color(t.primary).child(ACTIVE_MARK)))
            .hit_target(HitName::SettingsRow(entry.name.clone()).to_string())
        })
        .collect::<Vec<_>>();

        let confirming = themes.list_mode() == ListMode::ConfirmDelete;
        let footer = if confirming {
            let name = themes.selected_entry().map(|e| e.name.clone()).unwrap_or_default();
            self.confirm_footer(format!("Delete {name:?}?"), cx)
        } else {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(self.button(Btn::New, "New (n)", ButtonVariant::Outline, cx, |this, window, cx| {
                    this.list_op(ListOp::New, window, cx)
                }))
                .child(self.button(Btn::Edit, "Edit (e)", ButtonVariant::Outline, cx, |this, window, cx| {
                    this.list_op(ListOp::Edit, window, cx)
                }))
                .child(self.button(Btn::Delete, "Delete (d)", ButtonVariant::Destructive, cx, |this, window, cx| {
                    this.list_op(ListOp::Delete, window, cx)
                }))
                .child(div().flex_1())
                .child(self.button(Btn::Cancel, "Cancel", ButtonVariant::Outline, cx, |this, window, cx| this.request_cancel(window, cx)))
                .child(self.button(Btn::Apply, "Apply", ButtonVariant::Default, cx, |this, window, cx| {
                    let step = this.model.confirm();
                    this.step(step, window, cx);
                }))
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(div().text_xs().text_color(muted).child("Pick a theme to preview it; Apply makes it the default."))
            .child(self.list_frame(
                div()
                    .id("theme-list")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.list_scroll)
                    .children(rows),
                window,
                cx,
            ))
            .child(footer)
            .into_any_element()
    }

    /// The confirmation footer of a delete: the question, Keep, and Delete.
    pub(super) fn confirm_footer(&self, question: String, cx: &mut Context<Self>) -> gpui::Div {
        let fg = cx.ui_theme().foreground;
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().min_w_0().text_color(fg).child(SharedString::from(question)))
            .child(self.button(Btn::Keep, "Keep", ButtonVariant::Outline, cx, |this, window, cx| {
                let step = this.model.cancel();
                this.step(step, window, cx);
            }))
            .child(self.button(Btn::ConfirmDelete, "Delete (enter)", ButtonVariant::Destructive, cx, |this, window, cx| {
                let step = this.model.confirm();
                this.step(step, window, cx);
            }))
    }

    /// Theme editor field `field`'s input, framed, red when `invalid`.
    fn render_field(&self, field: FieldId, invalid: bool) -> impl IntoElement {
        div()
            .flex_1()
            .min_w_0()
            .children(self.theme_input(field).map(|input| Input::new(input).invalid(invalid)))
            .maybe_hit_target(super::themes::field_label(field).map(field_name))
    }

    pub(super) fn render_editor(&self, editor: &Editor, cx: &mut Context<Self>) -> AnyElement {
        let t = cx.ui_theme();
        let muted = t.muted_foreground;
        let name_error = self.model.themes.name_error(editor);

        let label = |text: SharedString| div().w(px(150.0)).flex_none().text_color(muted).child(text);
        let rows = SLOTS.iter().enumerate().map(|(ix, slot)| {
            let invalid = editor.parse_color(ix).is_err();
            let color = slot.get(&editor.current);
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .child(label(slot.label().into()))
                .child(Self::swatch(color, 18.0, &t))
                .child(self.render_field(FieldId::Color(ix), invalid))
                .when(slot.optional(), |d| {
                    d.child(self.button(Btn::Clear, "Clear", ButtonVariant::Outline, cx, |this, window, cx| {
                        if let Some(field) = this.model.clear_selection_foreground()
                            && let Some(input) = this.theme_input(field).cloned()
                        {
                            input.update(cx, |input, cx| input.set_text("", cx));
                            // Clear is disabled now: focus its field.
                            window.focus(&input.focus_handle(cx), cx);
                        }
                        this.changed(window, cx);
                    }))
                })
        })
        .collect::<Vec<_>>();

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(div().text_color(t.foreground).child(SharedString::from(editor.title())))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(label("Name".into()))
                    .child(self.render_field(FieldId::Name, name_error.is_some())),
            )
            .when_some(name_error, |d, e| d.child(div().text_xs().text_color(t.destructive).child(SharedString::from(e))))
            .child(
                div()
                    .id("editor-fields")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.editor_scroll)
                    .children(rows),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().text_xs().text_color(muted).child("tab moves between fields \u{b7} #rrggbb or #rgb"))
                    .child(self.editor_buttons(cx)),
            )
            .into_any_element()
    }

    /// An editor's Discard and Save.
    pub(super) fn editor_buttons(&self, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_none()
            .gap_2()
            .child(self.button(Btn::Discard, "Discard", ButtonVariant::Outline, cx, |this, window, cx| {
                let step = this.model.cancel();
                this.step(step, window, cx);
            }))
            .child(self.button(Btn::Save, "Save", ButtonVariant::Default, cx, |this, window, cx| {
                let step = this.model.confirm();
                this.step(step, window, cx);
            }))
    }
}
