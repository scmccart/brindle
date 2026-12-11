#!/usr/bin/env python3
"""Captures Codex's rollout `token_count` records (OpenSpec change
`agents-usage-codex`, design "Capture requests" C1 to C3), with no window.

    capture-codex-usage.py --out DIR [--codex-home DIR] -- AGENT [ARGS...]

It runs AGENT (codex-acp) behind scripts/acp-log-wrapper.py: initialize,
session/new, two prompts, then ends the agent, starts another and
`session/resume`s the conversation (what a continue does), and one more
prompt. Meanwhile a thread logs the size of every `rollout-*-<id>.jsonl`
under the Codex home's `sessions` every 20 ms, and each message from the
agent is timestamped as it arrives. Afterwards, for each turn, it reports
where the turn's last `token_count` line ends in the file and whether the
file had reached that size before the `session/prompt` answer arrived (C2).

DIR gets:
  acp.log                        the ACP traffic (acp-log-wrapper's format)
  codex-token-count.jsonl        the rollout's `token_count` lines, redacted
  first-line-keys.json           the rollout's first line's keys, and nothing else
  facts.json                     file names (ids replaced), folder day against
                                 the session's start, line counts by type,
                                 and C2's times and sizes

Redaction (the design's C1): every string value except those of `type`,
`payload.type`, `limit_id`, `limit_name`, `plan_type`,
`rate_limit_reached_type` and `timestamp` becomes "<redacted>"; `balance`
keeps its JSON type with the value zeroed; the session id becomes
00000000-0000-7000-8000-000000000001. No other line, no auth file and no
database is read or copied.

With --codex-home, CODEX_HOME is set for the agent to that directory (C3),
and the run stops after session/new and one prompt, reporting the folders
the agent made under it and under the default home. Paths only.
"""

import datetime
import glob
import json
import os
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402

PLACEHOLDER = "00000000-0000-7000-8000-000000000001"
KEEP = {"type", "limit_id", "limit_name", "plan_type", "rate_limit_reached_type", "timestamp"}


def redact(value, key=None, parent=None):
    if isinstance(value, dict):
        return {k: (zero(v) if k == "balance" else redact(v, k, value)) for k, v in value.items()}
    if isinstance(value, list):
        return [redact(v, key, parent) for v in value]
    if isinstance(value, str):
        return value if key in KEEP else "<redacted>"
    return value


def zero(value):
    if isinstance(value, bool):
        return False
    if isinstance(value, (int, float)):
        return type(value)(0)
    if isinstance(value, str):
        return "0"
    if isinstance(value, dict):
        return {k: zero(v) for k, v in value.items()}
    if isinstance(value, list):
        return [zero(v) for v in value]
    return value


def uuid7_time(session):
    try:
        ms = int(session.replace("-", "")[:12], 16)
        return datetime.datetime.fromtimestamp(ms / 1000, datetime.timezone.utc)
    except ValueError:
        return None


class Sizes(threading.Thread):
    """Logs the size of each of the session's rollout files every 20 ms."""

    def __init__(self, sessions_dir):
        super().__init__(daemon=True)
        self.sessions_dir = sessions_dir
        self.session = None
        self.samples = []  # (time, {name: size})
        self.stopped = False

    def files(self):
        if not self.session:
            return []
        return glob.glob(os.path.join(self.sessions_dir, "*", "*", "*", "rollout-*-%s.jsonl" % self.session))

    def run(self):
        while not self.stopped:
            now = time.time()
            sizes = {}
            for path in self.files():
                try:
                    sizes[path] = os.path.getsize(path)
                except OSError:
                    pass
            self.samples.append((now, sizes))
            time.sleep(0.02)


