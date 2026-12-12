//! One ignore file's patterns, as git reads them (OpenSpec change
//! `agents-file-mentions-ignore-files`, design decisions 1 and 4): what a
//! `.gitignore`, `.ignore` or `info/exclude` says, and whether one of its
//! patterns leaves a path out or takes it back.
//!
//! Pure (`fcis R1`–`R3`): [`Patterns::parse`] takes the file's bytes, which
//! the search's shell read (`finder.rs`), and [`Patterns::verdict`] a path
//! relative to the file's directory; which files apply where is
//! `files.rs`'s.
//!
//! The grammar is gitignore(5)'s, pinned against git 2.53 by the tests:
//! blank lines and `#` comments, `\` escapes, trailing spaces trimmed
//! unless escaped, `!` negation, a trailing `/` for directories, a `/` at
//! the start or in the middle anchoring the pattern, `*`, `?`, bracket
//! classes, and `**` before, between or after `/`. A pattern is matched by
//! running its tokens as a state set over the path's characters, never by
//! backtracking, so its cost is at most its length times the path's; and
//! what one path may cost against every pattern in force is bounded by
//! [`IGNORE_MATCH_STEPS`] (design decision 4), counted here, not timed.

use std::borrow::Cow;

use crate::server::platform::PathStyle;

/// The largest ignore file read; a larger one is passed over.
pub const IGNORE_FILE_BYTES: usize = 256 * 1024;
/// The most patterns one ignore file may hold; past it the file is passed
/// over.
pub const IGNORE_FILE_PATTERNS: usize = 4_096;
/// The longest line of an ignore file, in bytes; a longer one has the file
/// passed over.
pub const IGNORE_LINE_BYTES: usize = 1_024;
/// The most patterns in force for one path, every file that applies to it
/// together.
pub const IGNORE_PATTERNS: usize = 16_384;
/// The most matching work one path may cost against every pattern in
/// force, in steps: a step is one pattern's tokens tried at one character
/// of the path (or the pattern tried at all). Past it the path is taken as
/// no pattern's, so it is listed: a bound shows more, never fewer.
pub const IGNORE_MATCH_STEPS: usize = 1 << 22;

/// The matching work one path has left: [`Patterns::verdict`] spends it,
/// and stops with [`OutOfSteps`] when it would run out.
#[derive(Debug)]
pub struct Steps {
    left: usize,
}

impl Steps {
    /// [`IGNORE_MATCH_STEPS`] for one path.
    pub fn for_one_path() -> Self {
        Self { left: IGNORE_MATCH_STEPS }
    }

    fn spend(&mut self, cost: usize) -> Result<(), OutOfSteps> {
        match self.left.checked_sub(cost) {
            Some(left) => {
                self.left = left;
                Ok(())
            }
            None => {
                self.left = 0;
                Err(OutOfSteps)
            }
        }
    }
}

/// Matching one path ran past [`IGNORE_MATCH_STEPS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfSteps;

/// Whether patterns match with regard to case: exactly on a Linux host,
/// without on a Windows one (git's `core.ignorecase` default there).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Exact,
    Folded,
}

impl Case {
    /// How a host whose paths are written `style` compares names.
    pub fn of(style: PathStyle) -> Self {
        match style {
            PathStyle::Posix => Self::Exact,
            PathStyle::Windows => Self::Folded,
        }
    }

    /// `text` as patterns compare it: lower-cased character by character
    /// when folded.
    fn fold(self, text: &str) -> Cow<'_, str> {
        match self {
            Self::Exact => Cow::Borrowed(text),
            Self::Folded => Cow::Owned(text.chars().map(lower).collect()),
        }
    }

    fn fold_char(self, c: char) -> char {
        match self {
            Self::Exact => c,
            Self::Folded => lower(c),
        }
    }
}

/// `c` lower-cased when that is one character, else `c`.
fn lower(c: char) -> char {
    let mut lowered = c.to_lowercase();
    match (lowered.next(), lowered.next()) {
        (Some(one), None) => one,
        (Some(_), Some(_)) | (None, _) => c,
    }
}

