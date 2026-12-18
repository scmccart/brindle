#!/usr/bin/env python3
"""Captures what claude-agent-acp sends a client that declares JetBrains'
AIR extensions (OpenSpec change `agents-air-extensions`, task 1.1), with no
window.

    capture-air.py --out DIR --version V [--name N] [--old | --old-air | --declare D] [--plan-delta] [--only S1,S2] [--load ID] -- AGENT [ARGS...]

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
`session.promptSuggestions`. `--declare D` sends a later change's
declaration instead (one of DECLARATIONS' names). The scenarios:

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

agents-air-session-management (`--declare session`; design "Capture requests"):

  cursors            R1: three prompts, then session/load in a new process (`-load`)
  cursors-nocursors  R1 without `session.cursors`
  rewind             R2: rewind before prompt 3 while idle, a fourth prompt, the list,
                     then a made-up cursor and the cut one again
  rewind-busy        R2: rewind while a 30 s command runs
  rewind-background  R2: rewind with a background command running
  rewind-compaction  R2 (Claude): rewind to before a /compact
  fork               R3: fork whole and before prompt 2, close each, load each (`-load-N`)
  index              R4: three conversations (`-setup`), pages of 2, archive, rename,
                     load of an archived one (`-load-archived`), a row another process
                     runs (`-running`), an unknown id
  others             R6: one prompt and the list (Copilot, Antigravity)

agents-air-background-work (`--declare background`; design "Capture requests"):

  bg-bash              B1 (Claude): a background Bash command, then 30 s
  bg-stop              B2 (Claude): a 120 s one stopped, stopped again, and `nope`
  subagent             B3 (Claude, Bash set to ask): an Explore subagent, then the
                       parent's Bash; then B7, session/load of it (`-load`)
  subagent-child       B3: the subagent's own Bash permission request
  subagent-background  B4 (Claude): a background subagent, until it ends
  subagent-parallel    B5 (Claude): two subagents in one message
  forked-skill         B6 (Claude): a `context: fork` skill typed, then through Skill
  subagent-cancel      B8 (Claude): session/cancel with a background subagent and command
  goal                 B9 (Claude): /goal, then `_session/goal` clear and pause
  bg-terminal          B10 (Codex): a background terminal, stopped
  subagent-codex       B11 (Codex): a sub-agent
  goal-codex           B12 (Codex): /goal, then pause, resume, clear
  subagent-sendmessage agents-subagent-spawn-line 0.1 (Claude): a subagent, then SendMessage to it
  B13 is `bash` and `suggestion` with `--declare background` (Copilot, Antigravity).

After each, the update kinds and the `_meta.jetbrains.air` keys seen are printed.
"""

import json
import os
import queue
import sys
import tempfile
import time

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

# `--declare NAME`: the declaration a later change makes, instead of AIR's.
DECLARATIONS = {"air": AIR}


def declaration(capabilities=(), session=None):
    """AIR's declaration with `capabilities` added to its list and `session`
    merged into `clientCapabilities.session`."""
    value = json.loads(json.dumps(AIR))
    value["clientCapabilities"]["_meta"]["jetbrains"]["air"]["capabilities"] += list(capabilities)
    value["clientCapabilities"]["session"].update(session or {})
    return value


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


