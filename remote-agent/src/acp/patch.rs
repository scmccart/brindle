//! One file's change from a Git patch (OpenSpec change
//! `agents-air-extensions`, design decision 5): claude-agent-acp's
//! `diffPatch` record, and ACP v2's `diff { patch }` (`agents-acp-v2`
//! decision 9). A whole pure module: it names no ACP version, reads only
//! the text it is given, and refuses what it can't read rather than
//! guessing (`railway R5`). Its lines are kept and bounded as
//! [`diff::hunks`](super::diff::hunks) keeps them.

use brindle_transcript::{DiffLine, FileChange, FileOp};

use super::diff::Keep;

/// The longest patch read, in bytes: the line bound (`MAX_LINE`), so the
/// parse's work is bounded by what one line can hold.
pub const MAX_PATCH: usize = 8 * 1024 * 1024;

/// Why a patch wasn't read into a [`FileChange`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchRefusal {
    /// No `diff --git` or `---`/`+++` header.
    NoFile,
    /// Headers for more than one file.
    SeveralFiles,
    /// A file header with no hunk.
    NoHunk,
    /// An `@@` line that isn't `@@ -a[,b] +c[,d] @@`.
    BadHunkHeader,
    /// A hunk whose lines don't match its header's counts.
    CountsDisagree,
    /// A binary patch.
    Binary,
    /// A rename or copy.
    Rename,
    /// Longer than [`MAX_PATCH`].
    TooLarge,
}

/// `patch`'s change to the file shown as `path`: added when its old side is
/// `/dev/null`, deleted when its new side is, else modified. The patch's
/// own header has to name one file; the path shown is the caller's.
pub fn file_change(patch: &str, path: &str) -> Result<FileChange, PatchRefusal> {
    if patch.len() > MAX_PATCH {
        return Err(PatchRefusal::TooLarge);
    }
    let lines: Vec<&str> = patch.split_inclusive('\n').map(|line| line.strip_suffix('\n').unwrap_or(line)).collect();
    let gits = lines.iter().filter(|line| line.starts_with("diff --git ")).count();
    let olds = lines.iter().filter(|line| line.starts_with("--- ")).count();
    if gits > 1 {
        return Err(PatchRefusal::SeveralFiles);
    }
    let mut op = FileOp::Modify;
    let mut header = false;
    let mut at = 0;
    // The header: everything before the first hunk.
    while let Some(line) = lines.get(at) {
        if line.starts_with("@@") {
            break;
        }
        if line.starts_with("rename ") || line.starts_with("copy ") || line.starts_with("similarity index") {
            return Err(PatchRefusal::Rename);
        }
        if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
            return Err(PatchRefusal::Binary);
        }
        if line.starts_with("diff --git ") {
            header = true;
        } else if line.starts_with("new file mode") {
            op = FileOp::Add;
        } else if line.starts_with("deleted file mode") {
            op = FileOp::Delete;
        } else if let Some(old) = line.strip_prefix("--- ") {
            if olds > 1 {
                return Err(PatchRefusal::SeveralFiles);
            }
            header = true;
            if header_path(old) == "/dev/null" {
                op = FileOp::Add;
            }
        } else if let Some(new) = line.strip_prefix("+++ ")
            && header_path(new) == "/dev/null"
        {
            op = FileOp::Delete;
        }
        at += 1;
    }
    if !header {
        return Err(PatchRefusal::NoFile);
    }
    let mut keep = Keep::default();
    let mut hunks = 0;
    while let Some(line) = lines.get(at) {
        at += 1;
        if !line.starts_with("@@") {
            // Between hunks only `\ No newline…` or trailing text that is
            // no hunk line may stand.
            if line.starts_with(['+', '-', ' ']) {
                return Err(PatchRefusal::CountsDisagree);
            }
            continue;
        }
        let ((old_start, mut old_left), (new_start, mut new_left)) =
            hunk_header(line).ok_or(PatchRefusal::BadHunkHeader)?;
        hunks += 1;
        let hunk = keep.hunk(start(old_start, old_left), start(new_start, new_left));
        while old_left > 0 || new_left > 0 {
            let Some(line) = lines.get(at) else {
                return Err(PatchRefusal::CountsDisagree);
            };
            at += 1;
            if line.starts_with('\\') {
                continue;
            }
            // Some tools drop a blank context line's leading space.
            let (kind, text) = match line.split_at_checked(1) {
                Some((kind, text)) => (kind, text),
                None => (" ", ""),
            };
            let make: fn(String) -> DiffLine = match kind {
                " " if old_left > 0 && new_left > 0 => {
                    old_left -= 1;
                    new_left -= 1;
                    DiffLine::Context
                }
                "-" if old_left > 0 => {
                    old_left -= 1;
                    DiffLine::Removed
                }
                "+" if new_left > 0 => {
                    new_left -= 1;
                    DiffLine::Added
                }
                _ => return Err(PatchRefusal::CountsDisagree),
            };
            keep.push(hunk, text, make);
        }
    }
    if hunks == 0 {
        return Err(PatchRefusal::NoHunk);
    }
    let kept = keep.done();
    Ok(FileChange { op, path: path.to_owned(), hunks: kept.hunks, omitted: kept.omitted })
}

