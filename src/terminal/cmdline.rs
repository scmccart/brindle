//! What Brindle asks the terminal server to run on Windows: the default
//! program and the config editor's command, plus
//! program names and console titles. The holder builds the command line
//! itself (`remote-agent/src/conpty/cmdline.rs`). It also builds the Unix
//! config editor's command and the Unix default program.
//!
//! Pure, so they are tested on every platform.

use brindle_term_core::shell_integration::PathStyle;

/// `/bin/sh -c "<editor> '<path>'"`: the editor command (from `$VISUAL`,
/// else `$EDITOR`, else nano) run through the shell so values like
/// `code -w` work, with `path` quoted. An empty `$VISUAL` is used as given,
/// unlike in [`windows_editor_command`], which treats a blank one as unset.
#[cfg_attr(windows, allow(dead_code))]
pub fn unix_editor_command(
    visual: Option<&str>,
    editor: Option<&str>,
    path: &str,
) -> (String, Vec<String>) {
    let editor = visual.or(editor).unwrap_or("nano");
    (
        "/bin/sh".into(),
        vec!["-c".into(), format!("{editor} {}", shell_quote(path))],
    )
}

/// `s` in single quotes for a POSIX shell, each `'` written as `'\''`.
#[cfg_attr(windows, allow(dead_code))]
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// `cmd.exe /D /S /C "<editor> "<path>""`: the editor command (from
/// `%VISUAL%`, else `%EDITOR%`, else Notepad) run by cmd so values like
/// `code -w` work, with `path` quoted. `editor` is used as written, so it
/// can quote a program path with spaces itself.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_editor_command(
    visual: Option<&str>,
    editor: Option<&str>,
    path: &str,
) -> (String, Vec<String>) {
    let editor = [visual, editor]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|e| !e.is_empty())
        .unwrap_or("notepad.exe");
    let tail = format!("\"{editor} \"{path}\"\"");
    (
        "cmd.exe".into(),
        vec!["/D".into(), "/S".into(), "/C".into(), tail],
    )
}

/// Whether a Windows title is the console's rather than the program's: the
/// console host starts every program with the program's full path as its
/// title, and cmd, while it runs a command, appends ` - <command>` to the
/// title it started with (`C:\WINDOWS\system32\cmd.exe - python`, or pwsh's
/// path when started from pwsh). Neither names what's running.
pub fn is_console_title(title: &str) -> bool {
    let bytes = title.as_bytes();
    let drive = bytes.len() > 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    if !drive && !title.starts_with(r"\\") {
        return false;
    }
    // The path ends at the first `.exe` that ends a word. Lowercasing ASCII
    // keeps byte offsets.
    let lower = title.to_ascii_lowercase();
    let end = lower
        .match_indices(".exe")
        .map(|(at, _)| at + 4)
        .find(|&end| matches!(bytes.get(end), None | Some(b' ')));
    end.is_some_and(|end| title[end..].is_empty() || title[end..].starts_with(" - "))
}

/// The program a Windows tab runs when its profile names none: `pwsh.exe`
/// in one of `path_dirs` (the `PATH` entries), then `powershell.exe`, then
/// `comspec` (`%COMSPEC%`), then `cmd.exe`. PowerShell starts without its
/// logo. `is_file` is the probe for each candidate (the shell passes
/// `Path::is_file`).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_default_program(
    path_dirs: impl IntoIterator<Item = std::path::PathBuf>,
    comspec: Option<&str>,
    is_file: impl Fn(&std::path::Path) -> bool,
) -> (String, Vec<String>) {
    let dirs: Vec<std::path::PathBuf> = path_dirs.into_iter().collect();
    for exe in ["pwsh.exe", "powershell.exe"] {
        if let Some(found) = dirs
            .iter()
            .map(|dir| dir.join(exe))
            .find(|path| is_file(path))
        {
            return (found.display().to_string(), vec!["-NoLogo".to_string()]);
        }
    }
    let program = comspec
        .filter(|c| !c.trim().is_empty())
        .unwrap_or("cmd.exe");
    (program.to_string(), Vec::new())
}

/// The program a Unix tab runs when its profile names none, with the
/// profile's `args`: `shell` (`$SHELL`) as given, an empty one included,
/// else `/bin/sh`.
#[cfg_attr(windows, allow(dead_code))]
pub fn unix_default_program(shell: Option<String>, args: &[String]) -> (String, Vec<String>) {
    (shell.unwrap_or_else(|| "/bin/sh".into()), args.to_vec())
}

/// The program's own title: its OSC title, unless that is empty or blank,
/// or, where programs' paths are Windows paths (`style`), a title the
/// console built from a program's path (`is_console_title`). When
/// there is none, a zone's title needs the foreground process's name
/// ([`terminal_automatic_title`]). Callers pass
/// [`LOCAL_PATH_STYLE`](crate::terminal::process::LOCAL_PATH_STYLE).
pub fn program_title(osc_title: Option<&str>, style: PathStyle) -> Option<&str> {
    // A console host's default title is a Windows program's path.
    let console_titles = match style {
        PathStyle::Windows => true,
        PathStyle::Posix => false,
    };
    osc_title.filter(|t| !t.trim().is_empty() && !(console_titles && is_console_title(t)))
}

