//! The languages code is highlighted in, and how a fence's word or a file's
//! path names one (`agents-code-highlighting`, design decisions 8 and 9).
//!
//! A closed list: a fence word or a path that names none of them is plain
//! text, as in the reference, and nothing is guessed from the content
//! (a wrong guess colours prose as code). Each [`Language`] names its
//! syntax in `two-face`'s set in `engine.rs`, the only file that knows the
//! grammars, and a test there finds every one.
//!
//! Pure: text in, a language out, no IO, clock or environment
//! (`fcis R1`–`R3`). Both lookups take text from another process, so they
//! allocate nothing for it and never panic on it (`railway R5`).

/// A language the app has a grammar for: the reference's 13 and 21 more
/// (design decision 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Bash,
    Css,
    Diff,
    Html,
    JavaScript,
    Json,
    Jsx,
    Markdown,
    Python,
    Sql,
    Tsx,
    TypeScript,
    Yaml,
    C,
    Cpp,
    CSharp,
    Go,
    Java,
    Kotlin,
    Lua,
    Php,
    Ruby,
    Rust,
    Swift,
    Toml,
    Xml,
    Ini,
    Dockerfile,
    Makefile,
    Latex,
    Hcl,
    Dart,
    GraphQl,
    PowerShell,
}

/// What names a language: its own name (the dump's `language=`, first), its
/// aliases as a fence's word, the extensions of its files (without the dot)
/// and the whole file names it has.
struct Names {
    language: Language,
    fences: &'static [&'static str],
    extensions: &'static [&'static str],
    files: &'static [&'static str],
}

const fn names(
    language: Language,
    fences: &'static [&'static str],
    extensions: &'static [&'static str],
    files: &'static [&'static str],
) -> Names {
    Names { language, fences, extensions, files }
}

/// Every language, with the names of design decision 8: the reference's
/// aliases (js, md, py, sh, shell, shellscript, ts, yml, zsh) and the common
/// ones. `console` and `terminal` (a session of prompts and output) are not
/// among them, so they stay plain.
const NAMES: [Names; 34] = [
    names(
        Language::Bash,
        &["bash", "sh", "shell", "shellscript", "zsh"],
        &["sh", "bash", "zsh"],
        &[".bashrc", ".bash_profile", ".bash_aliases", ".bash_logout", ".profile", ".zshrc", ".zshenv", ".zprofile"],
    ),
    names(Language::Css, &["css"], &["css"], &[]),
    names(Language::Diff, &["diff", "patch"], &["diff", "patch"], &[]),
    names(Language::Html, &["html", "htm"], &["html", "htm"], &[]),
    names(Language::JavaScript, &["javascript", "js"], &["js", "mjs", "cjs"], &[]),
    names(Language::Json, &["json", "jsonc"], &["json", "jsonc"], &[]),
    names(Language::Jsx, &["jsx"], &["jsx"], &[]),
    names(Language::Markdown, &["markdown", "md"], &["md", "markdown"], &[]),
    names(Language::Python, &["python", "py"], &["py", "pyi", "pyw"], &[]),
    names(Language::Sql, &["sql"], &["sql"], &[]),
    names(Language::Tsx, &["tsx"], &["tsx"], &[]),
    names(Language::TypeScript, &["typescript", "ts"], &["ts", "mts", "cts"], &[]),
    names(Language::Yaml, &["yaml", "yml"], &["yaml", "yml"], &[]),
    names(Language::C, &["c"], &["c", "h"], &[]),
    names(Language::Cpp, &["cpp", "c++", "cxx", "cc"], &["cpp", "cc", "cxx", "hpp", "hh", "hxx"], &[]),
    names(Language::CSharp, &["csharp", "cs", "c#"], &["cs"], &[]),
    names(Language::Go, &["go", "golang"], &["go"], &[]),
    names(Language::Java, &["java"], &["java"], &[]),
    names(Language::Kotlin, &["kotlin", "kt"], &["kt", "kts"], &[]),
    names(Language::Lua, &["lua"], &["lua"], &[]),
    names(Language::Php, &["php"], &["php"], &[]),
    names(Language::Ruby, &["ruby", "rb"], &["rb", "rake", "gemspec"], &["Gemfile", "Rakefile"]),
    names(Language::Rust, &["rust", "rs"], &["rs"], &[]),
    names(Language::Swift, &["swift"], &["swift"], &[]),
    names(Language::Toml, &["toml"], &["toml"], &["Cargo.lock", "Pipfile"]),
    names(Language::Xml, &["xml"], &["xml", "svg", "xsd", "xsl", "plist", "csproj"], &[]),
    names(Language::Ini, &["ini"], &["ini", "cfg"], &[".gitconfig", ".editorconfig"]),
    names(Language::Dockerfile, &["dockerfile", "docker"], &["dockerfile"], &["Dockerfile", "Containerfile"]),
    names(Language::Makefile, &["makefile", "make"], &["mk", "mak"], &["Makefile", "makefile", "GNUmakefile"]),
    names(Language::Latex, &["latex", "tex", "math"], &["tex", "sty", "cls"], &[]),
    names(Language::Hcl, &["hcl", "terraform", "tf"], &["tf", "tfvars", "hcl"], &[]),
    names(Language::Dart, &["dart"], &["dart"], &[]),
    names(Language::GraphQl, &["graphql", "gql"], &["graphql", "gql"], &[]),
    names(Language::PowerShell, &["powershell", "ps1", "pwsh", "ps"], &["ps1", "psm1", "psd1"], &[]),
];