/// Where a hunk starts, 1-based as [`diff::hunks`](super::diff::hunks)
/// counts: a side with no lines names the line before it, so it starts
/// one after (and never before 1).
fn start(start: u64, count: u64) -> usize {
    let start = if count == 0 { start.saturating_add(1) } else { start.max(1) };
    usize::try_from(start).unwrap_or(usize::MAX)
}

/// `-a[,b] +c[,d]` of an `@@ … @@` line: each side's start and count.
fn hunk_header(line: &str) -> Option<((u64, u64), (u64, u64))> {
    let rest = line.strip_prefix("@@ ")?;
    let (ranges, _) = rest.split_once(" @@")?;
    let (old, new) = ranges.split_once(' ')?;
    Some((range(old.strip_prefix('-')?)?, range(new.strip_prefix('+')?)?))
}

fn range(text: &str) -> Option<(u64, u64)> {
    let (start, count) = match text.split_once(',') {
        Some((start, count)) => (start, count),
        None => (text, "1"),
    };
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(start) || !digits(count) {
        return None;
    }
    Some((start.parse().ok()?, count.parse().ok()?))
}

/// A `---`/`+++` header's path: Git's quoted form unquoted, and the tab
/// that ends a path holding a space dropped.
fn header_path(text: &str) -> String {
    let text = text.split_once('\t').map_or(text, |(path, _)| path);
    match text.strip_prefix('"').and_then(|quoted| quoted.strip_suffix('"')) {
        Some(quoted) => unquote(quoted),
        None => text.to_owned(),
    }
}

