"""Captures C1-C8 of OpenSpec change `agents-shared-process`: zones sharing
one ACP agent process, several sessions on one connection. Run through
`capture-clear-rename.py --mode shared`, behind scripts/acp-log-wrapper.py,
which writes the fixtures' log.

  overlap           C1: session/new A and B in two directories, a ~20 s prompt
                    in A, a short prompt in B while A runs.
  permission        C2: as C1, A in its asking mode (`default`, Codex's
                    `read-only`) asked for a file write; A's permission request
                    is answered once B streams.
  cancel            C3: as C1, then session/cancel of A mid-turn.
  fork-here         C4: a prompt in A, session/fork of A, session/close of the
                    fork, session/load of the fork, a prompt in it.
  fork-here-open    C4 without the close.
  cwd               C5: the process started in P, session/new in Q, whose
                    AGENTS.md and CLAUDE.md ask for French; `cd` run.
  ids               C6: initialize id 1, session/new id 2^32+1, a prompt id
                    2^32+2; when an answer's id differs (or none comes), the
                    same with string ids, written as `ids-string`.
  continue-here     C7: X made and its process ended; a new process makes A,
                    then session/load X, a prompt in each.
  continue-here-resume  C7 with session/resume X.
  close-busy        C8: as C1 (B's prompt runs a while too), then
                    session/close of A while B's turn runs.

Printed: every answer as the agent wrote it (its id exactly), the timeline
of updates by session (runs of one kind counted), the agent's requests and
the session each names, every tool call's directories, and each session's
reply text.
"""

import json
import os
import queue
import subprocess
import sys
import tempfile
import threading
import time

import acpclient

# What Brindle sends in `initialize` (acp/v1/encode.rs, after #270).
INITIALIZE = {
    "protocolVersion": 1,
    "clientCapabilities": {
        "auth": {"terminal": True},
        "session": {"configOptions": {"boolean": {}}, "compaction": {}, "promptSuggestions": {}, "cursors": {}},
        "plan": {},
        "elicitation": {"form": {}},
        "terminal": True,
        "_meta": {
            "jetbrains": {
                "air": {
                    "version": 1,
                    "capabilities": [
                        "diffPatch", "sessionFailure", "recommendedValue", "loadReplayEnd", "planContentDelta",
                        "sessionIndex", "sessionRewind", "asyncTasks", "nativeSubagentSessions", "backgroundSubagents",
                    ],
                }
            }
        },
    },
    "clientInfo": {"name": "brindle", "version": "0.3.0"},
}

PING_A = "Run `ping -n 20 127.0.0.1` in your shell tool, wait for it to finish, then reply with the single word DONE."
SHORT_B = "Reply with the single word YES."
SCENARIOS = (
    "overlap", "permission", "cancel", "fork-here", "fork-here-open", "cwd", "ids",
    "continue-here", "continue-here-resume", "close-busy",
)


