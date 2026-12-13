#!/usr/bin/env python3
"""Captures what OpenSpec change `agents-usage-ledger` needs from real agents
(design "Capture requests" U1 to U4), with no window.

    capture-usage-ledger.py --out DIR claude-transcript -- CLAUDE_ACP [ARGS...]
    capture-usage-ledger.py --out DIR claude-config-dir -- CLAUDE_ACP [ARGS...]
    capture-usage-ledger.py --out DIR claude-cost -- CLAUDE_ACP [ARGS...]
    capture-usage-ledger.py --out DIR copilot-continue -- COPILOT [ARGS...]
    capture-usage-ledger.py --out DIR codex-turn-context ROLLOUT

Each agent runs behind scripts/acp-log-wrapper.py, declared as Brindle's
`initialize` (acp/v1/encode.rs), in a new directory whose path holds a
space and a dot.

  claude-transcript  U1: two prompts in a new conversation (the second
                     running a tool), the agent ended, `session/resume` in a
                     new agent and one more prompt; then the conversation's
                     `~/.claude/projects/<folder>/*.jsonl` lines holding
                     "usage", redacted, and facts.json
  claude-config-dir  U1: one prompt with CLAUDE_CONFIG_DIR set to a new
                     directory, reporting the paths made under it (paths only)
  claude-cost        U3: two prompts, `session/resume` in a new agent and two
                     prompts, `session/load` in another and one prompt; the
                     `usage_update` cost values in order
  copilot-continue   U2: one prompt, `session/load` in a new agent, one more
                     prompt; the `session/prompt` answers' `usage` in order
  codex-turn-context U4: ROLLOUT's `turn_context` lines' payload key names
                     (no values) and the key holding the model

Redaction (U1): every string value but those of `type`, `model`,
`requestId` (replaced by `req-1`, `req-2`, ... consistently) and
`timestamp` becomes "<redacted>"; numbers, booleans and nulls stay. No
other line, and no auth file, is copied.
"""

import glob
import json
import os
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402

DECLARATION = {
    "protocolVersion": 1,
    "clientCapabilities": {
        "auth": {"terminal": True},
        "session": {"configOptions": {"boolean": {}}, "compaction": {}, "promptSuggestions": {}},
        "plan": {},
        "elicitation": {"form": {}},
        "_meta": {"jetbrains": {"air": {"version": 1, "capabilities": [
            "diffPatch", "sessionFailure", "recommendedValue", "loadReplayEnd", "planContentDelta"]}}},
    },
    "clientInfo": {"name": "brindle", "version": "0.3.0"},
}
NOTES = "Shopping list\n- apples\n- bread\n"
KEEP = {"type", "model", "timestamp"}


def allow(message):
    if message["method"] != "session/request_permission":
        return None
    options = (message.get("params") or {}).get("options") or []
    pick = next((o for o in options if "allow" in str(o.get("kind", ""))), None)
    if pick is None:
        return ("result", {"outcome": {"outcome": "cancelled"}})
    return ("result", {"outcome": {"outcome": "selected", "optionId": pick["optionId"]}})


def workdir():
    # A path with a space and a dot, as the design asks.
    path = tempfile.mkdtemp(prefix="brindle usage.ledger-")
    open(os.path.join(path, "notes.txt"), "w").write(NOTES)
    return path


class Agent:
    """One agent process: initialize, then a session made or continued."""

    def __init__(self, out, name, agent, cwd, env=None):
        self.log = os.path.join(out, name + ".log")
        self.client = acpclient.Client(self.log, agent, os.path.join(out, "agent-stderr-%s.txt" % name),
                                       env_extra=env, on_request=allow)
        self.init = self.client.call("initialize", DECLARATION).get("result") or {}
        self.cwd = cwd
        self.session = None
        self.answers = []  # (prompt, session/prompt result)

    def new(self):
        new = self.client.call("session/new", {"cwd": self.cwd, "mcpServers": []}, settle=3)
        self.session = (new.get("result") or {}).get("sessionId")
        if not self.session:
            raise SystemExit("session/new failed")
        return self.session

    def resume(self, session, method):
        answer = self.client.call(method, {"sessionId": session, "cwd": self.cwd, "mcpServers": []}, method, settle=4)
        if "error" in answer:
            raise SystemExit("%s failed" % method)
        self.session = session

    def prompt(self, text):
        answer = self.client.call("session/prompt", {"sessionId": self.session, "prompt": [{"type": "text", "text": text}]},
                                  "prompt %r" % text[:40], settle=5, timeout=420)
        self.answers.append((text, answer.get("result") or answer.get("error")))
        return answer

    def costs(self):
        return [u.get("cost") for u in self.client.updates if u.get("sessionUpdate") == "usage_update"]

    def close(self):
        self.client.close()


