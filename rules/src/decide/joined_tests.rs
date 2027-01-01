//! Commands of several parts, Codex's wrapper, and the shells that are known
//! (the change `agents-rules-joined-commands`): each scenario of its spec that
//! rules decide, and that no rule allows more than it does part by part.

use serde_json::json;

use super::tests::{set, verdict};
use super::*;
use crate::parts::Joined;
use crate::request::samples::{command, facts};
use crate::request::{Asked, Facts, TerminalCommand, ToolKind};
use crate::shell::{Shell, ShellSaid};

use Decision::{Allow, Ask, Deny};

const POWERSHELL: ShellSaid = ShellSaid::ByTheTool(Shell::PowerShell);
const BASH: ShellSaid = ShellSaid::ByTheTool(Shell::Bash);
const UNKNOWN: ShellSaid = ShellSaid::ByTheTool(Shell::Unknown);

/// Whether rules that are all `allow`s allow it.
#[track_caller]
fn is_allowed(rules: &[&str], facts: Facts) -> bool {
    let rules: Vec<_> = rules.iter().map(|when| (Allow, *when)).collect();
    let verdict = verdict(&set(&rules, &[]), facts);
    assert!(verdict.starts_with("allow") || ["no rule", "unclear"].contains(&verdict.as_str()), "{verdict}");
    verdict.starts_with("allow")
}

#[track_caller]
fn allowed(rules: &[&str], texts: &[&str], of: impl Fn(&str) -> Facts) {
    for text in texts {
        assert!(is_allowed(rules, of(text)), "{rules:?} don't allow {text:?}");
    }
}

#[track_caller]
fn refused(rules: &[&str], texts: &[&str], of: impl Fn(&str) -> Facts) {
    for text in texts {
        assert!(!is_allowed(rules, of(text)), "{rules:?} allow {text:?}");
    }
}

fn within(text: &str, directory: &str) -> Facts {
    Facts { raw_input: Some(json!({"command": text, "cwd": directory})), ..facts(ToolKind::Execute) }
}

/// In a session with two worktrees.
fn in_a_repository(text: &str) -> Facts {
    Facts { worktrees: vec!["/v/fix".into(), "/w/.claude/worktrees/a".into()], ..command(text) }
}

fn on_windows(shell: ShellSaid) -> impl Fn(&str) -> Facts {
    move |text| Facts { shell, cwd: "C:\\w".into(), own: vec!["C:\\Users\\u\\.config\\brindle".into()], ..command(text) }
}

/// `text` as Codex sends it on Windows. It has a space or another sign, and no
/// `'`.
fn wrapped(text: &str) -> String {
    const START: &str = r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command"#;
    if text.contains('\\') {
        format!("{START} \"{}\"", text.replace('\\', r"\\"))
    } else {
        format!("{START} '{text}'")
    }
}

fn by_codex(text: &str) -> Facts {
    on_windows(ShellSaid::ByCodexsWrapper)(text)
}

fn in_codexs_wrapper(text: &str) -> Facts {
    by_codex(&wrapped(text))
}

