//! Lists in the prompt input (OpenSpec change `agents-prompt-list-editing`):
//! what enter, tab and shift-tab do on a Markdown list item, a line at a
//! time. A whole pure module (`fcis R1`–`R3`, `R8`): the text and the
//! selection come in, and one replacement goes out for the prompt input to
//! apply ([`ListEdit`], decision 4); `None` means "not mine", and the key
//! does what it does without a list.
//!
//! A list item is recognised by its line alone ([`parse_item`]): after
//! leading spaces, a bullet (`-`, `*`, `+`) or a number of one to nine
//! digits and `.` or `)`, then a space or the line's end, and a task's box
//! after it. Lines of a fenced code block are never items. There is no
//! Markdown parser: only the cursor's line, and the lines of the list it
//! belongs to for numbering, are read.

use std::ops::Range;

/// The largest number a list item holds: one to nine digits are an item.
const MAX_NUMBER: u32 = 999_999_999;

/// A bullet's character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bullet {
    Dash,
    Star,
    Plus,
}

/// What follows an ordered item's number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delimiter {
    Dot,
    Paren,
}

/// An item's marker: a bullet, or a number with its delimiter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    Bullet(Bullet),
    Ordered { number: u32, delimiter: Delimiter },
}

/// A task item's box, as written: `[ ]` or `[x]` (or `[X]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Open,
    Done,
}

impl Marker {
    /// The marker as written, without the space after it.
    fn text(self) -> String {
        match self {
            Marker::Bullet(Bullet::Dash) => "-".to_string(),
            Marker::Bullet(Bullet::Star) => "*".to_string(),
            Marker::Bullet(Bullet::Plus) => "+".to_string(),
            Marker::Ordered { number, delimiter } => {
                let delimiter = match delimiter {
                    Delimiter::Dot => '.',
                    Delimiter::Paren => ')',
                };
                format!("{number}{delimiter}")
            }
        }
    }
}

/// One line read as a list item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListItem {
    /// Leading spaces.
    pub indent: usize,
    pub marker: Marker,
    /// The byte offset in the line just after the marker.
    pub marker_end: usize,
    /// The task box after the marker, when one was written.
    pub task: Option<Task>,
    /// The byte offset in the line where the item's text starts: after the
    /// marker, its space and a task's box.
    pub content: usize,
}

impl ListItem {
    /// The indentation of an item nested under this one: the column where
    /// its marker's text starts (two for `- `, three for `1. `, four for
    /// `10. `), where CommonMark nests a child.
    fn child_indent(&self) -> usize {
        self.indent + self.marker.text().len() + 1
    }

    /// Whether `line`, which this item was read from, holds no text after
    /// its marker (and box).
    fn is_empty_in(&self, line: &str) -> bool {
        line[self.content..].trim().is_empty()
    }

    /// The start of the item after this one, as written: the indentation,
    /// the same bullet or the next number, and an open box for a task.
    /// `None` past the largest number.
    fn continuation(&self) -> Option<String> {
        let marker = match self.marker {
            Marker::Bullet(_) => self.marker,
            Marker::Ordered { number, delimiter } => Marker::Ordered {
                number: number.checked_add(1).filter(|number| *number <= MAX_NUMBER)?,
                delimiter,
            },
        };
        let mut start = format!("{}{} ", " ".repeat(self.indent), marker.text());
        if self.task.is_some() {
            start.push_str("[ ] ");
        }
        Some(start)
    }
}

/// `line` as a list item, or `None` (decision 3).
pub fn parse_item(line: &str) -> Option<ListItem> {
    let indent = line.bytes().take_while(|b| *b == b' ').count();
    let rest = &line[indent..];
    let (marker, len) = match rest.chars().next()? {
        '-' => (Marker::Bullet(Bullet::Dash), 1),
        '*' => (Marker::Bullet(Bullet::Star), 1),
        '+' => (Marker::Bullet(Bullet::Plus), 1),
        '0'..='9' => {
            let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits > 9 {
                return None;
            }
            let delimiter = match rest[digits..].chars().next()? {
                '.' => Delimiter::Dot,
                ')' => Delimiter::Paren,
                _ => return None,
            };
            (Marker::Ordered { number: rest[..digits].parse().ok()?, delimiter }, digits + 1)
        }
        _ => return None,
    };
    let after = &rest[len..];
    if !after.is_empty() && !after.starts_with(' ') {
        return None;
    }
    let marker_end = indent + len;
    let mut content = marker_end + after.len().min(1);
    let text = &line[content..];
    let task = [("[ ]", Task::Open), ("[x]", Task::Done), ("[X]", Task::Done)]
        .into_iter()
        .find(|(boxed, _)| text.starts_with(boxed))
        .filter(|(boxed, _)| text[boxed.len()..].is_empty() || text[boxed.len()..].starts_with(' '))
        .map(|(boxed, task)| (boxed.len() + text[boxed.len()..].len().min(1), task));
    let task = task.map(|(len, task)| {
        content += len;
        task
    });
    Some(ListItem { indent, marker, marker_end, task, content })
}

/// One replacement of the text, as the prompt input applies it (decision
/// 4): `range` of the text it was asked about becomes `text`, and the
/// cursor goes to byte `cursor` of the result. A replacement of nothing by
/// nothing is a key taken that changes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListEdit {
    pub range: Range<usize>,
    pub text: String,
    pub cursor: usize,
}