/// Git's C-style quoting undone: `\\`, `\"`, `\t`, `\n`, and `\ooo` octal
/// bytes (a UTF-8 path's bytes). An escape it doesn't know is kept as is.
fn unquote(quoted: &str) -> String {
    let bytes = quoted.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        at += 1;
        if byte != b'\\' {
            out.push(byte);
            continue;
        }
        let Some(&next) = bytes.get(at) else {
            out.push(byte);
            break;
        };
        let octal = bytes.get(at..at + 3).filter(|digits| digits.iter().all(|d| (b'0'..=b'7').contains(d)));
        if let Some(digits) = octal {
            let value = digits.iter().fold(0u32, |acc, d| acc * 8 + u32::from(d - b'0'));
            out.push(u8::try_from(value).unwrap_or(u8::MAX));
            at += 3;
            continue;
        }
        at += 1;
        match next {
            b'\\' | b'"' => out.push(next),
            b't' => out.push(b'\t'),
            b'n' => out.push(b'\n'),
            other => out.extend([b'\\', other]),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::diff;
    use brindle_transcript::Hunk;

    fn context(text: &str) -> DiffLine {
        DiffLine::Context(text.into())
    }
    fn removed(text: &str) -> DiffLine {
        DiffLine::Removed(text.into())
    }
    fn added(text: &str) -> DiffLine {
        DiffLine::Added(text.into())
    }

    const MODIFY: &str = "diff --git a/notes.txt b/notes.txt\nindex 1a2b3c4..5d6e7f8 100644\n--- a/notes.txt\n+++ b/notes.txt\n@@ -1,3 +1,3 @@\n Shopping list\n - apples\n-- bread\n+- butter\n";

    #[test]
    fn a_modify_is_its_hunk() {
        let change = file_change(MODIFY, "notes.txt").expect("read");
        assert_eq!(change.op, FileOp::Modify);
        assert_eq!(change.path, "notes.txt");
        assert_eq!(
            change.hunks,
            [Hunk { old_start: 1, new_start: 1, lines: vec![context("Shopping list"), context("- apples"), removed("- bread"), added("- butter")] }]
        );
        assert_eq!(change.omitted, 0);
    }

    #[test]
    fn an_add_starts_at_one_on_both_sides() {
        let patch = "diff --git a/todo.txt b/todo.txt\nnew file mode 100644\nindex 0000000..1111111\n--- /dev/null\n+++ b/todo.txt\n@@ -0,0 +1,2 @@\n+call mum\n+buy milk\n";
        let change = file_change(patch, "todo.txt").expect("read");
        assert_eq!(change.op, FileOp::Add);
        assert_eq!(change.hunks, [Hunk { old_start: 1, new_start: 1, lines: vec![added("call mum"), added("buy milk")] }]);
    }

    #[test]
    fn a_delete_is_its_removed_lines() {
        let patch = "diff --git a/old.txt b/old.txt\ndeleted file mode 100644\n--- a/old.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\n";
        let change = file_change(patch, "old.txt").expect("read");
        assert_eq!(change.op, FileOp::Delete);
        assert_eq!(change.hunks, [Hunk { old_start: 1, new_start: 1, lines: vec![removed("gone")] }]);
    }

    #[test]
    fn a_quoted_path_and_a_path_with_a_space_are_read() {
        assert_eq!(header_path("\"a/caf\\303\\251 \\\"x\\\".txt\""), "a/café \"x\".txt");
        assert_eq!(header_path("a/my notes.txt\t"), "a/my notes.txt");
        assert_eq!(header_path("/dev/null"), "/dev/null");
        let patch = "diff --git \"a/caf\\303\\251.txt\" \"b/caf\\303\\251.txt\"\n--- \"a/caf\\303\\251.txt\"\n+++ \"b/caf\\303\\251.txt\"\n@@ -1 +1 @@\n-a\n+b\n";
        assert_eq!(file_change(patch, "café.txt").expect("read").op, FileOp::Modify);
        let spaced = "--- a/my notes.txt\t\n+++ /dev/null\t\n@@ -1 +0,0 @@\n-x\n";
        assert_eq!(file_change(spaced, "my notes.txt").expect("read").op, FileOp::Delete);
    }

    #[test]
    fn no_newline_at_end_of_file_is_skipped() {
        let patch = "--- a/f\n+++ b/f\n@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n";
        let change = file_change(patch, "f").expect("read");
        assert_eq!(change.hunks, [Hunk { old_start: 1, new_start: 1, lines: vec![removed("old"), added("new")] }]);
    }

    #[test]
    fn several_hunks_are_kept_in_order() {
        let patch = "--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n a\n-b\n+B\n@@ -10,2 +10,3 @@\n j\n k\n+l\n";
        let change = file_change(patch, "f").expect("read");
        assert_eq!(change.hunks.len(), 2);
        assert_eq!((change.hunks[1].old_start, change.hunks[1].new_start), (10, 10));
        assert_eq!(change.hunks[1].lines, [context("j"), context("k"), added("l")]);
    }

    #[test]
    fn each_refusal() {
        let refused = |patch: &str| file_change(patch, "f").expect_err("refused");
        assert_eq!(refused("just text\n"), PatchRefusal::NoFile);
        assert_eq!(refused(""), PatchRefusal::NoFile);
        assert_eq!(refused(&format!("{MODIFY}{MODIFY}")), PatchRefusal::SeveralFiles);
        assert_eq!(refused("--- a/f\n+++ b/f\n--- a/g\n+++ b/g\n@@ -1 +1 @@\n-a\n+b\n"), PatchRefusal::SeveralFiles);
        assert_eq!(refused("diff --git a/f b/f\nnew file mode 100644\n"), PatchRefusal::NoHunk);
        assert_eq!(refused("--- a/f\n+++ b/f\n@@ -x +1 @@\n-a\n+b\n"), PatchRefusal::BadHunkHeader);
        assert_eq!(refused("--- a/f\n+++ b/f\n@@ -1 +1\n-a\n+b\n"), PatchRefusal::BadHunkHeader);
        assert_eq!(refused("--- a/f\n+++ b/f\n@@ -1,2 +1 @@\n-a\n+b\n"), PatchRefusal::CountsDisagree);
        assert_eq!(refused("--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n+b\n+c\n"), PatchRefusal::CountsDisagree);
        assert_eq!(refused("diff --git a/f b/f\nBinary files a/f and b/f differ\n"), PatchRefusal::Binary);
        assert_eq!(refused("diff --git a/f b/f\nGIT binary patch\nliteral 3\n"), PatchRefusal::Binary);
        assert_eq!(refused("diff --git a/f b/g\nsimilarity index 90%\nrename from f\nrename to g\n"), PatchRefusal::Rename);
        assert_eq!(refused("diff --git a/f b/g\ncopy from f\ncopy to g\n"), PatchRefusal::Rename);
        let huge = format!("--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n+{}\n", "x".repeat(MAX_PATCH));
        assert_eq!(refused(&huge), PatchRefusal::TooLarge);
    }

    #[test]
    fn lines_past_the_item_limit_are_counted_left_out() {
        let line = "x".repeat(4096);
        let count = brindle_transcript::ITEM_LIMIT / 4096 + 10;
        let body: String = (0..count).map(|_| format!("+{line}\n")).collect();
        let patch = format!("--- /dev/null\n+++ b/f\n@@ -0,0 +1,{count} @@\n{body}");
        let change = file_change(&patch, "f").expect("read");
        let kept: usize = change.hunks.iter().map(|hunk| hunk.lines.len()).sum();
        assert!(change.omitted > 0);
        assert_eq!(kept + change.omitted as usize, count);
    }

    /// `hunks` written as a Git patch, as `git diff` writes them.
    fn written(hunks: &[Hunk]) -> String {
        let mut patch = String::from("diff --git a/f b/f\n--- a/f\n+++ b/f\n");
        for hunk in hunks {
            let old = hunk.lines.iter().filter(|line| !matches!(line, DiffLine::Added(_))).count();
            let new = hunk.lines.iter().filter(|line| !matches!(line, DiffLine::Removed(_))).count();
            let side = |start: u32, count: usize| if count == 0 { format!("{},0", start - 1) } else { format!("{start},{count}") };
            patch.push_str(&format!("@@ -{} +{} @@\n", side(hunk.old_start, old), side(hunk.new_start, new)));
            for line in &hunk.lines {
                let (mark, text) = match line {
                    DiffLine::Context(text) => (' ', text),
                    DiffLine::Removed(text) => ('-', text),
                    DiffLine::Added(text) => ('+', text),
                };
                patch.push(mark);
                patch.push_str(text);
                patch.push('\n');
            }
        }
        patch
    }

    /// `old`'s lines with `hunks` applied.
    fn apply(old: &str, hunks: &[Hunk]) -> Vec<String> {
        let old: Vec<&str> = old.split_inclusive('\n').map(|line| line.strip_suffix('\n').unwrap_or(line)).collect();
        let mut out = Vec::new();
        let mut at = 0;
        for hunk in hunks {
            let first = hunk.lines.iter().any(|line| !matches!(line, DiffLine::Added(_)));
            let start = (hunk.old_start as usize - 1).min(old.len());
            let start = if first { start } else { start.max(at) };
            out.extend(old[at..start].iter().map(|line| (*line).to_owned()));
            at = start;
            for line in &hunk.lines {
                match line {
                    DiffLine::Context(text) => {
                        out.push(text.clone());
                        at += 1;
                    }
                    DiffLine::Removed(_) => at += 1,
                    DiffLine::Added(text) => out.push(text.clone()),
                }
            }
        }
        out.extend(old[at.min(old.len())..].iter().map(|line| (*line).to_owned()));
        out
    }

    /// A fixed-seed xorshift, so the property run is the same every time.
    struct XorShift(u64);
    impl XorShift {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    /// A text of up to 40 lines drawn from a few words, so changes share
    /// context; with or without its final line break.
    fn text(rng: &mut XorShift) -> String {
        let words = ["alpha", "beta", "gamma", "delta", "", "  indented", "tab\there"];
        let lines = rng.below(40);
        let mut text: String = (0..lines).map(|_| format!("{}\n", words[rng.below(words.len() as u64) as usize])).collect();
        if rng.below(3) == 0 {
            text.pop();
        }
        text
    }

    /// Design decision 5's property: a patch written from `diff::hunks`
    /// reads back to the same hunks, and those hunks turn the old text
    /// into the new.
    #[test]
    fn a_patch_reads_back_to_the_hunks_that_turn_old_into_new() {
        let mut rng = XorShift(0x9e37_79b9_7f4a_7c15);
        for round in 0..500 {
            let old = text(&mut rng);
            let mut new: Vec<String> = old.split_inclusive('\n').map(str::to_owned).collect();
            for _ in 0..rng.below(6) {
                let at = rng.below(new.len() as u64 + 1) as usize;
                match rng.below(3) {
                    0 if at < new.len() => {
                        new.remove(at);
                    }
                    1 if at < new.len() => new[at] = format!("changed {round}\n"),
                    _ => new.insert(at, format!("inserted {round}\n")),
                }
            }
            let new = new.concat();
            let diffed = diff::hunks(&old, &new);
            if diffed.hunks.is_empty() {
                continue;
            }
            let change = file_change(&written(&diffed.hunks), "f").unwrap_or_else(|why| panic!("round {round}: {why:?}"));
            assert_eq!(change.hunks, diffed.hunks, "round {round}");
            let lines: Vec<String> = new.split_inclusive('\n').map(|line| line.strip_suffix('\n').unwrap_or(line).to_owned()).collect();
            assert_eq!(apply(&old, &change.hunks), lines, "round {round}: {old:?} -> {new:?}");
        }
    }

    /// The patches claude-agent-acp 0.115.1 sent (task 1.1's edit-write
    /// capture: two new files; its edits came as standard diffs) give the
    /// hunks `diff::hunks` gives for their texts.
    #[test]
    fn the_captured_patches_give_the_hunks_of_their_texts() {
        let captured: [(&str, &str); 2] = [
            (
                "diff --git a/C:/Users/USER/AppData/Local/Temp/brindle-capture-air-9cz29_f9/todo.txt b/C:/Users/USER/AppData/Local/Temp/brindle-capture-air-9cz29_f9/todo.txt\nnew file mode 100644\n--- /dev/null\n+++ b/C:/Users/USER/AppData/Local/Temp/brindle-capture-air-9cz29_f9/todo.txt\n@@ -0,0 +1 @@\n+call mum\n",
                "call mum\n",
            ),
            (
                "diff --git a/C:/Users/USER/AppData/Local/Temp/brindle-capture-air-9cz29_f9/later.txt b/C:/Users/USER/AppData/Local/Temp/brindle-capture-air-9cz29_f9/later.txt\nnew file mode 100644\n--- /dev/null\n+++ b/C:/Users/USER/AppData/Local/Temp/brindle-capture-air-9cz29_f9/later.txt\n@@ -0,0 +1 @@\n+later\n",
                "later\n",
            ),
        ];
        let log = include_str!("../../tests/fixtures/acp/claude-agent-acp-0.115.1-air-edit-write.log");
        for (patch, new) in captured {
            let escaped = brindle_remote_protocol::serde_json::to_string(patch).unwrap_or_default();
            assert!(log.contains(&escaped), "the capture holds {patch:?}");
            let change = file_change(patch, "todo.txt").unwrap_or_else(|why| panic!("{why:?}"));
            assert_eq!(change.op, FileOp::Add);
            assert_eq!(change.hunks, diff::hunks("", new).hunks);
        }
    }

    /// No input makes the parser panic.
    #[test]
    fn arbitrary_text_never_panics() {
        let mut rng = XorShift(0x2545_f491_4f6c_dd1d);
        let pieces = ["--- a/f\n", "+++ b/f\n", "@@ -1,2 +1,3 @@\n", "@@ -0,0 +1 @@\n", "-x\n", "+y\n", " z\n", "\\ No\n", "\n", "diff --git a b\n", "@@ -99999999999999999999 +1 @@\n", "\"", "\\3"];
        for _ in 0..2000 {
            let patch: String = (0..rng.below(20)).map(|_| pieces[rng.below(pieces.len() as u64) as usize]).collect();
            let _ = file_change(&patch, "f");
        }
    }
}
