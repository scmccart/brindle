#!/usr/bin/env python3
"""Captures what claude-agent-acp sends a client that declares JetBrains'
AIR extensions (OpenSpec change `agents-air-extensions`, task 1.1), with no
window.

    capture-air.py --out DIR --version V [--name N] [--old] [--only S1,S2] [--load ID] -- AGENT [ARGS...]

Each scenario runs its own agent and writes DIR/N-V-air-SCENARIO.log, N
defaulting to claude-agent-acp (with --old, `-old-SCENARIO`, declaring what
Brindle declared before this change). With another agent (codex-acp,
copilot, antigravity), the run shows how it takes the declaration, which
Brindle sends every agent, and whether it sends ACP's `compaction_update`
or `prompt_suggestions_update`; the Claude-specific steps (ExitPlanMode,
Skill) simply don't happen.
`initialize` carries the change's declaration (design decision 1):
`_meta.jetbrains.air` version 1 with `diffPatch`, `sessionFailure`,
`recommendedValue` and `loadReplayEnd`, and ACP's `session.compaction` and
`session.promptSuggestions`. The scenarios:

  edit-write   an Edit and a Write approved, then a Write rejected
  plan         plan mode: ExitPlanMode rejected, then approved
  mcp-skill    an MCP call (a tiny stdio MCP server this script runs) and a Skill call
  bash         a Bash call with a description
  compact      a turn, then a manual /compact
  limit        a long turn; meaningful only on an account at its limit (or forced overload)
  load         session/load of --load ID (a conversation with a failure in it), else of the limit run's
  options      the options at session/new, then after a model switch
  suggestion   two turns, recording both forms of the predicted prompt and their order

After each, the update kinds and the `_meta.jetbrains.air` keys seen are printed.
"""

import json
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402

# Brindle's `initialize` before this change (acp/v1/encode.rs).
OLD = {
    "protocolVersion": 1,
    "clientCapabilities": {"auth": {"terminal": True}, "session": {"configOptions": {"boolean": {}}}, "plan": {}},
    "clientInfo": {"name": "brindle", "version": "0.3.0"},
}
# This change's (design decision 1).
AIR = {
    "protocolVersion": 1,
    "clientCapabilities": {
        "auth": {"terminal": True},
        "session": {"configOptions": {"boolean": {}}, "compaction": {}, "promptSuggestions": {}},
        "plan": {},
        "_meta": {"jetbrains": {"air": {"version": 1, "capabilities": ["diffPatch", "sessionFailure", "recommendedValue", "loadReplayEnd"]}}},
    },
    "clientInfo": {"name": "brindle", "version": "0.3.0"},
}

NOTES = "Shopping list\n- apples\n- bread\n"

# A stdio MCP server with one tool, `echo`, enough for one MCP call.
MCP_SERVER = r'''
import json, sys
for line in sys.stdin:
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if "id" not in m:
        continue
    method = m.get("method")
    if method == "initialize":
        r = {"protocolVersion": m["params"].get("protocolVersion", "2024-11-05"), "capabilities": {"tools": {}},
             "serverInfo": {"name": "capture", "version": "1"}}
    elif method == "tools/list":
        r = {"tools": [{"name": "echo", "description": "Echoes its text back.",
                        "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}}]}
    elif method == "tools/call":
        r = {"content": [{"type": "text", "text": m["params"].get("arguments", {}).get("text", "")}]}
    else:
        r = {}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}) + "\n")
    sys.stdout.flush()
'''

SKILL = """---
name: shout
description: Repeats the user's words in capitals. Use when asked to shout something.
---

Reply with the words you were given in capital letters, and nothing else.
"""


