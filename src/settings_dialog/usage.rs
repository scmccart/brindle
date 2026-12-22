//! The settings dialog's Usage section, the view half (OpenSpec change
//! `agents-usage-ledger`, decisions 13 and 14): the period's `Select`, a
//! `Card` per host listed (its totals in a `Table`, a `Spinner` while it
//! answers, an `Alert` for why it couldn't be counted or what its ledger
//! says of itself, an `Empty` for no usage), after each a `Card` with its
//! conversations of the period, a `Card` for the sum of the hosts that gave
//! totals, and one for how each profile is paid for and the limits the
//! agents reported, an `Item` with a `Progress` per window.
//!
//! It composes `brindle-ui` components and sets no styling (`design R5`,
//! `agent_views_compose_only` in `tests/architecture.rs`). What it shows
//! is the pure [`UsageModel`](super::usage_model::UsageModel)'s: this
//! shell gathers the hosts (`Hosts`, this machine first), reads the clock,
//! and asks each host on the background executor (`process R13`), this
//! machine through `client::shared` (which starts its core as a local zone
//! does) and a remote one only through `client::existing`, never
//! connecting; each answer goes to the model with the ask it answers, so a
//! late one is dropped.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement as _, Styled, Subscription, div, px,
};

use brindle_ui::table::{Table, TableBody, TableCaption, TableCell, TableFooter, TableHead, TableHeader, TableRow};
use brindle_ui::{
    Alert, AlertVariant, Badge, Card, CardContent, CardDescription, CardHeader, ColumnAlign, Empty, HitTargetExt as _,
    Item, ItemGroup, ItemSize, Progress, Select, SelectEvent, SelectOption, Spinner, option_keyed,
};

use super::usage_model::{
    self, ConversationList, Day, Figure, HostAnswer, LimitsRead, Period, RowLabel, ShownConversation, ShownFigures,
    ShownLimits, ShownPool, ShownRow, Span, cost_note, figure_columns, reported_label, window_item,
};
use super::SettingsDialog;
use crate::agent::model::EpochSeconds;
use crate::server::Host;
use crate::server::client::{self, LocalServer};
use crate::server::hosts::Hosts;
use crate::terminal::start_secrets;

/// The period choice's name, which the dump's `field=` reports.
pub const PERIOD: &str = "Period";

/// How long a host may take to answer before it counts as failed
/// (decision 13).
const USAGE_WAIT: Duration = Duration::from_secs(5);

/// The period choice, over [`Period::ALL`] with 7 days chosen, and its
/// subscription: a change asks again.
pub(super) fn period_select(cx: &mut Context<SettingsDialog>) -> (Entity<Select>, Subscription) {
    let options = Period::ALL.map(|period| SelectOption::new(period.label()));
    let first = Period::ALL.iter().position(|period| *period == Period::default());
    let select = cx.new(|cx| Select::new(options, first, cx).with_name(PERIOD));
    let changed = cx.subscribe(&select, |this, select, event: &SelectEvent, cx| {
        let SelectEvent::Changed(key) = event;
        let Some(ix) = option_keyed(select.read(cx).options(), key) else { return };
        let Some(&period) = Period::ALL.get(ix) else { return };
        this.model.usage.set_period(period);
        this.ask_usage(cx);
        cx.notify();
    });
    (select, changed)
}

/// The wall clock in whole seconds (a clock before the epoch reads as the
/// epoch): the period's days and the limits' resets are wall time.
fn wall_now() -> EpochSeconds {
    EpochSeconds(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs())
}

/// Reads `host`'s ledger over `span`'s days, with the conversations active
/// in them: this machine's through `local`'s connection, made if needed; a
/// remote one's through the connection the process already has, never a new
/// one. Blocks: on the background executor only.
fn read_ledger(host: &Host, local: &LocalServer, span: Span) -> HostAnswer {
    let connection = match host {
        Host::Local => match client::shared(host, local) {
            Ok(connection) => connection,
            Err(error) => return HostAnswer::Failed(format!("{error:#}")),
        },
        Host::Remote { .. } => match client::existing(host) {
            Some(connection) => connection,
            None => return HostAnswer::Offline("not connected".into()),
        },
    };
    HostAnswer::of(connection.usage_over(span.since.map(|day| day.0), span.until.map(|day| day.0), true, Some(USAGE_WAIT)))
}

