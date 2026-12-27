//! Whether a patch or a diff is of the one file that a request names (OpenSpec
//! change `agents-permission-rules`, decision 5). Copilot writes an edit's call
//! as a patch in words, and its request as a file name with a diff.
//!
//! This doesn't know how the agent reads its own patch, so whatever may be
//! another head, at the start of a line or not quite there, leaves a doubt.

use crate::path;

const BEGIN: &str = "*** Begin Patch";
const END: &str = "*** End Patch";

/// Whether `text` is a patch in Copilot's words.
pub(crate) fn is_patch(text: &str) -> bool {
    text.lines().next() == Some(BEGIN)
}

/// Whether the patch `text` changes one file, and each of `paths` is that one,
/// by its whole path from `cwd`.
pub(crate) fn is_patch_of(text: &str, paths: &[String], cwd: &str) -> bool {
    let mut heads = lines(text).map(str::trim).filter(|line| line.starts_with("***"));
    let (begin, head, end, more) = (heads.next(), heads.next(), heads.next(), heads.next());
    let file = head.and_then(|head| ["*** Add File: ", "*** Update File: "].iter().find_map(|start| head.strip_prefix(start)));
    begin == Some(BEGIN) && end == Some(END) && more.is_none() && file.is_some_and(|file| is_each(file, paths, cwd))
}

/// Whether the diff `text` changes the lines of `paths`, which are one file, or
/// makes it, and nothing else.
///
/// Every line has to be one that such a diff has. So a move, a deletion, a
/// change of the mode, a link, a binary patch, and a second file leave a doubt.
/// So does a removed line that starts with `-- ` right before an added one that
/// starts with `++ `, which look like the heads of another file.
///
/// The server asks it of a change that comes as a patch beside a path: it is a
/// change of that path alone only when this holds.
pub fn is_diff_of(text: &str, paths: &[String], cwd: &str) -> bool {
    // `a/` and `b/` stand before a path that may have lost its root.
    let is_file = |head: &str, side: &str| {
        let path = head.strip_prefix(side).unwrap_or(head);
        is_each(path, paths, cwd) || is_each(&format!("/{path}"), paths, cwd)
    };
    let mut left = lines(text).skip_while(|line| line.is_empty()).peekable();
    let git = left.next_if(|line| line.starts_with("diff --git "));
    if let Some(git) = git {
        // A path may have spaces. With one that has ` b/` in it, there is more
        // than one way to split the line.
        let names = git.strip_prefix("diff --git ").unwrap_or_default();
        let mut splits = names.match_indices(" b/").map(|(at, _)| names.split_at(at));
        let (Some((old, new)), None) = (splits.next(), splits.next()) else {
            return false;
        };
        if !old.starts_with("a/") || !is_file(old, "a/") || !is_file(new.trim_start_matches(' '), "b/") {
            return false;
        }
        let makes_it = |line: &str| ["create", "new"].iter().any(|word| line.strip_prefix(word) == Some(" file mode 100644"));
        // Its mode stays as it is, and isn't a link's.
        let keeps_it = |line: &str| {
            let mut words = line.split(' ');
            words.next() == Some("index") && words.nth(1).is_none_or(|mode| matches!(mode, "100644" | "100755")) && words.next().is_none()
        };
        while left.next_if(|line| makes_it(line) || keeps_it(line)).is_some() {}
    }
    match left.next_if(|line| line.starts_with("--- ")) {
        Some(old) => {
            let old = old.strip_prefix("--- ").unwrap_or_default();
            let new = left.next().and_then(|line| line.strip_prefix("+++ "));
            let is_new = matches!(old, "/dev/null" | "a/dev/null");
            if !(is_new || is_file(old, "a/")) || !new.is_some_and(|new| is_file(new, "b/")) {
                return false;
            }
            // Copilot says so of a file that it makes.
            left.next_if_eq(&"copilot:whole-file-v1");
        }
        None if git.is_some() => return false,
        None => {}
    }
    // The last line that isn't empty: a reader may drop those between.
    let mut before = "";
    left.all(|line| {
        let is_head = before.starts_with("--- ") && line.starts_with("+++ ");
        if !line.is_empty() {
            before = line;
        }
        !is_head && (line.is_empty() || line.starts_with([' ', '+', '-', '\\']) || line.starts_with("@@ "))
    })
}

/// `\r\n` ends one line. A lone `\r` ends one for some readers, and not for
/// others.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').flat_map(|line| line.strip_suffix('\r').unwrap_or(line).split('\r'))
}