/// Automatic title for a zone: the program's own title ([`program_title`]),
/// else the foreground process's name (`process_name`, which the caller
/// looks up only when there is no program title), else the profile name.
pub fn terminal_automatic_title(
    osc_title: Option<&str>,
    profile_name: &str,
    style: PathStyle,
    process_name: Option<String>,
) -> String {
    match program_title(osc_title, style) {
        Some(title) => title.to_string(),
        None => process_name.unwrap_or_else(|| profile_name.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    #[test]
    fn editor_runs_through_cmd_with_the_path_quoted() {
        let path = r"C:\Users\me\App Data\brindle\config.toml";
        // The server passes the tail after `/S` as written.
        let cmd = |tail: &str| {
            (
                "cmd.exe".to_string(),
                ["/D", "/S", "/C", tail].map(String::from).to_vec(),
            )
        };
        assert_eq!(
            windows_editor_command(None, Some("code -w"), path),
            cmd(r#""code -w "C:\Users\me\App Data\brindle\config.toml"""#)
        );
        assert_eq!(
            windows_editor_command(
                Some(r#""C:\Program Files\Vim\gvim.exe""#),
                Some("code -w"),
                path
            ),
            cmd(r#"""C:\Program Files\Vim\gvim.exe" "C:\Users\me\App Data\brindle\config.toml"""#)
        );
        assert_eq!(
            windows_editor_command(Some(" "), None, r"C:\c.toml"),
            cmd(r#""notepad.exe "C:\c.toml"""#)
        );
    }

    #[test]
    fn the_unix_editor_is_visual_then_editor_then_nano() {
        let sh = |script: &str| {
            (
                "/bin/sh".to_string(),
                vec!["-c".to_string(), script.to_string()],
            )
        };
        let path = "/home/u/.config/brindle/config.toml";
        assert_eq!(
            unix_editor_command(Some("vim"), Some("code -w"), path),
            sh("vim '/home/u/.config/brindle/config.toml'")
        );
        assert_eq!(
            unix_editor_command(None, Some("code -w"), path),
            sh("code -w '/home/u/.config/brindle/config.toml'")
        );
        assert_eq!(
            unix_editor_command(None, None, path),
            sh("nano '/home/u/.config/brindle/config.toml'")
        );
        // The path is quoted for the shell.
        assert_eq!(
            unix_editor_command(Some("vi"), None, "/a b/c'd"),
            sh("vi '/a b/c'\\''d'")
        );
        // An empty $VISUAL is used as given, as it always was.
        assert_eq!(
            unix_editor_command(Some(""), Some("vim"), "/c"),
            sh(" '/c'")
        );
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("/a b/c'd"), "'/a b/c'\\''d'");
    }

    #[test]
    fn console_default_titles() {
        // The console host's default, the program's path, and cmd's title
        // while it runs a command, built on whatever title it started with.
        for console in [
            r"C:\Program Files\PowerShell\7\pwsh.exe",
            r"C:\WINDOWS\SYSTEM32\CMD.EXE",
            r"\\server\tools\make.exe",
            r"C:\WINDOWS\system32\cmd.exe - python",
            r"C:\Program Files\PowerShell\7\pwsh.exe - python",
            "C:/tools/cmd.exe - ping -n 3 x",
        ] {
            assert!(is_console_title(console), "{console}");
        }
        // Anything else is the program's own.
        for own in [
            "vim",
            r"Administrator: C:\Program Files\PowerShell\7\pwsh.exe",
            r"C:\src - nvim",
            r"C:\tools\app.exe.config",
            r"C:\tools\app.exe --flag",
            "c:",
        ] {
            assert!(!is_console_title(own), "{own}");
        }
    }

    /// The default program for `PATH` entries `dirs` when the only files are
    /// `files`, each written as `<dir>/<name>` and built with `join`.
    fn default_with(
        dirs: &[&str],
        files: &[(&str, &str)],
        comspec: Option<&str>,
    ) -> (String, Vec<String>) {
        let dirs: Vec<PathBuf> = dirs.iter().map(PathBuf::from).collect();
        let files: Vec<PathBuf> = files
            .iter()
            .map(|(dir, name)| Path::new(dir).join(name))
            .collect();
        windows_default_program(dirs, comspec, |path: &Path| {
            files.iter().any(|file| file == path)
        })
    }

    fn found(dir: &str, name: &str) -> (String, Vec<String>) {
        (
            Path::new(dir).join(name).display().to_string(),
            vec!["-NoLogo".to_string()],
        )
    }

    #[test]
    fn default_program_prefers_pwsh_in_any_directory_then_powershell() {
        let cmd = Some(r"C:\Windows\system32\cmd.exe");
        let dirs = ["a", "b", "c"];
        // pwsh anywhere on PATH wins over an earlier powershell.
        assert_eq!(
            default_with(&dirs, &[("a", "powershell.exe"), ("b", "pwsh.exe")], cmd),
            found("b", "pwsh.exe")
        );
        // PATH order within each program.
        assert_eq!(
            default_with(&dirs, &[("c", "pwsh.exe"), ("b", "pwsh.exe")], cmd),
            found("b", "pwsh.exe")
        );
        assert_eq!(
            default_with(
                &dirs,
                &[
                    ("a", "notepad.exe"),
                    ("c", "powershell.exe"),
                    ("b", "powershell.exe")
                ],
                None
            ),
            found("b", "powershell.exe")
        );
        // A file in a directory that isn't on PATH doesn't count.
        assert_eq!(
            default_with(&dirs, &[("d", "pwsh.exe"), ("c", "powershell.exe")], None),
            found("c", "powershell.exe")
        );
    }

    #[test]
    fn default_program_falls_back_to_comspec_then_cmd() {
        let none = [("a", "notepad.exe")];
        assert_eq!(
            default_with(&["a"], &none, Some(r"C:\tcc\tcc.exe")),
            (r"C:\tcc\tcc.exe".to_string(), vec![])
        );
        assert_eq!(
            default_with(&["a"], &none, Some(" ")),
            ("cmd.exe".to_string(), vec![])
        );
        assert_eq!(
            default_with(&["a"], &none, None),
            ("cmd.exe".to_string(), vec![])
        );
        assert_eq!(
            default_with(&[], &[("a", "pwsh.exe")], None),
            ("cmd.exe".to_string(), vec![])
        );
    }

    #[test]
    fn the_default_program_is_shell_as_given_else_bin_sh() {
        let args = ["-l".to_string()];
        assert_eq!(
            unix_default_program(Some("/usr/bin/fish".into()), &args),
            ("/usr/bin/fish".to_string(), args.to_vec())
        );
        assert_eq!(
            unix_default_program(None, &args),
            ("/bin/sh".to_string(), args.to_vec())
        );
        // An empty `$SHELL` is passed on as it is, as before.
        assert_eq!(
            unix_default_program(Some(String::new()), &[]),
            (String::new(), Vec::new())
        );
    }

    /// The program's own title is its OSC title when that has text, with
    /// either path style.
    #[test]
    fn a_programs_own_title_is_not_empty_or_blank() {
        for style in [PathStyle::Posix, PathStyle::Windows] {
            assert_eq!(
                program_title(Some("vim: Cargo.toml"), style),
                Some("vim: Cargo.toml"),
                "{style:?}"
            );
            assert_eq!(
                program_title(Some("  padded  "), style),
                Some("  padded  "),
                "{style:?}"
            );
            assert_eq!(program_title(Some(""), style), None, "{style:?}");
            assert_eq!(program_title(Some(" \t "), style), None, "{style:?}");
            assert_eq!(program_title(None, style), None, "{style:?}");
        }
    }

    /// A zone's automatic title: the program's own title, else the
    /// foreground process's name, else the profile's name.
    #[test]
    fn the_automatic_title_is_the_programs_then_the_process_then_the_profile() {
        let htop = || Some("htop".to_string());
        for style in [PathStyle::Posix, PathStyle::Windows] {
            assert_eq!(
                terminal_automatic_title(Some("vim: Cargo.toml"), "Shell", style, htop()),
                "vim: Cargo.toml"
            );
            assert_eq!(
                terminal_automatic_title(None, "Shell", style, htop()),
                "htop"
            );
            assert_eq!(
                terminal_automatic_title(Some("  "), "Shell", style, htop()),
                "htop"
            );
            assert_eq!(
                terminal_automatic_title(None, "Shell", style, None),
                "Shell"
            );
            assert_eq!(
                terminal_automatic_title(Some(""), "Shell", style, None),
                "Shell"
            );
        }
    }

    #[test]
    fn a_console_title_is_dropped_only_for_windows_paths() {
        let console = r"C:\WINDOWS\system32\cmd.exe - python";
        // A console host's title names no program: the foreground process
        // stands in for it, else the profile.
        assert_eq!(program_title(Some(console), PathStyle::Windows), None);
        assert_eq!(
            terminal_automatic_title(
                Some(console),
                "Shell",
                PathStyle::Windows,
                Some("python".into())
            ),
            "python"
        );
        assert_eq!(
            terminal_automatic_title(Some(console), "Shell", PathStyle::Windows, None),
            "Shell"
        );
        // Where programs' paths aren't Windows paths, the same text is the
        // program's own title.
        assert_eq!(
            program_title(Some(console), PathStyle::Posix),
            Some(console)
        );
        assert_eq!(
            terminal_automatic_title(
                Some(console),
                "Shell",
                PathStyle::Posix,
                Some("python".into())
            ),
            console
        );
    }
}