/// Asks `host`'s core for its agents' quota now (OpenSpec change
/// `agents-quota-status`, decision 10), through the connection the ledger's
/// read used (this machine's made by it, a remote's never made here);
/// none from a core that doesn't offer it or didn't answer, whose ledger's
/// limits then stand. Blocks: on the background executor only.
fn read_quota(
    host: &Host,
    local: &LocalServer,
    readers: Vec<brindle_remote_protocol::client::QuotaReader>,
) -> Option<Vec<brindle_remote_protocol::client::UsageLimits>> {
    let connection = match host {
        Host::Local => client::shared(host, local).ok()?,
        Host::Remote { .. } => client::existing(host)?,
    };
    connection.quota_within(None, readers, Some(USAGE_WAIT)).ok().map(|quota| quota.limits)
}

impl SettingsDialog {
    /// The section's stops: the period choice.
    pub(super) fn usage_field_stops(&self, cx: &App) -> Vec<FocusHandle> {
        vec![self.usage_period.focus_handle(cx)]
    }

    /// Asks every listed host for its ledger over the period, dropping
    /// what an earlier ask still waits for.
    pub(super) fn ask_usage(&mut self, cx: &mut Context<Self>) {
        let remotes = cx.try_global::<Hosts>().map(Hosts::states).unwrap_or_default();
        let hosts = usage_model::first_answers(remotes);
        let span = self.model.usage.period().span(Day::of(wall_now()));
        let asking: Vec<Host> =
            hosts.iter().filter(|(_, answer)| matches!(answer, HostAnswer::Waiting)).map(|(host, _)| host.clone()).collect();
        let asked = self.model.usage.ask(hosts);
        // The `billing` the profiles set, which the plans show.
        let set = cx.try_global::<crate::settings::Settings>().map(|settings| usage_model::set_billings(&settings.config));
        self.model.usage.set_profile_billing(set.unwrap_or_default());
        let local = cx.try_global::<LocalServer>().cloned();
        for host in asking {
            // The host's Antigravity profiles, whose limits it reads with
            // `agy` (`agents-usage-antigravity`, decision 4), each with the
            // secrets its profile maps, as any program Brindle starts under
            // a profile, read without a prompt (`env-secrets`).
            let wanting: Vec<_> = cx
                .try_global::<crate::settings::Settings>()
                .map(|settings| {
                    let config = &settings.config;
                    usage_model::quota_readers(config, &host)
                        .into_iter()
                        .map(|reader| {
                            let profile = config.profiles.iter().find(|profile| profile.name == reader.profile);
                            let wanted = profile.and_then(|profile| start_secrets::wanted(config, profile, &host));
                            (reader, wanted)
                        })
                        .collect()
                })
                .unwrap_or_default();
            // A reader whose secrets wait for an Unlock is left out: the
            // section reads it the next time it asks.
            let readers: Vec<_> = wanting
                .into_iter()
                .filter_map(|(reader, wanted)| match wanted {
                    Some(wanted) => start_secrets::ask_reader(wanted, cx).map(|asked| (reader, Some(asked))),
                    None => Some((reader, None)),
                })
                .collect();
            let (local, quota_local) = (local.clone(), local.clone());
            let ask = host.clone();
            let task = cx.background_executor().spawn(async move {
                match local {
                    Some(local) => read_ledger(&ask, &local, span),
                    None => HostAnswer::Failed("no terminal server".into()),
                }
            });
            cx.spawn(async move |this, cx| {
                let answer = task.await;
                // The quota after the ledger, so this machine's connection
                // exists; a core with no ledger has no quota either.
                let quota = matches!(answer, HostAnswer::Answered(_)).then(|| host.clone());
                let current = this.update(cx, |this, cx| {
                    let current = this.model.usage.answer(asked, &host, answer);
                    if current {
                        cx.notify();
                    }
                    current
                });
                let Some((ask, local)) = quota.filter(|_| current.unwrap_or(false)).zip(quota_local) else { return };
                let mut filled = Vec::with_capacity(readers.len());
                for (mut reader, asked) in readers {
                    if let Some((here, answer)) = asked {
                        // No answer: the read found the store locked, and
                        // a limit reader isn't held for an Unlock; it is
                        // left out, and read the next time it is asked.
                        let Ok(resolved) = answer.await else { continue };
                        here.fill(&mut reader.env, &resolved);
                    }
                    filled.push(reader);
                }
                let readers = filled;
                let limits = cx.background_executor().spawn(async move { read_quota(&ask, &local, readers) }).await;
                if let Some(limits) = limits {
                    this.update(cx, |this, cx| {
                        if this.model.usage.quota_answer(asked, &host, limits) {
                            cx.notify();
                        }
                    })
                    .ok();
                }
            })
            .detach();
        }
    }

