#!/usr/bin/env python3
"""Captures an ACP agent's `session/set_title` and `usage_update` cost
(OpenSpec change `agents-session-info`), with no window: it speaks ACP to
the agent itself, behind scripts/acp-log-wrapper.py, which writes the
fixtures' log.

    capture-session-info.py --out DIR --mode title|usage [--turns N] -- AGENT [ARGS...]

  --mode title   initialize, session/new, a prompt (the agent names the
                 conversation), session/set_title "Renamed by Brindle", a
                 second prompt, session/list, session/set_title with
                 "  padded   title  ", session/list again. Writes DIR/set-title.log.
  --mode usage   N prompts (default 3) in one session, so the log holds the
                 `usage_update`s of several turns. Writes DIR/usage-cost.log.

It sends what Brindle sends in `initialize`, `session/new` and
`session/list`. The facts are printed: what `initialize` advertises, each
answer, each `session_info_update` and `usage_update` that arrives.
"""

import json
import os
import queue
import subprocess
import sys
import tempfile
import threading
import time

WRAPPER = os.path.join(os.path.dirname(os.path.abspath(__file__)), "acp-log-wrapper.py")


def stop(child):
    """Ends the wrapper and the agent under it."""
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)], capture_output=True)


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    opts, agent = args[:split], args[split + 1 :]
    out = opts[opts.index("--out") + 1]
    mode = opts[opts.index("--mode") + 1]
    turns = int(opts[opts.index("--turns") + 1]) if "--turns" in opts else 3
    os.makedirs(out, exist_ok=True)
    log = os.path.join(out, "set-title.log" if mode == "title" else "usage-cost.log")
    if os.path.exists(log):
        os.remove(log)
    cwd = tempfile.mkdtemp(prefix="brindle-capture-")

    child = subprocess.Popen(
        [sys.executable, WRAPPER, "--log", log, "--"] + agent,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=open(os.path.join(out, "agent-stderr-%s.txt" % mode), "wb"),
        # Claude Code refuses to start inside another Claude Code session, and
        # takes its parent's settings (a Git Bash path) from these.
        env={k: v for k, v in os.environ.items() if not k.upper().startswith("CLAUDE")},
        bufsize=0,
    )
    messages = queue.Queue()

    def read():
        for line in iter(child.stdout.readline, b""):
            try:
                messages.put(json.loads(line))
            except ValueError:
                pass
        messages.put(None)

    threading.Thread(target=read, daemon=True).start()
    next_id = [0]
    updates = []

    def request(method, params):
        next_id[0] += 1
        child.stdin.write(
            json.dumps({"jsonrpc": "2.0", "id": next_id[0], "method": method, "params": params}).encode() + b"\n"
        )
        return next_id[0]

    def pump(until=None, timeout=180, settle=0.0):
        """Reads messages until the answer to `until` (and `settle` seconds more)."""
        deadline = time.time() + timeout
        answer = None
        quiet_until = None
        while time.time() < deadline:
            try:
                message = messages.get(timeout=0.5)
            except queue.Empty:
                if answer is not None and time.time() >= quiet_until:
                    return answer
                if until is None and time.time() >= quiet_until:
                    return None
                continue
            if message is None:
                raise SystemExit("the agent closed its output")
            if until is not None and message.get("id") == until and "method" not in message:
                answer = message
                quiet_until = time.time() + settle
                continue
            if "method" in message and "id" in message:
                child.stdin.write(
                    json.dumps({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32601, "message": "not here"}}).encode()
                    + b"\n"
                )
            elif message.get("method") == "session/update":
                updates.append((message.get("params") or {}).get("update") or {})
            if answer is not None:
                quiet_until = time.time() + settle
        raise SystemExit("timed out")

    def drain(label):
        """Prints, then forgets, the updates that matter and the others' kinds."""
        kinds = {}
        for update in updates:
            kind = update.get("sessionUpdate")
            if kind in ("session_info_update", "usage_update"):
                print("  %s: %s" % (label, json.dumps(update)))
            else:
                kinds[kind] = kinds.get(kind, 0) + 1
        print("  %s: other updates %s" % (label, kinds))
        del updates[:]

    def call(method, params, label=None, settle=1.5):
        answer = pump(request(method, params), settle=settle)
        print("%s -> %s" % (label or method, json.dumps({k: v for k, v in answer.items() if k in ("result", "error")})[:700]))
        return answer

    init = call(
        "initialize",
        {
            "protocolVersion": 1,
            "clientCapabilities": {"auth": {"terminal": True}, "session": {"configOptions": {"boolean": {}}}},
            "clientInfo": {"name": "brindle", "version": "0.3.0"},
        },
    )
    capabilities = (init.get("result") or {}).get("agentCapabilities") or {}
    print("agent:", (init.get("result") or {}).get("agentInfo"))
    print("sessionCapabilities:", json.dumps(capabilities.get("sessionCapabilities")))
    new = call("session/new", {"cwd": cwd, "mcpServers": []})
    session = (new.get("result") or {}).get("sessionId")
    if not session:
        stop(child)
        sys.exit("session/new failed")
    del updates[:]

    def prompt(text):
        call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": text}]}, "session/prompt", settle=3)
        drain("after the prompt")

    if mode == "usage":
        for number in range(1, turns + 1):
            prompt("Turn %d: reply with the single word OK." % number)
    else:
        prompt("Say hello in one short sentence.")
        call("session/set_title", {"sessionId": session, "title": "Renamed by Brindle"}, "set_title #1", settle=3)
        drain("after set_title #1")
        prompt("Say goodbye in one short sentence.")
        call("session/list", {"cwd": cwd}, "session/list #1")
        drain("after list #1")
        call("session/set_title", {"sessionId": session, "title": "  padded   title  "}, "set_title #2 (padded)", settle=3)
        drain("after set_title #2")
        call("session/list", {"cwd": cwd}, "session/list #2")
        drain("after list #2")

    child.stdin.close()
    try:
        child.wait(timeout=15)
    except subprocess.TimeoutExpired:
        stop(child)
    print("log:", log)


if __name__ == "__main__":
    main()