fn is_each(file: &str, paths: &[String], cwd: &str) -> bool {
    !paths.is_empty() && paths.iter().all(|path| path::is_same(file, path, cwd))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(head: &str, body: &str) -> String {
        format!("*** Begin Patch\n{head}\n{body}*** End Patch\n")
    }

    fn of(patch: &str, path: &str, cwd: &str) -> bool {
        is_patch(patch) && is_patch_of(patch, &[path.to_string()], cwd)
    }

    #[test]
    fn a_patch_is_of_the_file_its_head_names_by_its_whole_path() {
        let body = "@@\n-a\n+b\n+*** c\n";
        for (head, path, cwd) in [
            ("*** Update File: a.rs", "/w/a.rs", "/w"),
            ("*** Add File: a.rs", "/w/a.rs", "/w"),
            ("*** Update File: /w/a.rs", "/w/a.rs", "/w"),
            ("*** Update File: src/a.rs", "/w/src/a.rs", "/w"),
            ("*** Update File: C:\\Users\\USER\\a.py", "C:\\Users\\user\\a.py", "C:\\w"),
            ("*** Update File: a.py", "C:\\w\\a.py", "C:\\w"),
        ] {
            assert!(of(&patch(head, body), path, cwd), "{head} for {path}");
        }
        for head in [
            "*** Update File: /etc/x/a.rs",
            "*** Update File: b/a.rs",
            "*** Update File: b.rs",
            "*** Update File: ../w/a.rs",
            "*** Update File: ",
            "*** Update File:",
            "*** Delete File: a.rs",
            "*** Rename File: a.rs",
            "@@",
            "",
        ] {
            assert!(!of(&patch(head, body), "/w/a.rs", "/w"), "{head}");
        }
        assert!(!is_patch_of(&patch("*** Update File: a.rs", ""), &[], "/w"));
        let two = ["/w/a.rs".to_string(), "/w/b.rs".to_string()];
        assert!(!is_patch_of(&patch("*** Update File: a.rs", ""), &two, "/w"));
    }

    #[test]
    fn anything_like_another_head_leaves_a_doubt() {
        let head = "*** Update File: a.rs";
        for body in [
            "@@\n+b\n*** Update File: /etc/x\n@@\n",
            "@@\n+b\n *** Update File: /etc/x\n@@\n",
            "@@\n+b\n\t*** Add File: /etc/x\n",
            "@@\n+b\r*** Update File: /etc/x\n",
            "*** Move to: /etc/x\n@@\n",
            "@@\n ***\n",
            "*** End Patch\n*** Begin Patch\n",
        ] {
            assert!(!of(&patch(head, body), "/w/a.rs", "/w"), "{body:?}");
        }
        for text in ["", "a", " *** Begin Patch\n", "*** Begin Patch x\n", "x\n*** Begin Patch\n"] {
            assert!(!is_patch(text), "{text:?}");
        }
        assert!(!of("*** Begin Patch\n*** Update File: a.rs\n", "/w/a.rs", "/w"));
    }

    #[test]
    fn a_diff_is_of_the_file_that_its_heads_name() {
        let diff = |old: &str, new: &str| format!("\ndiff --git {old} {new}\nindex 0000000..0000000\n--- {old}\n+++ {new}\n@@ -1,1 +1,1 @@\n-a\n+b\n");
        let is = |diff: &str, path: &str, cwd: &str| is_diff_of(diff, &[path.to_string()], cwd);
        // As Copilot writes them, on Linux and on Windows.
        assert!(is(&diff("a/w/a.rs", "b/w/a.rs"), "/w/a.rs", "/w"));
        assert!(is(&diff("a/C:/Users/user/a.py", "b/C:/Users/user/a.py"), "C:\\Users\\user\\a.py", "C:\\w"));
        assert!(is(&diff("a/a.rs", "b/a.rs"), "/w/a.rs", "/w"));
        assert!(is("+b", "/w/a.rs", "/w"));
        assert!(is(&diff("a/w/a b.rs", "b/w/a b.rs"), "/w/a b.rs", "/w"));
        let made = "diff --git a/w/a.rs b/w/a.rs\ncreate file mode 100644\nindex 0000000..0000000\n--- a/dev/null\n+++ b/w/a.rs\ncopilot:whole-file-v1\n@@ -1,0 +1,1 @@\n+a\n\n";
        assert!(is(&diff("a/w/a.rs", "b/w/a.rs").replace("0000000\n---", "0000000 100644\n---"), "/w/a.rs", "/w"));
        assert!(is(made, "/w/a.rs", "/w") && is(&made.replace("create", "new"), "/w/a.rs", "/w"));
        // Text that looks like a head, but for its first character, and one
        // with the ends of Windows' lines.
        let text = "@@ -1,2 +1,2 @@\n copy this\n rename that\r\n--- a\n+b\n-c\n+++ d\n\\ No newline at end of file\n";
        assert!(is(&(diff("a/w/a.rs", "b/w/a.rs") + text), "/w/a.rs", "/w"));
        // With the ends of Windows' lines throughout.
        assert!(is(&diff("a/w/a.rs", "b/w/a.rs").replace('\n', "\r\n"), "/w/a.rs", "/w"));
        for other in [
            // A second file, after lines that end in each way.
            (diff("a/w/a.rs", "b/w/a.rs") + "--- a/etc/x\n+++ b/etc/x\n").replace('\n', "\r\n"),
            diff("a/w/a.rs", "b/w/a.rs") + "--- a/etc/x\r\n+++ b/etc/x\r\n",
            diff("a/w/a.rs", "b/w/a.rs") + "--- a/etc/x\r\r\n+++ b/etc/x\n",
            diff("a/w/a.rs", "b/w/a.rs") + "--- a/etc/x\n\n+++ b/etc/x\n",
            // The first line names another file, or can't be split for sure.
            diff("a/w/a.rs", "b/w/a.rs").replace("--git a/w/a.rs b/w/a.rs", "--git a/etc/x b/etc/x"),
            diff("a/w/a.rs", "b/w/a.rs").replace("--git a/w/a.rs b/w/a.rs", "--git a/w/a.rs b/etc/x"),
            diff("a/w/a.rs", "b/w/a.rs").replace("--git a/w/a.rs b/w/a.rs", "--git a/w/a.rs b/w/a.rs b/w/a.rs"),
            diff("a/w/a.rs", "b/w/a.rs").replace("--git a/w/a.rs b/w/a.rs", "--git /w/a.rs /w/a.rs"),
            diff("a/w/a.rs", "b/w/a.rs").replace("--git a/w/a.rs b/w/a.rs", "--git \"a/w/a.rs\" \"b/w/a.rs\""),
            // No heads, or half of them.
            "diff --git a/etc/x b/etc/x\n".into(),
            "diff --git a/w/a.rs b/w/a.rs\n".into(),
            "diff --git a/w/a.rs b/w/a.rs\n--- a/w/a.rs\n@@ -1,1 +1,1 @@\n".into(),
            "--- a/w/a.rs\n+a\n".into(),
            // Another change than one of its lines.
            "diff --git a/w/a.rs b/w/a.rs\nold mode 100644\nnew mode 100755\n".into(),
            made.replace("100644", "100755"),
            made.replace("100644", "120000"),
            diff("a/w/a.rs", "b/w/a.rs").replace("0000000\n---", "0000000 120000\n---"),
            made.replace("whole-file-v1", "other"),
            diff("a/w/a.rs", "b/w/a.rs").replace("index", "deleted file mode 100644\nindex"),
            "--- a/w/a.rs\n+++ /dev/null\n@@ -1,1 +1,0 @@\n-a\n".into(),
            diff("a/w/a.rs", "b/dev/null"),
            "diff --git a/w/a.rs b/w/a.rs\nindex 1..2\nGIT binary patch\nliteral 1\n".into(),
            diff("a/w/a.rs", "b/w/a.rs").replace("index", "rename from a.rs\nindex"),
            diff("a/w/a.rs", "b/w/a.rs") + "--- a/etc/x\n+++ b/etc/x\n",
            diff("a/w/a.rs", "b/w/a.rs") + "*** Update File: /etc/x\n",
            diff("a/etc/passwd", "b/etc/passwd"),
            diff("a/w/a.rs", "b/etc/passwd"),
            diff("a/w/b/a.rs", "b/w/b/a.rs"),
            diff("a/w/a.rs", "b/w/a.rs") + &diff("a/etc/x", "b/etc/x"),
            diff("a/w/a.rs", "b/w/a.rs") + "+a\r--- a/etc/x\r+++ b/etc/x\n",
            "rename from a.rs\nrename to /etc/x\n".into(),
            "Binary files a/x and b/x differ\n".into(),
        ] {
            assert!(!is(&other, "/w/a.rs", "/w"), "{other}");
        }
    }
}