class Client(acpclient.Client):
    """`acpclient.Client` that keeps every answer by id, so a request can be
    sent while another (a prompt) is out, and keeps each update with its
    session id."""

    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self.answered = {}
        self.session_updates = []  # (sessionId, update)

    def handle(self, message):
        if "method" in message and "id" in message:
            self.requests.append((message["method"], message.get("params")))
            outcome = self.on_request(message) if self.on_request else None
            key, value = outcome if outcome else ("error", {"code": -32601, "message": "not here"})
            self._send({"jsonrpc": "2.0", "id": message["id"], key: value})
        elif "method" in message:
            if message["method"] == "session/update":
                params = message.get("params") or {}
                update = params.get("update") or {}
                self.updates.append(update)
                self.session_updates.append((params.get("sessionId"), update))
        elif "id" in message:
            self.answered[message["id"]] = message

    def pump(self, until=None, timeout=240, quiet=None):
        """Handles messages until `until()` holds (True), `quiet` seconds pass
        with none (True), or `timeout` ends (True only without `until`)."""
        deadline = time.time() + timeout
        last = time.time()
        while time.time() < deadline:
            if until is not None and until():
                return True
            try:
                message = self.messages.get(timeout=0.25)
            except queue.Empty:
                if quiet is not None and time.time() - last >= quiet:
                    return True
                continue
            if message is None:
                raise SystemExit("the agent closed its output")
            last = time.time()
            self.handle(message)
        return until is None

    def wait(self, request_id, timeout=240, settle=1.5):
        if not self.pump(lambda: request_id in self.answered, timeout=timeout):
            raise SystemExit("timed out")
        self.pump(quiet=settle, timeout=settle + 60)
        return self.answered.pop(request_id)

    def notify(self, method, params):
        self._send({"jsonrpc": "2.0", "method": method, "params": params})


def shown(answer):
    return json.dumps({k: v for k, v in answer.items() if k in ("result", "error")})


class Run:
    def __init__(self, opts, agent, scenario, cwd, declare=None):
        self.opts, self.agent, self.scenario, self.cwd = opts, agent, scenario, cwd
        old = opts["old"] or opts["old_air"]
        delta = opts["plan_delta"] and not opts["old_air"]
        self.declare = declare or (OLD if opts["old"] else AIR_DELTA if delta else DECLARATIONS[opts.get("declare") or "air"])
        name = "%s-%s-air-%s%s" % (opts["name"], opts["version"], "old-" if old else "", scenario)
        self.log = os.path.join(opts["out"], name + ".log")
        if os.path.exists(self.log):
            os.remove(self.log)
        self.answers = Answers()
        self.stderr = os.path.join(opts["out"], "agent-stderr-%s.txt" % name)
        self.client = None
        self.session = None
        self.turns = []  # (text, first update, end) of each prompt
        self.init = None

    def start(self, mcp=None):
        self.client = Client(self.log, self.agent, self.stderr, on_request=self.answers)
        answer = self.client.call("initialize", self.declare)
        print("[%s] agent:" % self.scenario, (answer.get("result") or {}).get("agentInfo"))
        self.init = answer.get("result") or {}
        return answer

    def new(self, mcp=None):
        new = self.client.call("session/new", {"cwd": self.cwd, "mcpServers": mcp or []}, settle=3)
        self.session = (new.get("result") or {}).get("sessionId")
        if not self.session:
            acpclient.stop(self.client.child)
            sys.exit("session/new failed")
        return new

    def prompt(self, text, timeout=420):
        start = len(self.client.updates)
        answer = self.client.call("session/prompt", {"sessionId": self.session, "prompt": [{"type": "text", "text": text}]},
                                  "prompt %r" % text[:40], settle=6, timeout=timeout)
        self.turns.append((text, start, len(self.client.updates)))
        return answer

    def send_prompt(self, text):
        """Sends a prompt without waiting; `client.wait` the id it returns."""
        self.turns.append((text, len(self.client.updates), None))
        return self.client.request("session/prompt", {"sessionId": self.session, "prompt": [{"type": "text", "text": text}]})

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
# Run with no --only: the first nine. A later change's scenarios are named.
DEFAULT = SCENARIOS[:9]
RUNNERS = {"edit-write": edit_write, "plan": plan, "mcp-skill": mcp_skill, "bash": bash, "compact": compact,
           "options": options, "suggestion": suggestion, "plan-stream": plan_stream, "plan-command": plan_command,
           "load-phases": load_phases, "cancel-commentary": cancel_commentary}
# A scenario run with another declaration than --declare's: name -> DECLARATIONS key.
DECLARE_FOR = {}

