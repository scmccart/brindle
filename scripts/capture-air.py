#!/usr/bin/env python3
"""Captures what claude-agent-acp sends a client that declares JetBrains'
AIR extensions (OpenSpec change `agents-air-extensions`, task 1.1), with no
window.

    capture-air.py --out DIR --version V [--name N] [--old | --old-air] [--plan-delta] [--only S1,S2] [--load ID] -- AGENT [ARGS...]

Each scenario runs its own agent and writes DIR/N-V-air-SCENARIO.log, N
defaulting to claude-agent-acp (with --old, `-old-SCENARIO`, declaring what
Brindle declared before this change; with --old-air, also `-old-`, the
AIR declaration without `--plan-delta`'s capability). With another agent (codex-acp,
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

With --plan-delta the declaration adds `planContentDelta` (OpenSpec change
`agents-air-codex`, design decision 1), and these are Codex's (that
design's capture requests):

  plan-stream        C1: collaboration_mode=plan, a plan prompt; every plan_update and
                     the plan review's permission, answered revise_plan
  plan-command       C2: collaboration_mode=plan then =default, then `/plan` as a
                     prompt in a second session
  load-phases        C3: the bash scenario, then session/load of it in a new agent,
                     then session/resume of it in a third; the replayed chunks' phases
  cancel-commentary  C4: session/cancel once a commentary chunk has streamed and the
                     command's tool call is in progress

After each, the update kinds and the `_meta.jetbrains.air` keys seen are printed.
"""

import json
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402

import queue
import time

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

# agents-air-codex's (design decision 1): AIR plus `planContentDelta`.
AIR_DELTA = json.loads(json.dumps(AIR))
AIR_DELTA["clientCapabilities"]["_meta"]["jetbrains"]["air"]["capabilities"].append("planContentDelta")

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
        old = opts["old"] or opts["old_air"]
        name = "%s-%s-air-%s%s" % (opts["name"], opts["version"], "old-" if old else "", scenario)
        self.log = os.path.join(opts["out"], name + ".log")
        if os.path.exists(self.log):
            os.remove(self.log)
        self.answers = Answers()
        self.stderr = os.path.join(opts["out"], "agent-stderr-%s.txt" % name)
        self.client = None
        self.session = None

    def start(self, mcp=None):
        self.client = acpclient.Client(self.log, self.agent, self.stderr, on_request=self.answers)
        declared = OLD if self.opts["old"] else AIR_DELTA if self.opts["plan_delta"] and not self.opts["old_air"] else AIR
        answer = self.client.call("initialize", declared)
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


def air_of(update):
    return ((update.get("_meta") or {}).get("jetbrains") or {}).get("air") or {}


def set_option(run, config, value, settle=3):
    before = len(run.client.updates)
    answer = run.client.call("session/set_config_option", {"sessionId": run.session, "configId": config, "value": value},
                             "set_config_option %s=%s" % (config, value), settle=settle)
    for option in ((answer.get("result") or {}).get("configOptions") or []):
        if option.get("id") in (config, "mode"):
            print("    answer's %s: currentValue=%r" % (option.get("id"), option.get("currentValue")))
    for update in run.client.updates[before:]:
        kind = update.get("sessionUpdate")
        if kind == "config_option_update":
            for option in update.get("configOptions") or []:
                if option.get("id") in (config, "mode"):
                    print("    config_option_update %s: currentValue=%r" % (option.get("id"), option.get("currentValue")))
        elif kind == "available_commands_update":
            print("    available_commands_update:", sorted(c.get("name") for c in update.get("availableCommands") or []))
        else:
            print("    then", kind)
    return answer


def plan_stream(run):
    reviews = []

    def review(message):
        if message["method"] != "session/request_permission":
            return None
        params = message.get("params") or {}
        call = params.get("toolCall") or {}
        options = params.get("options") or []
        raw = call.get("rawInput") or {}
        plan_text = raw.get("plan") if isinstance(raw, dict) else None
        reviews.append({"toolCallId": call.get("toolCallId"), "kind": call.get("kind"), "title": call.get("title"),
                        "options": [(o.get("optionId"), o.get("kind"), o.get("name")) for o in options],
                        "rawInput keys": sorted(raw) if isinstance(raw, dict) else type(raw).__name__,
                        "rawInput.plan length": len(plan_text) if isinstance(plan_text, str) else None,
                        "after updates": len(run.client.updates)})
        pick = next((o for o in options if "revise" in str(o.get("optionId", "")).lower()), None)
        pick = pick or next((o for o in options if "reject" in str(o.get("kind", "")).lower()), None)
        if pick is None:
            return ("result", {"outcome": {"outcome": "cancelled"}})
        print("  plan review -> %s" % pick.get("optionId"))
        return ("result", {"outcome": {"outcome": "selected", "optionId": pick.get("optionId")}})

    run.answers = review
    run.start()
    run.client.on_request = review
    run.new()
    set_option(run, "collaboration_mode", "plan")
    start = len(run.client.updates)
    run.prompt("Plan, in at least eight numbered steps with a sentence each, how to add a `--verbose` flag to a small CLI. Don't change any file.")
    order, text, plans = [], "", 0
    for i, update in enumerate(run.client.updates[start:], start):
        kind = update.get("sessionUpdate")
        if kind == "plan_update" or kind == "plan":
            plans += 1
            plan = update.get("plan") if isinstance(update.get("plan"), dict) else update
            content = plan.get("content") if isinstance(plan.get("content"), str) else None
            delta = air_of(update).get("contentDelta")
            if content:
                form = "full"
                text = content if not delta else text
            elif delta is not None:
                form = "delta"
                text += delta
            else:
                form = "other(%s)" % sorted(plan)
            print("  #%d %s planId=%r content=%s delta=%s" % (i, kind, plan.get("planId") or update.get("planId"),
                  len(content) if content is not None else None, len(delta) if isinstance(delta, str) else None))
            order.append(form)
    print("  plan updates: %d; order: %s" % (plans, " ".join(order)))
    print("  streamed text: %d chars" % len(text))
    for r in reviews:
        print("  review:", json.dumps(r))
    run.finish()