class Answers:
    """Answers permission requests: the next decision from `plan` ("allow" or
    "reject"), then `default`."""

    def __init__(self, default="allow"):
        self.plan = []
        self.default = default

    def __call__(self, message):
        if message["method"] != "session/request_permission":
            return None
        options = (message.get("params") or {}).get("options") or []
        want = self.plan.pop(0) if self.plan else self.default
        pick = next((o for o in options if want in str(o.get("kind", "")).lower()), None)
        pick = pick or next((o for o in options if want in str(o.get("optionId", "")).lower()), None)
        if pick is None:
            return ("result", {"outcome": {"outcome": "cancelled"}})
        print("  permission %r -> %s" % ((message["params"].get("toolCall") or {}).get("title"), pick.get("optionId")))
        return ("result", {"outcome": {"outcome": "selected", "optionId": pick.get("optionId")}})


def air_keys(value, found, path=""):
    """Every key path under a `jetbrains.air` object, and the root `_meta` keys."""
    if isinstance(value, dict):
        for key, inner in value.items():
            here = "%s.%s" % (path, key) if path else key
            if ".air." in "." + here + "." or here.endswith("_meta.promptSuggestions"):
                found.add(here.split("jetbrains.air.", 1)[-1])
            air_keys(inner, found, here)
    elif isinstance(value, list):
        for inner in value:
            air_keys(inner, found, path)


def report(client):
    kinds, keys = {}, set()
    for update in client.updates:
        kind = update.get("sessionUpdate")
        kinds[kind] = kinds.get(kind, 0) + 1
        air_keys(update, keys)
    print("  update kinds:", kinds)
    print("  AIR keys:", sorted(keys))


class Run:
    def __init__(self, opts, agent, scenario, cwd):
        self.opts, self.agent, self.scenario, self.cwd = opts, agent, scenario, cwd
        name = "%s-%s-air-%s%s" % (opts["name"], opts["version"], "old-" if opts["old"] else "", scenario)
        self.log = os.path.join(opts["out"], name + ".log")
        if os.path.exists(self.log):
            os.remove(self.log)
        self.answers = Answers()
        self.stderr = os.path.join(opts["out"], "agent-stderr-%s.txt" % name)
        self.client = None
        self.session = None

    def start(self, mcp=None):
        self.client = acpclient.Client(self.log, self.agent, self.stderr, on_request=self.answers)
        answer = self.client.call("initialize", OLD if self.opts["old"] else AIR)
        print("[%s] agent:" % self.scenario, (answer.get("result") or {}).get("agentInfo"))
        return answer

    def new(self, mcp=None):
        new = self.client.call("session/new", {"cwd": self.cwd, "mcpServers": mcp or []}, settle=3)
        self.session = (new.get("result") or {}).get("sessionId")
        if not self.session:
            acpclient.stop(self.client.child)
            sys.exit("session/new failed")
        return new

    def prompt(self, text, timeout=420):
        return self.client.call("session/prompt", {"sessionId": self.session, "prompt": [{"type": "text", "text": text}]},
                                "prompt %r" % text[:40], settle=6, timeout=timeout)

    def finish(self):
        report(self.client)
        self.client.close()
        print("  log:", self.log)


def edit_write(run):
    run.start()
    run.new()
    run.prompt("In notes.txt, change 'bread' to 'butter' with the Edit tool. Then create todo.txt containing the line 'call mum' with the Write tool.")
    run.answers.plan = ["reject"]
    run.prompt("Create later.txt containing the line 'later' with the Write tool.")
    run.finish()


def plan(run):
    run.start()
    new = run.new()
    modes = [m.get("id") for m in ((new.get("result") or {}).get("modes") or {}).get("availableModes", [])]
    if "plan" in modes:
        run.client.call("session/set_mode", {"sessionId": run.session, "modeId": "plan"}, "set_mode plan")
    else:
        run.client.call("session/set_config_option", {"sessionId": run.session, "configId": "mode", "value": "plan"}, "set mode=plan")
    run.answers.plan = ["reject"]
    run.prompt("Plan how to add a 'milk' line to notes.txt, then present the plan for approval.")
    run.answers.plan = ["allow"]
    run.prompt("Present the same plan again for approval, then carry it out.")
    run.finish()


