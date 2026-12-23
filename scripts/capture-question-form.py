#!/usr/bin/env python3
"""Captures the question form an ACP agent sends (`elicitation/create`), the
answer sent, and what the question's tool call says afterwards, with no window.

    capture-question-form.py --out DIR [--only 1,2,3] -- AGENT [ARGS...]

Each scenario is a new session in a throwaway directory:

  1  options picked, every "Other" left empty
  2  "Other" alone for the first question; one pick and "Other" for the second
  3  a pick and "Other" for the first question; one pick for the second

Messages stay in memory until masked: ids become labels, paths placeholders,
the agent's words their length, and only the question's tool calls are kept.
The repository is public, so a log that still holds an address, the user's or
the machine's name, or a session id isn't written.
"""

import json
import os
import queue
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time

WINDOWS = os.name == "nt"
PROMPT = ("Before you do anything, ask me two multiple-choice questions with your question tool: my favourite color, "
          "and my favourite animals (several allowed).")
# What Brindle offers in `initialize` (acp/v1/encode.rs), without terminals.
INITIALIZE = {
    "protocolVersion": 1,
    "clientCapabilities": {
        "auth": {"terminal": True},
        "session": {"configOptions": {"boolean": {}}, "compaction": {}, "promptSuggestions": {}, "cursors": {}},
        "plan": {},
        "elicitation": {"form": {}},
        "_meta": {"jetbrains": {"air": {"version": 1, "capabilities": [
            "diffPatch", "sessionFailure", "recommendedValue", "loadReplayEnd", "planContentDelta", "sessionIndex",
            "sessionRewind", "asyncTasks", "nativeSubagentSessions", "backgroundSubagents"]}}},
    },
    "clientInfo": {"name": "brindle", "version": "0.3.0"},
}


def options(field):
    items = field.get("items") or {}
    listed = field.get("oneOf") or field.get("anyOf") or items.get("oneOf") or items.get("anyOf")
    if listed:
        return [one.get("const") for one in listed]
    return field.get("enum") or items.get("enum") or []


def answer(scenario, form):
    """The content to accept `form` with: its choice fields are the questions,
    and a free string field after one is that question's "Other"."""
    questions = []
    for key, field in ((form.get("requestedSchema") or {}).get("properties") or {}).items():
        if options(field):
            questions.append({"key": key, "field": field, "other": None})
        elif questions and field.get("type") == "string":
            questions[-1]["other"] = key
    content = {}
    for number, question in enumerate(questions):
        values, many = options(question["field"]), question["field"].get("type") == "array"
        pick = [values[0]] if many else values[0]
        if scenario == 1:
            content[question["key"]] = values[:2] if many else values[0]
        elif scenario == 2:
            if number == 0 and not many:
                if question["other"]:
                    content[question["other"]] = "teal"
            else:
                content[question["key"]] = pick
                if question["other"]:
                    content[question["other"]] = "otter"
        else:
            content[question["key"]] = pick
            if number == 0 and question["other"]:
                content[question["other"]] = "teal"
    return content


class Agent:
    def __init__(self, command, cwd):
        self.child = subprocess.Popen(
            command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=cwd, bufsize=0,
            **({"creationflags": subprocess.CREATE_NO_WINDOW} if WINDOWS else {"start_new_session": True}))
        self.inbox, self.next, self.kept = queue.Queue(), 0, []
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        for line in iter(self.child.stdout.readline, b""):
            try:
                self.inbox.put(json.loads(line))
            except ValueError:
                pass
        self.inbox.put(None)

    def write(self, message):
        self.child.stdin.write(json.dumps(message).encode() + b"\n")

    def call(self, method, params, scenario=0, timeout=300):
        """Sends a request and handles what comes until its answer."""
        self.next += 1
        number, deadline = self.next, time.time() + timeout
        self.write({"jsonrpc": "2.0", "id": number, "method": method, "params": params})
        while time.time() < deadline:
            try:
                message = self.inbox.get(timeout=1)
            except queue.Empty:
                continue
            if message is None:
                raise SystemExit("the agent closed its output")
            asked, params = message.get("method"), message.get("params") or {}
            if asked is None and message.get("id") == number:
                code = (message.get("error") or {}).get("code")
                if code in (-32000, -32003):
                    raise SystemExit("the agent asks for a login" if code == -32000 else "the account reached a limit")
                return message
            self.kept.append(("a>c", message))
            if asked is None or "id" not in message:
                continue
            if asked == "elicitation/create":
                reply = {"result": {"action": "accept", "content": answer(scenario, params)}}
            elif asked == "session/request_permission":
                once = next((o for o in params.get("options") or [] if o.get("kind") == "allow_once"), None)
                reply = {"result": {"outcome": {"outcome": "selected", "optionId": once["optionId"]} if once
                                    else {"outcome": "cancelled"}}}
            else:
                reply = {"error": {"code": -32601, "message": "Method not found"}}
            reply = {"jsonrpc": "2.0", "id": message["id"], **reply}
            self.kept.append(("c>a", reply))
            self.write(reply)
        raise SystemExit("timed out on " + method)

    def close(self):
        if WINDOWS:
            subprocess.run(["taskkill", "/F", "/T", "/PID", str(self.child.pid)], capture_output=True, check=False)
        else:
            os.killpg(self.child.pid, 9)
        self.child.wait()