# agents-air-session-management (design decision 1, capture requests R1-R6).
SESSION_CAPABILITIES = ["sessionIndex", "sessionRewind"]
DECLARATIONS["session"] = declaration(SESSION_CAPABILITIES, {"cursors": {}})
DECLARATIONS["session-nocursors"] = declaration(SESSION_CAPABILITIES)
UNKNOWN_ID = "00000000-0000-4000-8000-000000000000"
CHUNKS = ("user_message_chunk", "agent_message_chunk", "agent_thought_chunk")


def show_cursors(updates, label):
    found = [u for u in updates if u.get("sessionUpdate") == "cursor_update"]
    print("  %s: %d cursor_update(s)" % (label, len(found)))
    for u in found:
        print("    %s anchor=%s capabilities=%s%s" % (u.get("cursorId"), json.dumps(u.get("anchor")),
              sorted(u.get("capabilities") or {}), " _meta=" + json.dumps(u["_meta"]) if u.get("_meta") else ""))


def show_order(updates, label):
    """Chunk runs by messageId, cursors and tool calls, in order."""
    runs = []
    for u in updates:
        kind = u.get("sessionUpdate")
        if kind in CHUNKS:
            key = (kind, u.get("messageId"))
        elif kind == "cursor_update":
            key = ("cursor", u.get("cursorId"))
        elif kind == "tool_call":
            key = ("tool_call", u.get("toolCallId"))
        elif kind in ("compaction_update", "session_info_update", "usage_update"):
            key = (kind, None)
        else:
            continue
        if runs and runs[-1][0] == key and kind in CHUNKS:
            runs[-1][1] += 1
        else:
            runs.append([key, 1])
    print("  %s order:" % label)
    for (kind, ident), count in runs:
        print("    %s %s%s" % (kind, ident, " x%d" % count if count > 1 else ""))


def cursor_before(run, n):
    """The cursor announced in prompt `n`'s turn (1-based) that a rewind can use:
    one before a message, else any with rewind, else any."""
    text, start, end = run.turns[n - 1]
    found = [u for u in run.client.updates[start:end] if u.get("sessionUpdate") == "cursor_update"]
    pick = next((u for u in found if "rewind" in (u.get("capabilities") or {}) and not str(u.get("cursorId")).startswith("after:")), None)
    pick = pick or next((u for u in found if "rewind" in (u.get("capabilities") or {})), None)
    pick = pick or (found[0] if found else None)
    print("  cursor before prompt %d (%r): %s" % (n, text, pick.get("cursorId") if pick else None))
    return pick.get("cursorId") if pick else None


def reopen(run, suffix, session=None, method="session/load"):
    """A new agent process (its own log, `SCENARIO-SUFFIX`) that loads `session`."""
    again = Run(run.opts, run.agent, "%s-%s" % (run.scenario, suffix), run.cwd, declare=run.declare)
    again.start()
    again.session = session or run.session
    again.client.call(method, {"sessionId": again.session, "cwd": run.cwd, "mcpServers": []}, method, settle=5)
    return again


def listing(run, meta=None, cursor=None, label="session/list"):
    params = {"cwd": run.cwd}
    if meta is not None:
        params["_meta"] = {"jetbrains": {"air": {"list": meta}}}
    if cursor:
        params["cursor"] = cursor
    answer = run.client.call("session/list", params, label, settle=2)
    result = answer.get("result") or {}
    for row in result.get("sessions") or []:
        print("    row %s title=%r updatedAt=%s _meta=%s" % (row.get("sessionId"), row.get("title"), row.get("updatedAt"),
              json.dumps(row.get("_meta"))))
    print("    nextCursor:", result.get("nextCursor"))
    return result


def extension(run, method, params, label=None, settle=4):
    before = len(run.client.updates)
    answer = run.client.call(method, params, label or method, settle=settle)
    kinds = [u.get("sessionUpdate") for u in run.client.updates[before:]]
    print("    then:", kinds)
    show_cursors(run.client.updates[before:], "    after " + (label or method))
    return answer


