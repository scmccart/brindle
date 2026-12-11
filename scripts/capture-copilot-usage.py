#!/usr/bin/env python3
"""Captures Copilot CLI's `session.usage_record` lines (OpenSpec change
`agents-usage-copilot`, design "Capture requests" P1 to P3), with no window.

    capture-copilot-usage.py --out DIR --premium MODEL --included MODEL [--copilot-home DIR] -- COPILOT [ARGS...]

It runs COPILOT (`copilot --acp ...`) behind scripts/acp-log-wrapper.py
with `--model PREMIUM`: initialize, session/new, a prompt, `/model
INCLUDED` and a prompt, then `/usage`; then ends it, starts another (with
ARGS as given) and `session/load`s the conversation (what a continue
does), and one more prompt. Meanwhile a thread logs the size of
`<home>/session-state/<id>/events.jsonl` every 20 ms, and each answer from
the agent is timestamped as it arrives. Afterwards, for each turn, it
reports where the turn's last `session.usage_record` line ends and whether
the file had reached that size before the `session/prompt` answer (P3).

DIR gets:
  copilot-usage-records.jsonl  the file's `session.usage_record` lines, redacted
  facts.json                   the folder's name against the session id, the
                               first line's keys, line counts by `type`, the
                               `/usage` reply, `assistant_usage_events`'
                               numbers for the session, and P3's times and sizes

Redaction (the design's P1): every string value except those of `type`,
`provider`, `model`, `aiCreditsStatus`, `finishReason`, `reasoningEffort`
and `timestamp` becomes "<redacted>"; numbers stay. No other line, no
auth file is copied; the database is opened read-only and only that
table's numeric columns and model names for this session are read.

With --copilot-home, COPILOT_HOME is set for the agent to that directory
(P2), and the run stops after session/new and one prompt, reporting the
paths the agent made under it and whether the default home got the
session. Paths only.
"""

import glob
import json
import os
import sqlite3
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402

PLACEHOLDER = "00000000-0000-4000-8000-000000000001"
KEEP = {"type", "provider", "model", "aiCreditsStatus", "finishReason", "reasoningEffort", "timestamp"}


def redact(value, key=None):
    if isinstance(value, dict):
        return {k: redact(v, k) for k, v in value.items()}
    if isinstance(value, list):
        return [redact(v, key) for v in value]
    if isinstance(value, str):
        return value if key in KEEP else "<redacted>"
    return value


class Sizes(threading.Thread):
    def __init__(self):
        super().__init__(daemon=True)
        self.path = None
        self.samples = []
        self.stopped = False

    def run(self):
        while not self.stopped:
            size = None
            if self.path:
                try:
                    size = os.path.getsize(self.path)
                except OSError:
                    pass
            self.samples.append((time.time(), size))
            time.sleep(0.02)


class Timed(acpclient.Client):
    def call(self, method, params, label=None, settle=1.5, timeout=240):
        answer = self.wait(self.request(method, params), timeout=timeout, settle=settle)
        arrived = answer.pop("_arrived", None)
        shown = json.dumps({k: v for k, v in answer.items() if k in ("result", "error")})
        print("%s -> %s" % (label or method, shown[:300]))
        return answer, arrived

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

    def text_since(self, start):
        return "".join((u.get("content") or {}).get("text", "") for u in self.updates[start:]
                       if u.get("sessionUpdate") == "agent_message_chunk")


