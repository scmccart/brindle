#!/usr/bin/env python3
"""Captures whether an ACP agent calls `terminal/create` once the client
offers it (OpenSpec change `agents-client-terminals`), with no window.

    capture-client-terminal.py --out DIR -- AGENT [ARGS...]

`initialize` carries `clientCapabilities.terminal: true`. The prompt asks
for `seq 1 4`; if the agent doesn't call `terminal/create`, a second prompt
asks for `cmd /c echo 1 2 3 4`. Every permission is allowed, and the
terminal requests get canned answers (nothing runs). The log is
DIR/client-terminal.log; the facts are printed.
"""

import json
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402

PROMPTS = [
    "Run the shell command `seq 1 4` and tell me its output.",
    "Run `cmd /c echo 1 2 3 4` and tell me its output.",
]

CANNED = {
    "terminal/create": {"terminalId": "brindle-1"},
    "terminal/output": {"output": "1\n2\n3\n4\n", "truncated": False, "exitStatus": {"exitCode": 0, "signal": None}},
    "terminal/wait_for_exit": {"exitCode": 0, "signal": None},
    "terminal/kill": {},
    "terminal/release": {},
}


def allow(message):
    """Answers a request: a permission with an allow option, else canned."""
    method, params = message["method"], message.get("params") or {}
    if method == "session/request_permission":
        options = params.get("options") or []
        pick = next((o for o in options if "allow" in str(o.get("kind", o.get("optionId", ""))).lower()), None)
        pick = pick or (options[0] if options else None)
        if pick is None:
            return ("result", {"outcome": {"outcome": "cancelled"}})
        return ("result", {"outcome": {"outcome": "selected", "optionId": pick.get("optionId")}})
    if method in CANNED:
        return ("result", CANNED[method])
    return None


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    out = args[:split][args[:split].index("--out") + 1]
    agent = args[split + 1 :]
    os.makedirs(out, exist_ok=True)
    log = os.path.join(out, "client-terminal.log")
    if os.path.exists(log):
        os.remove(log)
    client = acpclient.Client(log, agent, os.path.join(out, "agent-stderr-client-terminal.txt"), on_request=allow)

    init = dict(acpclient.INITIALIZE)
    init["clientCapabilities"] = {
        "auth": {"terminal": True},
        "session": {"configOptions": {"boolean": {}}},
        "terminal": True,
    }
    answer = client.call("initialize", init)
    print("agent:", (answer.get("result") or {}).get("agentInfo"))
    new = client.call("session/new", {"cwd": tempfile.mkdtemp(prefix="brindle-capture-"), "mcpServers": []})
    session = (new.get("result") or {}).get("sessionId")
    if not session:
        acpclient.stop(client.child)
        sys.exit("session/new failed")

    used = []
    for text in PROMPTS:
        used.append(text)
        del client.updates[:]
        client.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": text}]}, "session/prompt", settle=3)
        called = [m for m, _ in client.requests if m == "terminal/create"]
        for update in client.updates:
            if update.get("sessionUpdate") in ("tool_call", "tool_call_update"):
                terminals = [c for c in update.get("content") or [] if c.get("type") == "terminal"]
                print("  %s kind=%s status=%s title=%r terminal content=%s" % (
                    update.get("sessionUpdate"), update.get("kind"), update.get("status"), update.get("title"), json.dumps(terminals)))
        if called:
            break
    print("prompts used:", used)
    print("agent -> client requests, in order:")
    for method, params in client.requests:
        print("  ", method, json.dumps(params)[:400])
    client.close()
    print("log:", log)


if __name__ == "__main__":
    main()