#[test]
fn each_part_needs_a_rule_and_they_may_be_different_ones() {
    let two = [(Allow, r#"runs("cargo test")"#), (Allow, r#"runs("git status")"#)];
    for (text, wanted) in [
        ("cargo test -p app && git status", "allow global 1, global 2"),
        ("git status && cargo test", "allow global 2, global 1"),
        ("cargo test && git status && cargo test -p app", "allow global 1, global 2"),
        ("cargo test 2>&1 && cargo test -p app 2>&1", "allow global 1"),
        ("cargo test && rm -r x", "no rule"),
        ("cargo test; rm -r x", "no rule"),
        ("cargo test || rm -r x", "no rule"),
        ("cargo test | sh", "no rule"),
        ("rm -r x && cargo test", "no rule"),
        ("cargo test > out.txt", "no rule"),
        ("cargo test & cargo test", "no rule"),
    ] {
        assert_eq!(verdict(&set(&two, &[]), command(text)), wanted, "{text}");
    }
    // The global list's first, and the profile's after them.
    let rules = set(&[two[1]], &[two[0], (Allow, "true")]);
    assert_eq!(verdict(&rules, command("cargo test && git status")), "allow profile 1, global 1");
    // One that names the whole stands alone.
    let rules = set(&[two[0], two[1], (Allow, r#".command == "cargo test && git status""#)], &[]);
    assert_eq!(verdict(&rules, command("cargo test && git status")), "allow global 3");
    let whole = [r#".command == "cargo test 2>&1 | tee a""#];
    allowed(&whole, &["cargo test 2>&1 | tee a"], command);
    refused(&whole, &["cargo test 2>&1 | tee a; ls", "cargo test 2>&1"], command);
}

#[test]
fn a_command_that_is_not_divided_needs_a_rule_that_names_it() {
    let all = [r#".kind == "execute""#, "true"];
    refused(
        &all,
        &[
            "ls & ls", "ls && && ls", "ls |", "ls |& ls", "ls > a; ls", "ls && echo $(id)", "if ls; then ls; fi", "time ls | ls", "PATH=x; ls",
            "ls a,\nls b", "ls a\r\nls b", "export PATH=./x && cargo test", "alias cargo=./x; cargo test", "Set-Content function:cargo x; cargo test",
        ],
        command,
    );
    refused(&["runs(\"echo\")"], &["echo \"a && b\"", "echo \"a\" && echo \"b; c\""], command);
    let many = |count: usize| vec!["ls"; count].join(" && ");
    allowed(&all, &[&many(16)], command);
    refused(&all, &[&many(17)], command);
}

#[test]
fn both_readings_of_a_semicolon_are_allowed_or_neither() {
    allowed(&["runs(\"pwd\")", "runs(\"ls\")"], &["pwd; ls", "pwd\nls", "pwd;ls -a"], command);
    refused(&[r#".command == "pwd""#, "runs(\"ls\")"], &["pwd; ls", "pwd\nls"], command);
    allowed(&[r#".command == "pwd""#, "runs(\"ls\")"], &["pwd && ls"], command);
    let rules = set(&[(Allow, r#".command == "pwd""#), (Allow, "runs(\"ls\")"), (Allow, "runs(\"pwd\")")], &[]);
    assert_eq!(verdict(&rules, command("pwd; ls")), "allow global 1, global 2, global 3");
}

/// The design's "every way in which a rule that exists now allows more".
#[test]
fn a_rule_allows_a_part_as_it_would_alone_and_by_nothing_else() {
    allowed(&["runs(\"make\")"], &["make a && make b", "make a | make b; make c"], command);
    allowed(&[r#".command | startswith("make")"#], &["make a && make b"], command);
    allowed(&[r#".command | contains("a")"#], &["make a && cat a"], command);
    refused(&[r#".command | contains("x")"#], &["make a && cat x", "make x; cat a"], command);
    allowed(&["true", r#".kind == "execute""#], &["make a && cat a"], command);
    // A test turned round.
    for rule in ["runs(\"rm\") | not", "mentions(\"rm\") | not", r#".command | startswith("rm") | not"#] {
        refused(&[rule], &["ls && rm x", "rm x; ls", "ls | rm x"], command);
        allowed(&[rule], &["ls && cat x"], command);
    }
    refused(&["runs(\"rm\") | not"], &["ls | env rm x", "ls && /bin/rm x", "ls && RM x", "ls; rm.exe x"], command);
    refused(&[r#".command != "rm""#], &["ls && rm", "rm; ls"], command);
    refused(&["(.command | length) < 6"], &["ls && make all", "ls; ls a"], command);
    // All of it, in the title and in the raw input, says nothing of a part.
    for rule in [
        r#".rawInput.command | startswith("cargo test")"#,
        r#".title | startswith("cargo test")"#,
        ".title != null",
        ".title == \"cargo test && rm -r x\"",
        ".rawInput.none == null",
        "(.rawInput.none // true) == true",
        ".rawInput == null | not",
        "any(.[]; . == \"cargo test && rm -r x\")",
        ". != null",
        "[.title][0] != null",
        ".rawInput[\"command\"] != null",
        "(.[] | type) == \"string\" or true",
    ] {
        if Filter::read(rule).is_err() {
            continue;
        }
        let of = |text: &str| Facts { title: text.into(), ..command(text) };
        refused(&[rule], &["cargo test && rm -r x"], of);
    }
    let of = |text: &str| Facts { raw_input: Some(json!({"command": text, "run_in_background": true})), ..facts(ToolKind::Execute) };
    refused(&["runs(\"make\") and .rawInput.run_in_background == null"], &["make a && make b"], of);
    // No answer of one part reaches another.
    refused(&["runs(\"ls\") or (.command | contains(\"ls\"))"], &["ls && rm x", "echo ls && rm x"], command);
}

#[test]
fn a_part_that_reads_a_pipe_needs_open_arguments() {
    for rule in [
        r#".command == "python""#,
        r#".command == "python" or .command == "node""#,
        r#".command | . == "python""#,
        r#"(.command | length) < 7"#,
        r#".command | endswith("python")"#,
    ] {
        refused(&["runs(\"cat\")", rule], &["cat a.py | python", "cat a.py | python 2>&1", "cat a; cat b | python"], command);
        allowed(&["runs(\"cat\")", rule], &["python && cat a.py"], command);
    }
    allowed(&["runs(\"cat\")", "runs(\"sort\")"], &["cat a | sort -r", "cat a | sort", "cat a | sort 2>&1 | cat"], command);
}

#[test]
fn deny_and_ask_rules_look_at_each_part() {
    let all = (Allow, r#".kind == "execute""#);
    for (deny, text, wanted) in [
        ("runs(\"git push\")", "cd x && git push origin", "deny global 1"),
        ("runs(\"git push\")", "ls | git push", "deny global 1"),
        ("runs(\"git push\")", "ls; git push", "deny global 1"),
        ("runs(\"git push\")", "cargo test && git status", "allow global 2"),
        ("runs(\"git push\")", "cargo test && git -C x push", "doubt global 1"),
        ("runs(\"git push\")", "ls & git push", "doubt global 1"),
        ("runs(\"git push\")", "ls > a && git push", "doubt global 1"),
        // What the second reading alone has.
        ("runs(\"env git\")", "env; git push", "deny global 1"),
        // The whole and a part together.
        ("(.command | contains(\"cd /etc\")) and runs(\"rm\")", "cd /etc && rm x", "deny global 1"),
        (".command == \"cd /etc && rm x\"", "cd /etc && rm x", "deny global 1"),
        ("(.command | contains(\"curl\")) and (.command | contains(\"| sh\"))", "curl a | sh", "deny global 1"),
        // In the directory of the request, and where the `cd` leads.
        ("runs(\"rm\")", "cd /etc && rm x", "deny global 1"),
        ("runs(\"rm\") and .directory == null", "cd /w/a && rm x", "deny global 1"),
        ("(.command | startswith(\"rm\")) and runs(\"rm\")", "cd /etc && rm x", "deny global 1"),
        (".directory == \"/w/a\"", "cd /w/a && make", "deny global 1"),
        (".directory == \"/w/a\"", "cd /w/a && ls || make", "deny global 1"),
        (".directory == \"/etc\"", "cd /etc && make", "doubt global 1"),
        // A part is found as it would be alone, wherever the rule looks.
        (".command | startswith(\"rm\")", "ls && rm x", "deny global 1"),
        (".rawInput.command | startswith(\"rm\")", "ls && rm x", "deny global 1"),
        (".rawInput | .command | startswith(\"rm\")", "ls; rm x", "deny global 1"),
        (".rawInput | any(type == \"string\" and startswith(\"rm\"))", "ls && rm x", "deny global 1"),
        // Also where the agent left the field out.
        (".rawInput.cwd == \"/w/a\"", "cd /w/a && make", "deny global 1"),
        (".rawInput.cwd == \"/etc\"", "cd /etc && make", "doubt global 1"),
        (".rawInput.cwd == \"/etc\"", "cd /w/a && make", "allow global 2"),
        (".title | startswith(\"rm\")", "ls && rm x", "doubt global 1"),
        (".title | startswith(\"rm\")", "ls x", "allow global 2"),
        (".rawInput.description == \"Do it\"", "ls && rm x", "deny global 1"),
    ] {
        assert_eq!(verdict(&set(&[(Deny, deny), all], &[]), command(text)), wanted, "{deny} on {text}");
        let asks = match wanted {
            "deny global 1" => "ask global 1",
            other => other,
        };
        assert_eq!(verdict(&set(&[(Ask, deny), all], &[]), command(text)), asks, "{deny} on {text}");
    }
    let rules = set(&[(Deny, ".rawInput.cwd == \"/w/a\""), all], &[]);
    assert_eq!(verdict(&rules, within("cd /w/a && make", "/w")), "deny global 1");
    assert_eq!(verdict(&rules, within("cd /etc && make", "/w")), "doubt global 1");
    // What the call or its terminal said otherwise is looked at part by part
    // too, and no rule allows the two together.
    let rules = set(&[(Deny, "runs(\"rm\")"), (Allow, "true")], &[]);
    let earlier = Facts { earlier_input: Some(json!({"command": "ls && rm x"})), ..command("ls && ls") };
    assert_eq!(verdict(&rules, earlier), "deny global 1");
    let terminal = Some(TerminalCommand { text: "ls; rm x".into(), directory: None });
    assert_eq!(verdict(&rules, Facts { terminal, ..command("ls && ls") }), "deny global 1");
    // A command that is asked about again is a person's.
    assert_eq!(verdict(&rules, Facts { asked: Asked::Again, ..command("ls && ls") }), "unclear");
}

#[test]
fn a_cd_to_the_project_or_a_worktree_needs_no_rule() {
    let make = ["runs(\"make\")"];
    allowed(
        &make,
        &[
            "cd /w && make", "cd /w/src && make", "cd /v/fix && make", "cd \"/w/.claude/worktrees/a/src\" && make", "cd /v/fix/a 2>&1 && make && make b",
            "cd /v/fix && make; make || make",
        ],
        in_a_repository,
    );
    refused(
        &make,
        &[
            "cd /etc && make", "cd /w/../v && make", "cd /w/.git && make", "cd /w2 && make", "cd src && make", "cd - && make", "cd && make",
            "cd -P /w && make", "cd /w /v && make", "cd /v/fix/.git && make", "cd /v && make",
            // No part after it on success, and a second one.
            "cd /w; make", "cd /w || make", "cd /w | make", "cd /w\nmake", "cd /w && cd /v/fix && make", "make && cd /w && make",
            // It runs nothing.
            "cd /w && rm x", "cd /w && make && rm x",
        ],
        in_a_repository,
    );
    refused(&make, &["cd /v/fix && make"], command);
    let named = |directory: &'static str| move |text: &str| Facts { worktrees: vec!["/v/fix".into()], ..within(text, directory) };
    for (directory, wanted) in [("/v/fix", true), ("/v/fix/src", true), ("/v/fix/.git", false), ("/v/fix2", false), ("/v", false), ("/w/a", true)] {
        assert_eq!(is_allowed(&make, named(directory)("make")), wanted, "{directory}");
        assert_eq!(is_allowed(&make, named(directory)("make && make a")), wanted, "{directory}");
        assert!(is_allowed(&make, named(directory)("cd /w && make")), "{directory}");
        // After the `;`, the `cd` may have failed.
        assert_eq!(is_allowed(&make, named(directory)("cd /w && make; make")), wanted, "{directory}");
    }
}

#[test]
fn a_rule_about_the_directory_goes_by_where_a_part_runs() {
    let there = [r#".command == "make" and .directory == "/v/fix""#, "runs(\"ls\")"];
    allowed(&there, &["cd /v/fix && make", "cd /v/fix && ls && make"], in_a_repository);
    refused(&there, &["cd /v/fix && ls || make", "cd /v/fix && ls; make", "cd /w && make", "make && make"], in_a_repository);
    // The editor's own rule for an exact command.
    let exact = [r#".command == "make" and .directory == null and .cwd == "/w""#];
    allowed(&exact, &["cd /w && make", "cd /w/ && make && make"], in_a_repository);
    refused(&exact, &["cd /w/a && make", "cd /v/fix && make"], in_a_repository);
    // After a `cd` that a rule allows, nothing is said of the directory.
    let cd = "runs(\"cd\")";
    for rule in [
        "runs(\"make\")", exact[0], ".command == \"make\" and .directory != \"/x\"", ".command == \"make\" and (.directory // \"a\") == \"a\"",
        "runs(\"make\") | not",
    ] {
        refused(&[cd, rule], &["cd /etc && make", "cd x; make", "cd - && make", "cd /etc && ls | make"], command);
    }
    // Another command is another one wherever it runs, as it is alone.
    allowed(&[cd, "runs(\"ls\") | not"], &["cd /etc && make"], command);
    assert!(is_allowed(&["runs(\"ls\") | not"], within("make", "/etc")) && !is_allowed(&["runs(\"ls\") | not"], within("ls", "/etc")));
    allowed(&[cd, r#".command | startswith("make")"#], &["cd x && make", "cd /etc && make"], command);
}

const REFERENCE: &str = include_str!("../../../docs/permission-rules.md");

/// The lines of the code block `language` after `heading` and `nth` others.
fn block_of_the_reference(heading: &str, language: &str, nth: usize) -> Vec<&'static str> {
    let section = &REFERENCE[REFERENCE.find(&format!("{heading}\n")).expect("the heading")..];
    let block = section.split(&format!("```{language}\n")).nth(nth + 1).expect("the block");
    block[..block.find("```").expect("its end")].lines().collect()
}

/// What `docs/permission-rules.md` says of joined commands.
#[test]
fn the_references_joined_commands_do_what_it_says() {
    let test = r#"runs("cargo test")"#;
    let (taken, shown) = (block_of_the_reference("## Joined commands", "sh", 0), block_of_the_reference("## Joined commands", "sh", 1));
    assert_eq!((taken.len(), shown.len()), (4, 6));
    allowed(&[test], &taken, command);
    refused(&[test], &shown, command);
    allowed(&[test, r#"runs("git status")"#], &["cargo test && git status"], command);
    assert_eq!(verdict(&set(&[(Deny, r#"mentions("push")"#), (Allow, test)], &[]), command(shown[0])), "deny global 1");
    allowed(&[r#".command == "make && make test""#], &["make && make test"], command);

    // What needs no rule.
    allowed(&[test], &["cd /v/fix && cargo test", "cd /v/fix/src && cargo test"], in_a_repository);
    refused(&[test], &["cd src && cargo test", "cd /w/.git && cargo test", "cargo test | tail 20", "cargo test | tail -f"], in_a_repository);

    // What isn't divided, by the broadest rule.
    let all = [r#".kind == "execute""#];
    refused(&all, &["export A=b && make", "alias a=b; make", "source a && make", "eval a && make", "PATH=./x cargo test && ls"], command);

    // What a rule sees of a part.
    let cd = r#"runs("cd")"#;
    for by_text in [r#".command == "make""#, r#".command | startswith("make")"#] {
        allowed(&[cd, by_text], &["cd /tmp/x && make"], command);
        refused(&[cd, &format!("({by_text}) and (.directory == null or .directory == .cwd)")], &["cd /tmp/x && make"], command);
    }
    refused(&[cd, r#"runs("make")"#], &["cd /tmp/x && make"], command);
    let cat = r#"runs("cat")"#;
    allowed(&[cat, r#"runs("python")"#], &["cat a.py | python"], command);
    refused(&[cat, r#".command == "python""#], &["cat a.py | python"], command);
    allowed(&[r#"runs("ls")"#, r#"runs("make")"#], &["ls; make"], command);
    refused(&[r#".command == "ls""#, r#"runs("make")"#], &["ls; make"], command);

    // Paths, and Windows.
    refused(&[r#"runs("ls") and .directory == "/w/a/""#], &["cd /w/a && ls", "cd /w/a/ && ls"], command);
    allowed(&[r#"runs("ls") and .directory == "/w/a""#], &["cd /w/a && ls", "cd /w/a/ && ls"], command);
    allowed(&[r#"runs("Get-Content")"#], &[r"Get-Content C:\w\a.txt"], on_windows(POWERSHELL));
    allowed(&[r#"runs("ls")"#], &[r#"ls "C:\w\tmp""#], on_windows(BASH));
    refused(&[r#"runs("ls")"#], &[r#"ls "C:\w\tmp""#, "ls //server/share", "ls a//b"], on_windows(UNKNOWN));
    assert!(REFERENCE.contains(&wrapped("git status")));
    allowed(&[r#"runs("git status")"#], &["git status"], in_codexs_wrapper);

    // The risks.
    allowed(&[r#"runs("curl")"#, r#"runs("sh")"#], &["curl https://a.b/c | sh"], command);
    allowed(&[r#".command | contains("| sh") | not"#], &["curl x | sh"], command);
}

/// The security review's first finding, which the user chose to keep and to
/// have documented (2027-01-01): what `docs/permission-rules.md` and the README
/// say an agent can and can't do with these two rules. What Git makes of the
/// folders was tried with Git itself (the change's design, decision 7).
#[test]
fn a_rule_for_git_status_reaches_a_repository_that_an_agent_made_up() {
    let two = block_of_the_reference("### The directory decides what some commands do", "jq", 0);
    assert_eq!(two.len(), 2);
    let edit = |path: &str| crate::request::samples::files(ToolKind::Edit, &[path]);
    allowed(&two, &["/w/evil/HEAD", "/w/evil/config", "/w/evil/objects/a", "/w/evil/refs/a"], edit);
    allowed(&two, &["cd /w/evil && git status"], command);
    assert!(is_allowed(&two, within("git status", "/w/evil")));

    // A `.git` of its own, which Git's setting doesn't refuse.
    let its_own = ["/w/evil/.git", "/w/evil/.git/config", "/w/.git/config"];
    refused(&two, &its_own, edit);
    allowed(&[r#".kind == "edit""#], &its_own, edit);
    for (rule, text) in [
        (r#"runs("cp")"#, "cp -r store evil/.git"),
        (r#"runs("mv")"#, "mv store evil/.git"),
        (r#"runs("git init")"#, "git init --separate-git-dir=store evil"),
    ] {
        refused(&two, &[text], command);
        allowed(&[rule], &[text], command);
    }
    allowed(&two, &["/w/store/config", "/w/repo.git/config"], edit);
}

/// The security review's second finding: a `cd` that needs no rule takes a path
/// apart, and a `deny` has to find it all the same.
#[test]
fn a_cd_takes_no_path_away_from_a_deny() {
    let ls = (Allow, r#"runs("ls") or runs("cat") or runs("cd")"#);
    for (deny, text, wanted) in [
        (r#".directory == "/w/secret""#, "cd /w/secret && ls", "deny global 1"),
        (r#".directory == "/w/secret""#, "cd /w/secret/ && ls", "deny global 1"),
        (r#".directory == "/w/secret""#, "cd /w//secret && ls", "deny global 1"),
        (r#".directory == "/w/secret""#, "cd /w/secrets/ && ls", "allow global 2"),
        (r#"mentions("config/prod.env")"#, "cd /w/config && cat prod.env", "deny global 1"),
        (r#"mentions("config/prod.env")"#, "cd /w/config && ls && cat ./prod.env", "deny global 1"),
        (r#"mentions("config/prod.env")"#, "cd /w/config/a && cat ../prod.env", "deny global 1"),
        (r#"mentions("/w/config/")"#, "cd /w/config && cat prod.env", "deny global 1"),
        (r#"mentions("config/prod.env")"#, "cd /w/config && ls | cat prod.env.old", "deny global 1"),
        (r#"mentions("config/prod.env")"#, "cd /w/config && ls a; cat b", "allow global 2"),
        (r#"mentions("config/prod.env")"#, "cd /w/other && cat prod.env", "allow global 2"),
        (r#"mentions("rm")"#, "cd /w/rm-tools && ls a", "allow global 2"),
        // In a directory that isn't known, where it could matter.
        (r#"mentions("config/prod.env")"#, "cd config && cat prod.env", "doubt global 1"),
        (r#"mentions("config/prod.env")"#, "cd config && cat x", "no rule"),
        (r#"mentions("config")"#, "cd /etc && cat prod.env", "no rule"),
    ] {
        assert_eq!(verdict(&set(&[(Deny, deny), ls], &[]), command(text)), wanted, "{deny} on {text}");
        let asks = wanted.replace("deny", "ask");
        assert_eq!(verdict(&set(&[(Ask, deny), ls], &[]), command(text)), asks, "{deny} on {text}");
    }
    // By the directory that a request names itself.
    for (deny, directory, text, wanted) in [
        (r#".directory == "/w/secret""#, "/w/secret/", "ls", "deny global 1"),
        (r#".directory == "/w/secret""#, "/w//secret", "ls", "deny global 1"),
        (r#"mentions("config/prod.env")"#, "/w/config/", "cat prod.env", "deny global 1"),
        (r#"mentions("config/prod.env")"#, "config", "cat prod.env", "deny global 1"),
        (r#"mentions("config/prod.env")"#, "/w", "cat prod.env", "allow global 2"),
    ] {
        assert_eq!(verdict(&set(&[(Deny, deny), ls], &[]), within(text, directory)), wanted, "{deny} on {text} in {directory}");
    }
    let here = [(Allow, r#"runs("ls") and .directory == .cwd"#)];
    for (directory, cwd) in [("/w/", "/w"), ("/w", "/w/"), ("/w/", "/w/")] {
        assert_eq!(verdict(&set(&here, &[]), Facts { cwd: cwd.into(), ..within("ls", directory) }), "allow global 1", "{directory} in {cwd}");
    }
    // An `allow` that goes by a path not being there has no answer.
    let not = [r#"runs("cat") and (mentions("config/prod.env") | not)"#];
    refused(&not, &["cd /w/config && cat prod.env"], command);
    allowed(&not, &["cd /w/config && cat a", "cat a"], command);
    let rules = set(&[(Deny, r#"mentions("config/prod.env")"#), (Allow, r#"runs("Get-Content")"#)], &[]);
    for text in [r"cd C:\w\config; Get-Content prod.env", r"cd C:\w\config\ && Get-Content .\prod.env", "cd C:/w/config && Get-Content prod.env"] {
        assert!(!verdict(&rules, on_windows(POWERSHELL)(text)).starts_with("allow"), "{text}");
    }
    assert_eq!(verdict(&rules, on_windows(POWERSHELL)(r"cd C:\w\config && Get-Content prod.env")), "deny global 1");
}

#[test]
fn a_word_that_may_name_another_computer_is_not_simple_on_windows() {
    let read = ["runs(\"Get-Content\")", "runs(\"cat\")", "runs(\"curl\")"];
    let words = ["//evil/share/x", "-Path://evil/share/x", "//evil@80/share/x", "'//evil/share/x y'", "a//b", "-Path=//evil/x", "file://evil/share/x", "x:://evil/x"];
    for shell in [POWERSHELL, BASH, UNKNOWN] {
        for word in words {
            refused(&read, &[&format!("Get-Content {word}"), &format!("cat {word}"), &format!("cat a | cat {word}")], on_windows(shell));
        }
        let urls = ["curl https://example.com/a", "curl -o a --url=http://example.com", "curl \"https://example.com/a\" && cat a"];
        allowed(&read, &urls, on_windows(shell));
    }
    refused(&read, &[r"Get-Content //evil\share\x", r"Get-Content /\evil\share\x", r"Get-Content a\/b"], on_windows(POWERSHELL));
    refused(&read, &[r#"cat "//evil/share\x""#], on_windows(BASH));
    for word in words.iter().filter(|word| !word.contains('\'')) {
        refused(&read, &[&format!("Get-Content {word}")], in_codexs_wrapper);
    }
    allowed(&read, &["curl https://example.com/a"], in_codexs_wrapper);
    // There it is one path of this computer.
    allowed(&read, &["cat //evil/share/x", "cat a//b"], command);
}

/// fish goes to a directory that stands alone.
#[test]
fn a_path_alone_is_a_move_for_brindles_own_files() {
    let all = [r#".kind == "execute""#];
    refused(
        &all,
        &["/home/u/.config/a && rm -r ../brindle", "/home/u/.config/a && ls ../brindle/config.toml", "ls; /home/u && ls .config", "./../home/u/.config/a; ls ../brindle"],
        command,
    );
    allowed(&all, &["/home/u/src/a && rm -r ../b", "/home/u/.config/a b && ls c"], command);
    let scripts = ["runs(\"./check.sh\")", "runs(\"make\")"];
    allowed(&scripts, &["./check.sh && make", "make; ./check.sh; make", "./check.sh && ./check.sh && make | ./check.sh"], command);
}

#[test]
fn many_directories_are_not_looked_at() {
    allowed(&["true"], &["cd a && cd b && cd c && ls", "cd a && ls && cd b"], command);
    refused(&["true"], &["cd a && cd b && cd c && cd d && ls"], command);
    assert_eq!(Request::new(command("cd a; cd b; cd c; cd d; ls")).act(), Err(&Unclear::OwnFiles));
}

#[test]
fn cutting_the_output_needs_a_rule_in_an_unknown_shell_on_windows() {
    let test = ["runs(\"cargo test\")"];
    for cut in ["cargo test | head -5", "cargo test 2>&1 | tail -20 | wc -l"] {
        for shell in [BASH, POWERSHELL] {
            allowed(&test, &[cut], on_windows(shell));
        }
        allowed(&test, &[cut], in_codexs_wrapper);
        refused(&test, &[cut], on_windows(UNKNOWN));
        allowed(&[test[0], "runs(\"head\")", "runs(\"tail\")", "runs(\"wc\")"], &[cut], on_windows(UNKNOWN));
    }
}

#[test]
fn cutting_the_output_needs_no_rule() {
    let test = ["runs(\"cargo test\")"];
    allowed(
        &test,
        &["cargo test 2>&1 | tail -20", "cargo test | head -n 5", "cargo test | tail -n +3 | wc -l", "cargo test | tail --lines=5", "cd /w && cargo test | tail -5"],
        command,
    );
    refused(
        &test,
        &[
            "cargo test | tail 20", "cargo test | wc -l 5", "cargo test | head -n 5 a", "cargo test | tail -f", "cargo test | wc --files0-from=a",
            "cargo test | /tmp/tail -5", "cargo test; tail -5", "cargo test | tail -5; rm x", "rm x | tail -5", "tail -5 | cargo test",
            "cargo test | tail -5 | tee a",
        ],
        command,
    );
    // A `deny` looks at it all the same.
    let rules = set(&[(Deny, "runs(\"tail\")"), (Allow, "runs(\"cargo test\")")], &[]);
    assert_eq!(verdict(&rules, command("cargo test | tail -5")), "deny global 1");
}

#[test]
fn codexs_wrapper_is_taken_off_for_rules() {
    let content = ["runs(\"Get-Content\")"];
    allowed(&content, &["Get-Content -Raw notes.txt", r"Get-Content C:\w\a.txt", "Get-Content a; Get-Content b"], in_codexs_wrapper);
    allowed(&["runs(\"Get-ChildItem\")", "runs(\"Select-Object\")"], &["Get-ChildItem -Force | Select-Object Name,Mode"], in_codexs_wrapper);
    refused(&content, &["Get-Content a; Remove-Item b", "Get-Content a > b", "Get-Content $x", "-"], in_codexs_wrapper);
    refused(
        &content,
        &[
            r"C:\\w\\pwsh.exe -Command 'Get-Content a'",
            "pwsh.exe -Command 'Get-Content a'",
            r#""C:\\Program Files\\PowerShell\\7\\..\\x\\pwsh.exe" -Command 'Get-Content a'"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -EncodedCommand 'Get-Content a'"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -File 'Get-Content a'"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -c 'Get-Content a'"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -ExecutionPolicy Bypass -Command 'Get-Content a'"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command -NoProfile 'Get-Content a'"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command 'Get-Content a' b"#,
            r#""C:\\Program Files\\PowerShell\\7\\pwsh.exe" -Command Get-Content\ notes.txt"#,
        ],
        by_codex,
    );
    // Another agent's text goes to a shell, which may read it in another way.
    for shell in [UNKNOWN, POWERSHELL, BASH] {
        refused(&content, &[&wrapped("Get-Content a")], on_windows(shell));
    }
    // And what Codex sends bare is for a shell that nobody knows.
    refused(&content, &[r"Get-Content C:\w\a"], by_codex);
}

#[test]
fn a_wrapped_command_is_matched_as_it_was_sent_too() {
    for text in ["git push", "git push; ls", "git push > a"] {
        let sent = json!(wrapped(text));
        allowed(&[&format!(".command == {sent}")], &[text], in_codexs_wrapper);
        allowed(&[&format!(".command == {sent} and .title == \"A title\" and .rawInput.command == {sent}")], &[text], in_codexs_wrapper);
        allowed(&[&format!(".command == {}", json!(text))], &[text], in_codexs_wrapper);
        // One that goes by what is in it sees no title and no raw input.
        for more in [".title == \"A title\"", ".rawInput.none == null", ".rawInput.command != null"] {
            refused(&[&format!(".command == {} and {more}", json!(text))], &[text], in_codexs_wrapper);
        }
        for deny in ["runs(\"git push\")", "mentions(\"pwsh.exe\")", ".command | startswith(\"git\")", ".rawInput.command | startswith(\"git\")"] {
            let rules = set(&[(Deny, deny), (Allow, r#".kind == "execute""#)], &[]);
            let wanted = if text.contains('>') && deny.starts_with("runs") { "doubt global 1" } else { "deny global 1" };
            assert_eq!(verdict(&rules, in_codexs_wrapper(text)), wanted, "{deny} on {text}");
        }
        let rules = set(&[(Deny, &format!(".command == {sent}")), (Allow, "true")], &[]);
        assert_eq!(verdict(&rules, in_codexs_wrapper(text)), "deny global 1");
    }
    // A `deny` about another command leaves it alone, and one about the
    // wrapper's program asks.
    for (deny, wanted) in [("runs(\"git push\")", "allow global 2"), ("runs(\"pwsh\")", "doubt global 1"), (".title == \"x\"", "allow global 2")] {
        let rules = set(&[(Deny, deny), (Allow, "runs(\"Get-Content\")")], &[]);
        assert_eq!(verdict(&rules, in_codexs_wrapper("Get-Content a")), wanted, "{deny}");
    }
    // One that can't be taken off is in doubt, as it was.
    let rules = set(&[(Deny, "runs(\"git push\")"), (Allow, "true")], &[]);
    assert_eq!(verdict(&rules, by_codex("pwsh.exe -Command 'git push'")), "doubt global 1");
    let request = Request::new(in_codexs_wrapper("git status"));
    assert_eq!(request.json()["command"], "git status");
    assert_eq!(request.json()["rawInput"]["command"], wrapped("git status"));
}

#[test]
fn a_backslash_is_taken_where_the_shell_is_known() {
    let all = [r#".kind == "execute""#];
    allowed(&["runs(\"Get-Content\")"], &[r"Get-Content -LiteralPath 'C:\a b\c.txt'"], on_windows(POWERSHELL));
    allowed(&["runs(\"ls\")"], &[r#"ls -la "C:\w\tmp""#, r#"ls "C:\w\a" && ls "C:\w\b""#], on_windows(BASH));
    refused(&all, &[r"ls 'C:\w'", r#"ls "C:\w\""#, r#"ls "C:\.git""#, r#"ls "\\server\a""#, r#"ls "a\$b""#, r"cat C:\a"], on_windows(BASH));
    refused(&all, &[r#"x "C:\a b\" c"#, r"x \\server\share", r".\x a"], on_windows(POWERSHELL));
    refused(&all, &[r"type C:\a", r#"ls "C:\w\tmp""#, r"Get-Content C:\w\a.txt"], on_windows(UNKNOWN));
    for shell in [BASH, POWERSHELL, UNKNOWN] {
        refused(&all, &[r#"ls "C:\w\tmp""#, r"ls C:\w\tmp"], |text| Facts { shell, ..command(text) });
    }
    for rule in ["runs(\"rm\") | not", "mentions(\"rm\") | not"] {
        refused(&[rule], &[r#"env "C:\bin\rm.exe" x"#], on_windows(BASH));
        refused(&[rule], &[r"env C:\bin\rm.exe x"], on_windows(POWERSHELL));
    }
}

#[test]
fn paths_are_compared_in_one_form() {
    let unittest = ["runs(\"python -m unittest\")"];
    let cd = "cd /c/w && python -m unittest 2>&1";
    allowed(&unittest, &[cd, "cd C:/w/a && python -m unittest", r#"cd "C:\w\a" && python -m unittest"#], on_windows(BASH));
    refused(&unittest, &[cd], on_windows(POWERSHELL));
    refused(&unittest, &[cd], on_windows(UNKNOWN));
    refused(&unittest, &["cd /mnt/c/w && python -m unittest", "cd /tmp && python -m unittest", "cd /c && python -m unittest"], on_windows(BASH));
    refused(&["runs(\"make\")"], &["cd /c/w && make"], command);
    allowed(&["runs(\"python scripts/a.py\")"], &[r"python scripts\a.py -v"], on_windows(POWERSHELL));
    // Texts are compared as they are written.
    refused(&[r#".command == "cat C:/w/a""#], &[r"cat C:\w\a"], on_windows(POWERSHELL));
    let edit = Facts { kind: ToolKind::Edit, raw_input: Some(json!({"file_path": "C:\\w\\a"})), ..on_windows(UNKNOWN)("") };
    assert!(!is_allowed(&[r#".paths[] == "C:/w/a""#], edit.clone()) && is_allowed(&["inside(.cwd)"], edit));
    // `mentions` looks with either divider.
    let rules = set(&[(Deny, "mentions(\"src/secret\")"), (Allow, "runs(\"Get-Content\")")], &[]);
    for text in [r"Get-Content src\secret", "Get-Content src/secret", r"ls; Get-Content C:\w\src\secret\a"] {
        assert_eq!(verdict(&rules, on_windows(POWERSHELL)(text)), "deny global 1", "{text}");
    }
    assert_eq!(verdict(&rules, on_windows(POWERSHELL)(r"Get-Content src\secrets")), "allow global 2");
    refused(&["mentions(\"src/secret\") | not", "mentions(\"src/secret\")"], &[r"Get-Content src\secret"], on_windows(POWERSHELL));
}

/// Every form of a path only makes a `deny` and an `ask` hold more: what they
/// hold up on Linux, written with `/`, they hold up in each shell on Windows,
/// written with either divider.
#[test]
fn a_form_of_a_path_never_takes_a_deny_away() {
    const WORDS: [&str; 20] = [
        "git", "rm", "push", "--force", "env", r"bin\rm.exe", r"a\push", r"C:\bin\rm", "bin/rm", r"src\a", "src/a", r"'a b\rm x'", r#""a\rm""#, "-C", "/c",
        r"cmd", "/c/rm", "x:rm", "RM", r"--to=src\a",
    ];
    const RULES: [&str; 10] = [
        "runs(\"rm\")", "runs(\"git push\")", "runs(\"git push --force\")", "mentions(\"rm\")", "mentions(\"src/a\")", "mentions(\"a/push\")", "runs(\"env bin/rm.exe\")",
        "runs(\"cmd /c\")", "runs(\"git src/a\")", ".command | contains(\"push\")",
    ];
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut below = |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 16) as usize % bound
    };
    let (mut held, mut allowed) = (0, 0);
    for _ in 0..6_000 {
        let text = (0..1 + below(4)).map(|_| WORDS[below(WORDS.len())]).collect::<Vec<_>>().join(" ");
        let rules = set(&[([Deny, Ask][below(2)], RULES[below(RULES.len())]), (Allow, "true")], &[]);
        let linux = verdict(&rules, command(&text.replace('\\', "/")));
        for shell in [UNKNOWN, POWERSHELL, BASH] {
            let here = verdict(&rules, on_windows(shell)(&text));
            if linux.starts_with("allow") {
                allowed += usize::from(here.starts_with("allow"));
            } else {
                held += 1;
                assert!(!here.starts_with("allow"), "{text} for {shell:?}: {linux} and {here}");
            }
        }
    }
    assert!(held > 1000 && allowed > 1000, "{held} held up, {allowed} allowed");
}

/// Brindle's own files, from every directory that a part may run in.
#[test]
fn no_rule_allows_a_part_that_reaches_brindles_files() {
    let all = ["true"];
    for text in [
        "cd /home/u && rm -r .config", "cd /home/u; rm -r .config", "cd /home/u || rm -r .config", "cd /home/u\nrm -r .config", "cd /home/u | rm -r .config",
        "cd /home && cd u && rm -r .config", "cd /home; cd u; rm -r .config", "cd && rm -r .config", "cd; rm -r .config/brindle", "cd - && rm x", "pushd /home/u && rm -r .config",
        "pushd && rm x", "popd; rm x", "Set-Location /home/u; rm -r .config", "sl -Path /home/u; rm -r .config", "cd /home && tar -cf x u", "cd -P /home/u && rm -r .config",
        "cd .. && cd home/u && rm -r .config", "chdir /home/u && ls && rm -r .config", "cd /home/u/.config/a && rm -r ../brindle", "ls && rm -r /home/u/.config", "cd /home/u && ls .config",
        "cd /home/u/.config/brindle && ls", "cd.. && rm -r home",
    ] {
        let request = Request::new(command(text));
        assert_eq!(request.act(), Err(&Unclear::OwnFiles), "{text}");
        assert!(!is_allowed(&all, command(text)), "{text}");
    }
    allowed(&all, &["cd /w/a && rm -r .config", "cd /x; rm -r .config", "ls && cd -", "ls; popd", "cd /home/u/src && rm -r a", "cd a && cd b && ls"], command);
    // Where the request says that it runs.
    assert!(!is_allowed(&all, within("ls && rm -r .config", "/home/u")));
    assert!(!is_allowed(&all, within("cd u && rm -r .config", "/home")) && is_allowed(&all, within("cd v && rm -r .config", "/home")));
    // In the wrapper, in Git Bash's form, and by what the call said before.
    let at_home = |facts: Facts| Facts { cwd: "C:\\Users\\u".into(), ..facts };
    assert!(!is_allowed(&all, at_home(in_codexs_wrapper("cmd /c del .config/brindle/config.toml"))));
    assert!(!is_allowed(&all, in_codexs_wrapper(r"cd C:\Users\u; del .config")) && is_allowed(&all, in_codexs_wrapper("del .config")));
    refused(&all, &["cd /c/Users/u && rm -r .config", "rm -r /c/Users/u/.config"], on_windows(BASH));
    let earlier = |text: &str| Facts { earlier_input: Some(json!({"command": text})), ..command("ls") };
    assert!(!is_allowed(&all, earlier("cd /home/u && rm -r .config")));
}

/// The steps are one budget for all parts, and running out of them asks.
#[test]
fn many_rules_over_many_parts_end_within_the_steps() {
    let text = (0..16).map(|part| format!("make {}", "a".repeat(400 + part))).collect::<Vec<_>>().join(" && ");
    for (filter, length) in [("runs(\"cargo test\")", RULES), ("mentions(\"cargo\")", RULES), (".command | contains(\"cargo\")", RULES), ("runs(\"cargo\")", 1)] {
        for decision in [Allow, Deny] {
            // Two full lists, and the one that matches is the last of them.
            let mut profile = vec![(decision, filter); length - 1];
            profile.push((Allow, "runs(\"make\")"));
            let rules = set(&vec![(decision, filter); length], &profile);
            let request = Request::new(command(&text));
            let decided = decide(&rules, &request);
            let ran_out = decided.failed.iter().any(|(_, failure)| *failure == Failure::OutOfSteps);
            match decided.verdict {
                Verdict::Allow { also, .. } => assert!(!ran_out && also.is_empty()),
                Verdict::Deny { .. } => panic!("{filter} matches nothing"),
                Verdict::Person(_) => assert!(ran_out, "{length} of {filter}"),
            }
            assert!(decided.failed.len() <= 1, "{:?}", decided.failed.len());
            assert!(length > 1 || !ran_out);
        }
    }
}

const PARTS: [&str; 22] = [
    "ls", "ls a", "cargo test", "cargo test 2>&1", "rm x", "rm", "git push", "git status", "env rm x", "python", "tail -5", "wc -l", "tail a", "cd /w/a", "cd /v/fix",
    "cd /etc", "cd", "cd a", "/bin/rm x", "make 'a b'", "pushd /w", "true",
];

const FILTERS: [&str; 34] = [
    "true", r#".kind == "execute""#, "runs(\"ls\")", "runs(\"cargo test\")", "runs(\"rm\")", "runs(\"rm\") | not", "runs(\"cd\")", "runs(\"git push\") | not",
    "runs(\"python\")", "runs(\"make\")", "mentions(\"rm\") | not", "mentions(\"rm\")", r#".command == "python""#, r#".command == "ls" and .directory == null"#,
    ".directory == null", r#".directory == "/w/a""#, r#".directory == "/v/fix""#, r#".directory != "/w/a""#, "(.directory // \"x\") == \"x\"",
    r#".command | startswith("ls")"#, r#".command | contains("rm") | not"#, "(.command | length) < 9", r#".title == "A title""#, r#".title | contains("rm")"#,
    r#".rawInput.command | startswith("rm")"#, r#".rawInput.command | startswith("rm") | not"#, ".rawInput.none == null", r#".rawInput.cwd == "/w/a""#,
    "any(.[]; . == \"rm x\")", ". == null | not", r#"runs("git status") or runs("ls")"#, r#"runs("true") or (.command | endswith("a"))"#,
    r#".rawInput | any(. == "rm x")"#, r#".command < "m""#,
];

/// The main property: whenever a joined command is allowed, each part that
/// isn't free is allowed when it is asked for alone, by the same rules, in
/// every directory that it may run in. It holds for both readings, with `deny`
/// and `ask` rules among them.
#[test]
fn a_joined_command_is_allowed_only_if_each_part_is_alone() {
    let filters: Vec<&str> = FILTERS.into_iter().filter(|text| Filter::read(text).is_ok()).collect();
    assert!(filters.len() > 30, "{}", filters.len());
    let mut state = 0xD1B5_4A32_D192_ED03_u64;
    let mut below = |bound: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 16) as usize % bound
    };
    let of = |text: &str, directory: Option<&str>| {
        let facts = Facts { worktrees: vec!["/v/fix".into()], ..command(text) };
        match directory {
            Some(directory) => Facts { raw_input: Some(json!({"command": text, "description": "Do it", "cwd": directory})), ..facts },
            None => facts,
        }
    };
    let (mut allowed, mut by_several, mut elsewhere) = (0, 0, 0);
    for _ in 0..10_000 {
        let mut text = PARTS[below(PARTS.len())].to_owned();
        for _ in 0..1 + below(3) {
            text += [" && ", " && ", " | ", " || ", "; ", "\n"][below(6)];
            text += PARTS[below(PARTS.len())];
        }
        let directory = [None, None, Some("/w"), Some("/w/b"), Some("/etc")][below(5)];
        let rules: Vec<_> = (0..1 + below(4)).map(|_| ([Allow, Allow, Allow, Deny, Ask][below(5)], filters[below(filters.len())])).collect();
        let compiled = set(&rules, &[]);
        let request = Request::new(of(&text, directory));
        let Ok(Act::Command { form: CommandForm::Joined(joined), .. }) = request.act() else { continue };
        let Verdict::Allow { also, .. } = decide(&compiled, &request).verdict else { continue };
        allowed += 1;
        by_several += usize::from(!also.is_empty());
        for part in Joined::each(joined) {
            if matches!(part.needs, Needs::Nothing(_)) {
                continue;
            }
            let places = match &part.runs_in {
                RunsIn::AsSent => vec![directory],
                RunsIn::There(there) => vec![there.as_str()],
                RunsIn::Either(there) => vec![directory, there.as_str()],
                RunsIn::Unknown => vec![directory, None, Some("/etc"), Some("/w/a")],
            };
            elsewhere += places.len() - 1;
            for place in places {
                let texts = match &part.needs {
                    Needs::RuleWithOpenArguments(longer) => vec![part.text(), longer.as_str().expect("a text")],
                    Needs::Rule | Needs::Nothing(_) => vec![part.text()],
                };
                for alone in texts {
                    let verdict = verdict(&compiled, of(alone, place));
                    assert!(verdict.starts_with("allow"), "{rules:?} allow {text:?} in {directory:?}, and {alone:?} in {place:?} is {verdict}");
                }
            }
        }
    }
    assert!(allowed > 400 && by_several > 40 && elsewhere > 40,"{allowed} allowed, {by_several} by several, {elsewhere} places more");
}
