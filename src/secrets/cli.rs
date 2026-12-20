//! `brindle secret set|rm|list` (OpenSpec changes `env-secrets`, decision
//! 9, and `secrets-unlock-on-request`, decision 6): parsed before the
//! instance hand-off, run against the store with no window, and never
//! with a prompt. `list` reads names, which needs no unlock, where that
//! can't prompt (Windows); where a locked store isn't listed (Linux,
//! review S5) it goes to a running Brindle as `set` and `rm` do. `set`
//! and `rm` write the store when it is open; when it is locked they go to
//! a running Brindle, which carries them out only while its secrets are
//! unlocked, and otherwise exit 1 saying to unlock them in Brindle.
//!
//! [`parse`] is pure. [`run`] takes the store, standard input and the
//! hand-off as values (main gathers them), so all are tested here; the
//! built program is run in `tests/cli.rs`, through the
//! `BRINDLE_TEST_SECRET_STORE` stand-in.

use std::fmt;

use super::names::{SecretName, SecretValue};
use super::store::{Store, StoreError};

/// What `set` and `rm` say, and the running instance answers, while
/// secrets are locked.
pub const SECRETS_LOCKED: &str = "secrets are locked; unlock them in Brindle";

/// A `set` or `rm` handed to the running instance.
#[derive(Clone, PartialEq, Eq)]
pub enum SecretRequest {
    Set { name: SecretName, value: SecretValue },
    Remove { name: SecretName },
}

/// Names the secret, never its value: requests are logged.
impl fmt::Debug for SecretRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Set { name, .. } => f.debug_struct("Set").field("name", name).field("value", &"<redacted>").finish(),
            Self::Remove { name } => f.debug_struct("Remove").field("name", name).finish(),
        }
    }
}

impl SecretRequest {
    /// Carries the request out on `store`, which never prompts.
    pub fn apply(&self, store: &Store) -> Result<(), StoreError> {
        match self {
            Self::Set { name, value } => store.set(name, value),
            Self::Remove { name } => store.delete(name),
        }
    }
}

/// What `brindle secret` hands to the running instance when the store is
/// locked to it: a write, or (where a locked store isn't listed, Linux,
/// review S5) the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretAsk {
    Write(SecretRequest),
    List,
}

/// How handing a request to the running instance went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandedOff {
    /// It carried the write out.
    Done,
    /// It listed its open store: these names.
    Listed(Vec<SecretName>),
    /// Its secrets are locked (or it is too old to take the request).
    Locked,
    /// It tried, and the store failed, for this reason.
    Failed(String),
    /// No instance runs.
    NoInstance,
}

/// What `brindle secret …` asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretCommand {
    /// Set or replace the secret, its value read from standard input.
    Set(SecretName),
    /// Delete the secret; one the store doesn't have is no failure.
    Remove(SecretName),
    /// Print the secrets' names, one per line.
    List,
}

/// The usage line each refusal ends with.
pub const USAGE: &str = "brindle secret set NAME < FILE | brindle secret rm NAME | brindle secret list";

/// What `set` says when standard input is a terminal (status 2).
pub const FROM_STDIN: &str =
    "secret set reads the value from standard input, so it never shows in an argument: brindle secret set NAME < file";

/// The command the words after `secret` ask for, or the usage error.
pub fn parse(words: &[String]) -> Result<SecretCommand, String> {
    let name = |word: Option<&String>, verb: &str| -> Result<SecretName, String> {
        let word = word.ok_or_else(|| format!("secret {verb} needs a secret's name: {USAGE}"))?;
        SecretName::parse(word).map_err(|problem| format!("secret {verb} {word:?}: {problem}"))
    };
    match words {
        [] => Err(format!("secret needs set, rm or list: {USAGE}")),
        [verb, rest @ ..] => match verb.as_str() {
            "set" => match rest {
                [] | [_] => name(rest.first(), "set").map(SecretCommand::Set),
                [_, ..] => Err(
                    "secret set takes the value only from standard input, never as an argument: brindle secret set NAME < file"
                        .to_string(),
                ),
            },
            "rm" => match rest {
                [] | [_] => name(rest.first(), "rm").map(SecretCommand::Remove),
                // The extra word isn't quoted: it may be a value typed by
                // mistake, and this goes to standard error or a dialog.
                [_, _, ..] => Err("secret rm takes one name, and nothing after it".to_string()),
            },
            "list" => match rest {
                [] => Ok(SecretCommand::List),
                [_, ..] => Err("secret list takes no arguments".to_string()),
            },
            other => Err(format!("unknown secret command {other:?}: {USAGE}")),
        },
    }
}

