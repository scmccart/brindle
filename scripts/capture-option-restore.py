#!/usr/bin/env python3
"""Captures what a continued conversation keeps and whether setting options
back takes effect (OpenSpec change `agents-option-restore`), with no window.

    capture-option-restore.py --out DIR --kind claude|codex|agy|copilot -- AGENT [ARGS...]

claude / codex / agy: run 1 sets non-default mode and model, sends a prompt
and ends; run 2 starts the agent again, continues the session (resume where
advertised, else load), reports what the answer holds, sets the values back
(`session/set_config_option`; Codex's mode also with `session/set_mode`),
sends a prompt and reports the model the turn ran on (from `usage` and
`_meta`). copilot: while the session is ready, changes mode and permissions
and lets turns run, printing every `config_option_update` and whether a
`currentValue` is empty. The log is DIR/option-restore-KIND.log.
"""

import json
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402

# What to set in run 1 and again in run 2 (config id, value).
PLAN = {
    "claude": {"set": [("model", "haiku")], "mode": None},
    "codex": {"set": [("model", "gpt-5.6-terra"), ("mode", "read-only")], "mode": "read-only"},
    "agy": {"set": [("mode", "plan"), ("model", None)], "mode": None},
}
PROMPT = "Reply with just OK."


def values(result):
    found = {}
    if result.get("modes"):
        found["currentModeId"] = result["modes"].get("currentModeId")
    if result.get("models"):
        found["currentModelId"] = result["models"].get("currentModelId")
    for option in result.get("configOptions") or []:
        found["option:" + option.get("id", "?")] = option.get("currentValue")
    return found


def models_used(answer):
    meta = ((answer.get("result") or {}).get("_meta") or {}).get("quota") or {}
    return [m.get("model") for m in meta.get("model_usage") or []]


def resolve(plan, result):
    """The plan's `None` values (agy's model) become another choice offered."""
    chosen = []
    for config_id, value in plan:
        if value is None:
            for option in result.get("configOptions") or []:
                if option.get("id") == config_id:
                    value = next((c["value"] for c in option.get("options") or [] if c.get("value") != option.get("currentValue")), None)
        if value is not None:
            chosen.append((config_id, value))
    return chosen


def print_updates(client, label):
    kinds = {}
    for update in client.updates:
        kind = update.get("sessionUpdate")
        if kind in ("config_option_update", "current_mode_update", "model_update"):
            shown = {o.get("id"): o.get("currentValue") for o in update.get("configOptions") or []} or update.get("currentModeId")
            print("  %s: %s %s" % (label, kind, json.dumps(shown)[:300]))
        else:
            kinds[kind] = kinds.get(kind, 0) + 1
    print("  %s: other updates %s" % (label, kinds))
    del client.updates[:]


def continuing(out, agent, kind):
    log = os.path.join(out, "option-restore-%s.log" % kind)
    if os.path.exists(log):
        os.remove(log)
    stderr = os.path.join(out, "agent-stderr-restore-%s.txt" % kind)
    cwd = tempfile.mkdtemp(prefix="brindle-capture-")
    plan = PLAN[kind]

    client = acpclient.Client(log, agent, stderr)
    init = client.call("initialize", acpclient.INITIALIZE)
    capabilities = (init.get("result") or {}).get("agentCapabilities") or {}
    print("agent:", (init.get("result") or {}).get("agentInfo"))
    new = client.call("session/new", {"cwd": cwd, "mcpServers": []})
    result = new.get("result") or {}
    session = result["sessionId"]
    print("new reports:", json.dumps(values(result)))
    chosen = resolve(plan["set"], result)
    for config_id, value in chosen:
        client.call("session/set_config_option", {"sessionId": session, "configId": config_id, "value": value}, "set %s=%s" % (config_id, value))
    done = client.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": PROMPT}]}, "run 1 prompt", settle=3)
    print("run 1 turn ran on:", models_used(done))
    client.close()

    client = acpclient.Client(log, agent, stderr)
    client.call("initialize", acpclient.INITIALIZE)
    method = "session/resume" if "resume" in (capabilities.get("sessionCapabilities") or {}) else "session/load"
    del client.updates[:]
    answer = client.call(method, {"sessionId": session, "cwd": cwd, "mcpServers": []}, method, settle=4)
    after = values(answer.get("result") or {})
    print("%s reports: %s" % (method, json.dumps(after)))
    print_updates(client, "after " + method)
    print("set in run 1:", json.dumps(chosen))
    for config_id, value in chosen:
        got = client.call("session/set_config_option", {"sessionId": session, "configId": config_id, "value": value}, "set back %s=%s" % (config_id, value))
        print("   answer holds %s = %s" % (config_id, json.dumps({o.get("id"): o.get("currentValue") for o in (got.get("result") or {}).get("configOptions") or []}.get(config_id))))
        print_updates(client, "after set back %s" % config_id)
    if plan["mode"]:
        got = client.call("session/set_mode", {"sessionId": session, "modeId": plan["mode"]}, "session/set_mode %s" % plan["mode"])
        print_updates(client, "after set_mode")
    done = client.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": PROMPT}]}, "run 2 prompt", settle=3)
    print("run 2 turn ran on:", models_used(done))
    print_updates(client, "after the prompt")
    client.close()
    print("log:", log)


def copilot(out, agent):
    log = os.path.join(out, "option-restore-copilot.log")
    if os.path.exists(log):
        os.remove(log)
    client = acpclient.Client(log, agent, os.path.join(out, "agent-stderr-restore-copilot.txt"))
    client.call("initialize", acpclient.INITIALIZE)
    new = client.call("session/new", {"cwd": tempfile.mkdtemp(prefix="brindle-capture-"), "mcpServers": []})
    session = (new.get("result") or {}).get("sessionId")
    mode_option = next((o for o in (new["result"].get("configOptions") or []) if o["id"] == "mode"), None)
    modes = [c["value"] for c in mode_option["options"]]
    print("modes:", modes)
    steps = [("mode", modes[1]), ("allow_all", "auto"), ("mode", modes[0])]
    empty = 0
    for config_id, value in steps:
        client.call("session/set_config_option", {"sessionId": session, "configId": config_id, "value": value}, "set %s=%s" % (config_id, value))
        print_updates(client, "after set %s" % config_id)
        client.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": PROMPT}]}, "prompt", settle=4)
        for update in client.updates:
            if update.get("sessionUpdate") == "config_option_update":
                empty += sum(1 for o in update.get("configOptions") or [] if o.get("currentValue") == "")
        print_updates(client, "during the turn")
    print("config_option_update entries with an empty currentValue while ready:", empty)
    client.close()
    print("log:", log)


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    opts, agent = args[:split], args[split + 1 :]
    out = opts[opts.index("--out") + 1]
    kind = opts[opts.index("--kind") + 1]
    os.makedirs(out, exist_ok=True)
    if kind == "copilot":
        copilot(out, agent)
    else:
        continuing(out, agent, kind)


if __name__ == "__main__":
    main()