def three(run):
    for text in ("Say one", "Say two", "Say three"):
        run.prompt(text)


def cursors(run):
    run.start()
    run.new()
    three(run)
    show_cursors(run.client.updates, "live")
    show_order(run.client.updates, "live")
    run.finish()
    again = reopen(run, "load")
    show_cursors(again.client.updates, "replayed")
    show_order(again.client.updates, "replayed")
    again.finish()


def rewind_at(run, cursor, label="_session/rewind"):
    return extension(run, "_session/rewind", {"sessionId": run.session, "cursorId": cursor}, label, settle=5)


def rewind(run):
    run.start()
    run.new()
    three(run)
    cursor = cursor_before(run, 3)
    rewind_at(run, cursor, "rewind before prompt 3 (idle)")
    run.prompt("Say four")
    show_cursors(run.client.updates[run.turns[-1][1]:], "prompt 4")
    listing(run)
    rewind_at(run, "before:" + UNKNOWN_ID, "rewind at a made-up cursor")
    rewind_at(run, cursor, "rewind at the cut cursor again")
    run.finish()


def wait_turn(run, rid, timeout=420):
    answer = run.client.wait(rid, timeout=timeout, settle=6)
    text, start, _ = run.turns[-1]
    run.turns[-1] = (text, start, len(run.client.updates))
    print("prompt %r -> %s" % (text[:40], shown(answer)[:600]))
    return answer


def running_tool(run, start):
    return any(u.get("sessionUpdate") in ("tool_call", "tool_call_update") and u.get("status") in ("pending", "in_progress")
               for u in run.client.updates[start:])


def rewind_busy(run):
    run.start()
    run.new()
    run.prompt("Say one")
    start = len(run.client.updates)
    rid = run.send_prompt("Run `ping -n 30 127.0.0.1` and tell me the result.")
    run.client.pump(lambda: running_tool(run, start), timeout=120)
    run.client.pump(timeout=2)
    cursor = cursor_before_live(run, start) or cursor_before(run, 1)
    rewind_at(run, cursor, "rewind mid-turn")
    wait_turn(run, rid)
    run.finish()


def cursor_before_live(run, start):
    found = [u for u in run.client.updates[start:] if u.get("sessionUpdate") == "cursor_update"
             and "rewind" in (u.get("capabilities") or {})]
    print("  cursor of the running prompt:", found[0].get("cursorId") if found else None)
    return found[0].get("cursorId") if found else None


def background_prompt(run):
    if "codex" in run.opts["name"]:
        # Asked for "a background terminal", Codex starts a detached process
        # (Start-Process), which is no background work of its own.
        return ("Run `ping -n 60 127.0.0.1` in your shell tool with a short yield time, so it keeps running "
                "as a background terminal session; don't use Start-Process and don't wait for it. End your turn.")
    return "Run `ping -n 60 127.0.0.1` in the background with Bash's run_in_background, tell me you started it, and end your turn."


def rewind_background(run):
    run.start()
    run.new()
    run.prompt("Say one")
    run.prompt(background_prompt(run))
    rewind_at(run, cursor_before(run, 2), "rewind with background work")
    run.client.pump(timeout=5)
    run.finish()


def rewind_compaction(run):
    run.start()
    run.new()
    run.prompt("Say one")
    run.prompt("Say two")
    run.prompt("/compact")
    run.prompt("Say three")
    rewind_at(run, cursor_before(run, 2), "rewind before the compaction")
    run.finish()