def plan_command(run):
    run.start()
    run.new()
    set_option(run, "collaboration_mode", "plan")
    set_option(run, "collaboration_mode", "default")
    run.new()
    before = len(run.client.updates)
    answer = run.prompt("/plan")
    kinds = {}
    for update in run.client.updates[before:]:
        kind = update.get("sessionUpdate")
        kinds[kind] = kinds.get(kind, 0) + 1
        if kind == "config_option_update":
            for option in update.get("configOptions") or []:
                if option.get("id") in ("collaboration_mode", "mode"):
                    print("    config_option_update %s: currentValue=%r" % (option.get("id"), option.get("currentValue")))
        if kind == "agent_message_chunk":
            print("    chunk %r" % ((update.get("content") or {}).get("text") or "")[:200])
    print("  /plan ->", json.dumps({k: v for k, v in answer.items() if k in ("result", "error")})[:300], kinds)
    run.finish()


def phases(updates, label):
    seen = {}
    for update in updates:
        if update.get("sessionUpdate") in ("agent_message_chunk", "agent_thought_chunk", "user_message_chunk"):
            key = (update.get("sessionUpdate"), update.get("messageId"), air_of(update).get("phase"))
            seen[key] = seen.get(key, 0) + 1
    print("  %s chunks by (kind, messageId, phase):" % label)
    for (kind, message, phase), count in seen.items():
        print("    %s %s phase=%r x%d" % (kind, message, phase, count))


def load_phases(run):
    run.start()
    run.new()
    run.prompt("Run `python --version` with the Bash tool and tell me the result.")
    session = run.session
    phases(run.client.updates, "live")
    run.finish()
    for method in ("session/load", "session/resume"):
        again = Run(run.opts, run.agent, "load-phases-%s" % method.split("/")[1], run.cwd)
        again.start()
        again.client.call(method, {"sessionId": session, "cwd": run.cwd, "mcpServers": []}, method, settle=5)
        phases(again.client.updates, method)
        again.finish()


def cancel_commentary(run):
    run.start()
    run.new()
    client = run.client
    rid = client.request("session/prompt", {"sessionId": run.session,
                         "prompt": [{"type": "text", "text": "Run `ping -n 30 127.0.0.1` and tell me the result."}]})
    commentary, running, cancelled, answer = False, False, None, None
    deadline = time.time() + 420
    while time.time() < deadline and answer is None:
        try:
            message = client.messages.get(timeout=0.5)
        except queue.Empty:
            continue
        if message is None:
            sys.exit("the agent closed its output")
        if "method" in message and "id" in message:
            outcome = run.answers(message) or ("error", {"code": -32601, "message": "not here"})
            client._send({"jsonrpc": "2.0", "id": message["id"], outcome[0]: outcome[1]})
        elif message.get("method") == "session/update":
            update = (message.get("params") or {}).get("update") or {}
            client.updates.append(update)
            if update.get("sessionUpdate") == "agent_message_chunk" and air_of(update).get("phase") == "commentary":
                commentary = True
            if update.get("sessionUpdate") in ("tool_call", "tool_call_update") and update.get("status") in ("in_progress", "pending"):
                running = True
        elif message.get("id") == rid:
            answer = message
        if commentary and running and cancelled is None:
            cancelled = time.time()
            client._send({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": run.session}})
            print("  session/cancel sent")
    if answer is None:
        sys.exit("timed out")
    time.sleep(3)
    while True:
        try:
            message = client.messages.get_nowait()
        except queue.Empty:
            break
        if message and message.get("method") == "session/update":
            client.updates.append((message.get("params") or {}).get("update") or {})
    print("  answer:", json.dumps({k: v for k, v in answer.items() if k in ("result", "error")})[:300])
    statuses = {}
    for update in client.updates:
        if update.get("sessionUpdate") in ("tool_call", "tool_call_update"):
            statuses[update.get("toolCallId")] = update.get("status") or statuses.get(update.get("toolCallId"))
    print("  tool calls' last status:", statuses)
    phases(client.updates, "turn")
    tail = [u.get("sessionUpdate") for u in client.updates[-8:]]
    print("  last updates:", tail)
    run.finish()


SCENARIOS = ["edit-write", "plan", "mcp-skill", "bash", "compact", "limit", "load", "options", "suggestion",
             "plan-stream", "plan-command", "load-phases", "cancel-commentary"]


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    raw, agent = args[:split], args[split + 1 :]
    opt = lambda name: raw[raw.index(name) + 1] if name in raw else None  # noqa: E731
    opts = {"out": opt("--out"), "version": opt("--version"), "old": "--old" in raw, "old_air": "--old-air" in raw,
            "plan_delta": "--plan-delta" in raw,
            "name": opt("--name") or "claude-agent-acp"}
    if not opts["out"] or not opts["version"]:
        sys.exit(__doc__)
    only = (opt("--only") or ",".join(SCENARIOS[:9])).split(",")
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
             "options": options, "suggestion": suggestion, "plan-stream": plan_stream, "plan-command": plan_command,
             "load-phases": load_phases, "cancel-commentary": cancel_commentary}[scenario](run)


if __name__ == "__main__":
    main()