/// `c` upper-cased when that is one character, else `c`.
fn upper(c: char) -> char {
    let mut raised = c.to_uppercase();
    match (raised.next(), raised.next()) {
        (Some(one), None) => one,
        (Some(_), Some(_)) | (None, _) => c,
    }
}

/// What the last pattern matching a path says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// A pattern leaves the path out.
    Ignored,
    /// A `!` pattern takes it back.
    Kept,
}

/// Why an ignore file is passed over whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skipped {
    /// More than [`IGNORE_FILE_BYTES`].
    TooLarge,
    /// More than [`IGNORE_FILE_PATTERNS`] patterns.
    TooManyPatterns,
    /// A line longer than [`IGNORE_LINE_BYTES`].
    LineTooLong,
}

/// One ignore file's patterns, in the file's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patterns {
    rules: Vec<Rule>,
    case: Case,
}

impl Patterns {
    /// The patterns in `bytes`, read lossily as UTF-8, with a leading
    /// byte-order mark and each line's trailing `\r` dropped. A pattern git
    /// can never match (an unclosed `[`, a trailing `\`, an unknown
    /// `[:class:]`) is left out. `Err` when the file is past one of its
    /// bounds.
    pub fn parse(bytes: &[u8], case: Case) -> Result<Self, Skipped> {
        if bytes.len() > IGNORE_FILE_BYTES {
            return Err(Skipped::TooLarge);
        }
        let text = String::from_utf8_lossy(bytes);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let mut rules = Vec::new();
        for line in text.split('\n') {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.len() > IGNORE_LINE_BYTES {
                return Err(Skipped::LineTooLong);
            }
            let Some(rule) = Rule::parse(line, case) else {
                continue;
            };
            if rules.len() == IGNORE_FILE_PATTERNS {
                return Err(Skipped::TooManyPatterns);
            }
            rules.push(rule);
        }
        Ok(Self { rules, case })
    }

    /// How many patterns are in force.
    pub fn count(&self) -> usize {
        self.rules.len()
    }

    /// What the last pattern matching `path` says, `None` when none does.
    /// `path` is relative to the file's directory, `/` between names, as
    /// the walk names it (folded here when the case is); `dir` says
    /// whether it is a directory. The matching is paid from `steps`:
    /// `Err` when they run out before a pattern decides.
    pub fn verdict(&self, path: &str, dir: bool, steps: &mut Steps) -> Result<Option<Verdict>, OutOfSteps> {
        let path = self.case.fold(path);
        let name = path.rsplit('/').next().unwrap_or(&path);
        for rule in self.rules.iter().rev() {
            if rule.matches(&path, name, dir, self.case, steps)? {
                return Ok(Some(if rule.negated { Verdict::Kept } else { Verdict::Ignored }));
            }
        }
        Ok(None)
    }
}

/// One pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    tokens: Vec<Token>,
    /// Starts with `!`.
    negated: bool,
    /// Ends with `/`: matches directories only.
    dir_only: bool,
    /// Holds a `/` before its end: matched against the whole relative
    /// path, else against the name alone.
    anchored: bool,
}

impl Rule {
    /// The pattern on `line`, `None` for a blank line, a comment or a
    /// pattern git never matches.
    fn parse(line: &str, case: Case) -> Option<Self> {
        let line = trim_trailing_spaces(line);
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        let (negated, rest) = match line.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        let (dir_only, rest) = match rest.strip_suffix('/') {
            Some(rest) => (true, rest),
            None => (false, rest),
        };
        let anchored = rest.contains('/');
        let rest = rest.strip_prefix('/').unwrap_or(rest);
        if rest.is_empty() {
            return None;
        }
        let tokens = compile(rest, case)?;
        Some(Self { tokens, negated, dir_only, anchored })
    }

    fn matches(&self, path: &str, name: &str, dir: bool, case: Case, steps: &mut Steps) -> Result<bool, OutOfSteps> {
        steps.spend(1)?;
        if self.dir_only && !dir {
            return Ok(false);
        }
        run(&self.tokens, if self.anchored { path } else { name }, case, steps)
    }
}

