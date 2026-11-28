#!/usr/bin/env python3
"""Captures an ACP agent's answers to `session/set_model` (OpenSpec change
`agents-commands`, task 1.5), with no window: it speaks ACP to the agent
itself, behind scripts/acp-log-wrapper.py, which writes the fixtures' log.

    capture-set-model.py --out DIR [--listed | --unlisted] [--model ID]
                         [--prompt TEXT] -- AGENT [ARGS...]

  --listed     sets a model from the `models.availableModels` of the
               `session/new` answer, other than the current one (or --model)
  --unlisted   sets `no-such-model` (or --model)

It sends what Brindle sends: the same `initialize` and `session/new`
params, then `session/set_model {sessionId, modelId}`, then one short
prompt, so the log shows whether the model in effect changed. The log is
DIR/set-model[-unlisted].log; the facts are printed.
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
    unlisted = "--unlisted" in opts
    model = opts[opts.index("--model") + 1] if "--model" in opts else None
    prompt = opts[opts.index("--prompt") + 1] if "--prompt" in opts else "Reply with just OK."
    os.makedirs(out, exist_ok=True)
    log = os.path.join(out, "set-model-unlisted.log" if unlisted else "set-model.log")
    if os.path.exists(log):
        os.remove(log)
    cwd = tempfile.mkdtemp(prefix="brindle-capture-")

    child = subprocess.Popen(
        [sys.executable, WRAPPER, "--log", log, "--"] + agent,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=open(os.path.join(out, "agent-stderr.txt"), "wb"),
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

    def request(method, params):
        next_id[0] += 1
        child.stdin.write(
            json.dumps({"jsonrpc": "2.0", "id": next_id[0], "method": method, "params": params}).encode() + b"\n"
        )
        return next_id[0]

    updates = []

    def answer(request_id, timeout=180):
        deadline = time.time() + timeout
        while time.time() < deadline:
            try:
                message = messages.get(timeout=1)
            except queue.Empty:
                continue
            if message is None:
                raise SystemExit("the agent closed its output")
            if message.get("id") == request_id and "method" not in message:
                return message
            if "method" in message and "id" in message:
                # An agent's request (permission): refuse, so the turn ends.
                child.stdin.write(
                    json.dumps({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32601, "message": "not here"}}).encode()
                    + b"\n"
                )
            else:
                updates.append(message)
        raise SystemExit("timed out waiting for the answer to %s" % request_id)

    init = answer(
        request(
            "initialize",
            {
                "protocolVersion": 1,
                "clientCapabilities": {"auth": {"terminal": True}, "session": {"configOptions": {"boolean": {}}}},
                "clientInfo": {"name": "brindle", "version": "0.3.0"},
            },
        )
    )
    info = (init.get("result") or {}).get("agentInfo")
    new = answer(request("session/new", {"cwd": cwd, "mcpServers": []}))
    result = new.get("result") or {}
    session = result.get("sessionId")
    if not session:
        print("session/new failed:", json.dumps(new.get("error") or new))
        stop(child)
        sys.exit(1)
    models = result.get("models") or {}
    available = [m.get("modelId") for m in models.get("availableModels", [])]
    current = models.get("currentModelId")
    print("agent:", info)
    print("session/new models: current=%r available=%r" % (current, available))
    if unlisted:
        target = model or "no-such-model"
    else:
        target = model or next((m for m in available if m != current), None)
        if target is None:
            sys.exit("the agent lists no other model to set")
    del updates[:]
    reply = answer(request("session/set_model", {"sessionId": session, "modelId": target}))
    print("session/set_model modelId=%r -> %s" % (target, json.dumps({k: v for k, v in reply.items() if k in ("result", "error")})))
    time.sleep(2)
    print("updates after set_model:", [(m.get("method"), (m.get("params") or {}).get("update", {}).get("sessionUpdate")) for m in updates])
    del updates[:]
    done = answer(request("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": prompt}]}), 240)
    print("session/prompt ->", json.dumps(done.get("result") or done.get("error")))
    kinds = {}
    for m in updates:
        kind = (m.get("params") or {}).get("update", {}).get("sessionUpdate", m.get("method"))
        kinds[kind] = kinds.get(kind, 0) + 1
    print("updates during the prompt:", kinds)
    child.stdin.close()
    try:
        child.wait(timeout=15)
    except subprocess.TimeoutExpired:
        stop(child)
    print("log:", log)


if __name__ == "__main__":
    main()
