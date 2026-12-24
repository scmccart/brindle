//! Files an agent sent, in an agent zone (OpenSpec change
//! `agents-mcp-server`, decisions 9 and 14): a line saying how many, the
//! caption under it, and a row for each file on shadcn's Attachment (`sm`),
//! with its name and size. Where a remote's file is, and why one isn't
//! shown, may be long, so it is a muted line under the attachment.
//!
//! A row of a file on this machine leads somewhere: a press (or an assistive
//! technology's click, which gpui turns into a press at the row's centre)
//! shows the file selected in its folder, and nothing else. It never opens
//! the file, runs it, or reads it. A row of a remote's file names the host
//! and the path and isn't pressable, since its folder isn't on this computer.
//! A file that can't be shown has the error state and says why.
//!
//! What the rows say is the model's ([`crate::agent::model::sent`]), what a
//! press found included, and the press is the agent's
//! ([`crate::agent::Agent::show_sent`]); this only draws them.

use std::sync::Arc;

use gpui::{App, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString, Styled as _, div};

use brindle_ui::a11y::{Role, Semantic as _, Semantics};
use brindle_ui::{Attachment, AttachmentSize, AttachmentState, ChatInset, HitTargetExt as _, Icon, Marker, TooltipFor as _, chat_inset};

use super::{AgentView, hit_name, item_padding};
use crate::agent::model::{Block, Which, more_lines_words, sent};
use crate::agent::transcript::SentFiles;
use crate::pointer_hook::AgentHit;

/// The sent-files entry `block` of list `which` as the conversation draws it.
pub(super) fn element(
    this: &AgentView,
    which: Which,
    block: &Block,
    caption: Option<&SharedString>,
    files: &Arc<SentFiles>,
    cx: &App,
) -> gpui::AnyElement {
    let entry = block.entry;
    let agent = this.agent.read(cx);
    let model = agent.model();
    let rows = model.sent_rows(which, entry, files, &agent.sent_place());
    let (top, bottom) = item_padding(block);
    let id = |what: &str, index: usize| ElementId::Name(format!("agent-sent-{what}-{}-{index}", entry.0).into());
    let heading = sent::heading(files);
    let row_elements = rows.into_iter().map(|row| {
        let mut attachment = Attachment::new(id("row", row.index), Icon::FileText, row.name.clone()).size(AttachmentSize::Sm);
        if let Some(description) = row.description.clone() {
            attachment = attachment.description(description);
        }
        if row.error {
            attachment = attachment.state(AttachmentState::Error);
        }
        if let Some(at) = model.sent_at(which, entry, &row) {
            let agent = this.agent.downgrade();
            attachment = attachment.on_press(move |_, cx| {
                let at = at.clone();
                agent.update(cx, |agent, cx| agent.show_sent(at, sent::ShownBy::Row, cx)).ok();
            });
        }
        // The attachment is narrow and keeps its description whole, so a
        // text that may be long is a line of its own, as wide as the
        // conversation. A marker has no node, so the line is given one.
        let under = row.under.map(|under| {
            div()
                .id(id("under", row.index))
                .semantics(&Semantics::new(Role::Group).name(under.clone()))
                .w_full()
                .min_w_0()
                .child(Marker::new(under).truncate().debug_selector("agent-sent-under"))
        });
        div()
            .id(id("tip", row.index))
            .debug_selector(|| "agent-sent-row".into())
            .flex()
            .flex_col()
            .items_start()
            .max_w_full()
            .min_w_0()
            .tooltip_for(SharedString::from(row.tip), None)
            .child(div().flex().max_w_full().child(attachment).hit_target(hit_name(AgentHit::Sent(entry.0, row.index))))
            .children(under)
    });
    let caption = caption.into_iter().flat_map(|caption| {
        let (shown, more) = sent::caption(caption);
        let shown = Marker::new(shown.to_string()).debug_selector("agent-sent-caption");
        std::iter::once(shown).chain((more > 0).then(|| Marker::new(more_lines_words(more)).debug_selector("agent-sent-more")))
    });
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
