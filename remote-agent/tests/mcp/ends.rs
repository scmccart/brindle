// The end of an MCP server whose agent runs in a session (OpenSpec change
// `agents-mcp-server`, task 4.2): no process is left over, however the
// agent goes. Linux only: a shell stands in for an agent that starts the
// server, until the fake agent can (task 6.1). On Windows
// `it_ends_when_its_agent_is_killed` has the same end of stdin.

use super::*;

/// How a session's agent goes.
#[derive(Debug, Clone, Copy)]
enum Going {
    /// It is killed, with no chance to say so.
    Killed,
    /// `brindle-remote stop` ends every session and the core.
    Stop,
    /// The core and the holder are killed: the core is gone for good, as
    /// nothing is left to start one.
    ServerKilled,
}

/// The agent starts the server with a pipe only it writes to, and the
/// server ignores the hang-up that its process group gets, so nothing but
/// the end of its stdin ends it.
const STARTS_THE_SERVER: &str = r#"
    mkfifo "$1/stdin"
    (trap '' HUP; exec "$2" mcp < "$1/stdin" > /dev/null 2>&1) &
    exec 3> "$1/stdin"
    echo $! > "$1/pid.new" && mv "$1/pid.new" "$1/pid"
    exec "$3" "$4"
"#;

#[test]
fn a_server_ends_with_its_sessions_agent() {
    for going in [Going::Killed, Going::Stop, Going::ServerKilled] {
        let (mut dir, mut client) = agent_core("mcp-ends", &[]);
        let (script, _) = started(&dir.path, "zone");
        let folder = dir.path.to_str().unwrap().to_owned();
        let args = ["-c", STARTS_THE_SERVER, "agent", &folder, BIN, FAKE_AGENT, script.write().to_str().unwrap()].map(str::to_owned);
        let mut spawn = client::SpawnAgent { command: "/bin/sh".into(), args: args.to_vec(), ..client_agent(&dir.path) };
        // A token that names nothing: what the server says isn't the point.
        spawn.env.insert(ENDPOINT.into(), core_endpoint(&dir.path).to_str().unwrap().into());
        spawn.env.insert(TOKEN.into(), NO_ONES.into());
        let (id, agent) = client.spawn_agent(spawn);
        dir.track(agent);
        client.transcript_until(id, "is ready", ready);
        let server: u32 = until("the server's pid", TIMEOUT, || fs::read_to_string(dir.path.join("pid")).ok()?.trim().parse().ok());
        dir.track(server);
        assert!(eventually(TIMEOUT, || program_of(server).is_some_and(|name| name.contains("brindle-remote"))), "{going:?}");
        assert!(alive(server) && alive(agent));
        match going {
            Going::Killed => kill(agent),
            Going::Stop => assert!(cli(&dir.path, &["stop"]).status.success()),
            Going::ServerKilled => {
                let holder = parent(agent).unwrap();
                kill(client.core_pid());
                kill(holder);
            }
        }
        assert!(gone(agent), "{going:?}: the agent is still there");
        assert!(gone(server), "{going:?}: the server outlived its agent");
    }
}