    /// How many hosts the section lists now: none once it is left.
    #[cfg(test)]
    pub fn usage_hosts_listed(&self) -> usize {
        self.model.usage.hosts().len()
    }

    /// The section's model as it is now.
    #[cfg(test)]
    pub fn usage_model(&self) -> &usage_model::UsageModel {
        &self.model.usage
    }

    /// The limits the section shows now.
    #[cfg(test)]
    pub fn usage_limits(&self) -> Vec<ShownLimits> {
        self.model.usage.limits(wall_now())
    }

    // ---- rendering ----

    pub(super) fn render_usage(&self) -> AnyElement {
        let now = wall_now();
        let usage = &self.model.usage;
        let profiles = self.model.profiles.profile_names();
        let rows = usage.rows(&profiles);
        let sum = usage.sum();
        let conversations = usage.conversations(&profiles);
        // Every host's table has the same columns, and so does every host's
        // list of conversations.
        let columns = figure_columns(&Figure::TOTALS, rows.iter().map(|row| &row.figures).chain([&sum.figures]));
        let listed_columns = figure_columns(&Figure::LISTED, conversations.iter().flat_map(|(_, list)| list.figures()));
        let list_note = usage_model::list_note(&listed_columns, &columns);
        let several = usage.hosts().len() > 1;

        let hosts = usage.hosts().iter().enumerate().flat_map(|(ix, host)| {
            let parts = HostParts { ix, rows: &rows, columns: &columns, cant_total: usage.cant_total_month(ix) };
            let content = CardContent::new().children(host_parts(&host.answer, &parts));
            let totals = Card::new(("usage-host", ix))
                .flex_none()
                .header(CardHeader::new(("usage-host-header", ix)).title(host.name.clone()).description(CardDescription::new(
                    "Brindle's count of the conversations it started on this host. Days and months are in UTC.",
                )))
                .child(content);
            let listed = conversations.iter().find(|(at, _)| *at == ix);
            let listed = listed.map(|(_, list)| conversations_card(ix, &host.name, list, &listed_columns, list_note.as_ref()));
            [Some(totals), listed].into_iter().flatten()
        });

        let sum_card = Card::new("usage-sum")
            .flex_none()
            .header(CardHeader::new("usage-sum-header").title("All hosts").description(CardDescription::new(sum.covers())))
            // Nothing under the description while no host counts in it.
            .when(sum.covered > 0, |card| {
                let content = if sum.figures.is_empty() {
                    Empty::new("No usage in this period").into_any_element()
                } else {
                    Table::new("usage-sum-table", "All hosts")
                        .header(TableHeader::new().row(head_row(&columns)))
                        .footer(TableFooter::new().row(figures_row(
                            "sum",
                            TableCell::new("Sum"),
                            String::new(),
                            &sum.figures,
                            &columns,
                        )))
                        .when_some(cost_note(&columns), |table, note| table.caption(TableCaption::new(note)))
                        .into_any_element()
                };
                card.child(CardContent::new().child(content))
            });

        let limits = usage.limits(now);
        let limits_card = (!limits.is_empty()).then(|| {
            let header = CardHeader::new("usage-limits-header").title("Reported by the agents").description(
                CardDescription::new("How each profile is paid for, and its limits as its agent last sent them, with when it sent them."),
            );
            Card::new("usage-limits").flex_none().header(header).child(
                CardContent::new()
                    .children(limits.iter().enumerate().flat_map(|(ix, shown)| {
                        let host = several.then(|| usage.hosts()[shown.host].name.as_str());
                        limit_items(ix, shown, host, now)
                    })),
            )
        });

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(
                div()
                    .w(px(160.))
                    .flex_none()
                    .child(self.usage_period.clone())
                    .hit_target(super::field_name(PERIOD)),
            )
            .child(
                div()
                    .id("usage-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .overflow_y_scroll()
                    .track_scroll(&self.usage_scroll)
                    .children(hosts)
                    .child(sum_card)
                    .children(limits_card),
            )
            .into_any_element()
    }
}

/// What a host's card holds under its description: a spinner while it
/// answers, why it couldn't be counted, or its ledger's notes and its rows
/// (an empty state when it has none in the period).
fn host_parts(answer: &HostAnswer, shown: &HostParts) -> Vec<AnyElement> {
    let HostParts { ix, rows, columns, cant_total } = *shown;
    match answer {
        HostAnswer::Waiting => vec![Spinner::new().id(("usage-waiting", ix)).name("Asking for its usage").into_any_element()],
        HostAnswer::Offline(why) => {
            vec![Alert::new(("usage-offline", ix), "Offline, not counted").description(why.clone()).into_any_element()]
        }
        HostAnswer::NoLedger => vec![
            Alert::new(("usage-no-ledger", ix), "Keeps no usage ledger")
                .description("Its terminal server is older than this Brindle, or has no folder for its state.")
                .into_any_element(),
        ],
        HostAnswer::Failed(why) => vec![
            Alert::new(("usage-failed", ix), "Couldn't read its usage ledger")
                .variant(AlertVariant::Destructive)
                .description(why.clone())
                .into_any_element(),
        ],
        HostAnswer::Answered(ledger) => {
            let mut parts = Vec::new();
            if let Some(name) = &ledger.kept_aside {
                parts.push(
                    Alert::new(("usage-kept-aside", ix), "Its ledger couldn't be read and was kept aside")
                        .description(format!("A new ledger started; the old one is {name}."))
                        .into_any_element(),
                );
            }
            if let Some(why) = &ledger.unsaved {
                parts.push(
                    Alert::new(("usage-unsaved", ix), "Its ledger isn't saved")
                        .variant(AlertVariant::Destructive)
                        .description(why.clone())
                        .into_any_element(),
                );
            }
            if cant_total {
                // An older core counts from the month's start to today.
                parts.push(
                    Alert::new(("usage-no-month", ix), "Can't total a calendar month")
                        .description("Its terminal server is older than this Brindle, so it can't end a period on a given day. Pick \"This month\" or a number of days.")
                        .into_any_element(),
                );
                return parts;
            }
            let own: Vec<&ShownRow> = rows.iter().filter(|row| row.host == ix).collect();
            if own.is_empty() {
                parts.push(Empty::new("No usage in this period").into_any_element());
            } else {
                let body = own.iter().enumerate().map(|(at, row)| match &row.label {
                    RowLabel::Row { profile, no_current_profile, agent, model } => {
                        let first = if *no_current_profile {
                            // The name kept, marked, and read as both.
                            TableCell::new(profile.clone())
                                .name(format!("{profile}, no current profile"))
                                .child(Badge::outline("No current profile"))
                        } else {
                            TableCell::new(profile.clone())
                        };
                        figures_row(("row", at), first, format!("{agent} · {model}"), &row.figures, columns)
                    }
                    RowLabel::More { rows } => {
                        let first = TableCell::new(format!("{rows} more rows"));
                        figures_row(("row", at), first, String::new(), &row.figures, columns)
                    }
                });
                let caption = match cost_note(columns) {
                    Some(note) => format!("{} conversations followed. {note}", ledger.conversations),
                    None => format!("{} conversations followed", ledger.conversations),
                };
                parts.push(
                    Table::new(("usage-table", ix), "Usage by profile, agent and model")
                        .header(TableHeader::new().row(head_row(columns)))
                        .body(TableBody::new().rows(body))
                        .caption(TableCaption::new(caption))
                        .into_any_element(),
                );
            }
            parts
        }
    }
}

/// What [`host_parts`] draws a host's card from.
#[derive(Clone, Copy)]
struct HostParts<'a> {
    ix: usize,
    rows: &'a [ShownRow],
    columns: &'a [Figure],
    /// The host answered but can't total last month.
    cant_total: bool,
}