/// Enter on a list item (decision 1): a non-empty item continues the list
/// (past the largest number, with a plain line break), an empty one ends it,
/// and the selection is deleted first. `None` on a line that isn't an item,
/// or in a fenced code block: enter sends.
pub fn on_enter(text: &str, selection: Range<usize>) -> Option<ListEdit> {
    let (start, end) = bounds(text, selection);
    let joined = format!("{}{}", &text[..start], &text[end..]);
    let mut lines = split(&joined);
    let (row, col) = position(&joined, start);
    let fenced = fence_flags(&lines);
    if fenced[row] {
        return None;
    }
    let item = parse_item(&lines[row])?;
    let (cursor_row, cursor_col, seeds) = if item.is_empty_in(&lines[row]) {
        // The marker goes, and the list after it is numbered on.
        let others = siblings(&lines, &fenced, row).into_iter().filter(|other| *other != row).collect();
        lines[row].clear();
        (row, 0, others)
    } else if col < item.content {
        // In the indentation or the marker: the item moves down.
        lines.insert(row, String::new());
        (row + 1, col, Vec::new())
    } else {
        // Past the largest number there is no next marker, and the key is
        // still taken: a plain line break, never a send.
        let start = item.continuation();
        let tail = lines[row].split_off(col);
        let width = start.as_ref().map_or(0, String::len);
        let seeds = if start.is_some() { vec![row + 1] } else { Vec::new() };
        lines.insert(row + 1, format!("{}{tail}", start.unwrap_or_default()));
        (row + 1, width, seeds)
    };
    let before = lines[cursor_row].clone();
    renumber(&mut lines, &seeds);
    let cursor_col = follow(&before, cursor_col, &lines[cursor_row]);
    Some(replacement_at(text, &lines.join("\n"), start, offset_of(&lines, cursor_row, cursor_col)))
}

/// Tab on a list item (decision 2): each item the selection touches nests
/// under the item above it at its level, its nested lines ([`subtree`])
/// moving with it. `None` when no line it touches is an item; a replacement
/// of nothing when none can nest.
pub fn on_indent(text: &str, selection: Range<usize>) -> Option<ListEdit> {
    let Touched { mut lines, rows, mut cursor } = touched(text, selection)?;
    let original = lines.clone();
    let fenced = fence_flags(&lines);
    let mut seeds = Vec::new();
    // How far each line moved with the item above it.
    let mut carried = vec![0; lines.len()];
    for row in rows {
        if carried[row] > 0 {
            // Already nested, with the selected item it belongs under.
            continue;
        }
        let Some(item) = parse_item(&lines[row]) else { continue };
        let Some((above, sibling)) = nearest_above(&lines, &fenced, row, |p| p.indent <= item.indent) else {
            continue;
        };
        if sibling.indent != item.indent {
            // The first item of its list has no item at its level above it.
            continue;
        }
        seeds.extend(siblings(&lines, &fenced, row));
        seeds.push(above);
        let moved = sibling.child_indent() - item.indent;
        lines[row] = format!("{}{}", " ".repeat(sibling.child_indent()), &lines[row][item.indent..]);
        for nested in subtree(&lines, &fenced, row, item.indent) {
            lines[nested].insert_str(0, &" ".repeat(moved));
            carried[nested] = moved;
        }
        // A list begun by this item is a new list, numbered from 1.
        if siblings(&lines, &fenced, row).first() == Some(&row) {
            set_number(&mut lines[row], Some(1));
        }
        seeds.push(row);
    }
    // A plain line that moved under an item takes the cursor with it.
    if carried[cursor.0] > 0 && parse_item(&original[cursor.0]).is_none() {
        cursor.1 += carried[cursor.0];
    }
    finish(text, original, lines, &seeds, cursor)
}

/// The rows nested under the item at `row`, whose indentation is `indent`:
/// the lines that follow it indented deeper, up to the next line at its
/// depth or shallower (a blank line or a fence ends them too).
fn subtree(lines: &[String], fenced: &[bool], row: usize, indent: usize) -> Range<usize> {
    let nested = (row + 1..lines.len()).take_while(|below| {
        let line = &lines[*below];
        !fenced[*below] && !line.trim().is_empty() && line.bytes().take_while(|b| *b == b' ').count() > indent
    });
    row + 1..row + 1 + nested.count()
}

/// Shift-tab on a list item (decision 2): each nested item the selection
/// touches takes its parent's indentation and kind of marker. `None` when
/// no line it touches is an item; a replacement of nothing when none is
/// nested.
pub fn on_outdent(text: &str, selection: Range<usize>) -> Option<ListEdit> {
    let Touched { mut lines, rows, cursor } = touched(text, selection)?;
    let original = lines.clone();
    let fenced = fence_flags(&lines);
    let mut seeds = Vec::new();
    for row in rows {
        let Some(item) = parse_item(&lines[row]) else { continue };
        let Some((_, parent)) = nearest_above(&lines, &fenced, row, |p| p.indent < item.indent) else { continue };
        let old_siblings = siblings(&lines, &fenced, row);
        seeds.extend(old_siblings.iter().copied());
        let marker = match parent.marker {
            Marker::Bullet(_) => parent.marker,
            Marker::Ordered { number, delimiter } => {
                Marker::Ordered { number: number.saturating_add(1).min(MAX_NUMBER), delimiter }
            }
        };
        lines[row] = format!("{}{}{}", " ".repeat(parent.indent), marker.text(), &lines[row][item.marker_end..]);
        // The items that followed it in its list are now a list nested
        // under it, which starts at 1.
        if let Some(next) = old_siblings.into_iter().find(|next| *next > row)
            && siblings(&lines, &fenced, next).first() == Some(&next)
        {
            set_number(&mut lines[next], Some(1));
        }
        seeds.push(row);
    }
    if seeds.is_empty() {
        // No selected item was nested: shift-tab moves focus.
        return None;
    }
    finish(text, original, lines, &seeds, cursor)
}