impl Language {
    /// Every language.
    #[cfg(test)]
    pub fn all() -> impl Iterator<Item = Language> {
        NAMES.iter().map(|names| names.language)
    }

    fn names(self) -> &'static Names {
        // Each language has its row (a test checks), so the search never
        // falls through to the first.
        NAMES.iter().find(|names| names.language == self).unwrap_or(&NAMES[0])
    }

    /// The language's own name: the dump's `language=` and a fence's word.
    pub fn name(self) -> &'static str {
        self.names().fences[0]
    }
}

/// More than the longest fence word any language has (`shellscript`, 11
/// bytes); a longer word names none and is not looked at.
const LONGEST_WORD: usize = 16;

/// The language a code fence's word names, ignoring case: `Rust`, `rs`,
/// `c++`. `None` for no word, a word no language has, and `console` or
/// `terminal`.
pub fn language_for_fence(word: &str) -> Option<Language> {
    if word.len() > LONGEST_WORD {
        return None;
    }
    NAMES.iter().find(|names| names.fences.iter().any(|fence| fence.eq_ignore_ascii_case(word))).map(|names| names.language)
}

/// The language a file's path names: by its extension, ignoring case, then
/// by its whole name (`Dockerfile`, `Makefile`, `Cargo.lock`), on the last
/// component of a Unix or a Windows path. A name with a dot only at its
/// start (`.bashrc`) has no extension. `None` for any other.
pub fn language_for_path(path: &str) -> Option<Language> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let extension = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map(|(_, extension)| extension);
    let by_extension = extension.and_then(|extension| {
        NAMES.iter().find(|names| names.extensions.iter().any(|known| known.eq_ignore_ascii_case(extension))).map(|names| names.language)
    });
    if by_extension.is_some() {
        return by_extension;
    }
    let by_name = NAMES.iter().find(|names| names.files.contains(&name)).map(|names| names.language);
    // `Dockerfile.dev`, `Dockerfile.prod`: a Dockerfile's variants.
    by_name.or_else(|| {
        let prefix = name.get(..11)?;
        (prefix.eq_ignore_ascii_case("dockerfile.") && name.len() > 11).then_some(Language::Dockerfile)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_one_row_and_a_distinct_name() {
        let all: Vec<Language> = Language::all().collect();
        assert_eq!(all.len(), 34);
        for (at, language) in all.iter().enumerate() {
            assert!(!all[..at].contains(language), "{language:?} has two rows");
            assert_eq!(language.names().language, *language);
        }
        let mut seen = Vec::new();
        for names in &NAMES {
            for word in names.fences {
                assert_eq!(*word, word.to_ascii_lowercase(), "{word} is not lower case");
                assert!(word.len() <= LONGEST_WORD, "{word} is longer than the longest word");
                assert!(!seen.contains(word), "{word} names two languages");
                seen.push(*word);
            }
        }
    }

    #[test]
    fn every_alias_names_its_language() {
        for names in &NAMES {
            for word in names.fences {
                assert_eq!(language_for_fence(word), Some(names.language), "{word}");
                assert_eq!(language_for_fence(&word.to_ascii_uppercase()), Some(names.language), "{word} in capitals");
            }
            assert_eq!(language_for_fence(names.language.name()), Some(names.language));
        }
    }

    #[test]
    fn the_references_aliases_and_the_common_ones() {
        let cases = [
            ("js", Language::JavaScript),
            ("md", Language::Markdown),
            ("py", Language::Python),
            ("sh", Language::Bash),
            ("shell", Language::Bash),
            ("shellscript", Language::Bash),
            ("ts", Language::TypeScript),
            ("yml", Language::Yaml),
            ("zsh", Language::Bash),
            ("rs", Language::Rust),
            ("golang", Language::Go),
            ("c++", Language::Cpp),
            ("cs", Language::CSharp),
            ("kt", Language::Kotlin),
            ("rb", Language::Ruby),
            ("jsonc", Language::Json),
            ("htm", Language::Html),
            ("patch", Language::Diff),
            ("terraform", Language::Hcl),
            ("tf", Language::Hcl),
            ("hcl", Language::Hcl),
            ("gql", Language::GraphQl),
            ("ps1", Language::PowerShell),
            ("pwsh", Language::PowerShell),
            ("ps", Language::PowerShell),
            ("tex", Language::Latex),
            ("math", Language::Latex),
            ("Rust", Language::Rust),
            ("TypeScript", Language::TypeScript),
            ("JSON", Language::Json),
        ];
        for (word, language) in cases {
            assert_eq!(language_for_fence(word), Some(language), "{word}");
        }
    }

    #[test]
    fn a_session_transcript_and_an_unknown_word_are_plain() {
        for word in ["console", "terminal", "text", "txt", "plaintext", "mermaid", "ansi", "", " ", "rust ", "rust,ignore", "{.rust}", "r\u{fc}st"] {
            assert_eq!(language_for_fence(word), None, "{word:?}");
        }
    }

    #[test]
    fn a_word_of_any_length_names_nothing_and_costs_nothing() {
        let long = "r".repeat(1 << 20);
        assert_eq!(language_for_fence(&long), None);
        assert_eq!(language_for_fence(&format!("rust{}", "\0".repeat(100))), None);
        assert_eq!(language_for_fence("ru\0st"), None);
        assert_eq!(language_for_fence("\0"), None);
        let multibyte = "\u{1f980}".repeat(1000);
        assert_eq!(language_for_fence(&multibyte), None);
    }

    #[test]
    fn a_path_is_read_by_its_extension_then_its_name() {
        let cases = [
            ("src/main.rs", Some(Language::Rust)),
            ("C:\\p\\a.RS", Some(Language::Rust)),
            ("C:/p/a.Rs", Some(Language::Rust)),
            ("a.tsx", Some(Language::Tsx)),
            ("App.jsx", Some(Language::Jsx)),
            ("a.js", Some(Language::JavaScript)),
            ("a.mjs", Some(Language::JavaScript)),
            ("a.yml", Some(Language::Yaml)),
            ("main.tf", Some(Language::Hcl)),
            ("x.tfvars", Some(Language::Hcl)),
            ("job.hcl", Some(Language::Hcl)),
            ("a.dart", Some(Language::Dart)),
            ("schema.gql", Some(Language::GraphQl)),
            ("schema.graphql", Some(Language::GraphQl)),
            ("Mod.psm1", Some(Language::PowerShell)),
            ("a.ps1", Some(Language::PowerShell)),
            ("a.psd1", Some(Language::PowerShell)),
            ("Dockerfile", Some(Language::Dockerfile)),
            ("/srv/app/Dockerfile", Some(Language::Dockerfile)),
            ("Dockerfile.dev", Some(Language::Dockerfile)),
            ("dockerfile.prod", Some(Language::Dockerfile)),
            ("Makefile", Some(Language::Makefile)),
            ("GNUmakefile", Some(Language::Makefile)),
            ("rules.mk", Some(Language::Makefile)),
            ("Cargo.lock", Some(Language::Toml)),
            ("Cargo.toml", Some(Language::Toml)),
            (".bashrc", Some(Language::Bash)),
            ("/home/u/.zshrc", Some(Language::Bash)),
            ("C:\\Users\\u\\.bashrc", Some(Language::Bash)),
            ("Gemfile", Some(Language::Ruby)),
            ("a.json", Some(Language::Json)),
            ("a.md", Some(Language::Markdown)),
            ("a.h", Some(Language::C)),
            ("a.hpp", Some(Language::Cpp)),
        ];
        for (path, language) in cases {
            assert_eq!(language_for_path(path), language, "{path}");
        }
    }

    #[test]
    fn a_dotfile_and_a_name_with_no_extension_are_plain() {
        for path in [".gitignore", ".env", "LICENSE", "README", "a/b/", "", "/", "a.", ".", "..", "Dockerfile.", "a.unknown", "src/.hidden", "a\\b\\"] {
            assert_eq!(language_for_path(path), None, "{path:?}");
        }
    }

    #[test]
    fn a_path_of_any_length_or_shape_never_panics() {
        let long = format!("{}a.rs", "d/".repeat(100_000));
        assert_eq!(language_for_path(&long), Some(Language::Rust));
        assert_eq!(language_for_path(&"a".repeat(1 << 20)), None);
        assert_eq!(language_for_path("a\0.rs"), Some(Language::Rust));
        assert_eq!(language_for_path("\u{1f980}.rs"), Some(Language::Rust));
        // `Dockerfile.` is eleven bytes; a name that splits a character there is not a Dockerfile.
        assert_eq!(language_for_path("Dockerfil\u{e9}.x"), None);
        assert_eq!(language_for_path("dockerfil\u{1f980}z"), None);
    }

    /// Words and paths of multi-byte characters, at every length around the
    /// bound and with a character split by no cut: nothing panics, nothing is named.
    #[test]
    fn unicode_words_and_paths_name_nothing_and_never_panic() {
        for ch in ['\u{e9}', '\u{20ac}', '\u{1f980}', '\u{0}', '\u{202e}'] {
            for count in 0..40 {
                let word: String = std::iter::repeat_n(ch, count).collect();
                assert_eq!(language_for_fence(&word), None);
                for path in [format!("{word}.rs"), format!("{word}/{word}.PY"), format!("{word}\\Dockerfile"), format!("{word}.")] {
                    let _ = language_for_path(&path);
                }
                assert_eq!(language_for_path(&format!("{word}.rs")), if count == 0 { None } else { Some(Language::Rust) });
            }
        }
    }
}