def fork(run):
    run.start()
    if "fork" not in ((run.init.get("agentCapabilities") or {}).get("sessionCapabilities") or {}):
        print("  no sessionCapabilities.fork advertised; nothing forked")
        run.finish()
        return
    run.new()
    three(run)
    forks = []
    for label, extra in (("whole", {}), ("before prompt 2", {"cursorId": cursor_before(run, 2)})):
        before = len(run.client.session_updates)
        answer = run.client.call("session/fork", dict({"sessionId": run.session, "cwd": run.cwd, "mcpServers": []}, **extra),
                                 "session/fork (%s)" % label, settle=5)
        forked = (answer.get("result") or {}).get("sessionId")
        mine = [u.get("sessionUpdate") for sid, u in run.client.session_updates[before:] if sid == forked]
        print("    updates for the fork:", mine)
        if forked:
            run.client.call("session/close", {"sessionId": forked}, "session/close (fork)", settle=3)
            forks.append(forked)
    run.finish()
    for i, forked in enumerate(forks, 1):
        again = reopen(run, "load-%d" % i, session=forked)
        show_cursors(again.client.updates, "fork %d replayed" % i)
        show_order(again.client.updates, "fork %d replayed" % i)
        if i == len(forks):
            listing(again)
        again.finish()


def index(run):
    setup = Run(run.opts, run.agent, run.scenario + "-setup", run.cwd, declare=run.declare)
    setup.start()
    made = []
    for text in ("Say one", "Say two", "Say three"):
        setup.new()
        setup.prompt(text)
        made.append(setup.session)
    setup.finish()
    run.start()
    page = listing(run, {"limit": 2}, label="session/list limit 2")
    while page.get("nextCursor"):
        page = listing(run, {"limit": 2}, cursor=page["nextCursor"], label="session/list limit 2, next page")
    listing(run, {"limit": 100, "archived": "archived"}, label="session/list archived")
    target = made[0]
    extension(run, "_session/rename", {"sessionId": target, "title": "Renamed by the capture"})
    extension(run, "_session/archive", {"sessionId": target})
    listing(run, {"limit": 100, "archived": "archived"}, label="session/list archived")
    extension(run, "_session/rename", {"sessionId": target, "title": "Renamed while archived"}, "_session/rename (archived)")
    loader = reopen(run, "load-archived", session=target)
    loader.finish()
    extension(run, "_session/unarchive", {"sessionId": target})
    listing(run, {"limit": 100}, label="session/list after unarchive")
    extension(run, "_session/archive", {"sessionId": UNKNOWN_ID}, "_session/archive (unknown id)")
    busy = reopen(run, "running", session=made[1])
    start = len(busy.client.updates)
    rid = busy.send_prompt("Run `ping -n 20 127.0.0.1` and tell me the result.")
    busy.client.pump(lambda: running_tool(busy, start), timeout=120)
    listing(run, {"limit": 100}, label="session/list while another process runs one")
    wait_turn(busy, rid)
    busy.finish()
    listing(run, {"limit": 100}, label="session/list after it ended")
    run.finish()


def others(run):
    run.start()
    run.new()
    run.prompt("Say one")
    listing(run)
    show_cursors(run.client.updates, "all")
    run.finish()


SCENARIOS += ["cursors", "cursors-nocursors", "rewind", "rewind-busy", "rewind-background", "rewind-compaction",
              "fork", "index", "others"]
RUNNERS.update({"cursors": cursors, "cursors-nocursors": cursors, "rewind": rewind, "rewind-busy": rewind_busy,
                "rewind-background": rewind_background, "rewind-compaction": rewind_compaction, "fork": fork,
                "index": index, "others": others})
DECLARE_FOR["cursors-nocursors"] = "session-nocursors"

# agents-air-background-work (design decision 1, capture requests B1-B13).
DECLARATIONS["background"] = declaration(["asyncTasks", "nativeSubagentSessions", "backgroundSubagents"])
WATCH = ("async_task_spawned", "async_task_progress", "async_task_state_update", "subagent_spawned",
         "subagent_state_update", "subagent_update", "_subagent_status", "state_update", "notice", "session_message",
         "user_message", "goal_update", "session_info_update")

FORKED_SKILL = """---
name: tally
description: Counts the lines of a file. Use when asked to tally a file.
context: fork
---

Count the lines of the file you were given with the Read tool, and reply with the number only.
"""


