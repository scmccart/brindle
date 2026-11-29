#!/usr/bin/env python3
"""Captures what an ACP agent reports for a continued conversation's mode,
model and config options (OpenSpec change `agents-option-defaults`,
decision 6), with no window.

    capture-continue-options.py --out DIR -- AGENT [ARGS...]

Run 1: initialize, session/new, then each mode and model config option set
to a value other than the current one (`session/set_config_option`; the
legacy `session/set_mode` / `session/set_model` when the answer has no
config options), one prompt, and the process ends. Run 2: the agent
starts again and continues the session with `session/resume` where it
advertises `sessionCapabilities.resume`, else `session/load`. The log is
DIR/continue-options.log (both runs); the facts are printed.
"""

import json
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402


def current_values(result):
    """What an answer reports: mode, model and each config option's value."""
    found = {}
    if result.get("modes"):
        found["modes.currentModeId"] = result["modes"].get("currentModeId")
    if result.get("models"):
        found["models.currentModelId"] = result["models"].get("currentModelId")
    for option in result.get("configOptions") or []:
        found["option:" + option.get("id", "?")] = option.get("currentValue")
    return found


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    out = args[:split][args[:split].index("--out") + 1]
    agent = args[split + 1 :]
    os.makedirs(out, exist_ok=True)
    log = os.path.join(out, "continue-options.log")
    if os.path.exists(log):
        os.remove(log)
    stderr = os.path.join(out, "agent-stderr-continue-options.txt")
    cwd = tempfile.mkdtemp(prefix="brindle-capture-")

    # Run 1.
    client = acpclient.Client(log, agent, stderr)
    init = client.call("initialize", acpclient.INITIALIZE)
    capabilities = (init.get("result") or {}).get("agentCapabilities") or {}
    print("agent:", (init.get("result") or {}).get("agentInfo"))
    print("loadSession:", capabilities.get("loadSession"), "sessionCapabilities:", json.dumps(capabilities.get("sessionCapabilities")))
    new = client.call("session/new", {"cwd": cwd, "mcpServers": []})
    result = new.get("result") or {}
    session = result.get("sessionId")
    if not session:
        acpclient.stop(client.child)
        sys.exit("session/new failed")
    print("new reports:", json.dumps(current_values(result)))
    wanted = {}
    options = result.get("configOptions") or []
    for option in options:
        if option.get("category") in ("mode", "model", "permissions") or option.get("id") in ("mode", "model", "allow_all"):
            choices = [c.get("value") for c in option.get("options") or [] if "value" in c]
            other = next((c for c in choices if c != option.get("currentValue")), None)
            if other is not None:
                wanted[option["id"]] = other
    if not options:
        modes = [m.get("id") for m in (result.get("modes") or {}).get("availableModes", [])]
        models = [m.get("modelId") for m in (result.get("models") or {}).get("availableModels", [])]
        mode = next((m for m in modes if m != (result.get("modes") or {}).get("currentModeId")), None)
        model = next((m for m in models if m != (result.get("models") or {}).get("currentModelId")), None)
        if mode:
            client.call("session/set_mode", {"sessionId": session, "modeId": mode}, "set_mode %s" % mode)
            wanted["legacy.mode"] = mode
        if model:
            client.call("session/set_model", {"sessionId": session, "modelId": model}, "set_model %s" % model)
            wanted["legacy.model"] = model
    for config_id, value in wanted.items():
        if config_id.startswith("legacy."):
            continue
        client.call("session/set_config_option", {"sessionId": session, "configId": config_id, "value": value},
                    "set_config_option %s=%s" % (config_id, value))
    print("values set:", json.dumps(wanted))
    client.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": "Reply with just OK."}]}, "session/prompt", settle=3)
    client.close()

    # Run 2: the agent starts again and continues the session.
    client = acpclient.Client(log, agent, stderr)
    client.call("initialize", acpclient.INITIALIZE)
    sessions = capabilities.get("sessionCapabilities") or {}
    method = "session/resume" if "resume" in sessions else "session/load"
    del client.updates[:]
    answer = client.call(method, {"sessionId": session, "cwd": cwd, "mcpServers": []}, method, settle=4)
    reported = current_values(answer.get("result") or {})
    print("%s reports: %s" % (method, json.dumps(reported)))
    kinds = {}
    for update in client.updates:
        kind = update.get("sessionUpdate")
        if kind in ("current_mode_update", "config_option_update", "model_update"):
            print("  update:", json.dumps(update)[:600])
        else:
            kinds[kind] = kinds.get(kind, 0) + 1
    print("  other updates:", kinds)
    client.close()
    print("log:", log)


if __name__ == "__main__":
    main()