/// The lines a tab or shift-tab touches with the cursor's place: the lines
/// of the selection that are list items, and where the selection ends.
/// `None` when none is.
fn touched(text: &str, selection: Range<usize>) -> Option<Touched> {
    let (start, end) = bounds(text, selection);
    let lines = split(text);
    let fenced = fence_flags(&lines);
    let (first, _) = position(text, start);
    let (mut last, last_col) = position(text, end);
    // A selection that ends at the start of a line leaves that line out.
    if end > start && last_col == 0 && last > first {
        last -= 1;
    }
    let rows: Vec<usize> = (first..=last).filter(|row| !fenced[*row] && parse_item(&lines[*row]).is_some()).collect();
    if rows.is_empty() {
        return None;
    }
    Some(Touched { lines, rows, cursor: position(text, end) })
}

/// The lines of a text, which of them a tab or shift-tab touches, and the
/// cursor's row and column.
struct Touched {
    lines: Vec<String>,
    rows: Vec<usize>,
    cursor: (usize, usize),
}

/// The edit of a tab or shift-tab that changed `original` into `lines`, the
/// lists of `seeds` numbered anew.
fn finish(text: &str, original: Vec<String>, mut lines: Vec<String>, seeds: &[usize], cursor: (usize, usize)) -> Option<ListEdit> {
    renumber(&mut lines, seeds);
    let (row, col) = cursor;
    let col = follow(&original[row], col, &lines[row]);
    Some(replacement(text, &lines.join("\n"), offset_of(&lines, row, col)))
}

/// The nearest item above `row` that `wanted` accepts, with its row, going
/// up through deeper items and plain lines and stopping at a blank line.
fn nearest_above(
    lines: &[String],
    fenced: &[bool],
    row: usize,
    wanted: impl Fn(&ListItem) -> bool,
) -> Option<(usize, ListItem)> {
    for above in (0..row).rev() {
        if fenced[above] {
            continue;
        }
        if lines[above].trim().is_empty() {
            return None;
        }
        if let Some(item) = parse_item(&lines[above]).filter(|item| wanted(item)) {
            return Some((above, item));
        }
    }
    None
}

/// What a line is to the ordered list at `indent` with `delimiter`
/// (decision 5).
enum Walk {
    /// Part of it, between two items or beside them.
    Pass,
    /// An item of the list itself.
    Item,
    /// Where the list ends.
    End,
}

fn walk(line: &str, in_fence: bool, indent: usize, delimiter: Delimiter) -> Walk {
    if in_fence {
        return Walk::Pass;
    }
    if line.trim().is_empty() {
        return Walk::End;
    }
    match parse_item(line) {
        Some(item) if item.indent > indent => Walk::Pass,
        Some(item) if item.indent == indent => match item.marker {
            Marker::Ordered { delimiter: other, .. } if other == delimiter => Walk::Item,
            Marker::Ordered { .. } | Marker::Bullet(_) => Walk::End,
        },
        Some(_) => Walk::End,
        None if line.bytes().take_while(|b| *b == b' ').count() < indent => Walk::End,
        None => Walk::Pass,
    }
}

/// The rows of the items of the ordered list that `row` belongs to, in
/// order, `row` among them: the items at its indentation with its delimiter,
/// with deeper items and plain lines between them, ended by a blank line, a
/// less indented line or another kind of marker. Empty when `row` isn't an
/// ordered item.
fn siblings(lines: &[String], fenced: &[bool], row: usize) -> Vec<usize> {
    let Some(ListItem { indent, marker: Marker::Ordered { delimiter, .. }, .. }) = parse_item(&lines[row]) else {
        return Vec::new();
    };
    let mut found = vec![row];
    for above in (0..row).rev() {
        match walk(&lines[above], fenced[above], indent, delimiter) {
            Walk::Pass => {}
            Walk::Item => found.insert(0, above),
            Walk::End => break,
        }
    }
    for below in row + 1..lines.len() {
        match walk(&lines[below], fenced[below], indent, delimiter) {
            Walk::Pass => {}
            Walk::Item => found.push(below),
            Walk::End => break,
        }
    }
    found
}

/// Numbers each ordered list that a row of `seeds` belongs to from its
/// first item's number, up by one per item (decision 5).
pub fn renumber(lines: &mut [String], seeds: &[usize]) {
    let fenced = fence_flags(lines);
    let mut done = vec![false; lines.len()];
    for &seed in seeds {
        if seed >= lines.len() || done[seed] || fenced[seed] {
            continue;
        }
        let rows = siblings(lines, &fenced, seed);
        for row in &rows {
            done[*row] = true;
        }
        let Some(Marker::Ordered { number: first, .. }) =
            rows.first().and_then(|row| parse_item(&lines[*row])).map(|item| item.marker)
        else {
            continue;
        };
        for (ix, row) in rows.iter().enumerate() {
            set_number(&mut lines[*row], first.checked_add(ix as u32));
        }
    }
}

/// `line`'s number made `number`, when it is an ordered item and the number
/// is one an item can hold.
fn set_number(line: &mut String, number: Option<u32>) {
    let Some(number) = number.filter(|number| *number <= MAX_NUMBER) else { return };
    let Some(item) = parse_item(line) else { return };
    let Marker::Ordered { number: old, delimiter } = item.marker else { return };
    if old != number {
        let marker = Marker::Ordered { number, delimiter };
        *line = format!("{}{}{}", " ".repeat(item.indent), marker.text(), &line[item.marker_end..]);
    }
}