def parent_of(update):
    meta = update.get("_meta") or {}
    return (meta.get("claudeCode") or {}).get("parentToolUseId")


def timeline(run, start=0, label="timeline"):
    """Each update from `start`: its session (root or another), kind, parent
    tool call, and the watched kinds whole."""
    root = run.session
    print("  %s:" % label)
    last = None
    for sid, u in run.client.session_updates[start:]:
        kind = u.get("sessionUpdate")
        who = "root" if sid == root else "other:%s" % str(sid)[:12]
        parent = parent_of(u)
        line = "%s %s%s" % (who, kind, " parent=%s" % parent if parent else "")
        if kind in WATCH or (kind in ("tool_call", "tool_call_update") and (u.get("_meta") or {})):
            print("    %s %s" % (line, json.dumps(u)[:900]))
            last = None
        elif line != last:
            print("    " + line)
            last = line
    for method, params in run.client.requests:
        if method == "session/request_permission":
            call = (params or {}).get("toolCall") or {}
            print("    permission asked in session %s for %r (%s)" % ((params or {}).get("sessionId"), call.get("title"), call.get("toolCallId")))


def task_ids(run, start=0):
    ids = []
    for _, u in run.client.session_updates[start:]:
        if u.get("sessionUpdate") == "async_task_spawned":
            ids.append(u.get("asyncTaskId") or u.get("taskId") or u.get("id"))
    return ids


def ask_bash(cwd):
    """A project setting that asks before every Bash command."""
    os.makedirs(os.path.join(cwd, ".claude"), exist_ok=True)
    open(os.path.join(cwd, ".claude", "settings.json"), "w").write(json.dumps({"permissions": {"ask": ["Bash"]}}))


def prompt_then(run, text, wait=0, timeout=420):
    start = len(run.client.session_updates)
    answer = run.prompt(text, timeout=timeout)
    print("  prompt answered at update #%d" % len(run.client.session_updates))
    if wait:
        run.client.pump(timeout=wait)
    return start, answer


def stop_task(run, task, label=None):
    return extension_bg(run, "_session/async_task/stop", {"sessionId": run.session, "asyncTaskId": task}, label)


def extension_bg(run, method, params, label=None, settle=4):
    before = len(run.client.session_updates)
    answer = run.client.call(method, params, label or method, settle=settle)
    timeline(run, before, "after " + (label or method))
    return answer


def bg_bash(run):
    run.start()
    run.new()
    start, _ = prompt_then(run, "Run `ping -n 20 127.0.0.1` in the background with Bash's run_in_background, tell me you started it, and end your turn.", wait=30)
    timeline(run, start)
    run.finish()


def bg_stop(run):
    run.start()
    run.new()
    start, _ = prompt_then(run, "Run `ping -n 120 127.0.0.1` in the background with Bash's run_in_background, tell me you started it, and end your turn.", wait=5)
    tasks = task_ids(run, start)
    print("  tasks:", tasks)
    task = tasks[0] if tasks else "missing"
    stop_task(run, task, "stop")
    stop_task(run, task, "stop again")
    stop_task(run, "nope", "stop nope")
    run.client.pump(timeout=5)
    timeline(run, start)
    run.finish()


def subagent(run):
    ask_bash(run.cwd)
    run.start()
    run.new()
    start, _ = prompt_then(run, "Use the Agent tool with the Explore subagent to list the files in this directory and report their names. Then run `echo done` with Bash yourself.", wait=5)
    timeline(run, start)
    run.finish()
    again = reopen(run, "load")
    timeline(again, 0, "replayed")
    again.finish()


def subagent_child(run):
    ask_bash(run.cwd)
    run.start()
    run.new()
    start, _ = prompt_then(run, "Use the Agent tool with the general-purpose subagent, and tell it to run `echo child` with Bash and report the output. Then run `echo done` with Bash yourself.", wait=5)
    timeline(run, start)
    run.finish()


