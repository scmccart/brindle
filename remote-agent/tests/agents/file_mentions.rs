// --- File searches (OpenSpec change `agents-file-mentions`, task 3.2) ----

use super::*;

/// A working directory for searches: files at two depths, hidden ones, and
/// ones under directories a search never descends.
fn search_tree(dir: &TempDir) -> PathBuf {
    let work = dir.path.join("work");
    for file in [
        "README.md",
        "src/main.rs",
        "src/agent/mail.rs",
        "docs/main.md",
        ".env",
        ".config/main.toml",
        ".git/main.rs",
        "target/debug/main.rs",
        "node_modules/x/main.js",
    ] {
        let path = work.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "x").unwrap();
    }
    work
}

#[test]
fn a_client_searches_its_agent_sessions_directory_through_the_core() {
    let (mut dir, mut client) = agent_core("agent-find-files", &[]);
    assert!(client.welcome.as_ref().unwrap().find_files, "protocol 4 offers file searches");
    let work = search_tree(&dir);
    let (script, _record) = agent_script(&dir, "find", &[]);
    let spawn = client::SpawnAgent {
        cwd: Some(work.display().to_string()),
        ..client_agent(&script)
    };
    let (id, pid) = client.spawn_agent(spawn);
    dir.track(pid);

    // Best first, relative with `/`, the skipped directories and hidden
    // entries left out.
    let found = client.find_files(id, "main").unwrap();
    assert_eq!(found.query, "main");
    assert_eq!(found.paths, ["src/main.rs", "docs/main.md"]);
    assert!(!found.partial);
    let found = client.find_files(id, "ma").unwrap();
    assert_eq!(found.paths, ["src/main.rs", "docs/main.md", "src/agent/mail.rs"]);
    // `\` reads as `/`, and a leading dot shows hidden entries.
    assert_eq!(client.find_files(id, "src\\ma").unwrap().paths, ["src/main.rs", "src/agent/mail.rs"]);
    assert_eq!(client.find_files(id, ".").unwrap().paths.len(), 6, "every file but the skipped ones");
    assert_eq!(client.find_files(id, ".con").unwrap().paths, [".config/main.toml"]);
    assert!(client.find_files(id, "zzz").unwrap().paths.is_empty());

    // Refused: a query past its bound, a session that isn't there, one that
    // isn't attached to this client, and a terminal session.
    let refusal = client.find_files(id, &"a".repeat(257)).unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: a file search takes a query of at most 256 bytes, not 257"));
    assert_eq!(client.find_files(999, "ma").unwrap_err().message, "no session 999");
    let mut other = TestClient::hello(&dir.path, "token-other");
    assert_eq!(other.find_files(id, "ma").unwrap_err().message, format!("session {id} isn't attached to this client"));
    #[cfg(unix)]
    let shell = client_shell("read x");
    #[cfg(windows)]
    let shell = client_shell("set /p x=");
    let (terminal, shell_pid) = client.spawn(shell);
    dir.track(shell_pid);
    assert_eq!(
        client.find_files(terminal, "ma").unwrap_err().message,
        format!("session {terminal} is not an agent session")
    );

    // A protocol 3 client is offered none, and refused one.
    let mut old = TestClient::hello_with(&dir.path, "old", |hello| hello.max = 3);
    assert!(!old.welcome.as_ref().unwrap().find_files);
    assert_eq!(old.find_files(id, "ma").unwrap_err().message, "AGENT_FIND_FILES needs client protocol 4");

    // A directory gone under the session: the search says so, and the
    // session runs on. (Windows keeps the agent's working directory.)
    #[cfg(unix)]
    {
        std::fs::remove_dir_all(&work).unwrap();
        let refusal = client.find_files(id, "ma").unwrap_err().message;
        assert!(
            refusal.starts_with(&format!("session {id}: can't read the session's directory {}: ", work.display())),
            "{refusal}"
        );
        assert!(listed(&mut client, id).is_some());
    }
}

#[test]
fn a_file_search_never_leaves_the_sessions_directory() {
    let (mut dir, mut client) = agent_core("agent-find-inside", &[]);
    let work = search_tree(&dir);
    std::fs::write(dir.path.join("outside-main.rs"), "x").unwrap();
    std::fs::create_dir_all(dir.path.join("elsewhere")).unwrap();
    std::fs::write(dir.path.join("elsewhere/main.rs"), "x").unwrap();
    // A link to a directory outside is never followed; a link to a file is
    // listed by its own path. (Windows links need a privilege; the
    // platform reader's own test covers junctions there.)
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path.join("elsewhere"), work.join("away")).unwrap();
        std::os::unix::fs::symlink(dir.path.join("outside-main.rs"), work.join("linked-main.rs")).unwrap();
    }
    let (script, _record) = agent_script(&dir, "find", &[]);
    let spawn = client::SpawnAgent {
        cwd: Some(work.display().to_string()),
        ..client_agent(&script)
    };
    let (id, pid) = client.spawn_agent(spawn);
    dir.track(pid);
    let found = client.find_files(id, "main").unwrap().paths;
    assert!(found.iter().all(|path| !path.contains("..") && !path.starts_with('/')), "{found:?}");
    assert!(!found.iter().any(|path| path.starts_with("away/")), "{found:?}");
    #[cfg(unix)]
    assert!(found.iter().any(|path| path == "linked-main.rs"), "{found:?}");
    // A query naming a way out is only matched against what is inside.
    assert!(client.find_files(id, "../elsewhere").unwrap().paths.is_empty());
}

/// `process R8`'s exception is bounded: a core runs at most four searches
/// at once. With four held at `BRINDLE_TEST_SEARCH_GATE`, a fifth is
/// refused and the session runs on; once the gate opens the four are
/// answered, and the next search is taken again.
#[test]
fn a_fifth_file_search_at_once_is_refused_until_one_ends() {
    const SWITCH: &str = "BRINDLE_TEST_SEARCH_GATE";
    if skip_without_switch(SWITCH) {
        return;
    }
    let mut dir = TempDir::new("agent-find-busy");
    let gate = dir.path.join("search-gate");
    let named = gate.display().to_string();
    start_core(&dir.path, &[(SWITCH, named.as_str())]).unwrap();
    let mut client = TestClient::hello(&dir.path, "token-agent-find-busy");
    dir.track(client.core_pid());
    let work = search_tree(&dir);
    let (script, _record) = agent_script(&dir, "find", &[]);
    let spawn = client::SpawnAgent {
        cwd: Some(work.display().to_string()),
        ..client_agent(&script)
    };
    let (id, pid) = client.spawn_agent(spawn);
    dir.track(pid);

    // The core takes each request in turn, so the four are running when
    // the fifth arrives, and none can end before the gate opens.
    let held: Vec<_> = (0..4).map(|_| client.start_find_files(id, "main")).collect();
    let refusal = client.find_files(id, "main").unwrap_err();
    assert_eq!(refusal.message, format!("session {id}: too many file searches are running"));
    assert!(listed(&mut client, id).is_some());

    std::fs::write(&gate, "open").unwrap();
    for req in held {
        assert_eq!(client.files_reply(id, req).unwrap().paths, ["src/main.rs", "docs/main.md"]);
    }
    // Their places are free again.
    assert_eq!(client.find_files(id, "ma").unwrap().paths.len(), 3);
}
