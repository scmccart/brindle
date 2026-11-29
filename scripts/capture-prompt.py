#!/usr/bin/env python3
"""Runs prompts through an agent with every permission allowed, logging the
raw ACP lines (scripts/acp-log-wrapper.py), with no window.

    capture-prompt.py --out DIR --name NAME [--prompt TEXT]... -- AGENT [ARGS...]

The log is DIR/NAME.log. Each prompt is sent in order in one session, and
the `tool_call` / `tool_call_update` lines of each are printed with their
raw input and content items.
"""

import json
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402


def allow(message):
    if message["method"] != "session/request_permission":
        return None
    options = (message.get("params") or {}).get("options") or []
    pick = next((o for o in options if "allow" in str(o.get("kind", o.get("optionId", ""))).lower()), None)
    pick = pick or (options[0] if options else None)
    if pick is None:
        return ("result", {"outcome": {"outcome": "cancelled"}})
    return ("result", {"outcome": {"outcome": "selected", "optionId": pick.get("optionId")}})


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    opts, agent = args[:split], args[split + 1 :]
    out = opts[opts.index("--out") + 1]
    name = opts[opts.index("--name") + 1]
    prompts = [opts[i + 1] for i, o in enumerate(opts) if o == "--prompt"]
    os.makedirs(out, exist_ok=True)
    log = os.path.join(out, name + ".log")
    if os.path.exists(log):
        os.remove(log)
    client = acpclient.Client(log, agent, os.path.join(out, "agent-stderr-%s.txt" % name), on_request=allow)
    answer = client.call("initialize", acpclient.INITIALIZE)
    print("agent:", (answer.get("result") or {}).get("agentInfo"))
    new = client.call("session/new", {"cwd": tempfile.mkdtemp(prefix="brindle-capture-"), "mcpServers": []})
    session = (new.get("result") or {}).get("sessionId")
    if not session:
        acpclient.stop(client.child)
        sys.exit("session/new failed")
    for text in prompts:
        del client.updates[:]
        client.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": text}]}, "session/prompt", settle=3)
        for update in client.updates:
            if update.get("sessionUpdate") in ("tool_call", "tool_call_update"):
                print("  %s kind=%s status=%s title=%r rawInput=%s content=%s" % (
                    update.get("sessionUpdate"), update.get("kind"), update.get("status"), update.get("title"),
                    json.dumps(update.get("rawInput"))[:300], json.dumps(update.get("content"))[:300]))
    client.close()
    print("log:", log)


if __name__ == "__main__":
    main()