def subagent_ended(run, start):
    return any(u.get("sessionUpdate") in ("subagent_state_update", "_subagent_status") and
               str(u.get("state") or u.get("status") or "").lower() in ("completed", "complete", "done", "failed", "cancelled", "stopped", "idle")
               for _, u in run.client.session_updates[start:])


def subagent_background(run):
    run.start()
    run.new()
    start, answer = prompt_then(run, "Start a background Explore subagent (run_in_background) to count the lines of every file here, and end your turn without waiting.")
    run.client.pump(lambda: subagent_ended(run, start), timeout=240)
    run.client.pump(timeout=20)
    timeline(run, start)
    run.finish()


def subagent_parallel(run):
    for name in ("a.txt", "b.txt", "readme.md", "notes.md"):
        open(os.path.join(run.cwd, name), "w").write(name + "\n")
    run.start()
    run.new()
    start, _ = prompt_then(run, "In one message, start two Explore subagents: one listing `*.txt` files, one listing `*.md` files.", wait=5)
    timeline(run, start)
    run.finish()


def forked_skill(run):
    skill = os.path.join(run.cwd, ".claude", "skills", "tally")
    os.makedirs(skill, exist_ok=True)
    open(os.path.join(skill, "SKILL.md"), "w").write(FORKED_SKILL)
    run.start()
    new = run.new()
    start, _ = prompt_then(run, "/tally notes.txt", wait=5)
    timeline(run, start, "typed /tally")
    start, _ = prompt_then(run, "Use the tally skill on notes.txt.", wait=5)
    timeline(run, start, "through the Skill tool")
    run.finish()


def subagent_cancel(run):
    run.start()
    run.new()
    start = len(run.client.session_updates)
    rid = run.send_prompt("Start `ping -n 60 127.0.0.1` in the background with Bash's run_in_background. Then start a background "
                          "general-purpose subagent (run_in_background) that runs `ping -n 40 127.0.0.1` with Bash and then "
                          "reports how many files are here. End your turn without waiting for either.")
    # No settle after the answer: the cancel goes out while the child runs.
    if not run.client.pump(lambda: rid in run.client.answered, timeout=420):
        raise SystemExit("timed out")
    print("prompt ->", shown(run.client.answered.pop(rid))[:300])
    running = [u.get("subagentSessionId") for _, u in run.client.session_updates[start:] if u.get("sessionUpdate") == "subagent_spawned"]
    ended = [u.get("subagentSessionId") for _, u in run.client.session_updates[start:] if u.get("sessionUpdate") == "subagent_state_update"]
    print("  session/cancel at update #%d; children spawned %s, with a state update %s" % (len(run.client.session_updates), running, ended))
    run.client.notify("session/cancel", {"sessionId": run.session})
    run.client.pump(timeout=75)
    timeline(run, start)
    run.finish()


def goal_claude(run):
    run.start()
    run.new()
    print("  _session/goal advertised:", "_session/goal" in json.dumps(run.init), "/goal in commands:",
          any(c.get("name") == "goal" for u in run.client.updates if u.get("sessionUpdate") == "available_commands_update"
              for c in u.get("availableCommands") or []))
    start, _ = prompt_then(run, "/goal Make notes.txt list three fruits", wait=20, timeout=600)
    extension_bg(run, "_session/goal", {"sessionId": run.session, "action": "clear"}, "goal clear")
    extension_bg(run, "_session/goal", {"sessionId": run.session, "action": "pause"}, "goal pause")
    timeline(run, start)
    run.finish()


def bg_terminal(run):
    run.start()
    run.new()
    start, _ = prompt_then(run, "Run `ping -n 60 127.0.0.1` in your shell tool with a short yield time, so it keeps running "
                              "as a background terminal session; don't use Start-Process and don't wait for it. End your turn.", wait=5)
    tasks = task_ids(run, start)
    print("  tasks:", tasks)
    stop_task(run, tasks[0] if tasks else "missing", "stop")
    run.client.pump(timeout=5)
    timeline(run, start)
    run.finish()