/// Which lines of `lines` are in a fenced code block, its fences included:
/// three or more backticks or tildes after up to three spaces, closed by at
/// least as many of the same.
fn fence_flags(lines: &[String]) -> Vec<bool> {
    let mut open: Option<(char, usize)> = None;
    lines
        .iter()
        .map(|line| {
            let stripped = line.trim_start_matches(' ');
            let fence = if line.len() - stripped.len() <= 3 { fence_run(stripped) } else { None };
            match (open, fence) {
                (None, Some((mark, count, info))) => {
                    // A backtick fence's info string holds no backtick.
                    let fenced = mark != '`' || !info.contains('`');
                    if fenced {
                        open = Some((mark, count));
                    }
                    fenced
                }
                (Some((mark, count)), Some((other, run, rest))) if other == mark && run >= count && rest.trim().is_empty() => {
                    open = None;
                    true
                }
                (Some(_), _) => true,
                (None, None) => false,
            }
        })
        .collect()
}

/// A line's leading run of at least three backticks or tildes: the
/// character, the run's length and what follows it.
fn fence_run(line: &str) -> Option<(char, usize, &str)> {
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let count = line.chars().take_while(|c| *c == mark).count();
    (count >= 3).then(|| (mark, count, &line[count..]))
}

/// Where the cursor on `col` of an item line that became `new` goes: after
/// the same part of its text, whatever the marker's width became.
fn follow(old: &str, col: usize, new: &str) -> usize {
    let col = match (parse_item(old), parse_item(new)) {
        (Some(was), Some(now)) if col >= was.content => now.content + (col - was.content),
        (Some(_), Some(now)) => col.min(now.content),
        (Some(_), None) | (None, Some(_)) | (None, None) => col,
    };
    col.min(new.len())
}

/// The selection's bounds, inside the text and on character boundaries.
fn bounds(text: &str, selection: Range<usize>) -> (usize, usize) {
    let floor = |offset: usize| {
        let mut offset = offset.min(text.len());
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    };
    let start = floor(selection.start);
    (start, floor(selection.end).max(start))
}

fn split(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_string).collect()
}

/// The row and the byte column of `offset` in `text`.
fn position(text: &str, offset: usize) -> (usize, usize) {
    let before = &text[..offset];
    (before.matches('\n').count(), offset - before.rfind('\n').map_or(0, |ix| ix + 1))
}

/// The byte offset of `col` on `row` of `lines`.
fn offset_of(lines: &[String], row: usize, col: usize) -> usize {
    lines[..row].iter().map(|line| line.len() + 1).sum::<usize>() + col
}

/// The one replacement that turns `old` into `new`: what lies between their
/// common start and common end.
fn replacement(old: &str, new: &str, cursor: usize) -> ListEdit {
    replacement_from(old, new, old.len(), cursor)
}

/// [`replacement`], starting at `at`, where the key was pressed, when that
/// says the same as shortly: a new item above one that starts alike could
/// as well start inside that one, whose text the edit would then touch.
fn replacement_at(old: &str, new: &str, at: usize, cursor: usize) -> ListEdit {
    let (near, shortest) = (replacement_from(old, new, at, cursor), replacement(old, new, cursor));
    if near.range.len() <= shortest.range.len() { near } else { shortest }
}

