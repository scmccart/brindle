#!/usr/bin/env python3
"""Captures what `/clear` and `/rename` need from an ACP agent (OpenSpec
change `agents-clear-rename`, design "Capture requests"), with no window,
behind scripts/acp-log-wrapper.py, which writes the fixtures' log.

    capture-clear-rename.py --out DIR --mode two-sessions|rename -- AGENT [ARGS...]
    capture-clear-rename.py --out DIR --mode shared --label NAME --only SCENARIO -- AGENT [ARGS...]

  --mode two-sessions  request 1: initialize, session/new (A), a prompt in A,
                       a second session/new (B) on the same connection, a
                       prompt in B, session/close of A, then session/list.
                       Writes DIR/two-sessions.log.
  --mode rename        request 2: initialize, session/new, `/rename Build`
                       sent as a prompt, then session/list. Writes
                       DIR/rename-command.log.

  --mode shared        OpenSpec change `agents-shared-process`'s captures C1-C8:
                       zones sharing one agent process, several sessions on
                       one connection (scripts/capture_shared.py). Writes
                       DIR/NAME-VERSION-shared-SCENARIO.log, NAME the agent's
                       label (`claude-agent-acp`, `codex-acp`, `copilot`,
                       `antigravity`) and VERSION from its `initialize`.

It sends what Brindle sends in `initialize`, `session/new` and
`session/list`. The facts are printed: each answer, the updates each
session got (by session id, so A's after its close show), each
`session_info_update`, and whether each session is listed.
"""

import json
import os
import queue
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402


class Client(acpclient.Client):
    """`acpclient.Client`, keeping each update with its session id."""

    def wait(self, request_id, timeout=240, settle=1.5):
        deadline = time.time() + timeout
        answer = None
        quiet_until = None
        while time.time() < deadline:
            try:
                message = self.messages.get(timeout=0.5)
            except queue.Empty:
                if answer is not None and time.time() >= quiet_until:
                    return answer
                continue
            if message is None:
                raise SystemExit("the agent closed its output")
            if "method" in message and "id" in message:
                self.requests.append((message["method"], message.get("params")))
                self._send({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32601, "message": "not here"}})
            elif "method" in message:
                if message["method"] == "session/update":
                    params = message.get("params") or {}
                    self.updates.append((params.get("sessionId"), params.get("update") or {}))
            elif request_id is not None and message.get("id") == request_id:
                answer = message
                quiet_until = time.time() + settle
                continue
            if answer is not None:
                quiet_until = time.time() + settle
        if request_id is None:
            return None
        raise SystemExit("timed out")

    def quiet(self, seconds):
        """Reads whatever arrives for `seconds`."""
        self.wait(None, timeout=seconds)


def summary(client, label, names):
    """Prints, then forgets, the updates so far: kinds per session, and
    every session_info_update and text reply in full."""
    per = {}
    texts = {}
    for session, update in client.updates:
        name = names.get(session, session)
        kind = update.get("sessionUpdate")
        per.setdefault(name, {}).setdefault(kind, 0)
        per[name][kind] += 1
        if kind == "session_info_update":
            print("  %s: %s session_info_update %s" % (label, name, json.dumps(update)))
        if kind == "agent_message_chunk":
            content = update.get("content") or {}
            if content.get("type") == "text":
                texts[name] = texts.get(name, "") + content.get("text", "")
    for name, kinds in per.items():
        print("  %s: %s updates %s" % (label, name, kinds))
    for name, text in texts.items():
        print("  %s: %s replied %r" % (label, name, text[:300]))
    if not per:
        print("  %s: no updates" % label)
    del client.updates[:]


def listed(answer, ids, names):
    sessions = ((answer or {}).get("result") or {}).get("sessions") or []
    seen = {s.get("sessionId"): s for s in sessions}
    for session in ids:
        entry = seen.get(session)
        state = "listed %s" % json.dumps({k: entry.get(k) for k in ("title", "updatedAt")}) if entry else "not listed"
        print("  %s: %s" % (names[session], state))
    print("  %d session(s) listed for the directory" % len(sessions))


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    opts, agent = args[:split], args[split + 1 :]
    out = opts[opts.index("--out") + 1]
    mode = opts[opts.index("--mode") + 1]
    if mode == "shared":
        import capture_shared

        return capture_shared.main(out, opts[opts.index("--label") + 1], opts[opts.index("--only") + 1], agent)
    if mode not in ("two-sessions", "rename"):
        sys.exit(__doc__)
    os.makedirs(out, exist_ok=True)
    log = os.path.join(out, mode + (".log" if mode == "two-sessions" else "-command.log"))
    if os.path.exists(log):
        os.remove(log)
    cwd = tempfile.mkdtemp(prefix="brindle-capture-")
    client = Client(log, agent, os.path.join(out, "agent-stderr-%s.txt" % mode))
    names = {}
    try:
        init = client.call("initialize", acpclient.INITIALIZE)
        result = init.get("result") or {}
        print("agent:", json.dumps(result.get("agentInfo")))
        print("sessionCapabilities:", json.dumps((result.get("agentCapabilities") or {}).get("sessionCapabilities")))

        def new(name):
            answer = client.call("session/new", {"cwd": cwd, "mcpServers": []}, "session/new (%s)" % name)
            session = (answer.get("result") or {}).get("sessionId")
            if session:
                names[session] = name
            return session

        def prompt(session, text):
            client.call(
                "session/prompt",
                {"sessionId": session, "prompt": [{"type": "text", "text": text}]},
                "session/prompt (%s)" % names.get(session, session),
                settle=3,
            )
            summary(client, "after the prompt in %s" % names.get(session, session), names)

        first = new("A")
        if not first:
            sys.exit("session/new failed")
        summary(client, "after session/new A", names)
        if mode == "rename":
            prompt(first, "/rename Build")
            answer = client.call("session/list", {"cwd": cwd}, "session/list")
            summary(client, "after session/list", names)
            listed(answer, [first], names)
            return
        prompt(first, "Reply with the single word OK.")
        second = new("B")
        summary(client, "after session/new B", names)
        if not second:
            print("the second session/new was refused")
            return
        prompt(second, "Reply with the single word YES.")
        client.call("session/close", {"sessionId": first}, "session/close (A)", settle=3)
        summary(client, "after session/close A", names)
        # A's updates should stop: anything for A from here on is after its close.
        client.quiet(5)
        late = [update for session, update in client.updates if session == first]
        print("  updates for A in the 5 s after its close: %d" % len(late))
        summary(client, "5 s after the close", names)
        answer = client.call("session/list", {"cwd": cwd}, "session/list")
        summary(client, "after session/list", names)
        listed(answer, [first, second], names)
    finally:
        client.close()
        print("log:", log)


if __name__ == "__main__":
    main()
