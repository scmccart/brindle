//! Files an agent sent, in an agent zone (OpenSpec change
//! `agents-mcp-server`, decisions 9 and 14): a line saying how many, the
//! caption under it, and a row for each file on shadcn's Attachment (`sm`).
//!
//! A row of a file on this machine leads somewhere: a press (or an assistive
//! technology's click, which gpui turns into a press at the row's centre)
//! shows the file selected in its folder, and nothing else. It never opens
//! the file, runs it, or reads it. A row of a remote's file names the host
//! and the path and isn't pressable, since its folder isn't on this computer.
//! A file that can't be shown has the error state and says why.
//!
//! What the rows say is the model's ([`crate::agent::model::sent`]); this
//! draws them and runs a press. The press's work, a look at the file and
//! the file manager's start, is on a thread of its own and its answer comes
//! back as the row's words (`process R13`).

use std::sync::Arc;

use gpui::{
    App, Context, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString, Styled as _, WeakEntity, div,
};

use brindle_ui::{Attachment, AttachmentSize, AttachmentState, ChatInset, HitTargetExt as _, Icon, Marker, TooltipFor as _, chat_inset};

use super::{AgentView, hit_name, item_padding};
use crate::agent::model::Block;
use crate::agent::model::sent;
use crate::agent::transcript::{EntryId, SentFiles};
use crate::links;
use crate::pointer_hook::AgentHit;
use crate::settings::Settings;

/// The sent-files entry `block` as the conversation draws it.
pub(super) fn element(
    view: WeakEntity<AgentView>,
    this: &AgentView,
    block: &Block,
    caption: Option<&SharedString>,
    files: &Arc<SentFiles>,
    cx: &App,
) -> gpui::AnyElement {
    let entry = block.entry;
    let place = this.agent.read(cx).sent_place();
    let rows = sent::rows(files, &place);
    let (top, bottom) = item_padding(block);
    let id = |what: &str, index: usize| ElementId::Name(format!("agent-sent-{what}-{}-{index}", entry.0).into());
    let heading = sent::heading(files);
    let row_elements = rows.into_iter().map(|row| {
        // A press that found the file gone says so in its place.
        let note = this.sent_notes.get(&(entry, row.index));
        let mut attachment = Attachment::new(id("row", row.index), Icon::FileText, row.name.clone())
            .description(note.cloned().unwrap_or(row.description.clone()))
            .size(AttachmentSize::Sm);
        if row.error || note.is_some() {
            attachment = attachment.state(AttachmentState::Error);
        }
        if let Some(path) = row.show.clone() {
            let (view, index) = (view.clone(), row.index);
            attachment = attachment.on_press(move |_, cx| {
                let path = path.clone();
                view.update(cx, |view, cx| view.show_sent(entry, index, path, cx)).ok();
            });
        }
        div()
            .id(id("tip", row.index))
            .debug_selector(|| "agent-sent-row".into())
            .flex()
            .self_start()
            .max_w_full()
            .tooltip_for(SharedString::from(row.tip.clone()), None)
            .child(attachment)
            .hit_target(hit_name(AgentHit::Sent(entry.0, row.index)))
    });
    let caption = caption.map(|caption| Marker::new(caption.clone()).debug_selector("agent-sent-caption"));
    chat_inset(ChatInset::Item { top, bottom })
        .child(
            div()
                .debug_selector(|| "agent-sent".into())
                .flex()
                .flex_col()
                .gap_1()
                .child(Marker::new(heading).icon(Icon::FileText).debug_selector("agent-sent-heading"))
                .children(caption)
                .children(row_elements),
        )
        .into_any_element()
}

impl AgentView {
    /// A press on a sent file's row: shows `path`, the file's real path, in
    /// its folder ([`links::show_in_folder`]), looking at it first on a
    /// thread of its own. When it is gone, or a link, a folder or a pipe now,
    /// the row says so in place of its description and nothing is opened.
    pub(super) fn show_sent(&mut self, entry: EntryId, index: usize, path: String, cx: &mut Context<Self>) {
        let opener = Settings::get(cx).folder_opener().clone();
        let opened = links::show_in_folder(&path, &opener, cx);
        cx.spawn(async move |this, cx| {
            let note = match opened.await {
                Ok(Ok(())) => None,
                Ok(Err(error)) => {
                    log::warn!("{}", links::show_failure_text(&path, &error));
                    Some(links::reason(&error))
                }
                Err(_) => None,
            };
            this.update(cx, |this, cx| {
                let changed = match note {
                    Some(note) => this.sent_notes.insert((entry, index), note.clone()) != Some(note),
                    None => this.sent_notes.remove(&(entry, index)).is_some(),
                };
                if changed {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}