class Agent:
    """One agent process: requests sent with chosen ids, answers kept by id
    (with their raw line), updates and the agent's requests in order."""

    def __init__(self, log, command, stderr, cwd=None):
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("CLAUDE")}
        self.child = subprocess.Popen(
            [sys.executable, acpclient.WRAPPER, "--log", log, "--"] + command,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=open(stderr, "ab"), env=env, bufsize=0, cwd=cwd,
        )
        self.lines = queue.Queue()
        self.answers = {}  # json.dumps(id) -> (message, raw line)
        self.events = []  # (seconds, kind, detail)
        self.updates = []  # (seconds, sessionId, update)
        self.held = []  # permission requests kept for later
        self.hold = set()  # sessions whose permission requests are kept
        self.names = {}
        self.next_id = 0
        self.start = time.time()
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in iter(self.child.stdout.readline, b""):
            self.lines.put(line)
        self.lines.put(None)

    def name(self, session):
        return self.names.get(session, session)

    def _send(self, message):
        self.child.stdin.write(json.dumps(message).encode() + b"\n")

    def send(self, method, params, request_id=None):
        if request_id is None:
            self.next_id += 1
            request_id = self.next_id
        self._send({"jsonrpc": "2.0", "id": request_id, "method": method, "params": params})
        self.events.append((self.now(), "sent", "%s id=%s %s" % (method, json.dumps(request_id), self.name(params.get("sessionId", "")))))
        return request_id

    def notify(self, method, params):
        self._send({"jsonrpc": "2.0", "method": method, "params": params})
        self.events.append((self.now(), "sent", "%s (notification) %s" % (method, self.name(params.get("sessionId", "")))))

    def now(self):
        return round(time.time() - self.start, 1)

    def allow(self, message):
        options = (message.get("params") or {}).get("options") or []
        chosen = next((o for o in options if o.get("kind") == "allow_once"), None) or next(
            (o for o in options if str(o.get("kind", "")).startswith("allow")), options[0] if options else {}
        )
        self._send({"jsonrpc": "2.0", "id": message["id"], "result": {"outcome": {"outcome": "selected", "optionId": chosen.get("optionId")}}})
        self.events.append((self.now(), "answered", "%s %s: %s" % (message["method"], self.name((message.get("params") or {}).get("sessionId")), chosen.get("optionId"))))

    def release(self):
        for message in self.held:
            self.allow(message)
        self.held = []

    def _handle(self, line):
        try:
            message = json.loads(line)
        except ValueError:
            return
        if "method" in message and "id" in message:
            params = message.get("params") or {}
            session = params.get("sessionId")
            self.events.append((self.now(), "request", "%s id=%s names %s" % (message["method"], json.dumps(message["id"]), self.name(session))))
            if message["method"] == "session/request_permission":
                if session in self.hold:
                    self.held.append(message)
                else:
                    self.allow(message)
            else:
                self._send({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32601, "message": "not here"}})
        elif "method" in message:
            params = message.get("params") or {}
            if message["method"] == "session/update":
                update = params.get("update") or {}
                self.updates.append((self.now(), params.get("sessionId"), update))
                self.events.append((self.now(), "update", (params.get("sessionId"), update.get("sessionUpdate"))))
            else:
                self.events.append((self.now(), "notification", message["method"]))
        elif "id" in message:
            self.answers[json.dumps(message["id"])] = (message, line.decode("utf-8", "replace").strip())
            self.events.append((self.now(), "answer", "id=%s" % json.dumps(message["id"])))

    def pump(self, until=lambda: False, timeout=240, settle=0.0):
        """Reads until `until()` holds (then `settle` seconds more) or
        `timeout`; whether it held."""
        deadline = time.time() + timeout
        done_at = None
        while time.time() < deadline:
            if done_at is None and until():
                done_at = time.time() + settle
            if done_at is not None and time.time() >= done_at:
                return True
            try:
                line = self.lines.get(timeout=0.2)
            except queue.Empty:
                continue
            if line is None:
                print("  the agent closed its output")
                return until()
            self._handle(line)
        return until()

    def answered(self, request_id):
        return json.dumps(request_id) in self.answers

    def call(self, method, params, label=None, request_id=None, timeout=240, settle=1.5):
        request_id = self.send(method, params, request_id)
        self.pump(lambda: self.answered(request_id), timeout=timeout, settle=settle)
        return self.show(request_id, label or method)

    def show(self, request_id, label):
        found = self.answers.get(json.dumps(request_id))
        if not found:
            print("%s (id %s) -> no answer" % (label, json.dumps(request_id)))
            return None
        message, raw = found
        print("%s -> %s" % (label, raw[:700]))
        return message

    def close(self):
        try:
            self.child.stdin.close()
        except OSError:
            pass
        try:
            self.child.wait(timeout=15)
        except subprocess.TimeoutExpired:
            acpclient.stop(self.child)


def result(message):
    return (message or {}).get("result") or {}


def stop_reason(agent, request_id):
    found = agent.answers.get(json.dumps(request_id))
    if not found:
        return "no answer"
    message = found[0]
    return result(message).get("stopReason") or json.dumps(message.get("error"))


def dirs_in(value, path=""):
    """(key path, value) of every key naming a directory."""
    if isinstance(value, dict):
        for key, inner in value.items():
            if key in ("cwd", "workdir", "workingDirectory", "path", "file_path", "filePath") and isinstance(inner, str):
                yield (path + key, inner)
            else:
                yield from dirs_in(inner, path + key + ".")
    elif isinstance(value, list):
        for inner in value:
            yield from dirs_in(inner, path)