/// `line` with its trailing spaces taken off, except one escaped with `\`
/// (git's `trim_trailing_spaces`).
fn trim_trailing_spaces(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut cut = None;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b' ' => {
                cut.get_or_insert(at);
                at += 1;
            }
            b'\\' => {
                cut = None;
                at += 2;
            }
            _ => {
                cut = None;
                at += 1;
            }
        }
    }
    // `cut` is the index of an ASCII space, so a character boundary.
    cut.map_or(line, |cut| &line[..cut])
}

/// One step of a pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// This character (folded when the case is).
    Char(char),
    /// `?`: any one character but `/`.
    One,
    /// `[...]`: one character of the class, never `/`.
    Class(Class),
    /// `*`: any run of characters without `/`.
    Star,
    /// `**` at the end, after a `/` (or the whole pattern): anything.
    Globstar,
    /// `**/` at the start or `/**/` in the middle (its first `/` a
    /// [`Token::Char`] before it): no directory or any directories, each
    /// with its `/`.
    Dirs,
}

/// A bracket class.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Class {
    /// `[!...]` or `[^...]`.
    negated: bool,
    items: Vec<Item>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    One(char),
    Range(char, char),
    Named(Named),
}

/// The POSIX classes, in the C locale (ASCII), as git's wildmatch reads
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    Alnum,
    Alpha,
    Blank,
    Cntrl,
    Digit,
    Graph,
    Lower,
    Print,
    Punct,
    Space,
    Upper,
    Xdigit,
}

impl Named {
    fn of(name: &str) -> Option<Self> {
        Some(match name {
            "alnum" => Self::Alnum,
            "alpha" => Self::Alpha,
            "blank" => Self::Blank,
            "cntrl" => Self::Cntrl,
            "digit" => Self::Digit,
            "graph" => Self::Graph,
            "lower" => Self::Lower,
            "print" => Self::Print,
            "punct" => Self::Punct,
            "space" => Self::Space,
            "upper" => Self::Upper,
            "xdigit" => Self::Xdigit,
            _ => return None,
        })
    }

    fn has(self, c: char) -> bool {
        match self {
            Self::Alnum => c.is_ascii_alphanumeric(),
            Self::Alpha => c.is_ascii_alphabetic(),
            Self::Blank => c == ' ' || c == '\t',
            Self::Cntrl => c.is_ascii_control(),
            Self::Digit => c.is_ascii_digit(),
            Self::Graph => c.is_ascii_graphic(),
            Self::Lower => c.is_ascii_lowercase(),
            Self::Print => c.is_ascii_graphic() || c == ' ',
            Self::Punct => c.is_ascii_punctuation(),
            Self::Space => c.is_ascii_whitespace() || c == '\u{b}',
            Self::Upper => c.is_ascii_uppercase(),
            Self::Xdigit => c.is_ascii_hexdigit(),
        }
    }
}

impl Item {
    fn has(self, c: char) -> bool {
        match self {
            Self::One(one) => c == one,
            Self::Range(low, high) => low <= c && c <= high,
            Self::Named(named) => named.has(c),
        }
    }
}

impl Class {
    /// The class from `chars[start..]`, just after its `[`, and the index
    /// after its `]`; `None` when it never closes or names an unknown
    /// `[:class:]`.
    fn parse(chars: &[char], start: usize) -> Option<(Self, usize)> {
        let mut at = start;
        let negated = matches!(chars.get(at), Some('!' | '^'));
        if negated {
            at += 1;
        }
        let mut items = Vec::new();
        let mut first = true;
        loop {
            let c = *chars.get(at)?;
            if c == ']' && !first {
                return Some((Self { negated, items }, at + 1));
            }
            first = false;
            // How many characters `low` takes: two for a `[:` that names
            // no class.
            let mut width = 1;
            if c == '[' && chars.get(at + 1) == Some(&':') {
                // git's wildmatch: the `[:name:]` ends at the next `]`,
                // and a class without one never matches.
                let rest = &chars[at + 2..];
                let end = rest.iter().position(|&c| c == ']')?;
                if end >= 1 && rest[end - 1] == ':' {
                    let name: String = rest[..end - 1].iter().collect();
                    items.push(Item::Named(Named::of(&name)?));
                    at += 2 + end + 1;
                    continue;
                }
                // No `:` before that `]`: the `[` is a member, and the
                // class goes on after the `:`.
                width = 2;
            }
            let low = if c == '\\' {
                at += 1;
                *chars.get(at)?
            } else {
                c
            };
            at += width;
            if chars.get(at) == Some(&'-') && chars.get(at + 1).is_some_and(|&next| next != ']') {
                at += 1;
                let mut high = chars[at];
                at += 1;
                if high == '\\' {
                    high = *chars.get(at)?;
                    at += 1;
                }
                items.push(Item::Range(low, high));
            } else {
                items.push(Item::One(low));
            }
        }
    }