/// The conversations of the period on host `name`, in a `Card` after the
/// host's own (OpenSpec change `agents-billing-plan`, decision 10; approved
/// gap G30): a `Table` of each one's tokens together and its cost, newest
/// first, then how many more there were, with `note` under it; or an
/// `Alert` when the host's core can't list them, or an `Empty` when there
/// were none.
fn conversations_card(ix: usize, name: &str, list: &ConversationList, columns: &[Figure], note: Option<&String>) -> Card {
    let title = format!("{name} · conversations");
    let header = CardHeader::new(("usage-conversations-header", ix)).title(title).description(CardDescription::new(
        "Conversations active in this period, newest first, each with its whole totals, not only this period's share.",
    ));
    let content = match list {
        ConversationList::Unsupported => Alert::new(("usage-no-conversations", ix), "Can't list its conversations")
            .description("Its terminal server is older than this Brindle.")
            .into_any_element(),
        ConversationList::Listed { rows, .. } if rows.is_empty() => {
            Empty::new("No conversations in this period").into_any_element()
        }
        ConversationList::Listed { rows, more } => {
            let body = rows.iter().enumerate().map(|(at, row)| conversation_row(at, row, columns)).chain((*more > 0).then(|| {
                let label = if *more == 1 { "1 more conversation".to_string() } else { format!("{more} more conversations") };
                TableRow::new("more")
                    .cell(TableCell::new(label))
                    .cell(TableCell::new(""))
                    .cell(TableCell::new(""))
                    .cells(columns.iter().map(|_| TableCell::new("")))
            }));
            Table::new(("usage-conversations-table", ix), "Conversations of the period")
                .header(TableHeader::new().row(conversation_head(columns)))
                .body(TableBody::new().rows(body))
                .when_some(note, |table, note| table.caption(TableCaption::new(note.clone())))
                .into_any_element()
        }
    };
    Card::new(("usage-conversations", ix)).flex_none().header(header).child(CardContent::new().child(content))
}