def report(agent, since=0.0):
    """The timeline from `since`, tool calls' directories, replies."""
    print("  timeline (seconds, runs of one session's kind counted):")
    last, count, first_at = None, 0, 0
    lines = []
    for at, kind, detail in agent.events:
        if at < since:
            continue
        if kind == "update":
            key = (agent.name(detail[0]), detail[1])
            if key == last:
                count += 1
                continue
            if last:
                lines.append("    %6.1f %s %s x%d" % (first_at, last[0], last[1], count))
            last, count, first_at = key, 1, at
            continue
        if last:
            lines.append("    %6.1f %s %s x%d" % (first_at, last[0], last[1], count))
            last = None
        lines.append("    %6.1f %s %s" % (at, kind, detail))
    if last:
        lines.append("    %6.1f %s %s x%d" % (first_at, last[0], last[1], count))
    print("\n".join(lines[:160]))
    if len(lines) > 160:
        print("    … %d more" % (len(lines) - 160))
    unnamed = [u for at, s, u in agent.updates if at >= since and s not in agent.names]
    print("  updates naming no session made here: %d %s" % (len(unnamed), sorted({json.dumps(u.get("sessionUpdate")) for u in unnamed})))
    texts = {}
    for at, session, update in agent.updates:
        if at < since:
            continue
        kind = update.get("sessionUpdate")
        if kind in ("tool_call", "tool_call_update"):
            found = sorted(set(dirs_in(update)))
            if found or kind == "tool_call":
                print("  %s %s %s %s: %s" % (agent.name(session), kind, update.get("toolCallId"), json.dumps(update.get("title")), found))
        if kind == "agent_message_chunk":
            content = update.get("content") or {}
            if content.get("type") == "text":
                texts[session] = texts.get(session, "") + content.get("text", "")
    for session, text in texts.items():
        print("  %s replied %r" % (agent.name(session), text[:400]))


class Run:
    def __init__(self, out, label, scenario, command):
        self.out, self.label, self.scenario, self.command = out, label, scenario, command
        self.root = tempfile.mkdtemp(prefix="brindle-shared-")
        self.logs = []

    def dir(self, name, files=None):
        path = os.path.join(self.root, name)
        os.makedirs(path, exist_ok=True)
        for file, text in (files or {}).items():
            with open(os.path.join(path, file), "w", encoding="utf-8") as f:
                f.write(text)
        return path

    def agent(self, suffix="", cwd=None):
        log = os.path.join(self.out, "pending-%s-%s%s.log" % (self.label, self.scenario, suffix))
        if os.path.exists(log):
            os.remove(log)
        agent = Agent(log, self.command, os.path.join(self.out, "agent-stderr-%s-shared-%s.txt" % (self.label, self.scenario)), cwd=cwd)
        agent.log, agent.suffix = log, suffix
        self.logs.append(agent)
        return agent

    def init(self, agent, request_id=None):
        answer = agent.call("initialize", INITIALIZE, request_id=request_id)
        info = result(answer).get("agentInfo") or {}
        caps = result(answer).get("agentCapabilities") or {}
        agent.version = info.get("version", "unknown")
        print("agent:", json.dumps(info), "loadSession:", caps.get("loadSession"))
        print("sessionCapabilities:", json.dumps(caps.get("sessionCapabilities")))
        return caps

    def new(self, agent, name, cwd, request_id=None):
        answer = agent.call("session/new", {"cwd": cwd, "mcpServers": []}, "session/new (%s)" % name, request_id=request_id)
        session = result(answer).get("sessionId")
        if session:
            agent.names[session] = name
        return session, answer

    def finish(self, name=None):
        for agent in self.logs:
            agent.close()
            version = getattr(agent, "version", "unknown")
            final = os.path.join(self.out, "%s-%s-shared-%s%s.log" % (self.label, version, name or self.scenario, agent.suffix))
            if os.path.exists(final):
                os.remove(final)
            os.replace(agent.log, final)
            print("log:", final)


def prompt(agent, session, text, request_id=None):
    return agent.send("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": text}]}, request_id)


def started_tool(agent, session):
    return any(s == session and u.get("sessionUpdate") == "tool_call" for _, s, u in agent.updates)


def streamed(agent, session):
    return any(s == session and u.get("sessionUpdate") == "agent_message_chunk" for _, s, u in agent.updates)


def two(run):
    """C1's start: A and B in two directories."""
    agent = run.agent()
    run.init(agent)
    a, _ = run.new(agent, "A", run.dir("a"))
    b, _ = run.new(agent, "B", run.dir("b"))
    if not (a and b):
        sys.exit("session/new failed")
    return agent, a, b


def overlap(run, b_text=SHORT_B, a_text=PING_A, before_b=None):
    agent, a, b = two(run)
    since = agent.now()
    pa = prompt(agent, a, a_text)
    agent.pump(lambda: started_tool(agent, a) or agent.held, timeout=60)
    if before_b:
        before_b(agent, a, b)
    pb = prompt(agent, b, b_text)
    return agent, a, b, pa, pb, since