def projects_dir(config=None):
    return os.path.join(config or os.path.join(os.path.expanduser("~"), ".claude"), "projects")


def transcripts(session, config=None):
    return sorted(glob.glob(os.path.join(projects_dir(config), "*", "*.jsonl")), key=os.path.getmtime)


def redact(value, ids, key=None):
    if isinstance(value, dict):
        return {k: redact(v, ids, k) for k, v in value.items()}
    if isinstance(value, list):
        return [redact(v, ids, key) for v in value]
    if isinstance(value, str):
        if key == "requestId":
            return ids.setdefault(value, "req-%d" % (len(ids) + 1))
        return value if key in KEEP else "<redacted>"
    return value


def claude_transcript(out, agent):
    cwd = workdir()
    started = time.time()
    first = Agent(out, "claude-agent-acp-usage-transcript", agent, cwd)
    session = first.new()
    first.prompt("In one sentence, what is a shopping list?")
    first.prompt("Read notes.txt with your Read tool and tell me what it lists.")
    first.close()
    second = Agent(out, "claude-agent-acp-usage-transcript-continue", agent, cwd)
    caps = (second.init.get("agentCapabilities") or {}).get("sessionCapabilities") or {}
    second.resume(session, "session/resume" if "resume" in caps else "session/load")
    second.prompt("In one sentence, which item comes first in that list?")
    second.close()

    made = [p for p in glob.glob(os.path.join(projects_dir(), "*", "*.jsonl")) if os.path.getmtime(p) >= started]
    mine = [p for p in made if session in open(p, encoding="utf-8").read()]
    print("transcripts written since the start:", len(made), "holding the session:", [os.path.basename(p) for p in mine])
    facts = {"cwd": cwd.replace(os.path.expanduser("~"), "~"), "session": session,
             "adapter": first.init.get("agentInfo"),
             "files": [{"folder": os.path.basename(os.path.dirname(p)), "name": os.path.basename(p).replace(session, "<session>")}
                       for p in mine]}
    ids, lines, per_request, versions, thinking, kinds = {}, [], {}, set(), False, {}
    for path in mine:
        for line in open(path, encoding="utf-8"):
            if '"usage"' not in line:
                continue
            entry = json.loads(line)
            versions.add(entry.get("version"))
            rid = entry.get("requestId")
            per_request[rid] = per_request.get(rid, 0) + 1
            thinking = thinking or "thinking_tokens" in line
            kinds[entry.get("type")] = kinds.get(entry.get("type"), 0) + 1
            lines.append(json.dumps(redact(entry, ids), separators=(",", ":")))
    facts.update({"claude_code_versions": sorted(v for v in versions if v), "usage_lines": len(lines),
                  "usage_line_types": kinds, "lines_per_request": {ids.get(k, str(k)): v for k, v in per_request.items()},
                  "thinking_tokens": thinking,
                  "folder_matches": os.path.basename(os.path.dirname(mine[0])) if mine else None})
    fixtures = os.path.join(out, "claude")
    os.makedirs(fixtures, exist_ok=True)
    version = facts["claude_code_versions"][-1] if facts["claude_code_versions"] else "unknown"
    open(os.path.join(fixtures, "claude-code-%s-usage.jsonl" % version), "w", encoding="utf-8", newline="\n").write(
        "\n".join(lines) + "\n")
    open(os.path.join(fixtures, "claude-code-%s-facts.json" % version), "w", encoding="utf-8", newline="\n").write(
        json.dumps(facts, indent=2) + "\n")
    print(json.dumps(facts, indent=2))


def claude_config_dir(out, agent):
    cwd = workdir()
    config = tempfile.mkdtemp(prefix="brindle-claude-config-")
    before = set(transcripts(None))
    one = Agent(out, "claude-agent-acp-usage-config-dir", agent, cwd, env={"CLAUDE_CONFIG_DIR": config})
    try:
        one.new()
        one.prompt("In one sentence, what is a shopping list?")
    except SystemExit as stop:
        print("  stopped:", stop)
    one.close()
    made = sorted(os.path.relpath(os.path.join(d, f), config) for d, _, fs in os.walk(config) for f in fs)
    print("paths under CLAUDE_CONFIG_DIR:", json.dumps(made, indent=1))
    print("new transcripts in the default ~/.claude/projects:", len(set(transcripts(None)) - before))
    print("first answer:", json.dumps(one.answers[:1])[:300])


