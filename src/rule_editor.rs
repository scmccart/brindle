//! The rule editor (OpenSpec change `agents-permission-rules`, design decision
//! 11): the modal `Dialog` that `Yes, and always allow in Brindle` opens on a
//! pending request. It gathers what is typed and what the server answers,
//! gives them to [`model::Model`], which decides what the dialog says, and on
//! Save writes the rule into the config. The workspace reads the config again
//! and only then answers the request, so the new rules reach the server first.

pub mod model;

use std::path::Path;

use gpui::{
    App, AppContext as _, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, rems,
};

use brindle_ui::{
    Alert, Button, ButtonSize, ButtonVariant, Dialog, Field, FieldDescription, FieldError, FieldLabel, FieldLegend, FieldSet,
    FocusStops, Icon, Input, RadioGroup, RadioItem, ScrollArea, ScrollAreaState, Select, SelectEvent, TextArea,
    TextAreaEvent, TextInput, TextInputEvent, Textarea, actions::TextAreaNewline,
};

use crate::agent::transcript::{EntryId, ThreadId};
use crate::agent::view::RuleEditorAsk;
use crate::agent::{Agent, RuleTryAnswer};
use crate::config_edit::{self, ConfigEdit, NewRule, RulesOf};
use crate::server::agent::NotSent;
use crate::settings::Settings;
use model::{Model, Offers, SaveIn, Status};

/// The dialog's title.
pub const TITLE: &str = "Always allow in Brindle";
/// The link's words.
pub const DOCS_LINK: &str = "Rule language and fields";
/// Where the link goes: the rule language and the request's fields.
pub const DOCS_URL: &str = "https://github.com/scmccart/brindle/blob/main/docs/permission-rules.md";

const EVERY_AGENT: &str = "Every agent";
/// The most lines the filter shows before it scrolls.
const FILTER_LINES: usize = 8;
/// What the dialog takes of the window's height besides its fields, in rems:
/// the window's margins, the dialog's padding, its title, and its footer.
const AROUND_FIELDS: f32 = 11.;

/// The profile whose list `Save in` offers: `name`, unless the config at
/// `path` was read and has no such agent profile. One that can't be read just
/// now is offered still, since the other list is wider; the save says why it
/// can't write there.
fn offered(name: String, path: &Path) -> Option<String> {
    let absent = match config_edit::read_text(path) {
        Ok(Some(text)) => config_edit::parse(&text).is_ok_and(|doc| config_edit::agent_profile_ref(&doc, &name).is_err()),
        Ok(None) => true,
        Err(_) => false,
    };
    (!absent).then_some(name)
}

/// The rule was saved. The workspace reads the config again, and answers the
/// request after that if `answer`.
pub struct RuleSaved {
    pub answer: bool,
}

/// The dialog's view, held in the workspace's modal overlay slot.
pub struct RuleEditor {
    agent: Entity<Agent>,
    /// The session the request is of ([`Agent::session_number`]).
    session: u64,
    /// The subagent whose request it is; the main conversation's if none.
    thread: Option<ThreadId>,
    entry: EntryId,
    model: Model,
    /// The zone's profile, whose list is offered; `None` if it has none.
    profile: Option<String>,
    filter: Entity<TextArea>,
    name: Entity<TextInput>,
    save_in: Entity<Select>,
    focus: FocusHandle,
    suggestions: FocusHandle,
    link: FocusHandle,
    cancel: FocusHandle,
    save: FocusHandle,
    /// The fields, which scroll in a window too short for them.
    scroll: ScrollAreaState,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for RuleEditor {}
impl EventEmitter<RuleSaved> for RuleEditor {}

impl Focusable for RuleEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FocusStops for RuleEditor {
    /// From top to bottom.
    fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        self.named_stops(cx).into_iter().map(|(_, handle)| handle).collect()
    }

    fn initial_focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.filter.focus_handle(cx))
    }
}

