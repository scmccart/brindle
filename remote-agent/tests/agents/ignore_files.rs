use super::*;

/// OpenSpec change `agents-file-mentions-ignore-files`, task 3.2: a
/// session in a repository's subdirectory leaves out what the repository's
/// ignore files leave out, above and below it, as git and `rg` would.
#[test]
fn a_file_search_leaves_out_what_the_repositorys_ignore_files_do() {
    let (mut dir, mut client) = agent_core("agent-find-ignored", &[]);
    let repo = dir.path.join("repo");
    let work = repo.join("crates").join("core");
    let write = |path: &Path, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(&repo.join(".git").join("info").join("exclude"), "*.local\n");
    write(&repo.join(".gitignore"), "*.gen.rs\ndist/\n");
    write(&repo.join("top.rs"), "x");
    write(&work.join(".ignore"), "*.bak\n");
    write(&work.join("src").join(".gitignore"), "!keep.gen.rs\n");
    // A nested repository reads only its own `.gitignore`.
    std::fs::create_dir_all(work.join("vendor").join("lib").join(".git")).unwrap();
    // Past its bound, a `.gitignore` is passed over.
    write(&work.join("big").join(".gitignore"), &format!("*.rs\n{}", "#\n".repeat(128 * 1024)));
    for file in [
        "lib.rs",
        "lib.gen.rs",
        "dist/main.js",
        "src/keep.gen.rs",
        "src/drop.gen.rs",
        "a.bak",
        "a.local",
        "vendor/lib/a.gen.rs",
        "big/x.rs",
    ] {
        write(&work.join(file), "x");
    }
    // A linked `.gitignore` isn't read. (Windows links need a privilege.)
    #[cfg(unix)]
    {
        write(&dir.path.join("elsewhere.gitignore"), "*.rs\n");
        write(&work.join("linked").join("y.rs"), "x");
        std::os::unix::fs::symlink(dir.path.join("elsewhere.gitignore"), work.join("linked").join(".gitignore"))
            .unwrap();
    }
    let (script, _record) = agent_script(&dir, "find", &[]);
    let spawn = client::SpawnAgent {
        cwd: Some(work.display().to_string()),
        ..client_agent(&script)
    };
    let (id, pid) = client.spawn_agent(spawn);
    dir.track(pid);
    let found = client.find_files(id, "").unwrap();
    #[cfg(unix)]
    let expected = ["lib.rs", "big/x.rs", "linked/y.rs", "src/keep.gen.rs", "vendor/lib/a.gen.rs"];
    #[cfg(windows)]
    let expected = ["lib.rs", "big/x.rs", "src/keep.gen.rs", "vendor/lib/a.gen.rs"];
    assert_eq!(found.paths, expected);
    assert!(!found.partial);
}