/// The replacement whose start is at most `limit`, a character boundary.
fn replacement_from(old: &str, new: &str, limit: usize, cursor: usize) -> ListEdit {
    let mut start = old.bytes().zip(new.bytes()).take(limit).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let room = old.len().min(new.len()) - start;
    let mut end = old.bytes().rev().zip(new.bytes().rev()).take(room).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - end) || !new.is_char_boundary(new.len() - end) {
        end -= 1;
    }
    ListEdit { range: start..old.len() - end, text: new[start..new.len() - end].to_string(), cursor }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` with its selection marked by `|` (one mark: a cursor; two: a
    /// selection), as the text and the selection.
    fn marked(text: &str) -> (String, Range<usize>) {
        let marks: Vec<usize> = text.match_indices('|').map(|(ix, _)| ix).collect();
        let plain = text.replace('|', "");
        match marks[..] {
            [at] => (plain, at..at),
            [from, to] => (plain, from..to - 1),
            _ => panic!("one or two marks in {text:?}"),
        }
    }

    /// What `f` does to `text`: the text it leaves with `|` at the cursor,
    /// after checking the edit is one replacement of the text asked about.
    fn run(f: fn(&str, Range<usize>) -> Option<ListEdit>, text: &str) -> Option<String> {
        let (plain, selection) = marked(text);
        let edit = f(&plain, selection)?;
        assert!(edit.range.end <= plain.len(), "{edit:?}");
        let mut done = format!("{}{}{}", &plain[..edit.range.start], edit.text, &plain[edit.range.end..]);
        done.insert(edit.cursor, '|');
        Some(done)
    }

    fn enter(text: &str) -> Option<String> {
        run(on_enter, text)
    }
    fn indent(text: &str) -> Option<String> {
        run(on_indent, text)
    }
    fn outdent(text: &str) -> Option<String> {
        run(on_outdent, text)
    }

    /// Among edits that say the same, a new item goes in at the cursor, not
    /// inside the next item that starts alike; a list numbered on past the
    /// cursor is still the shortest edit.
    #[test]
    fn a_new_item_goes_in_at_the_cursor() {
        let at = |text: &str| {
            let (plain, selection) = marked(text);
            let edit = on_enter(&plain, selection).expect("an item");
            (edit.range, edit.text)
        };
        assert_eq!(at("- x|\n- one"), (3..3, "\n- ".into()));
        assert_eq!(at("- é|\n- one"), (4..4, "\n- ".into()));
        assert_eq!(at("- a|b\n- one"), (3..3, "\n- ".into()));
        assert_eq!(at("1. a|\n2. b"), (8..8, "\n3. ".into()), "the next item changes");
    }

    #[test]
    fn every_marker_is_an_item() {
        let item = |line: &str| parse_item(line).unwrap_or_else(|| panic!("{line:?}"));
        assert_eq!(item("- a").marker, Marker::Bullet(Bullet::Dash));
        assert_eq!(item("* a").marker, Marker::Bullet(Bullet::Star));
        assert_eq!(item("+ a").marker, Marker::Bullet(Bullet::Plus));
        assert_eq!(item("1. a").marker, Marker::Ordered { number: 1, delimiter: Delimiter::Dot });
        assert_eq!(item("12) a").marker, Marker::Ordered { number: 12, delimiter: Delimiter::Paren });
        assert_eq!(item("123456789. a").marker, Marker::Ordered { number: 123_456_789, delimiter: Delimiter::Dot });
        let nested = item("   - a");
        assert_eq!((nested.indent, nested.marker_end, nested.content), (3, 4, 5));
        assert_eq!(item("1. a").content, 3);
        assert_eq!(item("10. a").child_indent(), 4);
        assert_eq!(item("- a").child_indent(), 2);
        assert_eq!(item("1. a").child_indent(), 3);
    }

    #[test]
    fn a_task_box_follows_the_marker() {
        let task = |line: &str| parse_item(line).unwrap().task;
        assert_eq!(task("- [ ] a"), Some(Task::Open));
        assert_eq!(task("- [x] a"), Some(Task::Done));
        assert_eq!(task("- [X] a"), Some(Task::Done));
        assert_eq!(task("- [ ]"), Some(Task::Open));
        assert_eq!(task("1. [x] a"), Some(Task::Done));
        assert_eq!(task("- [y] a"), None);
        assert_eq!(task("- [x]a"), None);
        assert_eq!(task("- a [ ]"), None);
        assert_eq!(parse_item("- [x] a").unwrap().content, 6);
        assert_eq!(parse_item("- [x]").unwrap().content, 5);
    }

    #[test]
    fn an_empty_item_is_an_item() {
        let item = parse_item("- ").unwrap();
        assert_eq!((item.content, item.is_empty_in("- ")), (2, true));
        assert!(parse_item("-").unwrap().is_empty_in("-"));
        assert!(parse_item("1.").unwrap().is_empty_in("1."));
        assert!(parse_item("- [ ] ").unwrap().is_empty_in("- [ ] "));
        assert!(!parse_item("- a").unwrap().is_empty_in("- a"));
    }

    #[test]
    fn other_lines_are_no_items() {
        for line in [
            "",
            "a",
            "-a",
            "-x",
            "**bold**",
            "1.a",
            "1 a",
            "1000000000. a",
            "\t- a",
            " \t- a",
            ". a",
            "a. b",
            "# 1. a",
            "> - a",
        ] {
            assert_eq!(parse_item(line), None, "{line:?}");
        }
    }

    #[test]
    fn enter_continues_every_kind_of_marker() {
        assert_eq!(enter("- milk|").as_deref(), Some("- milk\n- |"));
        assert_eq!(enter("* milk|").as_deref(), Some("* milk\n* |"));
        assert_eq!(enter("+ milk|").as_deref(), Some("+ milk\n+ |"));
        assert_eq!(enter("1. build|").as_deref(), Some("1. build\n2. |"));
        assert_eq!(enter("1) build|").as_deref(), Some("1) build\n2) |"));
        assert_eq!(enter("9. a|").as_deref(), Some("9. a\n10. |"));
        assert_eq!(enter("3. a|").as_deref(), Some("3. a\n4. |"));
        assert_eq!(enter("- [ ] build|").as_deref(), Some("- [ ] build\n- [ ] |"));
        assert_eq!(enter("Steps:\n  - a|").as_deref(), Some("Steps:\n  - a\n  - |"));
    }

    #[test]
    fn a_done_task_continues_open() {
        assert_eq!(enter("- [x] build|").as_deref(), Some("- [x] build\n- [ ] |"));
        assert_eq!(enter("- [X] build|").as_deref(), Some("- [X] build\n- [ ] |"));
        assert_eq!(enter("1. [x] build|").as_deref(), Some("1. [x] build\n2. [ ] |"));
    }

    #[test]
    fn enter_splits_an_item_at_the_cursor() {
        assert_eq!(enter("- milk |eggs").as_deref(), Some("- milk \n- |eggs"));
        assert_eq!(enter("1. milk |eggs").as_deref(), Some("1. milk \n2. |eggs"));
        assert_eq!(enter("- [x] a |b").as_deref(), Some("- [x] a \n- [ ] |b"));
        // Right after the marker's space, an empty head and the whole text moved.
        assert_eq!(enter("- |milk").as_deref(), Some("- \n- |milk"));
    }

    #[test]
    fn enter_ends_an_empty_item() {
        assert_eq!(enter("- milk\n- |").as_deref(), Some("- milk\n|"));
        assert_eq!(enter("- milk\n-|").as_deref(), Some("- milk\n|"));
        assert_eq!(enter("1. a\n2. |").as_deref(), Some("1. a\n|"));
        assert_eq!(enter("- [ ] |").as_deref(), Some("|"));
        assert_eq!(enter("- a\n  - |").as_deref(), Some("- a\n|"));
        assert_eq!(enter("- a\n    - |").as_deref(), Some("- a\n|"));
        // Trailing spaces are no text, and the cursor may be anywhere on it.
        assert_eq!(enter("- a\n-   |").as_deref(), Some("- a\n|"));
        assert_eq!(enter("- a\n|- ").as_deref(), Some("- a\n|"));
        assert_eq!(enter("- a\n- |\n- b").as_deref(), Some("- a\n|\n- b"));
    }

    #[test]
    fn enter_leaves_a_line_that_is_no_item() {
        assert_eq!(enter("fix the build|"), None);
        assert_eq!(enter("- milk\n|"), None);
        assert_eq!(enter("|"), None);
        assert_eq!(enter("- a\n\nb|"), None);
    }

    #[test]
    fn enter_in_a_fenced_block_sends() {
        assert_eq!(enter("```\n- not a list|"), None);
        assert_eq!(enter("~~~sh\n1. no|"), None);
        assert_eq!(enter("```\ncode\n```\n- a|").as_deref(), Some("```\ncode\n```\n- a\n- |"));
        // A longer closing fence, and a shorter one that doesn't close.
        assert_eq!(enter("````\n```\n- a|"), None);
        assert_eq!(enter("```\ncode\n````\n- a|").as_deref(), Some("```\ncode\n````\n- a\n- |"));
        // An info string with a backtick opens no fence.
        assert_eq!(enter("``` a`b\n- a|").as_deref(), Some("``` a`b\n- a\n- |"));
    }

    #[test]
    fn enter_deletes_the_selection_first() {
        assert_eq!(enter("- a |bc| d").as_deref(), Some("- a \n- | d"));
        assert_eq!(enter("- one\n- t|wo\n- th|ree").as_deref(), Some("- one\n- t\n- |ree"));
        // The selection's end leaves the line an item or not as the rest says.
        assert_eq!(enter("a|b\n- c|").as_deref(), None);
        assert_eq!(enter("- a|b\n- c|d").as_deref(), Some("- a\n- |d"));
        // Deleting everything after the marker leaves an empty item, which ends the list.
        assert_eq!(enter("- |a\n- b|").as_deref(), Some("|"));
    }

    #[test]
    fn enter_past_the_largest_number_is_a_plain_line_break() {
        // The key is taken: no `None`, which would send.
        assert_eq!(enter("999999999. a|").as_deref(), Some("999999999. a\n|"));
        assert_eq!(enter("999999999. a|b").as_deref(), Some("999999999. a\n|b"));
        assert_eq!(enter("  999999999) a|\n  1) b").as_deref(), Some("  999999999) a\n|\n  1) b"));
        // One short of it still continues.
        assert_eq!(enter("999999998. a|").as_deref(), Some("999999998. a\n999999999. |"));
    }

    #[test]
    fn enter_moves_an_item_down_from_its_marker() {
        assert_eq!(enter("|- a").as_deref(), Some("\n|- a"));
        assert_eq!(enter("-| a").as_deref(), Some("\n-| a"));
        assert_eq!(enter("x\n  |- a").as_deref(), Some("x\n\n  |- a"));
    }

    #[test]
    fn enter_counts_bytes_around_a_multi_byte_character() {
        let edit = on_enter("- café é", 10..10).unwrap();
        assert_eq!(edit.range, 10..10);
        assert_eq!(edit.text, "\n- ");
        assert_eq!(edit.cursor, 13);
        let edit = on_enter("- café é", 8..8).unwrap();
        assert_eq!((edit.range, edit.cursor), (8..8, 11));
        assert_eq!(enter("- é|é").as_deref(), Some("- é\n- |é"));
        assert_eq!(enter("1. 日本|語").as_deref(), Some("1. 日本\n2. |語"));
        assert_eq!(enter("- é\n- |").as_deref(), Some("- é\n|"));
        // The selection's ends fall back to a boundary.
        assert_eq!(on_enter("- é", 3..3).map(|edit| edit.range), Some(2..2));
    }

    #[test]
    fn enter_renumbers_the_items_after_it() {
        assert_eq!(enter("1. a|\n2. b").as_deref(), Some("1. a\n2. |\n3. b"));
        assert_eq!(enter("1. a\n2. b|\n3. c\n4. d").as_deref(), Some("1. a\n2. b\n3. |\n4. c\n5. d"));
        assert_eq!(enter("1. a|\n3. b").as_deref(), Some("1. a\n2. |\n3. b"));
        assert_eq!(enter("1. a|\n1. b").as_deref(), Some("1. a\n2. |\n3. b"));
        assert_eq!(enter("3. a|\n4. b").as_deref(), Some("3. a\n4. |\n5. b"));
        assert_eq!(enter("1. a\n2. b|\n3. c").as_deref(), Some("1. a\n2. b\n3. |\n4. c"));
        // The cursor follows its marker to ten.
        assert_eq!(
            enter("1. a\n2. b\n3. c\n4. d\n5. e\n6. f\n7. g\n8. h\n9. i|\n10. j").as_deref(),
            Some("1. a\n2. b\n3. c\n4. d\n5. e\n6. f\n7. g\n8. h\n9. i\n10. |\n11. j")
        );
        assert_eq!(
            enter("1. a\n2. b\n3. c\n4. d\n5. e\n6. f\n7. g\n8. h\n9. i\n10. j|").as_deref(),
            Some("1. a\n2. b\n3. c\n4. d\n5. e\n6. f\n7. g\n8. h\n9. i\n10. j\n11. |")
        );
    }

    #[test]
    fn a_list_is_numbered_around_its_children_and_lazy_lines() {
        let nested = "1. a\n   - x\n   - y\nlazy\n2. b|\n3. c";
        assert_eq!(enter(nested).as_deref(), Some("1. a\n   - x\n   - y\nlazy\n2. b\n3. |\n4. c"));
        // A nested list keeps its own count.
        assert_eq!(enter("1. a\n   1. x|\n   2. y\n2. b").as_deref(), Some("1. a\n   1. x\n   2. |\n   3. y\n2. b"));
        assert_eq!(enter("1. a|\n   1. x\n   2. y\n2. b").as_deref(), Some("1. a\n2. |\n   1. x\n   2. y\n3. b"));
    }

    #[test]
    fn a_blank_line_a_shallower_line_or_another_marker_ends_a_list() {
        assert_eq!(enter("1. a|\n\n5. b").as_deref(), Some("1. a\n2. |\n\n5. b"));
        assert_eq!(enter("1. a|\n- b\n5. c").as_deref(), Some("1. a\n2. |\n- b\n5. c"));
        assert_eq!(enter("1) a|\n7. b").as_deref(), Some("1) a\n2) |\n7. b"));
        assert_eq!(enter("1. a\n   1. x|\n2. b").as_deref(), Some("1. a\n   1. x\n   2. |\n2. b"));
        assert_eq!(enter("1. a|\n\n2. b").as_deref(), Some("1. a\n2. |\n\n2. b"));
    }

    #[test]
    fn a_fenced_block_inside_a_list_is_passed_over() {
        let text = "1. a|\n```\n- x\n2. y\n```\n9. b";
        assert_eq!(enter(text).as_deref(), Some("1. a\n2. |\n```\n- x\n2. y\n```\n3. b"));
    }

    #[test]
    fn ending_an_item_numbers_the_list_after_it_on() {
        assert_eq!(enter("1. a\n2. |\n3. c").as_deref(), Some("1. a\n|\n3. c"));
        assert_eq!(enter("1. a\n2. b\n   1. |\n3. c").as_deref(), Some("1. a\n2. b\n|\n3. c"));
    }

    #[test]
    fn tab_nests_an_item_under_the_one_above() {
        assert_eq!(indent("- a\n- b|").as_deref(), Some("- a\n  - b|"));
        assert_eq!(indent("- a\n- |b").as_deref(), Some("- a\n  - |b"));
        assert_eq!(indent("* a\n* b|").as_deref(), Some("* a\n  * b|"));
        assert_eq!(indent("- [ ] a\n- [x] b|").as_deref(), Some("- [ ] a\n  - [x] b|"));
        assert_eq!(indent("- a\n  - b\n  - c|").as_deref(), Some("- a\n  - b\n    - c|"));
        // Under the item above at its level, past that item's children.
        assert_eq!(indent("- a\n  - x\n- b|").as_deref(), Some("- a\n  - x\n  - b|"));
        // Under an ordered item, at the column its text starts.
        assert_eq!(indent("1. a\n- b|").as_deref(), Some("1. a\n   - b|"));
        assert_eq!(indent("10. a\n- b|").as_deref(), Some("10. a\n    - b|"));
        assert_eq!(indent("- a\n1. b|").as_deref(), Some("- a\n  1. b|"));
        // Lazy lines between.
        assert_eq!(indent("- a\nmore\n- b|").as_deref(), Some("- a\nmore\n  - b|"));
    }

    #[test]
    fn tab_on_a_firsts_item_changes_nothing() {
        let (text, selection) = marked("- a|");
        let edit = on_indent(&text, selection).unwrap();
        assert_eq!((edit.range, edit.text.as_str()), (text.len()..text.len(), ""));
        assert_eq!(indent("- a\n  - b|").as_deref(), Some("- a\n  - b|"));
        assert_eq!(indent("- a\n\n- b|").as_deref(), Some("- a\n\n- b|"));
        assert_eq!(indent("x\n- a|").as_deref(), Some("x\n- a|"));
    }

    #[test]
    fn tab_on_a_line_that_is_no_item_is_not_taken() {
        assert_eq!(indent("fix the build|"), None);
        assert_eq!(indent("- a\n|"), None);
        assert_eq!(indent("```\n- a\n- b|"), None);
    }

    #[test]
    fn tab_nests_an_ordered_item_in_a_list_of_its_own() {
        assert_eq!(indent("1. a\n2. b|\n3. c").as_deref(), Some("1. a\n   1. b|\n2. c"));
        assert_eq!(indent("1. a\n2. |b").as_deref(), Some("1. a\n   1. |b"));
        assert_eq!(indent("10. a\n11. b|").as_deref(), Some("10. a\n    1. b|"));
        // It joins the nested list the item above has.
        assert_eq!(indent("1. a\n   1. x\n2. b|").as_deref(), Some("1. a\n   1. x\n   2. b|"));
        assert_eq!(indent("1. a\n   1. x\n   2. y\n2. b|\n3. c").as_deref(), Some("1. a\n   1. x\n   2. y\n   3. b|\n2. c"));
        // The same delimiter or not.
        assert_eq!(indent("1) a\n2) b|").as_deref(), Some("1) a\n   1) b|"));
        assert_eq!(indent("1. a\n   1) x\n2. b|").as_deref(), Some("1. a\n   1) x\n   1. b|"));
    }

    #[test]
    fn tab_nests_every_item_the_selection_touches() {
        assert_eq!(indent("- a\n- |b\n- c|").as_deref(), Some("- a\n  - b\n  - c|"));
        // A selection that ends at a line's start leaves that line out.
        assert_eq!(indent("- a\n- |b\n- c\n|- d").as_deref(), Some("- a\n  - b\n  - c\n|- d"));
        // The first of the selected items has nothing to nest under.
        assert_eq!(indent("|- a\n- b|").as_deref(), Some("- a\n  - b|"));
        // Other lines in the selection stay as they are.
        assert_eq!(indent("- a\n|- b\ntext\n- c|").as_deref(), Some("- a\n  - b\ntext\n  - c|"));
        assert_eq!(indent("1. a\n2. |b\n3. c\n4. d|").as_deref(), Some("1. a\n   1. b\n   2. c\n   3. d|"));
    }

    #[test]
    fn tab_moves_the_items_nested_lines_with_it() {
        assert_eq!(indent("- a\n- b|\n  - c\n    - d\n- e").as_deref(), Some("- a\n  - b|\n    - c\n      - d\n- e"));
        // Numbered: the children keep their own list, starting at 1.
        assert_eq!(indent("1. a\n2. b|\n   1. x\n3. c").as_deref(), Some("1. a\n   1. b|\n      1. x\n2. c"));
        assert_eq!(
            indent("1. a\n   1. x\n2. b|\n   1. y\n   2. z").as_deref(),
            Some("1. a\n   1. x\n   2. b|\n      1. y\n      2. z")
        );
        // Lazy lines go along; a blank line or a fence ends what goes.
        assert_eq!(indent("- a\n- b|\n  more\n- c").as_deref(), Some("- a\n  - b|\n    more\n- c"));
        assert_eq!(indent("- a\n- b|\n  - c\n\n  - d").as_deref(), Some("- a\n  - b|\n    - c\n\n  - d"));
        assert_eq!(
            indent("- a\n- b|\n  - c\n  ```\n  - d\n  ```").as_deref(),
            Some("- a\n  - b|\n    - c\n  ```\n  - d\n  ```")
        );
        // Lines at the item's depth or shallower stay.
        assert_eq!(indent("- a\n- b|\n- c\n  - d").as_deref(), Some("- a\n  - b|\n- c\n  - d"));
        // A first item can't nest, and its children stay as they are.
        assert_eq!(indent("- a|\n  - b").as_deref(), Some("- a|\n  - b"));
    }

    #[test]
    fn tab_on_a_selected_item_and_its_children_nests_them_once() {
        assert_eq!(indent("- a\n|- b\n  - c\n  - d|").as_deref(), Some("- a\n  - b\n    - c\n    - d|"));
        assert_eq!(indent("1. a\n|2. b\n   1. x\n   2. y|\n3. c").as_deref(), Some("1. a\n   1. b\n      1. x\n      2. y|\n2. c"));
        // The cursor on a plain line that moved goes with it.
        assert_eq!(indent("- a\n|- b\n  more|").as_deref(), Some("- a\n  - b\n    more|"));
    }

    #[test]
    fn shift_tab_leaves_the_items_nested_lines_where_they_are() {
        assert_eq!(outdent("- a\n  - b|\n    - c").as_deref(), Some("- a\n- b|\n    - c"));
    }

    #[test]
    fn shift_tab_outdents_to_the_parent() {
        assert_eq!(outdent("- a\n  - b|").as_deref(), Some("- a\n- b|"));
        assert_eq!(outdent("- a\n  - |b").as_deref(), Some("- a\n- |b"));
        assert_eq!(outdent("- a\n  - b\n    - c|").as_deref(), Some("- a\n  - b\n  - c|"));
        assert_eq!(outdent("  - a\n    - b|").as_deref(), Some("  - a\n  - b|"));
        assert_eq!(outdent("- a\n  - [x] b|").as_deref(), Some("- a\n- [x] b|"));
        assert_eq!(outdent("- a\n  - [X] b|").as_deref(), Some("- a\n- [X] b|"));
        // An item between the parent and its sibling stays in place.
        assert_eq!(outdent("- a\n  - b|\n  - c").as_deref(), Some("- a\n- b|\n  - c"));
    }

    #[test]
    fn shift_tab_takes_the_parents_kind_of_marker_and_numbers_both_lists() {
        assert_eq!(outdent("1. a\n   1. b|").as_deref(), Some("1. a\n2. b|"));
        assert_eq!(outdent("1. a\n2. b\n   1. c|\n3. d").as_deref(), Some("1. a\n2. b\n3. c|\n4. d"));
        assert_eq!(outdent("1. a\n   - b|").as_deref(), Some("1. a\n2. b|"));
        assert_eq!(outdent("- a\n  1. b|").as_deref(), Some("- a\n- b|"));
        assert_eq!(outdent("1) a\n   1. b|").as_deref(), Some("1) a\n2) b|"));
        // The nested list left behind starts at 1, as every nested list does.
        assert_eq!(outdent("1. a\n   1. x|\n   2. y").as_deref(), Some("1. a\n2. x|\n   1. y"));
        assert_eq!(outdent("1. a\n   1. x\n   2. y|\n   3. z").as_deref(), Some("1. a\n   1. x\n2. y|\n   1. z"));
        assert_eq!(outdent("1. a\n   1. x|\n   2. y\n   3. z").as_deref(), Some("1. a\n2. x|\n   1. y\n   2. z"));
        // The last of a list leaves nothing behind.
        assert_eq!(outdent("1. a\n   1. x\n   2. y|").as_deref(), Some("1. a\n   1. x\n2. y|"));
        // A wider number moves the cursor with its text.
        assert_eq!(outdent("9. a\n   1. b|").as_deref(), Some("9. a\n10. b|"));
    }

    #[test]
    fn shift_tab_on_a_top_level_item_is_not_taken() {
        assert_eq!(outdent("- a|"), None);
        assert_eq!(outdent("- a\n- b|"), None);
        assert_eq!(outdent("- a\n\n  - b|"), None);
        assert_eq!(outdent("fix the build|"), None);
        assert_eq!(outdent("```\n- a|"), None);
    }

    #[test]
    fn shift_tab_outdents_every_nested_item_the_selection_touches() {
        assert_eq!(outdent("- a\n  - |b\n  - c|").as_deref(), Some("- a\n- b\n- c|"));
        assert_eq!(outdent("- a\n  - |b\n- c|").as_deref(), Some("- a\n- b\n- c|"));
    }
}
