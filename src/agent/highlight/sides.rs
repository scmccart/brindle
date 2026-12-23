//! A file change's hunks as the two versions they are made of
//! (`agents-code-highlighting`, design decision 10).
//!
//! A hunk is a partial file, and a removed line and an added one are
//! different versions of it. Each hunk is tokenized twice from a fresh state:
//! its old side (context and removed lines, in order) and its new side
//! (context and added lines). A drawn row takes the spans of its own side's
//! line (a context row the new side's), so a removed line never breaks the
//! state of the lines added in its place. This is the reference's approach
//! for a diff block, done per side.
//!
//! Pure: values in, values out (`fcis R1`–`R3`). The text is another
//! process's, so nothing here indexes without a check.

use std::collections::HashMap;

use brindle_ui::{CodeHighlight, CodeSpan};

use super::cache::Side;
use crate::agent::transcript::{DiffLine, Hunk};

/// One hunk's two texts: each line of its side followed by a newline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HunkSides {
    pub old: String,
    pub new: String,
}

impl HunkSides {
    /// The text of `side`.
    pub fn text(&self, side: Side) -> &str {
        match side {
            Side::Old => &self.old,
            Side::New => &self.new,
        }
    }
}

/// Where a drawn row's text is: its hunk, its side and its line (from 0) in
/// that side's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowAt {
    pub hunk: usize,
    pub side: Side,
    pub line: usize,
}

/// A change's sides, and one [`RowAt`] for each of its rows in the order
/// `tool::diff_rows` draws them (hunk by hunk, line by line).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sides {
    pub hunks: Vec<HunkSides>,
    pub rows: Vec<RowAt>,
}

/// The sides of a change's hunks. A line's text keeps its bytes but for a
/// line break inside it, which becomes a space (one byte for one), so the
/// side's lines are the rows and a span's offsets on a side's line are its
/// row's.
pub fn diff_sides(hunks: &[Hunk]) -> Sides {
    let mut out = Sides { hunks: Vec::with_capacity(hunks.len()), rows: Vec::new() };
    for (at, hunk) in hunks.iter().enumerate() {
        let mut sides = HunkSides { old: String::new(), new: String::new() };
        let (mut old_lines, mut new_lines) = (0, 0);
        for line in &hunk.lines {
            let (side, lines) = match line {
                DiffLine::Removed(_) => (Side::Old, &mut old_lines),
                DiffLine::Added(_) | DiffLine::Context(_) => (Side::New, &mut new_lines),
            };
            out.rows.push(RowAt { hunk: at, side, line: *lines });
            *lines += 1;
            let flat = |text: &str| text.chars().map(|ch| if ch == '\n' { ' ' } else { ch }).collect::<String>();
            let text = flat(line.text());
            match line {
                DiffLine::Context(_) => {
                    // A context line is on both sides, and its row reads the new side's.
                    sides.old.push_str(&text);
                    sides.old.push('\n');
                    sides.new.push_str(&text);
                    sides.new.push('\n');
                    old_lines += 1;
                }
                DiffLine::Removed(_) => {
                    sides.old.push_str(&text);
                    sides.old.push('\n');
                }
                DiffLine::Added(_) => {
                    sides.new.push_str(&text);
                    sides.new.push('\n');
                }
            }
        }
        out.hunks.push(sides);
    }
    out
}

/// A side's spans split by line: entry `n` is line `n`'s spans, moved to the
/// line's start. A line is the bytes up to a newline. A span (a block
/// comment) over several lines is cut at each break. `spans` are in order
/// and inside `text`, as the engine gives them; any that are not are
/// dropped.
pub fn split_lines(text: &str, spans: &[CodeSpan]) -> Vec<Vec<CodeSpan>> {
    let mut lines: Vec<Vec<CodeSpan>> = Vec::new();
    let mut starts = vec![0usize];
    starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
    // The last start is after the final newline: no line begins there.
    if starts.last() == Some(&text.len()) {
        starts.pop();
    }
    let mut spans =
        spans.iter().filter(|(range, _)| range.start < range.end && range.end <= text.len() && text.is_char_boundary(range.start) && text.is_char_boundary(range.end)).peekable();
    for (n, start) in starts.iter().enumerate() {
        let end = starts.get(n + 1).map_or(text.len(), |next| next - 1);
        let mut line = Vec::new();
        while let Some((range, role)) = spans.peek() {
            if range.start >= end {
                break;
            }
            let (from, to) = (range.start.max(*start), range.end.min(end));
            if from < to {
                line.push((from - start..to - start, *role));
            }
            if range.end > end {
                // The span goes on into the next line: it is not consumed.
                break;
            }
            spans.next();
        }
        lines.push(line);
    }
    lines
}

