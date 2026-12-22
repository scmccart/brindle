// --- Directory lookups (OpenSpec change `agents-directory-picker`, task 3.2) ----

use super::*;

#[test]
fn a_client_checks_paths_and_completes_a_typed_one_through_the_core() {
    let (dir, mut client) = agent_core("find-dirs", &[]);
    assert!(client.welcome.as_ref().unwrap().find_dirs, "protocol 4 offers directory lookups");
    let work = dir.path.join("work");
    for folder in ["api", "web", "Apps", ".hidden", "docs/guide"] {
        std::fs::create_dir_all(work.join(folder)).unwrap();
    }
    std::fs::write(work.join("a.txt"), "x").unwrap();
    let work_text = spelled(&work);
    let sep = std::path::MAIN_SEPARATOR;

    // Checks answer in order: a directory, a file, a missing path.
    let file = spelled(&work.join("a.txt"));
    let gone = spelled(&work.join("gone"));
    let found = client.find_dirs(&[&work_text, &file, &gone], None).unwrap();
    assert_eq!(found.checked, [Some(work_text.clone()), None, None]);
    assert!(found.complete.is_none());

    // A path ending in a separator lists the folders of that directory, a
    // folder and not a file, no hidden ones, sorted without regard to case.
    let found = client.find_dirs(&[], Some(&format!("{work_text}{sep}"))).unwrap();
    let completion = found.complete.unwrap();
    assert_eq!(completion.dir.as_deref(), Some(work_text.as_str()));
    assert_eq!(completion.names, ["api", "Apps", "docs", "web"]);
    assert!(!completion.partial);

    // A start narrows them; a dot shows the hidden ones.
    let typed = format!("{work_text}{sep}a");
    let completion = client.find_dirs(&[], Some(&typed)).unwrap().complete.unwrap();
    // Windows names match without regard to case, so `a` also starts `Apps`.
    let starting_a: &[&str] = if cfg!(windows) { &["api", "Apps"] } else { &["api"] };
    assert_eq!((completion.dir, completion.names), (None, starting_a.iter().map(|name| name.to_string()).collect::<Vec<_>>()));
    let typed = format!("{work_text}{sep}.");
    let completion = client.find_dirs(&[], Some(&typed)).unwrap().complete.unwrap();
    assert_eq!(completion.names, [".hidden"]);

    // Refused: nothing asked, a relative path, too many checks, a folder
    // that can't be read.
    assert_eq!(
        client.find_dirs(&[], None).unwrap_err().message,
        "a directory lookup needs a path to check or complete"
    );
    assert_eq!(client.find_dirs(&[], Some("src/api")).unwrap_err().message, "src/api isn't an absolute path");
    let many = vec![work_text.as_str(); 33];
    assert_eq!(
        client.find_dirs(&many, None).unwrap_err().message,
        "a directory lookup checks at most 32 paths, not 33"
    );
    let typed = format!("{gone}{sep}x");
    let refusal = client.find_dirs(&[], Some(&typed)).unwrap_err().message;
    assert!(refusal.starts_with(&format!("can't read {gone}")), "{refusal}");

    // A protocol 3 client is offered none, and refused one.
    let mut old = TestClient::hello_with(&dir.path, "old", |hello| hello.max = 3);
    assert!(!old.welcome.as_ref().unwrap().find_dirs);
    assert_eq!(old.find_dirs(&[&work_text], None).unwrap_err().message, "FIND_DIRS needs client protocol 4");
}

#[test]
fn a_home_relative_path_is_the_cores_users_home() {
    let (_dir, mut client) = agent_core("find-dirs-home", &[]);
    // The core's own home, as an agent's `~` is: the environment it was
    // started with, so only the shape is checked here.
    let found = client.find_dirs(&["~"], Some("~/")).unwrap();
    let home_dir = found.checked[0].clone().expect("the core has a home directory");
    assert!(Path::new(&home_dir).is_absolute(), "{home_dir}");
    assert_eq!(found.complete.unwrap().dir, Some(home_dir));
}