def prompt(client, session, text, turns=None):
    start = len(client.updates)
    sent = time.time()
    answer, arrived = client.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": text}]},
                                  "prompt %r" % text, settle=4, timeout=300)
    reply = client.text_since(start)
    print("   reply: %r" % reply[:400])
    if turns is not None:
        turns.append({"prompt": text, "sent": sent, "answered": arrived,
                      "stopReason": (answer.get("result") or {}).get("stopReason"), "error": answer.get("error")})
    return answer, reply


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    raw, agent = args[:split], args[split + 1 :]
    opt = lambda name: raw[raw.index(name) + 1] if name in raw else None  # noqa: E731
    out, premium, included, home = opt("--out"), opt("--premium"), opt("--included"), opt("--copilot-home")
    os.makedirs(out, exist_ok=True)
    default_home = os.path.join(os.path.expanduser("~"), ".copilot")
    cwd = tempfile.mkdtemp(prefix="brindle-capture-copilot-")
    log = os.path.join(out, "acp.log")
    if os.path.exists(log):
        os.remove(log)
    stderr = os.path.join(out, "agent-stderr.txt")

    if home:
        client = Timed(log, agent, stderr, env_extra={"COPILOT_HOME": home})
        client.call("initialize", acpclient.INITIALIZE)
        new, _ = client.call("session/new", {"cwd": cwd, "mcpServers": []})
        session = (new.get("result") or {}).get("sessionId")
        if session:
            prompt(client, session, "Reply with the single word OK.")
        client.close()
        made = sorted(os.path.relpath(p, home) for p in glob.glob(os.path.join(home, "**"), recursive=True) if p != home)
        facts = {"COPILOT_HOME": "<the run's directory>", "session/new error": new.get("error"),
                 "made under COPILOT_HOME": [m.replace(session, "<id>") if session else m for m in made],
                 "the default home has the session": bool(session) and os.path.isdir(os.path.join(default_home, "session-state", session))}
        json.dump(facts, open(os.path.join(out, "facts.json"), "w"), indent=1)
        print(json.dumps(facts, indent=1))
        return

    sizes = Sizes()
    sizes.start()
    turns = []
    model_args = [a for a in agent]
    if "--model" in model_args:
        i = model_args.index("--model")
        model_args[i + 1] = premium
    else:
        model_args += ["--model", premium]
    client = Timed(log, model_args, stderr)
    init, _ = client.call("initialize", acpclient.INITIALIZE)
    info = (init.get("result") or {}).get("agentInfo")
    new, _ = client.call("session/new", {"cwd": cwd, "mcpServers": []})
    session = new["result"]["sessionId"]
    sizes.path = os.path.join(default_home, "session-state", session, "events.jsonl")
    prompt(client, session, "Reply with the single word OK.", turns)
    _, switched = prompt(client, session, "/model %s" % included)
    prompt(client, session, "Reply with the single word YES.", turns)
    _, usage = prompt(client, session, "/usage")
    client.close()

    client = Timed(log, agent, stderr)
    client.call("initialize", acpclient.INITIALIZE)
    client.call("session/load", {"sessionId": session, "cwd": cwd, "mcpServers": []}, settle=3)
    prompt(client, session, "Reply with the single word DONE.", turns)
    _, usage_after = prompt(client, session, "/usage")
    client.close()
    time.sleep(1)
    sizes.stopped = True
    sizes.join()

    folder = os.path.dirname(sizes.path)
    facts = {"agentInfo": info, "premium": premium, "included": included,
             "folder named by the ACP session id": os.path.isdir(folder),
             "/model reply": switched, "/usage before quitting": usage.replace(session, PLACEHOLDER),
             "/usage after the continue": usage_after.replace(session, PLACEHOLDER)}
    counts, records, ends, first_keys = {}, [], [], None
    offset = 0
    with open(sizes.path, "rb") as handle:
        for index, line in enumerate(handle):
            offset += len(line)
            try:
                record = json.loads(line)
            except ValueError:
                counts["<not json>"] = counts.get("<not json>", 0) + 1
                continue
            if index == 0:
                first_keys = {"keys": sorted(record), "data keys": sorted(record.get("data") or {})}
            kind = record.get("type")
            counts[kind] = counts.get(kind, 0) + 1
            if kind == "session.usage_record":
                records.append(json.dumps(redact(record), separators=(",", ":")))
                ends.append((offset, index, record))
    facts["first line"] = first_keys
    facts["lines by type"] = counts
    facts["session.start lines"] = counts.get("session.start", 0)

    for number, turn in enumerate(turns):
        next_sent = turns[number + 1]["sent"] if number + 1 < len(turns) else float("inf")
        best = None
        for end, index, _ in ends:
            reached = next((t for t, s in sizes.samples if s is not None and s >= end), None)
            if reached is not None and turn["sent"] <= reached < next_sent:
                best = (end, index, reached)
        entry = {"turn": number + 1, "stopReason": turn["stopReason"], "error": turn["error"],
                 "answered - sent (ms)": round((turn["answered"] - turn["sent"]) * 1000) if turn["answered"] else None}
        if best:
            end, index, reached = best
            entry.update({"last usage_record line": index, "ends at byte": end,
                          "reached that size, ms after the answer": round((reached - turn["answered"]) * 1000),
                          "before the answer": reached <= turn["answered"]})
        facts.setdefault("turns", []).append(entry)

    db = os.path.join(default_home, "session-store.db").replace("\\", "/")
    rows = []
    try:
        conn = sqlite3.connect("file:%s?mode=ro" % db, uri=True)
        for row in conn.execute(
            "select turn_index, model, copilot_usage_model, request_multiplier, total_nano_aiu, input_tokens, output_tokens,"
            " cache_read_tokens, reasoning_tokens from assistant_usage_events where session_id = ? order by id", (session,)):
            rows.append(dict(zip(["turn_index", "model", "copilot_usage_model", "request_multiplier", "total_nano_aiu",
                                  "input_tokens", "output_tokens", "cache_read_tokens", "reasoning_tokens"], row)))
        conn.close()
    except sqlite3.Error as error:
        rows = ["database: %s" % error]
    facts["assistant_usage_events"] = rows
    facts["records' cost and model"] = [{"line": i, "model": (r.get("data") or {}).get("model") or ((r.get("data") or {}).get("usage") or {}).get("model"),
                                         "cost": (r.get("data") or {}).get("cost") or ((r.get("data") or {}).get("usage") or {}).get("cost")}
                                        for _, i, r in ends]
    facts["samples"] = len(sizes.samples)
    open(os.path.join(out, "copilot-usage-records.jsonl"), "w", newline="\n").write("".join(r + "\n" for r in records))
    json.dump(facts, open(os.path.join(out, "facts.json"), "w"), indent=1)
    print(json.dumps(facts, indent=1))


if __name__ == "__main__":
    main()