/// One optional highlight for each of a change's drawn rows (`sides.rows`'
/// order), over the row's own line: `highlight_of(hunk, side)` is the
/// highlight of that side's whole text, if it has one, and each row takes the
/// spans of its line. A row whose line has no span, or whose side has no
/// highlight, is `None` and drawn plain.
pub fn row_highlights(sides: &Sides, highlight_of: impl Fn(usize, Side) -> Option<CodeHighlight>) -> Vec<Option<CodeHighlight>> {
    // Each side's lines and their spans, made once: a row finds its line by
    // index, not by walking the text (rows times lines is quadratic).
    type Lines<'a> = (Vec<&'a str>, Vec<Vec<CodeSpan>>);
    let mut per_side: HashMap<(usize, Side), Lines> = HashMap::new();
    for (at, hunk) in sides.hunks.iter().enumerate() {
        for side in [Side::Old, Side::New] {
            if let Some(highlight) = highlight_of(at, side) {
                let text = hunk.text(side);
                per_side.insert((at, side), (text.split('\n').collect(), split_lines(text, highlight.spans())));
            }
        }
    }
    sides
        .rows
        .iter()
        .map(|row| {
            let (lines, spans) = per_side.get(&(row.hunk, row.side))?;
            let spans = spans.get(row.line)?;
            if spans.is_empty() {
                return None;
            }
            CodeHighlight::new(lines.get(row.line)?.to_string(), spans.iter().cloned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use brindle_ui::CodeToken;

    use super::*;

    fn hunk(lines: &[&str]) -> Hunk {
        let lines = lines
            .iter()
            .map(|line| match line.split_at(1) {
                ("+", text) => DiffLine::Added(text.into()),
                ("-", text) => DiffLine::Removed(text.into()),
                (_, text) => DiffLine::Context(text.into()),
            })
            .collect();
        Hunk { old_start: 1, new_start: 1, lines }
    }

    #[test]
    fn a_hunk_of_context_is_the_same_on_both_sides() {
        let sides = diff_sides(&[hunk(&[" fn a() {", " }"])]);
        assert_eq!(sides.hunks.len(), 1);
        assert_eq!(sides.hunks[0].old, "fn a() {\n}\n");
        assert_eq!(sides.hunks[0].new, "fn a() {\n}\n");
        assert_eq!(
            sides.rows,
            [RowAt { hunk: 0, side: Side::New, line: 0 }, RowAt { hunk: 0, side: Side::New, line: 1 }]
        );
    }

    #[test]
    fn removed_lines_are_the_old_side_and_added_lines_the_new() {
        let sides = diff_sides(&[hunk(&[" a", "-b", "-c", "+d", " e"])]);
        assert_eq!(sides.hunks[0].old, "a\nb\nc\ne\n");
        assert_eq!(sides.hunks[0].new, "a\nd\ne\n");
        let at = |side, line| RowAt { hunk: 0, side, line };
        assert_eq!(
            sides.rows,
            [at(Side::New, 0), at(Side::Old, 1), at(Side::Old, 2), at(Side::New, 1), at(Side::New, 2)]
        );
        // Each row's line, read back from its side's text, is the row's own text.
        let texts = ["a", "b", "c", "d", "e"];
        for (row, expect) in sides.rows.iter().zip(texts) {
            let text = sides.hunks[row.hunk].text(row.side);
            assert_eq!(text.lines().nth(row.line), Some(expect), "{row:?}");
        }
    }

    #[test]
    fn each_hunk_starts_fresh() {
        let sides = diff_sides(&[hunk(&["-a", "+b"]), hunk(&[" c", "+d"])]);
        assert_eq!(sides.hunks.len(), 2);
        assert_eq!((sides.hunks[0].old.as_str(), sides.hunks[0].new.as_str()), ("a\n", "b\n"));
        assert_eq!((sides.hunks[1].old.as_str(), sides.hunks[1].new.as_str()), ("c\n", "c\nd\n"));
        assert_eq!(sides.rows[2], RowAt { hunk: 1, side: Side::New, line: 0 });
        assert_eq!(sides.rows[3], RowAt { hunk: 1, side: Side::New, line: 1 });
    }

    #[test]
    fn an_empty_change_and_an_empty_hunk_have_no_rows() {
        assert_eq!(diff_sides(&[]), Sides { hunks: vec![], rows: vec![] });
        let sides = diff_sides(&[hunk(&[])]);
        assert_eq!(sides.hunks, [HunkSides { old: String::new(), new: String::new() }]);
        assert!(sides.rows.is_empty());
    }

    #[test]
    fn a_line_break_inside_a_line_keeps_the_rows_apart() {
        let change = Hunk {
            old_start: 1,
            new_start: 1,
            lines: vec![DiffLine::Added("a\nb".into()), DiffLine::Added("c".into())],
        };
        let sides = diff_sides(&[change]);
        assert_eq!(sides.hunks[0].new, "a b\nc\n");
        assert_eq!(sides.rows[1], RowAt { hunk: 0, side: Side::New, line: 1 });
    }

    #[test]
    fn a_lines_spans_land_on_its_row() {
        let sides = diff_sides(&[hunk(&["-let a;", "+let b;", " x"])]);
        let new = &sides.hunks[0].new;
        // `let` in the new side's first line, `x` (the context row) in its second.
        let spans = vec![(0..3, CodeToken::Keyword), (7..8, CodeToken::Constant)];
        let lines = split_lines(new, &spans);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], [(0..3, CodeToken::Keyword)]);
        assert_eq!(lines[1], [(0..1, CodeToken::Constant)]);
        // The added row is new line 0, the context row new line 1.
        assert_eq!(sides.rows[1], RowAt { hunk: 0, side: Side::New, line: 0 });
        assert_eq!(sides.rows[2], RowAt { hunk: 0, side: Side::New, line: 1 });
        let old = split_lines(&sides.hunks[0].old, &[(0..3, CodeToken::Keyword)]);
        assert_eq!(old.len(), 2);
        assert_eq!(old[0], [(0..3, CodeToken::Keyword)]);
    }

    #[test]
    fn a_span_over_several_lines_is_cut_at_each_break() {
        let text = "/* a\nbb\nc */\nd\n";
        let lines = split_lines(text, &[(0..12, CodeToken::Comment), (13..14, CodeToken::Keyword)]);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0], [(0..4, CodeToken::Comment)]);
        assert_eq!(lines[1], [(0..2, CodeToken::Comment)]);
        assert_eq!(lines[2], [(0..4, CodeToken::Comment)]);
        assert_eq!(lines[3], [(0..1, CodeToken::Keyword)]);
    }

    #[test]
    fn split_lines_drops_spans_outside_the_text_and_never_panics() {
        assert!(split_lines("", &[]).is_empty());
        assert_eq!(split_lines("a\n", &[(5..9, CodeToken::Tag), (1..1, CodeToken::Tag)]), vec![Vec::<CodeSpan>::new()]);
        let lines = split_lines("ab\ncd", &[(0..2, CodeToken::Tag), (3..5, CodeToken::String)]);
        assert_eq!(lines, [vec![(0..2, CodeToken::Tag)], vec![(0..2, CodeToken::String)]]);
        // Out of order spans cost lines their spans, not a panic.
        let _ = split_lines("ab\ncd\n", &[(3..5, CodeToken::String), (0..2, CodeToken::Tag)]);
    }

    /// Arbitrary Unicode lines in arbitrary hunks, through the sides, the
    /// engine and the split: every row's spans fit its own text, as
    /// `CodeHighlight::new` checks, and nothing panics.
    #[test]
    fn arbitrary_lines_give_rows_whose_spans_fit_their_text() {
        use super::super::engine::{Grammars, Work, tokenize};
        use super::super::language::Language;
        const PIECES: &[&str] = &["fn ", "let x = ", "\"", "'", "/*", "*/", "//", "\u{e9}", "\u{20ac}", "\u{1f980}", "e\u{301}", "\t", "\0", "\r", "\n", "{", "}", "<b>", "#", " "];
        let grammars = Grammars::new();
        let mut seed = 0x1234_5678_9abc_def1_u64;
        let mut next = move |bound: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as usize) % bound.max(1)
        };
        let languages: Vec<Language> = Language::all().collect();
        for round in 0..60 {
            let language = languages[round % languages.len()];
            let mut hunks = Vec::new();
            let mut row_texts = Vec::new();
            for _ in 0..1 + next(3) {
                let mut lines = Vec::new();
                for _ in 0..next(12) {
                    let text: String = (0..next(8)).map(|_| PIECES[next(PIECES.len())]).collect();
                    row_texts.push(text.clone());
                    lines.push(match next(3) {
                        0 => DiffLine::Added(text),
                        1 => DiffLine::Removed(text),
                        _ => DiffLine::Context(text),
                    });
                }
                hunks.push(Hunk { old_start: 1, new_start: 1, lines });
            }
            let sides = diff_sides(&hunks);
            assert_eq!(sides.rows.len(), row_texts.len());
            let mut per_side = std::collections::HashMap::new();
            for (at, hunk) in sides.hunks.iter().enumerate() {
                for side in [Side::Old, Side::New] {
                    let text = hunk.text(side);
                    let out = tokenize(&grammars, &Work { language, text: text.to_string(), base: 0, lines_before: 0, spans_before: 0, resume: None });
                    let spans: Vec<CodeSpan> = out.spans.iter().chain(&out.tail).cloned().collect();
                    per_side.insert((at, side), split_lines(text, &spans));
                }
            }
            for (row, shown) in sides.rows.iter().zip(&row_texts) {
                let lines = &per_side[&(row.hunk, row.side)];
                let spans = lines.get(row.line).cloned().unwrap_or_default();
                // A row's text is its side's line but for the line breaks inside it, so its spans may
                // reach past it only through those: the checked constructor takes them or refuses them.
                let flat: String = shown.chars().map(|ch| if ch == '\n' { ' ' } else { ch }).collect();
                if let Some(highlight) = brindle_ui::CodeHighlight::new(flat.clone(), spans) {
                    let _ = highlight.slice(0..flat.len() / 2);
                }
            }
        }
    }

    #[test]
    fn each_drawn_row_takes_the_highlight_of_its_own_line() {
        let sides = diff_sides(&[hunk(&["-let a;", "+let b;", " x", "+y"])]);
        // The new side's text is `let b;\nx\ny\n`: `let` and `y` are spans.
        let new = CodeHighlight::new(sides.hunks[0].new.clone(), [(0..3, CodeToken::Keyword), (9..10, CodeToken::Constant)]).unwrap();
        let rows = row_highlights(&sides, |hunk, side| (hunk == 0 && side == Side::New).then(|| new.clone()));
        assert_eq!(rows.len(), 4);
        // The removed row's side has none: plain.
        assert_eq!(rows[0], None);
        assert_eq!(rows[1].as_ref().map(|h| (h.text().as_str(), h.spans())), Some(("let b;", &[(0..3, CodeToken::Keyword)][..])));
        // The context row's line has no span.
        assert_eq!(rows[2], None);
        assert_eq!(rows[3].as_ref().map(|h| (h.text().as_str(), h.spans())), Some(("y", &[(0..1, CodeToken::Constant)][..])));
        assert!(row_highlights(&diff_sides(&[]), |_, _| None).is_empty());
    }

    #[test]
    fn the_engines_spans_split_back_to_each_line() {
        let grammars = super::super::engine::Grammars::new();
        let sides = diff_sides(&[hunk(&["-fn old() {}", "+fn new() {}", " // same"])]);
        let new = &sides.hunks[0].new;
        let out = super::super::engine::tokenize(
            &grammars,
            &super::super::engine::Work {
                language: super::super::language::Language::Rust,
                text: new.clone(),
                base: 0,
                lines_before: 0,
                spans_before: 0,
                resume: None,
            },
        );
        let lines = split_lines(new, &out.spans);
        assert_eq!(lines.len(), 2);
        let row = |at: usize| sides.rows[at];
        assert_eq!(row(1).line, 0);
        let first = &lines[row(1).line];
        assert_eq!(first[0], (0..2, CodeToken::Keyword), "`fn` of the added row");
        assert!(lines[row(2).line].iter().any(|(_, role)| *role == CodeToken::Comment));
    }
}
