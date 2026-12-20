//! `brindle secret set|rm|list` (OpenSpec change `env-secrets`, decision
//! 9): parsed before the instance hand-off, run against the store with no
//! window, and never handed to a running Brindle.
//!
//! [`parse`] is pure. [`run`] takes the store and standard input as values
//! (main gathers them), so both are tested here; the built program is run
//! in `tests/cli.rs`, through the `BRINDLE_TEST_SECRET_STORE` stand-in.

use super::names::{SecretName, SecretValue};
use super::store::{Store, StoreError};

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
    fn failed(error: &StoreError) -> Self {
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

/// Runs `command` against `store`, unlocking it first as Brindle does (the
/// provider's prompt, or Windows Hello). `input` is read only by `set`.
pub fn run(command: &SecretCommand, store: &Store, input: impl FnOnce() -> Input) -> Ran {
    let value = match command {
        SecretCommand::Set(_) => match value_of(input()) {
            Ok(value) => Some(value),
            Err(why) => return Ran::usage(why),
        },
        SecretCommand::Remove(_) | SecretCommand::List => None,
    };
    if let Err(error) = store.unlock() {
        return Ran::failed(&error);
    }
    let done = match (command, value) {
        (SecretCommand::Set(name), Some(value)) => store.set(name, &value).map(|()| String::new()),
        (SecretCommand::Remove(name), _) => store.delete(name).map(|()| String::new()),
        (SecretCommand::List, _) => {
            store.list().map(|names| names.iter().map(|name| format!("{}\n", name.as_str())).collect())
        }
        // `set` always has its value by here.
        (SecretCommand::Set(_), None) => Ok(String::new()),
    };
    match done {
        Ok(stdout) => Ran::ok(stdout),
        Err(error) => Ran::failed(&error),
    }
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
        }
    }

    /// `set`, `list` and `rm` through the stand-in: set unlocks, stores
    /// and prints nothing; list prints names only; rm of a name not there
    /// succeeds.
    #[test]
    fn set_list_and_rm_act_on_the_store() {
        let store = store(fixture(vec![Outcome::Accept], &["github"]));
        let set = run(&SecretCommand::Set(name("openai")), &store, || Input::Read(b"sk-123\n".to_vec()));
        assert_eq!(set, Ran::ok(String::new()));
        let stand_in = store.as_stand_in().unwrap();
        assert_eq!(stand_in.prompts_shown(), 1);
        let listed = run(&SecretCommand::List, &store, || unreachable!("list reads no input"));
        assert_eq!(listed, Ran::ok("github\nopenai\n".into()));
        assert!(!listed.stdout.contains("sk-123") && !listed.stdout.contains("value-of"));
        assert_eq!(store.get(&name("openai")).unwrap().map(|v| v.expose().to_string()), Some("sk-123".into()));
        assert_eq!(run(&SecretCommand::Remove(name("openai")), &store, || Input::Absent), Ran::ok(String::new()));
        assert_eq!(run(&SecretCommand::Remove(name("openai")), &store, || Input::Absent).status, 0);
        assert_eq!(stand_in.names(), ["github"]);
    }

    /// A refused unlock and no store exit 1 with the reason; a refused
    /// value exits 2 before the store is touched.
    #[test]
    fn store_failures_exit_1_and_a_refused_value_exits_2() {
        let dismissed = store(fixture(vec![Outcome::Dismiss], &[]));
        let ran = run(&SecretCommand::List, &dismissed, || Input::Absent);
        assert_eq!(ran.status, 1);
        assert!(ran.stderr.contains("dismissed"), "{}", ran.stderr);
        let mut missing = fixture(Vec::new(), &[]);
        missing.unavailable = Some(Missing::NoSecretService);
        let ran = run(&SecretCommand::List, &store(missing), || Input::Absent);
        assert_eq!(ran.status, 1);
        assert!(ran.stderr.contains("isn't available"), "{}", ran.stderr);
        let untouched = store(fixture(vec![Outcome::Accept], &[]));
        let ran = run(&SecretCommand::Set(name("openai")), &untouched, || Input::Terminal);
        assert_eq!(ran, Ran::usage(FROM_STDIN));
        assert_eq!(untouched.as_stand_in().unwrap().prompts_shown(), 0);
    }
}