class Timed(acpclient.Client):
    """`acpclient.Client`, keeping each message's arrival time."""

    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self.times = {}

    def call(self, method, params, label=None, settle=1.5, timeout=240):
        rid = self.request(method, params)
        answer = self.wait(rid, timeout=timeout, settle=settle)
        self.times[rid] = answer.pop("_arrived", None)
        shown = json.dumps({k: v for k, v in answer.items() if k in ("result", "error")})
        print("%s -> %s" % (label or method, shown[:300]))
        return answer, self.times[rid]

    def _read(self):
        for line in iter(self.child.stdout.readline, b""):
            try:
                message = json.loads(line)
            except ValueError:
                continue
            if isinstance(message, dict) and "id" in message and "method" not in message:
                message["_arrived"] = time.time()
            self.messages.put(message)
        self.messages.put(None)


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    raw, agent = args[:split], args[split + 1 :]
    out = raw[raw.index("--out") + 1]
    home = raw[raw.index("--codex-home") + 1] if "--codex-home" in raw else None
    os.makedirs(out, exist_ok=True)
    default_home = os.path.join(os.path.expanduser("~"), ".codex")
    cwd = __import__("tempfile").mkdtemp(prefix="brindle-capture-usage-")
    log = os.path.join(out, "acp.log")
    if os.path.exists(log):
        os.remove(log)
    stderr = os.path.join(out, "agent-stderr.txt")

    if home:
        before = set(glob.glob(os.path.join(default_home, "sessions", "*", "*", "*", "rollout-*.jsonl")))
        client = Timed(log, agent, stderr, env_extra={"CODEX_HOME": home})
        client.call("initialize", acpclient.INITIALIZE)
        new, _ = client.call("session/new", {"cwd": cwd, "mcpServers": []})
        session = (new.get("result") or {}).get("sessionId")
        error = new.get("error")
        if session:
            client.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": "Reply with the single word OK."}]},
                        "prompt", settle=3)
        client.close()
        made = sorted(os.path.relpath(p, home) for p in glob.glob(os.path.join(home, "**"), recursive=True) if p != home)
        after = set(glob.glob(os.path.join(default_home, "sessions", "*", "*", "*", "rollout-*.jsonl")))
        new_default = sorted(os.path.relpath(p, default_home) for p in after - before)
        facts = {"CODEX_HOME": "<the run's directory>", "session/new error": error,
                 "made under CODEX_HOME": [m.replace(session, "<id>") if session else m for m in made],
                 "new rollouts under the default home": [m.replace(session, "<id>") if session else m for m in new_default]}
        json.dump(facts, open(os.path.join(out, "facts.json"), "w"), indent=1)
        print(json.dumps(facts, indent=1))
        return

    sizes = Sizes(os.path.join(default_home, "sessions"))
    sizes.start()
    turns = []

    client = Timed(log, agent, stderr)
    init, _ = client.call("initialize", acpclient.INITIALIZE)
    info = (init.get("result") or {}).get("agentInfo")
    new, _ = client.call("session/new", {"cwd": cwd, "mcpServers": []})
    session = new["result"]["sessionId"]
    sizes.session = session
    for text in ("Reply with the single word OK.", "Reply with the single word YES."):
        sent = time.time()
        _, arrived = client.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": text}]},
                                 "prompt", settle=4)
        turns.append({"sent": sent, "answered": arrived})
    client.close()

    client = Timed(log, agent, stderr)
    client.call("initialize", acpclient.INITIALIZE)
    client.call("session/resume", {"sessionId": session, "cwd": cwd, "mcpServers": []}, settle=3)
    sent = time.time()
    _, arrived = client.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": "Reply with the single word DONE."}]},
                             "prompt", settle=4)
    turns.append({"sent": sent, "answered": arrived})
    client.close()
    time.sleep(1)
    sizes.stopped = True
    sizes.join()

    files = sorted(sizes.files())
    facts = {"agentInfo": info, "files": [], "turns": []}
    start = uuid7_time(session)
    facts["session start"] = {"utc": start.isoformat() if start else None,
                              "local": start.astimezone().isoformat() if start else None}
    token_lines = []
    ends = []  # (path, end offset, line index) of every token_count line
    for path in files:
        rel = os.path.relpath(path, os.path.join(default_home, "sessions")).replace(session, PLACEHOLDER)
        counts = {}
        offset = 0
        first_keys = None
        with open(path, "rb") as handle:
            for index, line in enumerate(handle):
                offset += len(line)
                try:
                    record = json.loads(line)
                except ValueError:
                    counts["<not json>"] = counts.get("<not json>", 0) + 1
                    continue
                if index == 0:
                    first_keys = {"keys": sorted(record), "payload keys": sorted((record.get("payload") or {}))}
                payload = record.get("payload") if isinstance(record.get("payload"), dict) else {}
                kind = "%s/%s" % (record.get("type"), payload.get("type"))
                counts[kind] = counts.get(kind, 0) + 1
                if record.get("type") == "event_msg" and payload.get("type") == "token_count":
                    token_lines.append(json.dumps(redact(record), separators=(",", ":")))
                    ends.append((path, offset, index))
        facts["files"].append({"name": rel, "folder day": "/".join(rel.replace("\\", "/").split("/")[:3]),
                               "lines by type/payload.type": counts})
        json.dump(first_keys, open(os.path.join(out, "first-line-keys.json"), "w"), indent=1)

    # C2: for each turn, the last token_count line written before the next
    # turn was sent, and when the file reached its end.
    for number, turn in enumerate(turns):
        next_sent = turns[number + 1]["sent"] if number + 1 < len(turns) else float("inf")
        best = None
        for path, end, index in ends:
            reached = next((t for t, s in sizes.samples if s.get(path, 0) >= end), None)
            if reached is not None and turn["sent"] <= reached < next_sent:
                best = (path, end, index, reached)
        entry = {"turn": number + 1, "answered - sent (ms)": round((turn["answered"] - turn["sent"]) * 1000)}
        if best:
            path, end, index, reached = best
            entry.update({"last token_count line": index, "ends at byte": end,
                          "reached that size, ms after the answer": round((reached - turn["answered"]) * 1000),
                          "before the answer": reached <= turn["answered"],
                          "file": os.path.basename(path).replace(session, PLACEHOLDER)})
        else:
            entry["last token_count line"] = None
        facts["turns"].append(entry)
    facts["samples"] = len(sizes.samples)
    open(os.path.join(out, "codex-token-count.jsonl"), "w", newline="\n").write("".join(l + "\n" for l in token_lines))
    json.dump(facts, open(os.path.join(out, "facts.json"), "w"), indent=1)
    print(json.dumps(facts, indent=1))


if __name__ == "__main__":
    main()
