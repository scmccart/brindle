//! How a list of commands or options is split into page events (OpenSpec
//! change `agents-bounds-no-silent-loss`, decision 5). Pure: the core's
//! reducer and [`crate::Transcript::replay`] both call these, so a live
//! list and a replayed one go out in the same pages.
//!
//! Each page is filled in order while its encoding stays within
//! [`TEXT_CHUNK`], with room kept for its own `page` field at its widest.
//! A command is never split. An option that doesn't fit the rest of a
//! page starts the next one; one that doesn't fit an empty page is split
//! between its choices: the page holds the option with its first choices,
//! and each page after starts with [`MoreChoices`] holding the next run of
//! them. A choice is never split. An item larger than a page alone (which
//! the reducer's bounds never make) takes a page of its own.

use crate::event::counted;
use crate::{Event, ListPage, MoreChoices, OptionChoice, OptionControl, SessionOption, SlashCommand, TEXT_CHUNK};

/// The widest `page` a list carries, for measuring a page's own fields.
const WIDEST: ListPage = ListPage {
    index: u16::MAX,
    count: u16::MAX,
};

/// Room in a page for its event's own fields around its list: the
/// `event` tag, the list's key and brackets, and the `page` field at its
/// widest, without `more`; pinned by a test against the encodings.
pub const LIST_PAGE_ROOM: usize = 128;

/// `commands` as the page events that send it: one [`Event::Commands`]
/// with no `page` when it fits one event (an empty list included), else
/// one a page, each within [`TEXT_CHUNK`].
pub fn command_pages(commands: &[SlashCommand]) -> Vec<Event> {
    let room = counted(&Event::Commands {
        commands: Vec::new(),
        page: WIDEST,
    });
    let mut pages: Vec<Vec<SlashCommand>> = vec![Vec::new()];
    let mut len = room;
    for command in commands {
        let size = counted(command).saturating_add(1);
        if len.saturating_add(size) > TEXT_CHUNK && pages.last().is_some_and(|page| !page.is_empty()) {
            pages.push(Vec::new());
            len = room;
        }
        len = len.saturating_add(size);
        if let Some(page) = pages.last_mut() {
            page.push(command.clone());
        }
    }
    let count = pages.len();
    pages
        .into_iter()
        .enumerate()
        .map(|(index, commands)| Event::Commands {
            commands,
            page: numbered(index, count),
        })
        .collect()
}

/// A page being filled with options.
#[derive(Default)]
struct OptionPage {
    more: Option<MoreChoices>,
    options: Vec<SessionOption>,
}

impl OptionPage {
    fn is_empty(&self) -> bool {
        self.more.is_none() && self.options.is_empty()
    }
}

/// `options` as the page events that send it, as [`command_pages`] does,
/// a select too large for an empty page continuing on the pages after it
/// with [`MoreChoices`].
pub fn option_pages(options: &[SessionOption]) -> Vec<Event> {
    let room = counted(&Event::Options {
        more: None,
        options: Vec::new(),
        page: WIDEST,
    });
    let mut pages: Vec<OptionPage> = vec![OptionPage::default()];
    let mut len = room;
    for option in options {
        let size = counted(option).saturating_add(1);
        if len.saturating_add(size) <= TEXT_CHUNK {
            len = len.saturating_add(size);
            push_option(&mut pages, option.clone());
            continue;
        }
        if pages.last().is_some_and(|page| !page.is_empty()) {
            pages.push(OptionPage::default());
            len = room;
        }
        let OptionControl::Select { current, choices } = &option.kind else {
            // A toggle is never split: alone on its page.
            len = len.saturating_add(size);
            push_option(&mut pages, option.clone());
            continue;
        };
        if room.saturating_add(size) <= TEXT_CHUNK {
            len = len.saturating_add(size);
            push_option(&mut pages, option.clone());
            continue;
        }
        // Split between its choices: the option's fields with its first
        // choices, then runs of the rest behind `more`.
        let head = SessionOption {
            kind: OptionControl::Select {
                current: current.clone(),
                choices: Vec::new(),
            },
            ..option.clone()
        };
        len = len.saturating_add(counted(&head).saturating_add(1));
        push_option(&mut pages, head);
        // Choices on the page being filled, for the never-empty rule.
        let mut on_page = 0usize;
        for choice in choices {
            let size = counted(choice).saturating_add(1);
            if len.saturating_add(size) > TEXT_CHUNK && on_page > 0 {
                let more = MoreChoices {
                    option: option.id.clone(),
                    choices: Vec::new(),
                };
                len = room.saturating_add(counted(&more)).saturating_add(1);
                pages.push(OptionPage {
                    more: Some(more),
                    options: Vec::new(),
                });
                on_page = 0;
            }
            len = len.saturating_add(size);
            on_page += 1;
            push_choice(&mut pages, choice.clone());
        }
    }
    let count = pages.len();
    pages
        .into_iter()
        .enumerate()
        .map(|(index, page)| Event::Options {
            more: page.more,
            options: page.options,
            page: numbered(index, count),
        })
        .collect()
}