/// Standard input as main found it.
pub enum Input {
    /// A terminal: `set` refuses it.
    Terminal,
    /// None at all (a Windows GUI program started with nothing redirected).
    Absent,
    /// What it read, to its end.
    Read(Vec<u8>),
}

/// How a run ended: its status, and what it prints on standard output and
/// standard error.
#[derive(Debug, PartialEq, Eq)]
pub struct Ran {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Ran {
    fn ok(stdout: String) -> Self {
        Self { status: 0, stdout, stderr: String::new() }
    }

    /// A refusal before the store is touched (status 2).
    fn usage(message: &str) -> Self {
        Self { status: 2, stdout: String::new(), stderr: format!("brindle: {message}\n") }
    }

    /// A store failure (status 1).
    fn failed(error: &dyn fmt::Display) -> Self {
        Self { status: 1, stdout: String::new(), stderr: format!("brindle: {error}\n") }
    }
}

/// The value `set` stores: `input` with one trailing newline (`\n` or
/// `\r\n`) dropped, or why it is refused.
pub fn value_of(input: Input) -> Result<SecretValue, &'static str> {
    let bytes = match input {
        Input::Terminal => return Err(FROM_STDIN),
        Input::Absent => return Err("secret set reads the value from standard input, and there is none"),
        Input::Read(bytes) => bytes,
    };
    let mut text = String::from_utf8(bytes).map_err(|_| "secret set: the value isn't UTF-8 text")?;
    if text.ends_with("\r\n") {
        text.truncate(text.len() - 2);
    } else if text.ends_with('\n') {
        text.truncate(text.len() - 1);
    }
    if text.is_empty() {
        return Err("secret set: standard input is empty; nothing is stored");
    }
    Ok(SecretValue::new(text))
}

/// How a `set` or `rm` ends once the store said `written`: done, or, when
/// it was locked, what the running instance made of `hand_off` (pure).
pub fn after_write(written: Result<(), StoreError>, hand_off: impl FnOnce() -> HandedOff) -> Ran {
    match written {
        Ok(()) => Ran::ok(String::new()),
        Err(StoreError::Locked) => match hand_off() {
            HandedOff::Done => Ran::ok(String::new()),
            HandedOff::Listed(_) => Ran::failed(&"the running Brindle answered a write with a list"),
            HandedOff::Locked | HandedOff::NoInstance => Ran::failed(&SECRETS_LOCKED),
            HandedOff::Failed(why) => Ran::failed(&why),
        },
        Err(error @ (StoreError::Unavailable(_) | StoreError::Dismissed | StoreError::Undecryptable | StoreError::Failed(_))) => {
            Ran::failed(&error)
        }
    }
}

/// How a `list` ends once the store `listed`: its names, or, where a locked
/// store isn't listed (Linux, review S5), what the running instance made
/// of `hand_off`: its open store's names, or "secrets are locked" (pure).
pub fn after_list(listed: Result<Vec<SecretName>, StoreError>, hand_off: impl FnOnce() -> HandedOff) -> Ran {
    let names = |names: Vec<SecretName>| Ran::ok(names.iter().map(|name| format!("{}\n", name.as_str())).collect());
    match listed {
        Ok(listed) => names(listed),
        Err(StoreError::Locked) => match hand_off() {
            HandedOff::Listed(listed) => names(listed),
            HandedOff::Done => Ran::failed(&"the running Brindle answered a list with no names"),
            HandedOff::Locked | HandedOff::NoInstance => Ran::failed(&SECRETS_LOCKED),
            HandedOff::Failed(why) => Ran::failed(&why),
        },
        Err(error @ (StoreError::Unavailable(_) | StoreError::Dismissed | StoreError::Undecryptable | StoreError::Failed(_))) => {
            Ran::failed(&error)
        }
    }
}