def subagent_codex(run):
    run.start()
    run.new()
    start, _ = prompt_then(run, "Spawn a sub-agent to list the files here and report back.", wait=10)
    timeline(run, start)
    run.finish()


def goal_codex(run):
    run.start()
    run.new()
    start, _ = prompt_then(run, "/goal Make notes.txt list three fruits", wait=10, timeout=600)
    for action in ("pause", "resume", "clear"):
        extension_bg(run, "_session/goal", {"sessionId": run.session, "action": action}, "goal " + action)
    run.client.pump(timeout=10)
    timeline(run, start)
    run.finish()


SCENARIOS += ["bg-bash", "bg-stop", "subagent", "subagent-child", "subagent-background", "subagent-parallel",
              "forked-skill", "subagent-cancel", "goal", "bg-terminal", "subagent-codex", "goal-codex"]
RUNNERS.update({"bg-bash": bg_bash, "bg-stop": bg_stop, "subagent": subagent, "subagent-child": subagent_child,
                "subagent-background": subagent_background, "subagent-parallel": subagent_parallel,
                "forked-skill": forked_skill, "subagent-cancel": subagent_cancel, "goal": goal_claude,
                "bg-terminal": bg_terminal, "subagent-codex": subagent_codex, "goal-codex": goal_codex})


def subagent_sendmessage(run):
    """agents-subagent-spawn-line task 0.1: the main agent messages a subagent it already ran."""
    os.makedirs(os.path.join(run.cwd, ".claude"), exist_ok=True)
    open(os.path.join(run.cwd, ".claude", "settings.json"), "w").write(json.dumps({"remoteControlAtStartup": False}))
    run.start()
    run.new()
    text = os.environ.get("CAPTURE_SENDMESSAGE_PROMPT") or (
        "Use a subagent to list the files in this directory. When it finishes, use SendMessage to ask that same "
        "subagent to count them, and report both answers.")
    start, _ = prompt_then(run, text, wait=15)
    timeline(run, start)
    run.finish()


SCENARIOS += ["subagent-sendmessage"]
RUNNERS["subagent-sendmessage"] = subagent_sendmessage


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    raw, agent = args[:split], args[split + 1 :]
    opt = lambda name: raw[raw.index(name) + 1] if name in raw else None  # noqa: E731
    opts = {"out": opt("--out"), "version": opt("--version"), "old": "--old" in raw, "old_air": "--old-air" in raw,
            "plan_delta": "--plan-delta" in raw,
            "name": opt("--name") or "claude-agent-acp", "declare": opt("--declare")}
    if not opts["out"] or not opts["version"] or (opts["declare"] or "air") not in DECLARATIONS:
        sys.exit(__doc__)
    only = (opt("--only") or ",".join(DEFAULT)).split(",")
    unknown = [s for s in only if s not in SCENARIOS]
    if unknown:
        sys.exit("unknown scenarios: %s\n\n%s" % (", ".join(unknown), __doc__))
    os.makedirs(opts["out"], exist_ok=True)
    limited = opt("--load")
    for scenario in SCENARIOS:
        if scenario not in only:
            continue
        cwd = tempfile.mkdtemp(prefix="brindle-capture-air-")
        open(os.path.join(cwd, "notes.txt"), "w").write(NOTES)
        declare = DECLARATIONS[DECLARE_FOR[scenario]] if scenario in DECLARE_FOR else None
        run = Run(opts, agent, scenario, cwd, declare=declare)
        try:
            if scenario == "limit":
                limited = limited or limit(run)
            elif scenario == "load":
                load(run, limited)
            else:
                RUNNERS[scenario](run)
        except SystemExit as stop:
            # One scenario's failure doesn't end the batch.
            print("[%s] FAILED: %s" % (scenario, stop))
            if run.client:
                acpclient.stop(run.client.child)
    sys.stdout.flush()
    # The readers' daemon threads can hang the interpreter's shutdown on Windows.
    os._exit(0)


if __name__ == "__main__":
    main()