/// `agents-remote-home-paths` 3.1: the core says the home directory it
/// expands `~` with in its `WELCOME`, to a protocol 4 client alone.
#[test]
fn a_welcome_says_the_cores_home_directory_on_protocol_4() {
    let mut dir = TempDir::new("welcome-home");
    let home = spelled(&dir.path.join("home"));
    std::fs::create_dir_all(&home).unwrap();
    start_core(&dir.path, &[("HOME", &home), ("USERPROFILE", &home)]).unwrap();
    let mut client = TestClient::hello(&dir.path, "token-welcome-home");
    dir.track(client.core_pid());
    assert_eq!(client.welcome().home.as_deref(), Some(home.as_str()));
    assert_eq!(client.find_dirs(&["~"], None).unwrap().checked, [Some(home)], "what it expands ~ with");
    let old = TestClient::hello_with(&dir.path, "old", |hello| hello.max = 3);
    assert_eq!(old.welcome().home, None);
}

/// `process R8`'s exception is bounded and shared: with four lookups held at
/// `BRINDLE_TEST_SEARCH_GATE`, a fifth is refused and the core runs on;
/// once the gate opens the four are answered.
#[test]
fn a_fifth_directory_lookup_at_once_is_refused_until_one_ends() {
    const SWITCH: &str = "BRINDLE_TEST_SEARCH_GATE";
    if skip_without_switch(SWITCH) {
        return;
    }
    let mut dir = TempDir::new("find-dirs-busy");
    let gate = dir.path.join("search-gate");
    let named = gate.display().to_string();
    start_core(&dir.path, &[(SWITCH, named.as_str())]).unwrap();
    let mut client = TestClient::hello(&dir.path, "token-find-dirs-busy");
    dir.track(client.core_pid());
    let here = spelled(&dir.path);
    let held: Vec<_> = (0..4).map(|_| client.start_find_dirs(&[&here], None)).collect();
    assert_eq!(client.find_dirs(&[&here], None).unwrap_err().message, "too many directory lookups are running");

    std::fs::write(&gate, "open").unwrap();
    for req in held {
        assert_eq!(client.dirs_reply(req).unwrap().checked, [Some(here.clone())]);
    }
    assert_eq!(client.find_dirs(&[&here], None).unwrap().checked, [Some(here.clone())]);
}

/// `SPAWN_AGENT`'s `cwd_required`: a directory that isn't there is refused
/// naming it and nothing starts; one that is is the agent's; without the
/// field the home directory still stands in.
#[test]
fn a_required_directory_that_is_missing_is_refused_and_one_that_is_there_is_used() {
    let (mut dir, mut client) = agent_core("agent-required-cwd", &[]);
    let work = dir.path.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let gone = dir.path.join("gone");
    let (script, record) = agent_script(&dir, "required", &[]);

    let refused = client::SpawnAgent {
        cwd: Some(spelled(&gone)),
        cwd_required: true,
        ..client_agent(&script)
    };
    match client.spawn_agent_reply(refused) {
        ToClient::Error(error) => assert_eq!(error.message, format!("{} isn't a directory here", gone.display())),
        other => panic!("expected ERROR, got {other:?}"),
    }
    assert!(client.list().is_empty(), "nothing was started");
    assert!(!record.exists() || recorded(&record).is_empty(), "the agent never ran");

    // Relative or none is as much a refusal as a missing one.
    for cwd in [Some("src".to_string()), None] {
        let spawn = client::SpawnAgent { cwd, cwd_required: true, ..client_agent(&script) };
        assert!(matches!(client.spawn_agent_reply(spawn), ToClient::Error(_)));
    }

    let given = client::SpawnAgent {
        cwd: Some(spelled(&work)),
        cwd_required: true,
        ..client_agent(&script)
    };
    let (id, _) = spawned(&mut client, &mut dir, given);
    client.transcript_until(id, "is ready", ready);
    let sent = recorded(&record);
    assert_eq!(Path::new(sent[1]["params"]["cwd"].as_str().unwrap()), work);

    // Not required, a missing directory still starts the agent at home.
    let (script, record) = agent_script(&dir, "unrequired", &[]);
    let spawn = client::SpawnAgent { cwd: Some(spelled(&gone)), ..client_agent(&script) };
    let (id, _) = spawned(&mut client, &mut dir, spawn);
    client.transcript_until(id, "is ready", ready);
    let given = recorded(&record)[1]["params"]["cwd"].as_str().unwrap().to_owned();
    assert!(Path::new(&given).is_absolute() && Path::new(&given) != gone, "{given}");
}