def claude_cost(out, agent):
    cwd = workdir()
    first = Agent(out, "claude-agent-acp-usage-cost", agent, cwd)
    session = first.new()
    first.prompt("In one sentence, what is a shopping list?")
    first.prompt("Read notes.txt with your Read tool and tell me what it lists.")
    first.close()
    report = [("first agent", first.costs())]
    for method, prompts in (("session/resume", 2), ("session/load", 1)):
        name = "claude-agent-acp-usage-cost-" + method.split("/")[1]
        agent_n = Agent(out, name, agent, cwd)
        caps = (agent_n.init.get("agentCapabilities") or {}).get("sessionCapabilities") or {}
        if method == "session/resume" and "resume" not in caps or method == "session/load" and not (
                agent_n.init.get("agentCapabilities") or {}).get("loadSession"):
            print("  %s not offered" % method)
            agent_n.close()
            continue
        mark = len(agent_n.client.updates)
        agent_n.resume(session, method)
        replayed = [u.get("cost") for u in agent_n.client.updates[mark:] if u.get("sessionUpdate") == "usage_update"]
        for text in ("In one sentence, which item comes first in that list?", "In one sentence, which comes last?")[:prompts]:
            agent_n.prompt(text)
        report.append(("%s (during the continue: %s)" % (method, replayed), agent_n.costs()))
        agent_n.close()
    for label, costs in report:
        print("  %s: usage_update costs %s" % (label, json.dumps(costs)))


def copilot_continue(out, agent):
    cwd = workdir()
    first = Agent(out, "copilot-usage-continue", agent, cwd)
    session = first.new()
    first.prompt("In one sentence, what is a shopping list?")
    first.close()
    second = Agent(out, "copilot-usage-continue-load", agent, cwd)
    second.resume(session, "session/load")
    second.prompt("In one sentence, what did I just ask you?")
    second.close()
    for label, a in (("before", first), ("after the load", second)):
        for text, result in a.answers:
            print("  %s: usage %s" % (label, json.dumps((result or {}).get("usage"))))
        print("  %s: usage_update %s" % (label, json.dumps([{k: u.get(k) for k in ("used", "size", "cost")}
                                                             for u in a.client.updates if u.get("sessionUpdate") == "usage_update"])))


def codex_turn_context(out, rollout):
    keys, models, meta = {}, {}, {}
    for line in open(rollout, encoding="utf-8"):
        entry = json.loads(line)
        if entry.get("type") == "session_meta":
            meta = {k: entry["payload"].get(k) for k in ("cli_version", "originator") if k in entry.get("payload", {})}
        if entry.get("type") != "turn_context":
            continue
        payload = entry.get("payload") or {}
        names = tuple(sorted(payload))
        keys[names] = keys.get(names, 0) + 1
        for key, value in payload.items():
            if "model" in key.lower():
                models.setdefault(key, set()).add(type(value).__name__)
    facts = {"rollout_meta": meta, "turn_context_lines": sum(keys.values()),
             "payload_keys": [{"keys": list(k), "lines": n} for k, n in keys.items()],
             "model_keys": {k: sorted(v) for k, v in models.items()}}
    print(json.dumps(facts, indent=2))
    open(os.path.join(out, "codex-turn-context-facts.json"), "w", encoding="utf-8", newline="\n").write(
        json.dumps(facts, indent=2) + "\n")


def main():
    args = sys.argv[1:]
    if len(args) < 4 or args[0] != "--out":
        sys.exit(__doc__)
    out, scenario, rest = args[1], args[2], args[3:]
    os.makedirs(out, exist_ok=True)
    if scenario == "codex-turn-context":
        codex_turn_context(out, rest[0])
    else:
        if rest[:1] != ["--"]:
            sys.exit(__doc__)
        runner = {"claude-transcript": claude_transcript, "claude-config-dir": claude_config_dir,
                  "claude-cost": claude_cost, "copilot-continue": copilot_continue}.get(scenario)
        if runner is None:
            sys.exit(__doc__)
        try:
            runner(out, rest[1:])
        except SystemExit as stop:
            print("[%s] FAILED: %s" % (scenario, stop))
    sys.stdout.flush()
    os._exit(0)


if __name__ == "__main__":
    main()
