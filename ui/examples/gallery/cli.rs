//! The gallery's command line: `--check` and `--page NAME`.

use crate::catalogue::{Page, page_named};

/// What the arguments ask for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Options {
    /// Run the checks and exit.
    pub(crate) check: bool,
    /// The page to open on, and with `--check` the only page whose checks run.
    pub(crate) page: Option<Page>,
}

/// A command line the gallery can't act on; the exit status is 2.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Usage {
    /// `--page` with no name after it.
    MissingPage,
    /// `--page` with a name no page has.
    UnknownPage(String),
}

impl Usage {
    /// What to print: the problem and the names `--page` takes.
    pub(crate) fn message(&self) -> String {
        let slugs = Page::ALL.iter().map(|page| page.slug()).collect::<Vec<_>>().join("\n  ");
        match self {
            Usage::MissingPage => format!("--page takes a page name. The pages are:\n  {slugs}"),
            Usage::UnknownPage(name) => format!("no page named {name:?}. The pages are:\n  {slugs}"),
        }
    }
}

/// The options in `args` (the arguments after the program's name).
pub(crate) fn parse(args: &[String]) -> Result<Options, Usage> {
    let mut options = Options { check: false, page: None };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let name = match arg.as_str() {
            "--check" => {
                options.check = true;
                continue;
            }
            "--page" => args.next().ok_or(Usage::MissingPage)?.as_str(),
            other => match other.strip_prefix("--page=") {
                Some(name) => name,
                None => continue,
            },
        };
        options.page = Some(page_named(name).ok_or_else(|| Usage::UnknownPage(name.to_string()))?);
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Options, Usage> {
        parse(&args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn no_arguments_open_the_first_page_without_checks() {
        assert_eq!(parsed(&[]), Ok(Options { check: false, page: None }));
    }

    #[test]
    fn page_takes_a_slug_after_it_or_joined_by_an_equals_sign() {
        assert_eq!(parsed(&["--page", "button"]), Ok(Options { check: false, page: Some(Page::Button) }));
        assert_eq!(parsed(&["--check", "--page=context-menu"]), Ok(Options { check: true, page: Some(Page::ContextMenu) }));
    }

    #[test]
    fn an_unknown_or_missing_page_is_a_usage_error_naming_the_slugs() {
        let unknown = parsed(&["--page", "buton"]).unwrap_err();
        assert_eq!(unknown, Usage::UnknownPage("buton".to_string()));
        assert!(unknown.message().contains("\n  button\n"), "{}", unknown.message());
        assert_eq!(parsed(&["--check", "--page"]), Err(Usage::MissingPage));
    }
}