    fn matches(&self, c: char, case: Case) -> bool {
        if c == '/' {
            return false;
        }
        let has = |c: char| self.items.iter().any(|item| item.has(c));
        let hit = match case {
            Case::Exact => has(c),
            Case::Folded => has(c) || has(upper(c)),
        };
        hit != self.negated
    }
}

/// `pattern`'s tokens (after its `!`, its trailing `/` and its leading
/// `/` are taken off); `None` when git can never match it.
fn compile(pattern: &str, case: Case) -> Option<Vec<Token>> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        match chars[at] {
            '\\' => {
                tokens.push(Token::Char(case.fold_char(*chars.get(at + 1)?)));
                at += 2;
            }
            '?' => {
                tokens.push(Token::One);
                at += 1;
            }
            '[' => {
                let (class, next) = Class::parse(&chars, at + 1)?;
                tokens.push(Token::Class(class));
                at = next;
            }
            '*' => {
                let start = at;
                while chars.get(at) == Some(&'*') {
                    at += 1;
                }
                let after_slash = start == 0 || chars[start - 1] == '/';
                let before_slash = at == chars.len() || chars[at] == '/';
                if at - start >= 2 && after_slash && before_slash {
                    if at == chars.len() {
                        tokens.push(Token::Globstar);
                    } else {
                        // `**/`: the `/` is the token's own.
                        tokens.push(Token::Dirs);
                        at += 1;
                    }
                } else if tokens.last() != Some(&Token::Star) {
                    tokens.push(Token::Star);
                }
            }
            c => {
                tokens.push(Token::Char(case.fold_char(c)));
                at += 1;
            }
        }
    }
    Some(tokens)
}

/// Whether `tokens` match the whole of `text`: the set of states (a
/// token's index, and for [`Token::Dirs`] whether it is inside a name)
/// advanced one character at a time, each character paid from `steps`
/// with one step per token.
fn run(tokens: &[Token], text: &str, case: Case, steps: &mut Steps) -> Result<bool, OutOfSteps> {
    let cost = tokens.len() + 1;
    steps.spend(cost)?;
    // State `2 * i` is "before token i", `2 * i + 1` "inside a name of
    // token i's directories".
    let size = 2 * (tokens.len() + 1);
    let mut now = vec![false; size];
    let mut next = vec![false; size];
    now[0] = true;
    close(tokens, &mut now);
    for c in text.chars() {
        steps.spend(cost)?;
        next.fill(false);
        let mut alive = false;
        for (state, _) in now.iter().enumerate().filter(|(_, on)| **on) {
            let (at, inside) = (state / 2, state % 2 == 1);
            let Some(token) = tokens.get(at) else {
                continue;
            };
            let to = match token {
                Token::Char(want) => (c == *want).then_some(2 * (at + 1)),
                Token::One => (c != '/').then_some(2 * (at + 1)),
                Token::Class(class) => class.matches(c, case).then_some(2 * (at + 1)),
                Token::Star => (c != '/').then_some(2 * at),
                Token::Globstar => Some(2 * at),
                Token::Dirs if inside => Some(if c == '/' { 2 * at } else { 2 * at + 1 }),
                Token::Dirs => (c != '/').then_some(2 * at + 1),
            };
            if let Some(to) = to {
                next[to] = true;
                alive = true;
            }
        }
        if !alive {
            return Ok(false);
        }
        close(tokens, &mut next);
        std::mem::swap(&mut now, &mut next);
    }
    Ok(now[2 * tokens.len()])
}