/// Runs `command` against `store`, never with a prompt. `input` is read
/// only by `set`; `hand_off` gives a `set` or `rm`, or a `list` the store
/// won't answer while locked, to the running instance.
pub fn run(
    command: &SecretCommand,
    store: &Store,
    input: impl FnOnce() -> Input,
    hand_off: impl FnOnce(&SecretAsk) -> HandedOff,
) -> Ran {
    let request = match command {
        SecretCommand::List => return after_list(store.list(), || hand_off(&SecretAsk::List)),
        SecretCommand::Set(name) => match value_of(input()) {
            Ok(value) => SecretRequest::Set { name: name.clone(), value },
            Err(why) => return Ran::usage(why),
        },
        SecretCommand::Remove(name) => SecretRequest::Remove { name: name.clone() },
    };
    let written = request.apply(store);
    let ask = SecretAsk::Write(request);
    after_write(written, || hand_off(&ask))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::store::stand_in::{Fixture, Missing, Outcome};

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }

    fn name(text: &str) -> SecretName {
        SecretName::parse(text).unwrap()
    }

    #[test]
    fn set_rm_and_list_are_parsed() {
        assert_eq!(parse(&words("set openai")), Ok(SecretCommand::Set(name("openai"))));
        assert_eq!(parse(&words("rm openai")), Ok(SecretCommand::Remove(name("openai"))));
        assert_eq!(parse(&words("list")), Ok(SecretCommand::List));
    }

    /// `command-line`'s "A value as an argument" and "Invalid name
    /// refused", and the other usage errors.
    #[test]
    fn a_value_as_an_argument_an_invalid_name_and_extra_words_are_refused() {
        let error = parse(&words("set openai sk-123")).unwrap_err();
        assert!(error.contains("only from standard input"), "{error}");
        assert!(!error.contains("sk-123"), "the value isn't echoed: {error}");
        let error = parse(&["set".to_string(), "my key".to_string()]).unwrap_err();
        assert!(error.contains("may only hold letters, digits, `.`, `_` and `-`"), "{error}");
        assert!(parse(&words("set")).unwrap_err().contains("needs a secret's name"));
        // N5: an extra word, perhaps a value, isn't echoed.
        let error = parse(&words("rm a sk-123")).unwrap_err();
        assert!(error.contains("takes one name") && !error.contains("sk-123"), "{error}");
        let error = parse(&words("list sk-123")).unwrap_err();
        assert!(error.contains("no arguments") && !error.contains("sk-123"), "{error}");
        assert!(parse(&words("show openai")).unwrap_err().contains("unknown secret command \"show\""));
        assert!(parse(&[]).unwrap_err().contains("set, rm or list"));
    }

    #[test]
    fn the_value_drops_one_trailing_newline_and_refuses_a_terminal_or_nothing() {
        let value = |bytes: &[u8]| value_of(Input::Read(bytes.to_vec())).map(|v| v.expose().to_string());
        assert_eq!(value(b"sk-1\n"), Ok("sk-1".into()));
        assert_eq!(value(b"sk-1\r\n"), Ok("sk-1".into()));
        assert_eq!(value(b"sk-1\n\n"), Ok("sk-1\n".into()));
        assert_eq!(value(b"sk-1"), Ok("sk-1".into()));
        assert!(value(b"").is_err());
        assert!(value(b"\n").is_err());
        assert_eq!(value_of(Input::Terminal).map(|_| ()), Err(FROM_STDIN));
        assert!(value_of(Input::Absent).is_err());
    }

    fn store(fixture: Fixture) -> Store {
        Store::stand_in(fixture)
    }

    fn fixture(prompts: Vec<Outcome>, secrets: &[&str]) -> Fixture {
        Fixture {
            unavailable: None,
            locked: true,
            prompts,
            secrets: secrets.iter().map(|name| (name.to_string(), format!("value-of-{name}"))).collect(),
            ..Fixture::default()
        }
    }

    fn no_hand_off(ask: &SecretAsk) -> HandedOff {
        unreachable!("the store answered: nothing to hand off, yet {ask:?}")
    }

    /// `set`, `list` and `rm` on an open store: set stores and prints
    /// nothing; list prints names only; rm of a name not there succeeds.
    /// Nothing prompts.
    #[test]
    fn set_list_and_rm_act_on_an_open_store() {
        let mut open = fixture(vec![Outcome::Accept], &["github"]);
        open.locked = false;
        let store = store(open);
        let set = run(&SecretCommand::Set(name("openai")), &store, || Input::Read(b"sk-123\n".to_vec()), no_hand_off);
        assert_eq!(set, Ran::ok(String::new()));
        let stand_in = store.as_stand_in().unwrap();
        let listed = run(&SecretCommand::List, &store, || unreachable!("list reads no input"), no_hand_off);
        assert_eq!(listed, Ran::ok("github\nopenai\n".into()));
        assert!(!listed.stdout.contains("sk-123") && !listed.stdout.contains("value-of"));
        assert_eq!(stand_in.value("openai"), Some("sk-123".into()));
        let remove = || run(&SecretCommand::Remove(name("openai")), &store, || Input::Absent, no_hand_off);
        assert_eq!(remove(), Ran::ok(String::new()));
        assert_eq!(remove().status, 0);
        assert_eq!(stand_in.names(), ["github"]);
        assert_eq!(stand_in.prompts_shown(), 0);
    }

    /// `command-line`'s "List while locked", "Set while locked hands off"
    /// and "Set while locked with no unlocked instance": list reads names
    /// with no prompt; set and rm go to the running instance, and with
    /// none, or one whose secrets are locked, exit 1 saying so. No prompt
    /// shows at any point.
    #[test]
    fn a_locked_store_lists_and_hands_writes_to_the_instance_never_prompting() {
        let store = store(fixture(vec![Outcome::Accept], &["github"]));
        let listed = run(&SecretCommand::List, &store, || Input::Absent, no_hand_off);
        assert_eq!(listed, Ran::ok("github\n".into()));
        let mut handed = Vec::new();
        let set = run(&SecretCommand::Set(name("openai")), &store, || Input::Read(b"sk-1".to_vec()), |request| {
            handed.push(request.clone());
            HandedOff::Done
        });
        assert_eq!(set, Ran::ok(String::new()));
        assert_eq!(
            handed,
            [SecretAsk::Write(SecretRequest::Set { name: name("openai"), value: SecretValue::new("sk-1".into()) })]
        );
        for answer in [HandedOff::Locked, HandedOff::NoInstance] {
            let ran = run(&SecretCommand::Remove(name("github")), &store, || Input::Absent, |_| answer.clone());
            assert_eq!(ran, Ran { status: 1, stdout: String::new(), stderr: format!("brindle: {SECRETS_LOCKED}\n") });
        }
        let ran = run(&SecretCommand::Remove(name("github")), &store, || Input::Absent, |_| HandedOff::Failed("bus".into()));
        assert_eq!(ran.stderr, "brindle: bus\n");
        assert_eq!(store.as_stand_in().unwrap().prompts_shown(), 0);
        assert_eq!(store.as_stand_in().unwrap().names(), ["github"], "the store itself wasn't written");
    }

    /// Review S5: where a locked store isn't listed (Linux), `list` never
    /// searches it. It goes to the running instance, which lists its open
    /// store; with none, or one whose secrets are locked, it exits 1 saying
    /// so. No prompt shows. Open, it lists directly.
    #[test]
    fn list_while_locked_where_it_isnt_listed_hands_off_never_prompting() {
        let mut linux = fixture(vec![Outcome::Accept], &["github"]);
        linux.lists_while_locked = false;
        let store = store(linux);
        let mut asked = Vec::new();
        let listed = run(&SecretCommand::List, &store, || Input::Absent, |ask| {
            asked.push(ask.clone());
            HandedOff::Listed(vec![name("github"), name("openai")])
        });
        assert_eq!(listed, Ran::ok("github\nopenai\n".into()));
        assert_eq!(asked, [SecretAsk::List]);
        for answer in [HandedOff::Locked, HandedOff::NoInstance] {
            let ran = run(&SecretCommand::List, &store, || Input::Absent, |_| answer.clone());
            assert_eq!(ran, Ran { status: 1, stdout: String::new(), stderr: format!("brindle: {SECRETS_LOCKED}\n") });
        }
        let ran = run(&SecretCommand::List, &store, || Input::Absent, |_| HandedOff::Failed("bus".into()));
        assert_eq!((ran.status, ran.stderr.as_str()), (1, "brindle: bus\n"));
        assert_eq!(store.as_stand_in().unwrap().prompts_shown(), 0);
        store.unlock(crate::secrets::store::Cancel::never()).unwrap();
        assert_eq!(run(&SecretCommand::List, &store, || Input::Absent, no_hand_off), Ran::ok("github\n".into()));
    }

    /// No store exits 1 with the reason; a refused value exits 2 before
    /// the store is touched.
    #[test]
    fn store_failures_exit_1_and_a_refused_value_exits_2() {
        let mut missing = fixture(Vec::new(), &[]);
        missing.unavailable = Some(Missing::NoSecretService);
        let missing = store(missing);
        let ran = run(&SecretCommand::List, &missing, || Input::Absent, no_hand_off);
        assert_eq!(ran.status, 1);
        assert!(ran.stderr.contains("isn't available"), "{}", ran.stderr);
        let ran = run(&SecretCommand::Remove(name("x")), &missing, || Input::Absent, no_hand_off);
        assert_eq!(ran.status, 1);
        let untouched = store(fixture(vec![Outcome::Accept], &[]));
        let ran = run(&SecretCommand::Set(name("openai")), &untouched, || Input::Terminal, no_hand_off);
        assert_eq!(ran, Ran::usage(FROM_STDIN));
        assert_eq!(untouched.as_stand_in().unwrap().prompts_shown(), 0);
    }

    /// Requests are logged: their Debug names the secret, never the value.
    #[test]
    fn a_requests_debug_shows_no_value() {
        let set = SecretRequest::Set { name: name("openai"), value: SecretValue::new("sk-secret".into()) };
        let shown = format!("{set:?}");
        assert!(shown.contains("openai") && !shown.contains("sk-secret"), "{shown}");
    }
}