fn push_option(pages: &mut [OptionPage], option: SessionOption) {
    if let Some(page) = pages.last_mut() {
        page.options.push(option);
    }
}

/// A choice of the select being split, onto the page being filled: into
/// its `more` when the page has one, else into the select it holds last.
fn push_choice(pages: &mut [OptionPage], choice: OptionChoice) {
    let Some(page) = pages.last_mut() else {
        return;
    };
    if let Some(more) = &mut page.more {
        more.choices.push(choice);
        return;
    }
    if let Some(SessionOption {
        kind: OptionControl::Select { choices, .. },
        ..
    }) = page.options.last_mut()
    {
        choices.push(choice);
    }
}

/// Page `index` of `count`: [`ListPage::WHOLE`] for a list of one page.
fn numbered(index: usize, count: usize) -> ListPage {
    ListPage {
        index: u16::try_from(index).unwrap_or(u16::MAX),
        count: u16::try_from(count).unwrap_or(u16::MAX),
    }
}

/// The encoded length of a list's pages together: what
/// [`crate::LIST_LIMIT`] bounds.
pub fn pages_len(pages: &[Event]) -> usize {
    pages
        .iter()
        .map(Event::encoded_len)
        .fold(0usize, usize::saturating_add)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LIST_LIMIT, MAX_CHOICES, MAX_LIST_PAGES, OptionCategory, Transcript};

    fn command(name: &str, description: &str) -> SlashCommand {
        SlashCommand {
            name: name.into(),
            description: description.into(),
            hint: None,
            skill: None,
            sets: None,
            prefix: false,
        }
    }

    fn choice(value: &str, description: &str) -> OptionChoice {
        OptionChoice {
            value: value.into(),
            name: value.to_uppercase(),
            description: Some(description.into()),
            group: None,
            efforts: None,
            mode: None,
        }
    }

    fn model(choices: Vec<OptionChoice>) -> SessionOption {
        SessionOption {
            id: "model".into(),
            name: "Model".into(),
            description: None,
            category: OptionCategory::Model,
            kind: OptionControl::Select {
                current: choices.first().map(|choice| choice.value.clone()).unwrap_or_default(),
                choices,
            },
            default: None,
            recommended: None,
        }
    }

    fn toggle(id: &str) -> SessionOption {
        SessionOption {
            id: id.into(),
            name: id.into(),
            description: None,
            category: OptionCategory::Other { name: "speed".into() },
            kind: OptionControl::Toggle { on: true },
            default: None,
            recommended: None,
        }
    }

    /// The pages folded into a fresh transcript: what a reader holds.
    fn folded(pages: &[Event]) -> Transcript {
        let mut transcript = Transcript::new();
        for page in pages {
            assert_eq!(transcript.apply(page), Ok(()), "{page:?}");
        }
        assert!(!transcript.has_pending_list());
        transcript
    }

    fn assert_within_a_chunk(pages: &[Event]) {
        for page in pages {
            assert!(page.encoded_len() <= TEXT_CHUNK, "{}", page.encoded_len());
        }
    }

    #[test]
    fn the_room_kept_holds_an_empty_pages_own_fields_at_their_widest() {
        let commands = Event::Commands {
            commands: Vec::new(),
            page: WIDEST,
        };
        let options = Event::Options {
            more: None,
            options: Vec::new(),
            page: WIDEST,
        };
        assert!(commands.encoded_len() <= LIST_PAGE_ROOM, "{}", commands.encoded_len());
        assert!(options.encoded_len() <= LIST_PAGE_ROOM, "{}", options.encoded_len());
    }

    #[test]
    fn a_list_of_one_page_encodes_as_it_did_before_paging() {
        let commands = vec![command("compact", "Free up context")];
        let pages = command_pages(&commands);
        assert_eq!(pages.len(), 1);
        assert_eq!(
            pages[0].to_value(),
            serde_json::json!({"event": "commands", "commands": [
                {"name": "compact", "description": "Free up context"}]})
        );
        let pages = option_pages(&[toggle("fast")]);
        assert_eq!(pages.len(), 1);
        assert_eq!(
            pages[0].to_value(),
            serde_json::json!({"event": "options", "options": [
                {"id": "fast", "name": "fast", "category": {"category": "other", "name": "speed"},
                 "kind": {"control": "toggle", "on": true}}]})
        );
        // An empty list is one page that clears.
        assert_eq!(command_pages(&[]), [Event::Commands { commands: Vec::new(), page: ListPage::WHOLE }]);
        assert_eq!(
            option_pages(&[]),
            [Event::Options { more: None, options: Vec::new(), page: ListPage::WHOLE }]
        );
    }

    #[test]
    fn many_commands_go_out_in_numbered_pages_that_join_to_the_list() {
        let commands: Vec<SlashCommand> =
            (0..256).map(|n| command(&format!("c{n}"), &"d".repeat(1024))).collect();
        let pages = command_pages(&commands);
        assert!(pages.len() > 1, "{}", pages.len());
        assert_within_a_chunk(&pages);
        for (index, page) in pages.iter().enumerate() {
            let Event::Commands { page, commands } = page else {
                panic!("{page:?}");
            };
            assert_eq!((page.index as usize, page.count as usize), (index, pages.len()));
            assert!(!commands.is_empty());
        }
        assert_eq!(folded(&pages).commands(), commands.as_slice());
    }

    #[test]
    fn a_long_model_option_continues_its_choices_on_the_pages_after_it() {
        let choices: Vec<OptionChoice> =
            (0..200).map(|n| choice(&format!("m{n}"), &"d".repeat(1024))).collect();
        let options = vec![toggle("fast"), model(choices), toggle("after")];
        let pages = option_pages(&options);
        assert!(pages.len() > 2, "{}", pages.len());
        assert_within_a_chunk(&pages);
        // The toggle fits the first page; the model doesn't fit its rest,
        // nor an empty page, so it starts the second and goes on with
        // `more` from the third, where the last toggle follows.
        let Event::Options { options: first, more: None, .. } = &pages[0] else {
            panic!("{:?}", pages[0]);
        };
        assert_eq!(first.as_slice(), &options[..1]);
        let Event::Options { options: second, more: None, .. } = &pages[1] else {
            panic!("{:?}", pages[1]);
        };
        assert_eq!(second.iter().map(|option| option.id.as_str()).collect::<Vec<_>>(), ["model"]);
        for page in &pages[2..] {
            let Event::Options { more, .. } = page else {
                panic!("{page:?}");
            };
            assert_eq!(more.as_ref().map(|more| more.option.as_str()), Some("model"));
        }
        let Event::Options { options: last, .. } = &pages[pages.len() - 1] else {
            panic!("no last page");
        };
        assert_eq!(last.iter().map(|option| option.id.as_str()).collect::<Vec<_>>(), ["after"]);
        assert_eq!(folded(&pages).options(), options.as_slice());
    }

    #[test]
    fn a_list_at_the_budget_takes_at_most_the_pages_allowed() {
        // Commands whose pages add up to about `LIST_LIMIT`.
        let mut commands = Vec::new();
        while pages_len(&command_pages(&commands)) < LIST_LIMIT - 4096 {
            commands.push(command(&format!("c{}", commands.len()), &"\"".repeat(1000)));
        }
        let pages = command_pages(&commands);
        assert!(pages.len() <= MAX_LIST_PAGES, "{}", pages.len());
        assert_within_a_chunk(&pages);
        assert_eq!(folded(&pages).commands(), commands.as_slice());
        // And a model option of 240 choices, each 1,000 quotes, near the
        // budget.
        let choices: Vec<OptionChoice> =
            (0..MAX_CHOICES - 16).map(|n| choice(&format!("m{n}"), &"\"".repeat(1000))).collect();
        let options = vec![model(choices)];
        let pages = option_pages(&options);
        assert!(pages_len(&pages) <= LIST_LIMIT && pages.len() <= MAX_LIST_PAGES, "{}", pages.len());
        assert_eq!(folded(&pages).options(), options.as_slice());
    }
}