/// The conversations table's head: the title, the profile and model, the
/// last day, then each figure shown.
fn conversation_head(columns: &[Figure]) -> TableRow {
    TableRow::new("head")
        .cell(TableHead::new("Title"))
        .cell(TableHead::new("Profile · model"))
        .cell(TableHead::new("Last day"))
        .cells(columns.iter().map(|figure| TableHead::new(figure.label()).align(ColumnAlign::End)))
}

/// One conversation's row.
fn conversation_row(at: usize, row: &ShownConversation, columns: &[Figure]) -> TableRow {
    let profile = if row.no_current_profile {
        TableCell::new(format!("{} · {}", row.profile, row.model))
            .name(format!("{}, no current profile · {}", row.profile, row.model))
            .child(Badge::outline("No current profile"))
    } else {
        TableCell::new(format!("{} · {}", row.profile, row.model))
    };
    TableRow::new(("conversation", at))
        .cell(TableCell::new(row.title.clone()))
        .cell(profile)
        .cell(TableCell::new(row.last_day.clone()))
        .cells(columns.iter().map(|figure| figure_cell(*figure, &row.figures)))
}

/// A figure's cell: drawn short when it is a token count, and named in full.
fn figure_cell(figure: Figure, figures: &ShownFigures) -> TableCell {
    TableCell::new(figure.drawn(figures).to_string()).name(figure.exact(figures).to_string()).align(ColumnAlign::End)
}

/// The head row: the profile, the agent and model, then each figure shown.
fn head_row(columns: &[Figure]) -> TableRow {
    TableRow::new("head")
        .cell(TableHead::new("Profile"))
        .cell(TableHead::new("Agent · model"))
        .cells(columns.iter().map(|figure| TableHead::new(figure.label()).align(ColumnAlign::End)))
}

/// A row of `first`, then `second`, then each figure shown.
fn figures_row(
    id: impl Into<gpui::ElementId>,
    first: TableCell,
    second: String,
    figures: &ShownFigures,
    columns: &[Figure],
) -> TableRow {
    TableRow::new(id)
        .cell(first)
        .cell(TableCell::new(second))
        .cells(columns.iter().map(|figure| figure_cell(*figure, figures)))
}

/// The items for one pool of a profile's quota: one per window with its
/// bar, one per amount, or, for a pool with neither, one with its state
/// and description; its `url` as plain text.
fn pool_items(ix: usize, at: usize, who: &str, when: &str, shown: &ShownPool, now: EpochSeconds) -> Vec<Item> {
    let pool = &shown.pool;
    let url = pool.url.as_ref().map(|url| format!(" · {url}")).unwrap_or_default();
    let mut items: Vec<Item> = shown
        .windows
        .iter()
        .enumerate()
        .map(|(meter, window)| {
            let item = window_item(window, now);
            let title = format!("{who} · {}", item.title);
            Item::new().size(ItemSize::Sm).title(title.clone()).description(format!("{}; {when}{url}", item.description)).children(
                item.share.map(|share| Progress::new(SharedString::from(format!("usage-quota-{ix}-{at}-{meter}")), title, share)),
            )
        })
        .collect();
    items.extend(pool.amounts.iter().map(|amount| {
        Item::new().size(ItemSize::Sm).title(format!("{who} · {}", pool.name)).description(format!("{amount}; {when}{url}"))
    }));
    if items.is_empty() {
        let state = pool.state.as_ref().map(|state| format!(" · {state}")).unwrap_or_default();
        let about = pool.description.as_ref().map(|about| format!("{about}; ")).unwrap_or_default();
        items.push(Item::new().size(ItemSize::Sm).title(format!("{who} · {}{state}", pool.name)).description(format!("{about}{when}{url}")));
    }
    items
}