impl RuleEditor {
    pub fn new(ask: &RuleEditorAsk, cx: &mut Context<Self>) -> Self {
        let (agent, session, thread, entry) = (ask.agent.clone(), ask.session, ask.thread, ask.entry);
        let profile = agent.read(cx).session_profile_name();
        let profile = offered(profile, Settings::get(cx).config_path());
        let subject = agent.read(cx).model().request_subject(thread, entry);
        let mut model = Model::new(subject.as_deref().map(String::as_str));
        if profile.is_none() {
            model.set_save_in(SaveIn::EveryAgent);
        }
        let filter = cx.new(|cx| TextArea::new("", cx).with_name("Rule").with_max_lines(FILTER_LINES).tab_stop());
        let name = cx.new(|cx| TextInput::new(model.name(), cx).with_name("Name").tab_stop());
        let options = profile.iter().cloned().chain([EVERY_AGENT.to_owned()]).collect::<Vec<_>>();
        let save_in = cx.new(|cx| Select::new(options, Some(0), cx).with_name("Save in"));
        let subscriptions = vec![
            cx.subscribe(&filter, |this: &mut Self, filter, event: &TextAreaEvent, cx| match event {
                TextAreaEvent::Changed => {
                    let text = filter.read(cx).text().to_owned();
                    this.model.set_filter(&text);
                    this.show_name(cx);
                    this.try_next(cx);
                }
                TextAreaEvent::TokensRemoved(_) => {}
            }),
            cx.subscribe(&name, |this: &mut Self, name, event: &TextInputEvent, cx| match event {
                TextInputEvent::Changed => {
                    this.model.set_name(name.read(cx).text());
                    cx.notify();
                }
            }),
            cx.subscribe(&save_in, |this: &mut Self, select, _: &SelectEvent, cx| {
                let profile = this.profile.is_some() && select.read(cx).selected() == Some(0);
                this.model.set_save_in(if profile { SaveIn::Profile } else { SaveIn::EveryAgent });
                cx.notify();
            }),
            cx.subscribe(&agent, |this: &mut Self, _, answer: &RuleTryAnswer, cx| {
                match &answer.0 {
                    Ok(tried) => this.model.tried(tried.clone()),
                    Err(why) => this.model.not_tried(why.text()),
                }
                this.show_name(cx);
                this.try_next(cx);
            }),
            cx.observe(&agent, |this: &mut Self, _, cx| this.check_waiting(cx)),
        ];
        let mut this = Self {
            agent,
            session,
            thread,
            entry,
            model,
            profile,
            filter,
            name,
            save_in,
            focus: cx.focus_handle(),
            suggestions: cx.focus_handle(),
            link: cx.focus_handle(),
            cancel: cx.focus_handle(),
            save: cx.focus_handle(),
            scroll: ScrollAreaState::new(cx),
            _subscriptions: subscriptions,
        };
        this.check_waiting(cx);
        this.try_next(cx);
        this
    }

    /// Tells the model once the request no longer waits.
    fn check_waiting(&mut self, cx: &mut Context<Self>) {
        let agent = self.agent.read(cx);
        let gone = agent.session_number() != self.session || agent.model().allow_once_of(self.thread, self.entry).is_none();
        if self.model.answers() && gone {
            self.model.request_answered();
            cx.notify();
        }
    }

    /// Sends the try that the model says is due.
    fn try_next(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(when) = self.model.next_try() else { return };
        let (thread, entry) = (self.thread, self.entry);
        let sent = self.agent.update(cx, |agent, _| agent.try_rule(thread, entry, when.as_deref()));
        match sent {
            Ok(()) => {}
            Err(NotSent::Starting | NotSent::LinkDown) => self.model.not_tried("the session's server can't be reached"),
            Err(NotSent::Gone) => self.model.not_tried("the session has ended"),
            Err(NotSent::NotOffered) => self.model.not_tried("the session's server doesn't take permission rules"),
        }
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(filter) = self.model.choose(index) else { return };
        self.filter.update(cx, |area, cx| area.set_text(&filter, cx));
        self.show_name(cx);
        self.try_next(cx);
    }

    /// Shows the model's name, which the filter can change.
    fn show_name(&mut self, cx: &mut Context<Self>) {
        let name = self.model.name().to_owned();
        self.name.update(cx, |input, cx| input.set_text(&name, cx));
    }

    /// Writes the rule into the config. A failed write stays in the dialog
    /// with its reason, and nothing is answered.
    fn submit(&mut self, cx: &mut Context<Self>) {
        let Some((name, when)) = self.model.rule() else { return };
        let profile = self.profile.clone().filter(|_| self.model.save_in() == SaveIn::Profile);
        let rule = NewRule { name, decision: brindle_remote_protocol::client::RuleDecision::Allow, when };
        let written = config_edit::save(Settings::get(cx).config_path(), |doc| {
            let list = match &profile {
                Some(profile) => RulesOf::Profile(config_edit::agent_profile_ref(doc, profile)?),
                None => RulesOf::EveryAgent,
            };
            ConfigEdit::AddRule { list, rule }.apply(doc)
        });
        match written {
            Ok(_) => {
                cx.emit(RuleSaved { answer: self.model.answers() });
                cx.emit(DismissEvent);
            }
            Err(why) => {
                self.model.save_failed(why);
                cx.notify();
            }
        }
    }