def scenario_overlap(run):
    agent, a, b, pa, pb, since = overlap(run)
    agent.pump(lambda: agent.answered(pa) and agent.answered(pb), timeout=240, settle=2)
    agent.show(pa, "session/prompt (A)")
    agent.show(pb, "session/prompt (B)")
    report(agent, since)
    print("stopReasons: A %s, B %s" % (stop_reason(agent, pa), stop_reason(agent, pb)))


def scenario_permission(run):
    agent, a, b = two(run)
    asking = "read-only" if "codex" in run.label else "default"
    agent.call("session/set_config_option", {"sessionId": a, "configId": "mode", "value": asking}, "set mode of A to %s" % asking)
    agent.hold.add(a)
    since = agent.now()
    pa = prompt(agent, a, "Create a file named hello.txt in the current directory containing the word hi, with your file-writing tool.")
    held = agent.pump(lambda: agent.held, timeout=90)
    print("A's permission request held: %s" % held)
    for message in agent.held:
        print("  request id=%s names %s" % (json.dumps(message["id"]), agent.name((message.get("params") or {}).get("sessionId"))))
    pb = prompt(agent, b, "Count from one to thirty in words, one per line.")
    agent.pump(lambda: streamed(agent, b), timeout=90)
    print("B streaming when A's request is answered: %s" % streamed(agent, b))
    agent.release()
    agent.pump(lambda: agent.answered(pa) and agent.answered(pb), timeout=240, settle=2)
    agent.show(pa, "session/prompt (A)")
    agent.show(pb, "session/prompt (B)")
    report(agent, since)
    print("hello.txt in A's directory: %s" % os.path.exists(os.path.join(run.root, "a", "hello.txt")))
    print("stopReasons: A %s, B %s" % (stop_reason(agent, pa), stop_reason(agent, pb)))


def scenario_cancel(run):
    agent, a, b, pa, pb, since = overlap(run, b_text="Count from one to twenty in words, one per line.")
    agent.pump(lambda: streamed(agent, b), timeout=30)
    agent.notify("session/cancel", {"sessionId": a})
    agent.pump(lambda: agent.answered(pa) and agent.answered(pb), timeout=240, settle=2)
    agent.show(pa, "session/prompt (A)")
    agent.show(pb, "session/prompt (B)")
    report(agent, since)
    print("stopReasons: A %s, B %s" % (stop_reason(agent, pa), stop_reason(agent, pb)))


def scenario_close_busy(run):
    b_text = "Run `ping -n 15 127.0.0.1` in your shell tool, wait for it to finish, then reply with the single word YES."
    agent, a, b, pa, pb, since = overlap(run, b_text=b_text)
    agent.pump(lambda: started_tool(agent, b), timeout=60)
    closed = agent.call("session/close", {"sessionId": a}, "session/close (A)", settle=0)
    closed_at = agent.now()
    agent.pump(lambda: agent.answered(pb), timeout=240)
    agent.pump(timeout=5)
    agent.show(pa, "session/prompt (A)")
    agent.show(pb, "session/prompt (B)")
    report(agent, since)
    late = [u.get("sessionUpdate") for at, s, u in agent.updates if s == a and at > closed_at]
    print("A's updates after its close answered: %d %s" % (len(late), sorted(set(late))))
    print("stopReasons: A %s, B %s; close %s" % (stop_reason(agent, pa), stop_reason(agent, pb), "answered" if closed else "unanswered"))


def wait_prompt(agent, session, text, label):
    request_id = prompt(agent, session, text)
    agent.pump(lambda: agent.answered(request_id), timeout=240, settle=2)
    agent.show(request_id, label)
    return request_id


def scenario_fork(run, close):
    agent = run.agent()
    caps = run.init(agent)
    cwd = run.dir("a")
    a, _ = run.new(agent, "A", cwd)
    wait_prompt(agent, a, "Remember the word PELICAN. Reply with the single word OK.", "session/prompt (A)")
    forked = agent.call("session/fork", {"sessionId": a, "cwd": cwd, "mcpServers": []}, "session/fork (A)")
    fork = result(forked).get("sessionId")
    if not fork:
        print("no fork; sessionCapabilities.fork: %s" % json.dumps((caps.get("sessionCapabilities") or {}).get("fork")))
        return
    agent.names[fork] = "F"
    if close:
        agent.call("session/close", {"sessionId": fork}, "session/close (F)")
    since = agent.now()
    loaded = agent.call("session/load", {"sessionId": fork, "cwd": cwd, "mcpServers": []}, "session/load (F)", settle=3)
    replay = [u.get("sessionUpdate") for at, s, u in agent.updates if s == fork and at >= since]
    print("F's replay: %d updates %s" % (len(replay), {k: replay.count(k) for k in dict.fromkeys(replay)}))
    if loaded and "result" in loaded:
        wait_prompt(agent, fork, "What word did I ask you to remember? Reply with that word only.", "session/prompt (F)")
    wait_prompt(agent, a, "Reply with the single word STILL.", "session/prompt (A) after")
    report(agent, since)