def mcp_skill(run):
    server = os.path.join(run.cwd, "mcp_echo.py")
    open(server, "w").write(MCP_SERVER)
    skill = os.path.join(run.cwd, ".claude", "skills", "shout")
    os.makedirs(skill, exist_ok=True)
    open(os.path.join(skill, "SKILL.md"), "w").write(SKILL)
    run.start()
    run.new(mcp=[{"name": "capture", "command": sys.executable, "args": [server], "env": []}])
    run.prompt("Call the capture MCP server's echo tool with the text 'hello'.")
    run.prompt("Use the shout skill on the words 'good morning'.")
    run.finish()


def bash(run):
    run.start()
    run.new()
    run.prompt("Run `python --version` with the Bash tool and tell me the result.")
    run.finish()


def compact(run):
    run.start()
    run.new()
    run.prompt("Read notes.txt and tell me what it lists.")
    run.prompt("/compact")
    run.finish()


def limit(run):
    run.start()
    run.new()
    run.prompt("Write a 3000-word essay on the history of bread.", timeout=900)
    print("  session:", run.session, "(pass it to --load for the load scenario)")
    run.finish()
    return run.session


def load(run, session):
    if not session:
        print("[load] skipped: no --load ID and no limit run's session")
        return
    run.start()
    run.client.call("session/load", {"sessionId": session, "cwd": run.cwd, "mcpServers": []}, "session/load", settle=5)
    run.finish()


def options(run):
    run.start()
    new = run.new()
    result = new.get("result") or {}
    for option in result.get("configOptions") or []:
        print("  option:", json.dumps(option)[:1500])
    model = next((o for o in result.get("configOptions") or [] if o.get("category") == "model" or o.get("id") == "model"), None)
    if model:
        values = [c.get("value") for c in model.get("options") or [] if "value" in c]
        other = next((v for v in values if v != model.get("currentValue")), None)
        if other:
            run.client.call("session/set_config_option", {"sessionId": run.session, "configId": model["id"], "value": other},
                            "set_config_option %s=%s" % (model["id"], other), settle=3)
    run.finish()


def suggestion(run):
    run.start()
    run.new()
    run.prompt("Read notes.txt and tell me what it lists.")
    run.prompt("Add 'milk' to it with the Edit tool.")
    order = [u.get("sessionUpdate") if u.get("sessionUpdate") != "session_info_update" else "session_info_update(%s)" % ",".join(sorted((u.get("_meta") or {}).keys()))
             for u in run.client.updates if u.get("sessionUpdate") in ("prompt_suggestions_update", "session_info_update")]
    print("  suggestion order:", order)
    run.finish()


SCENARIOS = ["edit-write", "plan", "mcp-skill", "bash", "compact", "limit", "load", "options", "suggestion"]


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    raw, agent = args[:split], args[split + 1 :]
    opt = lambda name: raw[raw.index(name) + 1] if name in raw else None  # noqa: E731
    opts = {"out": opt("--out"), "version": opt("--version"), "old": "--old" in raw,
            "name": opt("--name") or "claude-agent-acp"}
    if not opts["out"] or not opts["version"]:
        sys.exit(__doc__)
    only = (opt("--only") or ",".join(SCENARIOS)).split(",")
    os.makedirs(opts["out"], exist_ok=True)
    limited = opt("--load")
    for scenario in SCENARIOS:
        if scenario not in only:
            continue
        cwd = tempfile.mkdtemp(prefix="brindle-capture-air-")
        open(os.path.join(cwd, "notes.txt"), "w").write(NOTES)
        run = Run(opts, agent, scenario, cwd)
        if scenario == "limit":
            limited = limited or limit(run)
        elif scenario == "load":
            load(run, limited)
        else:
            {"edit-write": edit_write, "plan": plan, "mcp-skill": mcp_skill, "bash": bash, "compact": compact,
             "options": options, "suggestion": suggestion}[scenario](run)


if __name__ == "__main__":
    main()