    fn open_docs(&mut self, cx: &mut Context<Self>) {
        let opening = crate::links::open_reporting(DOCS_URL, Settings::get(cx).link_opener());
        cx.spawn(async move |this, cx| {
            if let Some(why) = opening.await {
                this.update(cx, |this, cx| {
                    this.model.save_failed(why);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// Enter in the name saves, as Save does. In the filter it adds a line,
    /// as in any text area, so that a rule half written is never saved. A
    /// button takes its own.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "enter" || event.keystroke.modifiers.modified() {
            return;
        }
        if self.filter.focus_handle(cx).is_focused(window) {
            cx.stop_propagation();
            window.dispatch_action(Box::new(TextAreaNewline), cx);
        } else if self.name.focus_handle(cx).is_focused(window) {
            cx.stop_propagation();
            self.submit(cx);
        }
    }

    /// The controls that show, from top to bottom, each with its word in the
    /// dump's focus line.
    fn named_stops(&self, cx: &App) -> Vec<(&'static str, FocusHandle)> {
        let offers = matches!(self.model.offers(), Offers::Some(_));
        let mut stops = Vec::new();
        stops.extend(self.scroll.scrolls().then(|| ("fields", self.scroll.focus_handle().clone())));
        stops.extend(offers.then(|| ("suggestions", self.suggestions.clone())));
        stops.push(("link", self.link.clone()));
        stops.push(("rule", self.filter.focus_handle(cx)));
        stops.push(("name", self.name.focus_handle(cx)));
        stops.push(("save-in", self.save_in.focus_handle(cx)));
        stops.push(("cancel", self.cancel.clone()));
        stops.extend(self.model.can_save().then(|| ("save", self.save.clone())));
        stops
    }

    /// The control with keyboard focus, if one of the dialog's has it.
    pub fn focused_stop(&self, window: &Window, cx: &App) -> Option<&'static str> {
        self.named_stops(cx).into_iter().find(|(_, handle)| handle.is_focused(window)).map(|(word, _)| word)
    }

    /// Whether focus is anywhere in the dialog.
    pub fn contains_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    pub fn filter_area(&self) -> &Entity<TextArea> {
        &self.filter
    }

    pub fn name_input(&self) -> &Entity<TextInput> {
        &self.name
    }

    /// The dump's `--- rule editor` lines.
    pub fn describe(&self) -> String {
        self.model.describe()
    }
}

impl Render for RuleEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let room = window.viewport_size().height - rems(AROUND_FIELDS).to_pixels(window.rem_size());
        let mono = Settings::get(cx).font().family;
        let allow = FieldSet::new("rule-editor-allow").name("Allow").choices(true).child(FieldLegend::new("Allow"));
        let allow = match self.model.offers() {
            Offers::Some(labels) => {
                let items = labels
                    .into_iter()
                    .enumerate()
                    .map(|(ix, label)| RadioItem { key: ix.to_string().into(), label: label.into(), description: None, disabled: false })
                    .collect();
                let editor = cx.entity().downgrade();
                let group = RadioGroup::new("rule-editor-suggestions", "Allow", &self.suggestions, items)
                    .chosen(self.model.chosen().map(|ix| SharedString::from(ix.to_string())))
                    .on_choose(move |key, _, cx| {
                        let Ok(index) = key.parse() else { return };
                        editor.update(cx, |editor, cx| editor.choose(index, cx)).ok();
                    });
                allow.child(group)
            }
            Offers::None(why) => allow.child(FieldDescription::new(why)),
        };
        let link = Button::new("rule-editor-docs", DOCS_LINK)
            .variant(ButtonVariant::Link)
            .size(ButtonSize::Sm)
            .focus(&self.link)
            .on_click(cx.listener(|this, _, _, cx| this.open_docs(cx)));
        let status = self.model.status();
        let invalid = matches!(status, Status::Error(_));
        let rule = Field::new()
            .child(div().flex().flex_wrap().justify_between().items_center().child(FieldLabel::new("Rule")).child(link))
            .child(Textarea::new(&self.filter).code_font(mono).invalid(invalid));
        let rule = match status {
            Status::Line(text) => rule.child(FieldDescription::new(text)),
            Status::Error(text) => rule.child(FieldError::new(text)),
        };
        let warnings = self.model.warnings().into_iter().enumerate().map(|(ix, warning)| {
            Alert::new(("rule-editor-warning", ix), "Check this rule").icon(Icon::TriangleAlert).description(warning)
        });
        let name = Field::new().child(FieldLabel::new("Name")).child(Input::new(&self.name));
        let save_in = Field::new().child(FieldLabel::new("Save in")).child(self.save_in.clone());
        let save = Button::new("rule-editor-save", self.model.save_label())
            .variant(ButtonVariant::Default)
            .disabled(!self.model.can_save())
            .focus(&self.save)
            .on_click(cx.listener(|this, _, _, cx| this.submit(cx)));
        let cancel = Button::new("rule-editor-cancel", "Cancel")
            .variant(ButtonVariant::Outline)
            .focus(&self.cancel)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)));
        // shadcn's dialog with scrollable content and a footer that stays.
        let fields = div().flex().flex_col().gap_4().child(allow).child(rule).children(warnings).child(name).child(save_in);
        // Margins, as that dialog's `-mx-4 px-4`: room inside the area for a
        // control's focus ring, and at its end for the scrollbar.
        let fields = div().mx_1().when(self.scroll.scrolls(), |d| d.mr_4()).child(fields);
        let fields = ScrollArea::new("rule-editor-fields", &self.scroll, "Rule fields").max_height(room).child(fields);
        let fields = div().mx(-window.rem_size() * 0.25).child(fields);
        div().track_focus(&self.focus).on_key_down(cx.listener(Self::key_down)).child(
            Dialog::new("rule-editor", TITLE)
                .title(TITLE)
                .child(fields)
                .children(self.model.failure().map(|why| FieldError::new(why.to_owned())))
                .footer(cancel)
                .footer(save),
        )
    }
}