def scenario_cwd(run):
    p = run.dir("p")
    french = "Always answer in French, whatever language the question is in.\n"
    q = run.dir("q", {"AGENTS.md": french, "CLAUDE.md": french})
    agent = run.agent(cwd=p)
    run.init(agent)
    print("process directory P:", p)
    print("session directory Q:", q)
    session, _ = run.new(agent, "Q", q)
    since = agent.now()
    wait_prompt(agent, session, "Run `cd` and print the current directory.", "session/prompt (Q)")
    report(agent, since)


def scenario_ids(run):
    agent = run.agent()
    run.init(agent, request_id=1)
    cwd = run.dir("a")
    big_new, big_prompt = 4294967297, 4294967298
    session, _ = run.new(agent, "A", cwd, request_id=big_new)
    good = session is not None
    if session:
        request_id = prompt(agent, session, "Reply with the single word OK.", big_prompt)
        agent.pump(lambda: agent.answered(request_id), timeout=120, settle=2)
        good = agent.show(request_id, "session/prompt (A)") is not None
    print("answers by id:", sorted(agent.answers))
    run.finish()
    if good and session:
        print("ids kept: yes")
        return
    print("ids kept: no; again with string ids")
    run2 = Run(run.out, run.label, "ids-string", run.command)
    agent = run2.agent()
    run2.init(agent, request_id=1)
    session, _ = run2.new(agent, "A", run2.dir("a"), request_id="1:1")
    if session:
        request_id = prompt(agent, session, "Reply with the single word OK.", "1:2")
        agent.pump(lambda: agent.answered(request_id), timeout=120, settle=2)
        agent.show(request_id, "session/prompt (A)")
    print("answers by id:", sorted(agent.answers))
    run2.finish()


def scenario_continue(run, method):
    cwd = run.dir("x")
    first = run.agent("-setup")
    run.init(first)
    x, _ = run.new(first, "X", cwd)
    wait_prompt(first, x, "Remember the word FALCON. Reply with the single word OK.", "session/prompt (X)")
    first.close()
    print("X's process ended")
    agent = run.agent()
    run.init(agent)
    a, _ = run.new(agent, "A", run.dir("a"))
    wait_prompt(agent, a, "Remember the word HERON. Reply with the single word OK.", "session/prompt (A)")
    agent.names[x] = "X"
    since = agent.now()
    loaded = agent.call(method, {"sessionId": x, "cwd": cwd, "mcpServers": []}, "%s (X)" % method, settle=3)
    replay = [u.get("sessionUpdate") for at, s, u in agent.updates if s == x and at >= since]
    print("X's replay: %d updates %s" % (len(replay), {k: replay.count(k) for k in dict.fromkeys(replay)}))
    if loaded and "result" in loaded:
        wait_prompt(agent, x, "What word did I ask you to remember? Reply with that word only.", "session/prompt (X)")
    wait_prompt(agent, a, "What word did I ask you to remember? Reply with that word only.", "session/prompt (A)")
    report(agent, since)


def main(out, label, scenario, command):
    if scenario not in SCENARIOS:
        sys.exit("--only one of: " + ", ".join(SCENARIOS))
    os.makedirs(out, exist_ok=True)
    run = Run(out, label, scenario, command)
    print("== %s %s (directories under %s)" % (label, scenario, run.root))
    try:
        if scenario == "overlap":
            scenario_overlap(run)
        elif scenario == "permission":
            scenario_permission(run)
        elif scenario == "cancel":
            scenario_cancel(run)
        elif scenario == "close-busy":
            scenario_close_busy(run)
        elif scenario in ("fork-here", "fork-here-open"):
            scenario_fork(run, close=scenario == "fork-here")
        elif scenario == "cwd":
            scenario_cwd(run)
        elif scenario == "ids":
            return scenario_ids(run)
        elif scenario in ("continue-here", "continue-here-resume"):
            scenario_continue(run, "session/load" if scenario == "continue-here" else "session/resume")
    finally:
        if scenario != "ids":
            run.finish()