def question_calls(kept):
    """The tool calls that are the question's: named by a form or a permission
    request for one, or whose own title or name says it asks."""
    found = set()
    for _, message in kept:
        params = message.get("params") or {}
        if message.get("method") == "elicitation/create" and params.get("toolCallId"):
            found.add(params["toolCallId"])
        call = params.get("toolCall") or params.get("update") or {}
        named = "%s %s" % (call.get("title"), call.get("name"))
        if call.get("toolCallId") and re.search(r"(?i)question|\bask", named):
            found.add(call["toolCallId"])
    return found


def labelled(value, labels, places, key=""):
    if isinstance(value, dict):
        return {name: labelled(inner, labels, places, name) for name, inner in value.items()}
    if isinstance(value, list):
        return [labelled(inner, labels, places, key) for inner in value]
    if not isinstance(value, str):
        return value
    if key in ("sessionId", "toolCallId", "elicitationId", "messageId", "requestId"):
        kind = key[0]
        return labels.setdefault(value, "%s%d" % (kind, 1 + sum(1 for one in labels.values() if one[0] == kind)))
    for real, label in labels.items():
        value = value.replace(real, label)
    for real, label in places:
        for form in (real, real.replace("\\", "/")):
            value = re.sub(re.escape(form), label, value, flags=re.I)
    return value


def log_of(kept, places, labels, words):
    calls, lines, said = question_calls(kept), [], ""
    for way, message in kept:
        params = message.get("params") or {}
        update = params.get("update") or {}
        kind = update.get("sessionUpdate")
        if message.get("method") == "session/update":
            if kind == "agent_message_chunk":
                said += (update.get("content") or {}).get("text") or ""
                continue
            if kind not in ("tool_call", "tool_call_update"):
                continue
            if update.get("toolCallId") not in calls:
                message = {"method": "session/update", "params": {"sessionId": params.get("sessionId"), "update": {
                    "sessionUpdate": kind, "toolCallId": "other", "kind": update.get("kind")}}}
        elif message.get("method") and message["method"] not in ("elicitation/create", "session/request_permission"):
            continue
        lines.append("%s\t%s\n" % (way, json.dumps(labelled(message, labels, places), ensure_ascii=True)))
    # The agent's words aren't kept, only whether they name what was answered.
    named = {word: word.lower() in said.lower() for word in words}
    lines.append("run\t%s\n" % json.dumps({"replyLength": len(said), "replyNames": named}))
    return "".join(lines)


def main():
    args = sys.argv[1:]
    if "--" not in args or "--out" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    mine, command = args[:split], args[split + 1:]
    out = mine[mine.index("--out") + 1]
    wanted = [int(one) for one in (mine[mine.index("--only") + 1] if "--only" in mine else "1,2,3").split(",")]
    os.makedirs(out, exist_ok=True)
    home = os.path.expanduser("~")
    private = {os.environ.get("USERNAME"), os.environ.get("USER"), os.environ.get("COMPUTERNAME"), socket.gethostname(),
               os.path.basename(home)}
    for setting in ("user.name", "user.email"):
        value = subprocess.run(["git", "config", "--get", setting], capture_output=True, text=True, check=False).stdout.strip()
        private.add(value)
        if setting == "user.name":
            private.update(part for part in value.split() if len(part) > 3)
    private = {value.lower() for value in private if value and len(value) > 2}

    for scenario in wanted:
        cwd = tempfile.mkdtemp(prefix="brindle-question-form-")
        agent = Agent(command, cwd)
        try:
            initialized = agent.call("initialize", INITIALIZE)
            version = ((initialized.get("result") or {}).get("agentInfo") or {}).get("version", "")
            if not re.fullmatch(r"[0-9][0-9.]{0,15}", version):
                version = "unknown"
            session = (agent.call("session/new", {"cwd": cwd, "mcpServers": []}).get("result") or {}).get("sessionId")
            if not session:
                raise SystemExit("session/new failed")
            done = agent.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": PROMPT}]},
                              scenario, timeout=420)
        finally:
            agent.close()
            shutil.rmtree(cwd, ignore_errors=True)
        labels = {session: "s1"}
        places = [(os.path.realpath(cwd), "<cwd>"), (cwd, "<cwd>"), (home, "<home>")]
        # The reply is searched for every option's name, picked or not, and for what was typed.
        words, forms = [], 0
        for way, message in agent.kept:
            if message.get("method") == "elicitation/create":
                forms += 1
                for field in message["params"]["requestedSchema"]["properties"].values():
                    items = field.get("items") or {}
                    listed = field.get("oneOf") or field.get("anyOf") or items.get("oneOf") or items.get("anyOf") or []
                    words += [one["title"].replace("(Recommended) ", "") for one in listed if one.get("title")]
            content = (message.get("result") or {}).get("content") if way == "c>a" else None
            for value in (content or {}).values():
                words += [one for one in (value if isinstance(value, list) else [value]) if one in ("teal", "otter")]
        text = log_of(agent.kept, places, labels, words)
        stop = json.dumps({"stopReason": (done.get("result") or {}).get("stopReason")})
        text += "run\t%s\n" % stop
        bad = "@" in text or "://" in text or any(value in text.lower() for value in private) or session in text
        if bad:
            raise SystemExit("scenario %d: the masked log isn't clean, not written" % scenario)
        name = "antigravity-%s-question-form-%d.log" % (version, scenario)
        with open(os.path.join(out, name), "w", encoding="utf-8", newline="\n") as log:
            log.write(text)
        print("%s: clean, %d lines, %d forms" % (name, text.count("\n"), forms))


if __name__ == "__main__":
    main()