/// Adds to `states` what they reach without a character: past a `*`, a
/// `**` or a run of directories that may be empty.
fn close(tokens: &[Token], states: &mut [bool]) {
    for (at, token) in tokens.iter().enumerate() {
        let skippable = match token {
            Token::Star | Token::Globstar | Token::Dirs => true,
            Token::Char(_) | Token::One | Token::Class(_) => false,
        };
        if skippable && states[2 * at] {
            states[2 * (at + 1)] = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Patterns {
        /// [`Patterns::verdict`] with a whole path's steps, which the short
        /// paths here never run out of.
        fn say(&self, path: &str, dir: bool) -> Option<Verdict> {
            self.verdict(path, dir, &mut Steps::for_one_path()).unwrap()
        }
    }

    fn patterns(text: &str) -> Patterns {
        Patterns::parse(text.as_bytes(), Case::Exact).unwrap()
    }

    /// Whether `text`, as a root `.gitignore`, leaves `path` out.
    fn ignored(text: &str, path: &str, dir: bool) -> bool {
        patterns(text).say(path, dir) == Some(Verdict::Ignored)
    }

    /// git 2.53's answers (`git check-ignore` in a repository whose root
    /// `.gitignore` is the pattern): pattern, path, directory, ignored.
    const GIT: &[(&str, &str, bool, bool)] = &[
        ("*.log", "a.log", false, true),
        ("*.log", "d/a.log", false, true),
        ("*.log\n!keep.log", "keep.log", false, false),
        ("*.log\n!keep.log", "a.log", false, true),
        ("/root.txt", "root.txt", false, true),
        ("/root.txt", "src/root.txt", false, false),
        ("dist/", "dist", true, true),
        ("dist/", "dst/dist", false, false),
        ("dist/", "src/dist", true, true),
        ("b/f", "b/f", false, true),
        ("b/f", "sub/b/f", false, false),
        ("a/**/c", "a/c", true, true),
        ("a/**/c", "a/b/c", true, true),
        ("a/**/c", "a/b/d/c", true, true),
        ("a/**/c", "x/a/c", true, false),
        ("**/deep", "deep", false, true),
        ("**/deep", "a/deep", false, true),
        ("**/deep", "a/b/deep", false, true),
        ("doc/**", "doc/z", false, true),
        ("doc/**", "doc/a/z", false, true),
        ("doc/**", "doc", true, false),
        ("x/*.o", "x/a.o", false, true),
        ("x/*.o", "x/y/a.o", false, false),
        ("[a-c]x", "bx", false, true),
        ("[a-c]x", "dx", false, false),
        ("[!a-c]x", "dx", false, true),
        ("[!a-c]x", "bx", false, false),
        ("[^a-c]x", "dx", false, true),
        ("[^a-c]x", "bx", false, false),
        ("?.md", "a.md", false, true),
        ("?.md", "ab.md", false, false),
        ("x/a*b", "x/acb", false, true),
        ("x/a*b", "x/a/b", false, false),
        ("*", "q", false, true),
        ("**", "q/r", false, true),
        ("abc/**/", "abc/x", true, true),
        ("abc/**/", "abc/y", false, false),
        ("[]]x", "]x", false, true),
        ("[]]x", "ax", false, false),
        ("a**b", "aXb", false, true),
        ("d/a**b", "d/a/x/b", false, false),
        ("d/a**b", "d/aXb", false, true),
        ("[[:upper:]]*", "Abc", false, true),
        ("[[:upper:]]*", "abc", false, false),
        ("[[:digit:]]*.n", "1a.n", false, true),
        ("[[:digit:]]*.n", "a.n", false, false),
        ("/**/x", "x", false, true),
        ("/**/x", "a/x", false, true),
        ("a[[:bogus:]]", "ab", false, false),
        ("a[[:bogus:]]", "a[", false, false),
        ("a[[:alpha:]", "ab", false, false),
        ("A.TXT", "a.txt", false, false),
        ("x/**/y/**/z", "x/y/z", false, true),
        ("x/**/y/**/z", "x/1/y/2/3/z", false, true),
        ("x/**/y/**/z", "x/yz", false, false),
        ("[a\\]]x", "]x", false, true),
        ("[a\\]]x", "ax", false, true),
        // A `[:` with no `:` before the next `]` names no class: its `[`
        // is a member and the class goes on after the `:`.
        ("[[:a]b:]]", "ab:]]", false, true),
        ("[[:a]b:]]", "[b:]]", false, true),
        ("[[:a]b:]]", ":b:]]", false, false),
        ("[[:]x]", "[x]", false, true),
        ("[[:]x]", ":x]", false, false),
        ("f\\*", "f*", false, true),
        ("f\\*", "fo", false, false),
        ("*/", "d1", true, true),
        ("*/", "f1", false, false),
        ("/a/", "a", true, true),
        ("/a/", "b/a", true, false),
        ("foo[", "foo[", false, false),
        ("bar\\", "bar\\", false, false),
        ("sp\\ ", "sp ", false, true),
        ("sp\\ ", "sp", false, false),
        ("trail   ", "trail", false, true),
        ("trail   ", "trail   ", false, false),
        ("\\#hash", "#hash", false, true),
        ("\\!bang", "!bang", false, true),
        ("CRLF.txt\r\n", "CRLF.txt", false, true),
        ("foo/", "foo", false, false),
        ("foo/", "lib/foo", true, true),
    ];

    #[test]
    fn patterns_match_as_git_matches_them() {
        let wrong: Vec<_> = GIT
            .iter()
            .filter(|(pattern, path, dir, want)| ignored(pattern, path, *dir) != *want)
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn comments_blank_lines_and_a_bare_bang_or_slash_are_no_pattern() {
        let read = patterns("# *.rs\n\n   \n!\n/\n#\n");
        assert_eq!(read.count(), 0);
        assert_eq!(read.say("# *.rs", false), None);
    }

    #[test]
    fn the_last_matching_pattern_decides() {
        let read = patterns("*.log\n!keep.log\nkeep.log\n");
        assert_eq!(read.say("keep.log", false), Some(Verdict::Ignored));
        let read = patterns("keep.log\n!*.log\n");
        assert_eq!(read.say("keep.log", false), Some(Verdict::Kept));
        assert_eq!(read.say("main.rs", false), None);
    }

    #[test]
    fn a_byte_order_mark_is_dropped_and_bytes_that_arent_text_never_match() {
        let read = Patterns::parse(b"\xef\xbb\xbf*.log\nbad\xff\n", Case::Exact).unwrap();
        assert!(read.say("a.log", false).is_some());
        assert_eq!(read.say("bad", false), None);
        assert_eq!(read.count(), 2);
    }

    #[test]
    fn a_file_past_a_bound_is_passed_over() {
        let large = "#\n".repeat(IGNORE_FILE_BYTES / 2).into_bytes();
        assert_eq!(large.len(), IGNORE_FILE_BYTES);
        let large = [large, b"#".to_vec()].concat();
        assert_eq!(Patterns::parse(&large, Case::Exact), Err(Skipped::TooLarge));
        assert!(Patterns::parse(&large[..IGNORE_FILE_BYTES], Case::Exact).is_ok());
        let many = "a\n".repeat(IGNORE_FILE_PATTERNS + 1);
        assert_eq!(Patterns::parse(many.as_bytes(), Case::Exact), Err(Skipped::TooManyPatterns));
        let enough = "a\n".repeat(IGNORE_FILE_PATTERNS);
        assert_eq!(Patterns::parse(enough.as_bytes(), Case::Exact).unwrap().count(), IGNORE_FILE_PATTERNS);
        let long = format!("ok\n{}\n", "x".repeat(IGNORE_LINE_BYTES + 1));
        assert_eq!(Patterns::parse(long.as_bytes(), Case::Exact), Err(Skipped::LineTooLong));
        let longest = "x".repeat(IGNORE_LINE_BYTES);
        assert!(Patterns::parse(longest.as_bytes(), Case::Exact).is_ok());
    }

    #[test]
    fn folded_case_matches_without_regard_to_case() {
        assert_eq!(Case::of(PathStyle::Windows), Case::Folded);
        assert_eq!(Case::of(PathStyle::Posix), Case::Exact);
        let read = Patterns::parse(b"*.LOG\nBuild/\n[A-C]x\n[[:upper:]]q\n", Case::Folded).unwrap();
        // The path is folded by the patterns, not by the caller.
        assert_eq!(read.say("Main.Log", false), Some(Verdict::Ignored));
        assert_eq!(read.say("BUILD", true), Some(Verdict::Ignored));
        assert_eq!(read.say("bX", false), Some(Verdict::Ignored));
        assert_eq!(read.say("aq", false), Some(Verdict::Ignored));
        assert_eq!(read.say("main.rs", false), None);
        assert_eq!(Case::Exact.fold("Main"), "Main");
        let exact = Patterns::parse(b"*.LOG\n", Case::Exact).unwrap();
        assert_eq!(exact.say("Main.Log", false), None);
    }

    #[test]
    fn a_pattern_that_would_backtrack_answers_at_once() {
        let pattern = "*a".repeat(200) + "b";
        let read = patterns(&pattern);
        let path = "a".repeat(4000);
        assert_eq!(read.say(&path, false), None);
        let read = patterns(&"**/a".repeat(100));
        assert_eq!(read.say(&"a/".repeat(2000), true), None);
    }

    /// Lines of `*a*a…*ab` as long as a line may be, filling the file up
    /// to its bound, under a first line `*.log`.
    fn hostile() -> Patterns {
        let line = "*a".repeat(IGNORE_LINE_BYTES / 2 - 1) + "b";
        let lines = (IGNORE_FILE_BYTES - 6) / (line.len() + 1);
        let text = format!("*.log\n{}", format!("{line}\n").repeat(lines));
        assert!(text.len() <= IGNORE_FILE_BYTES);
        Patterns::parse(text.as_bytes(), Case::Exact).unwrap()
    }

    #[test]
    fn one_paths_matching_stops_at_its_steps() {
        let read = hostile();
        // A long name keeps every `*` alive for every character: the steps
        // run out before the last line, `*.log`, is tried.
        let long = "a".repeat(200) + ".log";
        let mut steps = Steps::for_one_path();
        assert_eq!(read.verdict(&long, false, &mut steps), Err(OutOfSteps));
        assert_eq!(steps.left, 0);
        // A short one is answered within them, by `*.log`.
        let mut steps = Steps::for_one_path();
        assert_eq!(read.verdict("x.log", false, &mut steps), Ok(Some(Verdict::Ignored)));
        assert!(steps.left > 0);
        // Every rule tried costs a step, even one that can't match.
        let read = patterns("a/\nb/\n");
        let mut steps = Steps { left: 1 };
        assert_eq!(read.verdict("c", false, &mut steps), Err(OutOfSteps));
    }

    #[test]
    fn any_bytes_parse_without_a_panic() {
        for byte in 0..=u8::MAX {
            for text in [
                vec![byte],
                vec![b'[', byte],
                vec![b'\\', byte],
                vec![b'[', b'!', byte, b']'],
                vec![b'[', byte, b'-'],
                vec![b'[', b'a', b'-', byte],
                vec![b'[', b'[', b':', byte],
                vec![b'*', b'*', byte, b'*', b'*'],
            ] {
                let read = Patterns::parse(&text, Case::Folded).unwrap();
                let _ = read.say("a/b", false);
                let _ = read.say("", true);
            }
        }
        for text in ["[", "[!", "[]", "[a-", "[a-\\", "[[:", "[[:alpha", "\\", "!\\", "**/", "/**", "/**/"] {
            let read = patterns(text);
            let _ = read.say("x/y", true);
        }
    }
}