/// The items for one profile's reported limits: one per window, its share
/// as a bar, or one saying the report couldn't be read; Codex's balance
/// when it sent a number. A profile whose last read failed (OpenSpec change
/// `agents-usage-antigravity`, decision 5) shows why in an Alert first,
/// in one ItemGroup with what was last read.
fn limit_items(ix: usize, shown: &ShownLimits, host: Option<&str>, now: EpochSeconds) -> Vec<AnyElement> {
    let on = host.map(|host| format!(" on {host}")).unwrap_or_default();
    // A plan a profile's own setting gives names no agent.
    let who = if shown.agent.is_empty() {
        format!("{}{on}", shown.profile)
    } else {
        format!("{} · {}{on}", shown.profile, shown.agent)
    };
    let items = read_items(ix, shown, &who, now);
    let Some(failed) = &shown.failed else { return items };
    let alert = Alert::new(SharedString::from(format!("usage-limits-failed-{ix}")), format!("Couldn't read {who}'s limits"))
        .variant(AlertVariant::Destructive)
        .description(format!("{}; failed {}", failed.reason, reported_label(failed.at, now)));
    vec![
        ItemGroup::new(SharedString::from(format!("usage-limits-group-{ix}")))
            .size(ItemSize::Sm)
            .child(alert)
            .children(items)
            .into_any_element(),
    ]
}

/// The items for what one profile's agent last reported, as
/// [`limit_items`] shows them.
fn read_items(ix: usize, shown: &ShownLimits, who: &str, now: EpochSeconds) -> Vec<AnyElement> {
    let who = who.to_owned();
    let when = format!("reported {}", reported_label(shown.reported_at, now));
    // A report older than six hours is marked (`agents-quota-status`).
    let old = || shown.old.then(|| Badge::outline("old"));
    // The profile's plan (`agents-billing-plan`, decision 7) is a badge on
    // the first item drawn for the profile.
    let plan = std::cell::RefCell::new(shown.plan.clone());
    let plan_badge = || plan.borrow_mut().take().map(Badge::outline);
    let mut items = match &shown.read {
        LimitsRead::NoRead => Vec::new(),
        LimitsRead::Pools { pools } if pools.is_empty() => Vec::new(),
        LimitsRead::Pools { pools } => vec![
            ItemGroup::new(SharedString::from(format!("usage-quota-{ix}")))
                .size(ItemSize::Sm)
                .children(pools.iter().enumerate().flat_map(|(at, shown_pool)| {
                    pool_items(ix, at, &who, &when, shown_pool, now)
                        .into_iter()
                        .map(|item| item.children(plan_badge()).children(old()).into_any_element())
                        .collect::<Vec<_>>()
                }))
                .into_any_element(),
        ],
        LimitsRead::Unread { source } => vec![
            Item::new()
                .size(ItemSize::Sm)
                .title(who.clone())
                .description(format!("Limits from {source} this Brindle can't read; {when}"))
                .children(plan_badge())
                .children(old())
                .into_any_element(),
        ],
        LimitsRead::Read { windows, balance } => {
            let mut items: Vec<AnyElement> = windows
                .iter()
                .enumerate()
                .map(|(at, window)| {
                    let item = window_item(window, now);
                    let title = format!("{who} · {}", item.title);
                    Item::new()
                        .size(ItemSize::Sm)
                        .title(title.clone())
                        .description(format!("{}; {when}", item.description))
                        .children(item.share.map(|share| {
                            Progress::new(SharedString::from(format!("usage-limit-{ix}-{at}")), title, share)
                        }))
                        .children(plan_badge())
                        .children(old())
                        .into_any_element()
                })
                .collect();
            if let Some(balance) = balance {
                items.push(
                    Item::new()
                        .size(ItemSize::Sm)
                        .title(format!("{who} · credits"))
                        .description(format!("Balance {balance}; {when}"))
                        .children(plan_badge())
                        .children(old())
                        .into_any_element(),
                );
            }
            items
        }
    };
    // No item took it: the limits were never read, or the report held no
    // window, pool or balance.
    if let Some(badge) = plan_badge() {
        let item = Item::new().size(ItemSize::Sm).title(who).child(badge);
        // A plan the profile's own setting gives has no report.
        items.push(match shown.reported_at.0 {
            0 => item.into_any_element(),
            _ => item.description(when.clone()).into_any_element(),
        });
    }
    items
}
