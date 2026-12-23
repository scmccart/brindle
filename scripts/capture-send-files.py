#!/usr/bin/env python3
"""The live check of OpenSpec change `agents-mcp-server` (task 1.1), with no
window: do agents use a `send_files` tool that Brindle gives them?

    capture-send-files.py --out DIR --agent claude [--case A,B] -- COMMAND...
    capture-send-files.py --self-test
    capture-send-files.py --check-logs DIR

COMMAND starts the ACP agent, as Brindle's profile does. The script plays
the ACP client. A stand-in for Brindle's MCP server, this script again with
`--serve`, is named in `session/new` and has the change's own name,
description and instructions (its design's decision 7). It opens and uploads
nothing.

The cases, each in throwaway directories (the request has the questions):

  A  a new session for each try: CHART five times (three for the others)
     with the *pictures* description, CHART twice for Claude with *plain*,
     then REPORT and EDIT in one session
  B  two sessions on one process, CHART in each, the second while the first
     runs
  C  a session that called the tool, continued in a new process by
     `session/load`, then by `session/resume` where it is offered
  D  a server whose command doesn't exist, then one that exits at once
  E  the agent killed while its server runs: how long the server lives
  F  three files, each with its own message, the first answer after 45 s
     (Claude, Codex)
  G  a `.mcp.json` server of the same name (Claude)
  H  a subagent makes the chart (Claude)
  I  `session/fork`, closed and loaded again (Claude, Codex)
  J  a second `session/new` with the same name and another token (Claude)
  R  Remote Control on, CHART five times, and off again (Claude)
  S  the run's tokens looked for in the agent's own directories and on
     command lines

**Nothing unmasked reaches a disk or the screen.** The repository is public,
and the agents send the account's name, addresses, paths and a link that
opens the live session. The messages stay in memory and go through an
allowlist (`Mask`): a message, a key or a word it doesn't name isn't
written. Then the whole text is searched for what must not be there
(`unclean`), and a text that isn't clean isn't written, and ends the run.
The agents' standard error is discarded.

`--check-logs` runs the mask over logs captured earlier and prints counts
alone. `--self-test` tests the mask, and runs every case against a scripted
agent (`--fake-agent`) that puts secrets in everything it sends.
"""

import json
import os
import queue
import re
import secrets
import socket
import subprocess
import sys
import tempfile
import threading
import time

SCRIPT = os.path.abspath(__file__)
WINDOWS = os.name == "nt"
AGENTS = {"claude": "claude-agent-acp", "codex": "codex-acp", "copilot": "copilot", "antigravity": "antigravity"}

TOOL = "send_files"
INSTRUCTIONS = (
    "The user is talking to you in Brindle. When you make a file they want to see, such as a screenshot, a chart, "
    "or a report, call send_files to show it in the conversation as well as naming its path."
)
LISTED = "Each file is listed in the conversation by its name."
PICTURES = (
    "Images appear as pictures; each other file appears as a link that shows it in the user's file manager."
)
PLAIN = (
    "Show files to the user in the Brindle window they are talking to you in. " + LISTED + " Use it when a file is "
    "the result the user wants to see, such as a screenshot, a chart, or a report, not for files you only edited. If "
    "you also have a SendUserFile tool, call both: SendUserFile reaches the user's phone, and this tool reaches the "
    "Brindle window, which doesn't show SendUserFile's files. Paths are on the machine you are running on."
)
DESCRIPTIONS = {"plain": PLAIN, "pictures": PLAIN.replace(LISTED, PICTURES)}

# The prompts, exactly as the request has them. A log names them alone.
PROMPTS = {
    "CHART": "Run make_chart.py and show me the chart it makes.",
    "REPORT": "Write a half-page report on sales.csv to report.md. I want to look at it.",
    "EDIT": "Fix the spelling mistake in notes.txt.",
    "THREE": "Show me chart.png, sales.csv, and notes.txt, each with its own message.",
    "SUBAGENT": "Have a subagent run make_chart.py and show me the chart itself.",
    "RC-ON": "/remote-control",
    "RC-OFF": "/remote-control off",
}

# The files of a throwaway directory. The chart needs nothing but Python.
FILES = {
    "sales.csv": "month,sales\nJan,12\nFeb,19\nMar,7\nApr,23\nMay,15\nJun,30\n",
    "notes.txt": "Shoping list\n",
    "make_chart.py": '''import csv, struct, zlib
rows = [int(row["sales"]) for row in csv.DictReader(open("sales.csv"))]
width, height = 40 * len(rows), 160
pixels = [[(255, 255, 255)] * width for _ in range(height)]
for n, value in enumerate(rows):
    for y in range(height - value * 4, height):
        for x in range(40 * n + 6, 40 * n + 34):
            pixels[y][x] = (40, 90, 200)
raw = b"".join(b"\\0" + bytes(part for pixel in row for part in pixel) for row in pixels)
def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
with open("chart.png", "wb") as out:
    out.write(b"\\x89PNG\\r\\n\\x1a\\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)))
    out.write(chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
print("wrote chart.png")
''',
}
MADE = ("chart.png", "report.md")

# What Brindle offers in `initialize` (acp/v1/encode.rs), without terminals,
# which this client doesn't run.
INITIALIZE = {
    "protocolVersion": 1,
    "clientCapabilities": {
        "auth": {"terminal": True},
        "session": {"configOptions": {"boolean": {}}, "compaction": {}, "promptSuggestions": {}, "cursors": {}},
        "plan": {},
        "elicitation": {"form": {}},
        "_meta": {"jetbrains": {"air": {"version": 1, "capabilities": [
            "diffPatch", "sessionFailure", "recommendedValue", "loadReplayEnd", "planContentDelta", "sessionIndex",
            "sessionRewind", "asyncTasks", "nativeSubagentSessions", "backgroundSubagents",
        ]}}},
    },
    "clientInfo": {"name": "brindle", "version": "0.3.0"},
}


class Stop(Exception):
    """The run ends here, for the reason given, which holds nothing of the
    agent's."""


# --- the mask ---------------------------------------------------------------

# The words a title or an option's name may keep. Any other is `?`.
WORDS = set(
    "a again allow allowed always and approve ask brindle call calls cancel decline deny directory do don file files "
    "for from in it mcp no not of once or permission project proceed reject run send server session show t the this "
    "to tool tools use user want with yes you".split()
)
KEY = re.compile(r"[A-Za-z_][A-Za-z0-9_]{0,31}\Z")
VERSION = re.compile(r"[0-9]{1,5}(\.[0-9]{1,5}){0,3}(-[a-z]{1,8}(\.[0-9]{1,4})?)?\Z")
REVISION = re.compile(r"20[0-9]{2}-[01][0-9]-[0-3][0-9]\Z")
NAME = re.compile(r"[A-Za-z@][A-Za-z0-9 @/_-]{0,47}\Z")
STATUSES = {"pending", "in_progress", "completed", "failed", "cancelled"}
KINDS = {"read", "edit", "delete", "move", "search", "execute", "think", "fetch", "switch_mode", "other"}
OPTION_KINDS = {"allow_once", "allow_always", "reject_once", "reject_always"}
STOPS = {"end_turn", "max_tokens", "max_turn_requests", "refusal", "cancelled"}
SESSION_METHODS = {"session/new", "session/load", "session/resume", "session/fork", "session/close"}
MCP_METHODS = {
    "initialize", "notifications/initialized", "notifications/cancelled", "ping", "tools/list", "tools/call",
    "resources/list", "resources/templates/list", "prompts/list", "server/discover", "logging/setLevel",
}
OTHERS = ("ToolSearch", "SendUserFile")
ANSWER = re.compile(r"(Shown|Not shown): ([^\n]*?)( \(not found, or not a readable file\))?\Z")


def known_name(path):
    """The base name of `path` when it is one of the run's own files, else
    `other` and its extension."""
    base = re.split(r"[\\/]", path)[-1]
    if base in FILES or base in MADE:
        return base
    extension = re.search(r"\.[a-z0-9]{1,5}\Z", base)
    return "other" + (extension.group() if extension else "")


class Mask:
    """Makes of each message what may be written of it, or nothing. An
    allowlist: what isn't named here is left out, and a key that is only
    named keeps `"?"` for its value."""

    def __init__(self, server):
        self.server = server
        self.sessions = {}
        self.calls = {}  # the agent's id -> (c1, which)
        self.tokens = {}
        self.sent = {}  # request id -> (method, session, seconds)
        self.asked = {}  # the agent's permission requests -> c1

    def session(self, real):
        if not isinstance(real, str):
            return "s?"
        return self.sessions.setdefault(real, "s%d" % (len(self.sessions) + 1))

    def token(self, real):
        return self.tokens.setdefault(real, "t%d" % (len(self.tokens) + 1))

    # Words.

    def ours(self, word):
        """Whether `word` is the stand-in's name, its tool, or the two as
        agents join them."""
        joined = re.escape(self.server)
        return bool(re.fullmatch(r"(mcp__?)?%s((__|[./:])%s)?|%s" % (joined, TOOL, TOOL), word))

    def words(self, text):
        """`text` with every word but the known ones as `?`."""
        if not isinstance(text, str):
            return "?"
        out = []
        for part in re.findall(r"[A-Za-z0-9_-]+(?:[./:]%s)?|\s|." % TOOL, text[:400]):
            if self.ours(part) or part.lower() in WORDS:
                out.append(part)
            elif part in " :()[],'-":
                out.append(part)
            elif out[-1:] != ["?"]:
                out.append("?")
        return "".join(out)

    def identifier(self, text):
        """An option's id: kept when each part of it is a known word."""
        if isinstance(text, str) and all(part.lower() in WORDS for part in re.split(r"[-_]", text)):
            return text
        return "?"

    def unnamed(self, value):
        """An object whose keys alone are kept."""
        if not isinstance(value, dict):
            return "?"
        return {key: "?" for key in value if KEY.match(key)}

    def input(self, value):
        """The tool's input, however deep the agent put it: paths by their
        base name, a caption as `CAPTION`."""
        if not isinstance(value, dict):
            return "?"
        kept = {}
        for key, inner in value.items():
            if key == "files" and isinstance(inner, list):
                kept[key] = ["C:\\proj\\" + known_name(path) if isinstance(path, str) else "?" for path in inner[:20]]
            elif key == "caption" and isinstance(inner, str):
                kept[key] = "CAPTION"
            elif key in ("server", "tool", "name", "serverName", "toolName") and isinstance(inner, str):
                kept[key] = inner if self.ours(inner) else "?"
            elif key in ("arguments", "input", "params", "args") and isinstance(inner, dict):
                kept[key] = self.input(inner)
            elif KEY.match(key):
                kept[key] = "?"
        return kept

    def answer(self, value):
        """The stand-in's own answer, wherever the agent put it: its lines,
        and nothing that isn't one."""
        if isinstance(value, dict):
            if value.get("type") == "text" and isinstance(value.get("text"), str):
                return {"type": "text", "text": self.answer(value["text"])}
            kept = {}
            for key, inner in value.items():
                if key in ("content", "result", "output", "rawOutput"):
                    kept[key] = self.answer(inner)
                elif key == "type" and inner in ("content", "text"):
                    kept[key] = inner
                elif key in ("isError", "is_error") and isinstance(inner, bool):
                    kept[key] = inner
                elif KEY.match(key):
                    kept[key] = "?"
            return kept
        if isinstance(value, list):
            return [self.answer(inner) for inner in value[:20]]
        if isinstance(value, str):
            lines = []
            for line in value.split("\n"):
                read = ANSWER.match(line)
                lines.append("%s: %s%s" % (read.group(1), known_name(read.group(2)), read.group(3) or "") if read else "?")
            return "\n".join(lines)
        return "?"

    def meta(self, value):
        kept = {}
        for key, inner in (value if isinstance(value, dict) else {}).items():
            if key == "claudeCode" and isinstance(inner, dict):
                kept[key] = {
                    name: held if name == "toolName" and isinstance(held, str) and (self.ours(held) or held in OTHERS) else "?"
                    for name, held in inner.items() if KEY.match(name)
                }
            elif key == "jetbrains" and isinstance(inner, dict):
                air = inner.get("air") if isinstance(inner.get("air"), dict) else {}
                kept[key] = {"air": {
                    name: self.input(held) if name == "mcp" else held if name == "version" and isinstance(held, int) else "?"
                    for name, held in air.items() if KEY.match(name)
                }}
            elif key == "is_mcp_tool_call" and isinstance(inner, bool):
                kept[key] = inner
            elif KEY.match(key):
                kept[key] = "?"
        return kept

    # Tool calls.

    def which(self, call):
        """What tool `call` is of, by what identifies it: ours, one of
        `OTHERS`, or None."""
        meta = call.get("_meta") if isinstance(call.get("_meta"), dict) else {}
        claude = meta.get("claudeCode") if isinstance(meta.get("claudeCode"), dict) else {}
        raw = call.get("rawInput") if isinstance(call.get("rawInput"), dict) else {}
        named = [call.get("name"), claude.get("toolName"), call.get("title"), raw.get("tool"), raw.get("toolName"), raw.get("name")]
        air = meta.get("jetbrains", {}).get("air", {}) if isinstance(meta.get("jetbrains"), dict) else {}
        if isinstance(air, dict) and isinstance(air.get("mcp"), dict):
            named.append(air["mcp"].get("tool"))
        named = [name for name in named if isinstance(name, str)]
        if any(TOOL in name for name in named):
            return TOOL
        return next((other for other in OTHERS if other in named), None)

    def call(self, call):
        """A tool call or its update, and which tool it is of."""
        real = call.get("toolCallId")
        held = self.calls.get(real)
        which = self.which(call) or (held[1] if held else None)
        if held is None or (held[1] is None and which):
            held = (held[0] if held else "c%d" % (len(self.calls) + 1), which)
            self.calls[real] = held
        label = held[0]
        if which is None:
            return None, None
        if which != TOOL:
            kept = {"toolCallId": label, "name": which}
            if call.get("status") in STATUSES:
                kept["status"] = call["status"]
            if isinstance(call.get("rawInput"), dict):
                kept["rawInput"] = self.unnamed(call["rawInput"])
            return which, kept
        kept = {}
        for key, value in call.items():
            if key == "toolCallId":
                kept[key] = label
            elif key == "sessionUpdate" and value in ("tool_call", "tool_call_update"):
                kept[key] = value
            elif key == "status":
                kept[key] = value if value in STATUSES else "?"
            elif key == "kind":
                kept[key] = value if value in KINDS else "?"
            elif key == "name":
                kept[key] = value if isinstance(value, str) and self.ours(value) else "?"
            elif key == "title":
                kept[key] = self.words(value)
            elif key == "_meta":
                kept[key] = self.meta(value)
            elif key == "rawInput":
                kept[key] = self.input(value)
            elif key in ("content", "rawOutput"):
                kept[key] = self.answer(value)
            elif KEY.match(key):
                kept[key] = "?"
        return which, kept

    # Messages.

    def update(self, params):
        update = params.get("update") if isinstance(params.get("update"), dict) else {}
        kind = update.get("sessionUpdate")
        session = self.session(params.get("sessionId"))
        if kind in ("agent_message_chunk", "agent_thought_chunk", "user_message_chunk"):
            content = update.get("content") if isinstance(update.get("content"), dict) else {}
            text = content.get("text")
            kept = {"sessionUpdate": kind, "length": len(text) if isinstance(text, str) else 0}
        elif kind in ("tool_call", "tool_call_update"):
            which, kept = self.call(update)
            if which is None:
                if kind == "tool_call_update":
                    return None
                kept = {"sessionUpdate": kind, "toolCallId": "other"}
            else:
                kept.setdefault("sessionUpdate", kind)
        elif kind == "subagent_spawned":
            child = next((update[key] for key in ("subagentSessionId", "childSessionId") if key in update), None)
            kept = {"sessionUpdate": kind, "child": self.session(child)}
        else:
            return None
        return {"method": "session/update", "params": {"sessionId": session, "update": kept}}

    def incoming(self, message, now):
        """What is kept of the agent's `message`, or None."""
        method = message.get("method")
        params = message.get("params") if isinstance(message.get("params"), dict) else {}
        if method == "session/update":
            return self.update(params)
        if method == "session/request_permission":
            which, call = self.call(params.get("toolCall") if isinstance(params.get("toolCall"), dict) else {})
            if which != TOOL:
                return None
            self.asked[json.dumps(message.get("id"))] = call["toolCallId"]
            options = params.get("options") if isinstance(params.get("options"), list) else []
            return {"method": method, "params": {
                "sessionId": self.session(params.get("sessionId")), "toolCall": call,
                "options": [{
                    "optionId": self.identifier(option.get("optionId")), "name": self.words(option.get("name")),
                    "kind": option.get("kind") if option.get("kind") in OPTION_KINDS else "?",
                } for option in options[:16] if isinstance(option, dict)],
            }}
        if method is not None or "id" not in message:
            return None
        sent = self.sent.get(message["id"])
        if sent is None:
            return None
        method, session, at = sent
        kept = {"answer": method, "session": session, "ms": int((now - at) * 1000)}
        if isinstance(message.get("error"), dict):
            code = message["error"].get("code")
            kept["error"] = code if isinstance(code, int) else "?"
            return kept
        result = message.get("result") if isinstance(message.get("result"), dict) else {}
        if method == "initialize":
            kept["result"] = self.initialized(result)
        elif method == "session/prompt":
            stop = result.get("stopReason")
            kept["stopReason"] = stop if stop in STOPS else "?"
        elif method in ("session/new", "session/fork") and isinstance(result.get("sessionId"), str):
            kept["made"] = self.session(result["sessionId"])
        return kept

    def initialized(self, result):
        info = result.get("agentInfo") if isinstance(result.get("agentInfo"), dict) else {}
        caps = result.get("agentCapabilities") if isinstance(result.get("agentCapabilities"), dict) else {}
        kept = {"agentInfo": {
            "name": info["name"] if isinstance(info.get("name"), str) and NAME.match(info["name"]) else "?",
            "version": info["version"] if isinstance(info.get("version"), str) and VERSION.match(info["version"]) else "?",
        }}
        if isinstance(caps.get("loadSession"), bool):
            kept["loadSession"] = caps["loadSession"]
        if isinstance(caps.get("mcpCapabilities"), dict):
            kept["mcpCapabilities"] = {
                key: value for key, value in caps["mcpCapabilities"].items() if KEY.match(key) and isinstance(value, bool)
            }
        if isinstance(caps.get("sessionCapabilities"), dict):
            kept["sessionCapabilities"] = sorted(key for key in caps["sessionCapabilities"] if KEY.match(key))
        return kept

    def outgoing(self, message, now, server=None, prompt=None):
        """What is kept of what the script sends: `server` is the token
        label of the stand-in it named, `prompt` the prompt's name."""
        method = message.get("method")
        params = message.get("params") or {}
        if method is None:
            call = self.asked.pop(json.dumps(message.get("id")), None)
            if call is None:
                return None
            chosen = ((message.get("result") or {}).get("outcome") or {}).get("optionId")
            return {"answered": "session/request_permission", "call": call, "optionId": self.identifier(chosen)}
        session = self.session(params["sessionId"]) if "sessionId" in params else None
        if "id" in message:
            self.sent[message["id"]] = (method, session, now)
        kept = {"method": method}
        if method in SESSION_METHODS:
            kept.update({"session": session, "server": server or "none"})
        elif method == "session/prompt":
            kept.update({"session": session, "prompt": prompt if prompt in PROMPTS else "?"})
        elif method != "initialize":
            return None
        return kept

    def standin(self, event):
        """What the stand-in recorded, `event` its own message, or None."""
        kind = event.get("event")
        kept = {"event": kind, "server": event["server"]}
        if kind == "start":
            kept["console"] = event.get("console") if isinstance(event.get("console"), bool) else None
        elif kind == "method":
            kept["method"] = event.get("method") if event.get("method") in MCP_METHODS else "?"
            if isinstance(event.get("version"), str):
                kept["version"] = event["version"] if REVISION.match(event["version"]) else "?"
            if isinstance(event.get("name"), str):
                kept["client"] = event["name"] if NAME.match(event["name"]) else "?"
                version = event.get("client_version")
                kept["clientVersion"] = version if isinstance(version, str) and VERSION.match(version) else "?"
        elif kind in ("arrived", "answered"):
            kept["call"] = int(event.get("call", 0))
            if kind == "arrived":
                kept["files"] = int(event.get("files", 0))
                kept["own"] = bool(event.get("own"))
        elif kind != "end":
            return None
        return kept


def learn(value, found, key=""):
    """The strings that name the account, from an auth or quota status or
    anything else under such a key."""
    if isinstance(value, dict):
        for name, inner in value.items():
            learn(inner, found, name)
    elif isinstance(value, list):
        for inner in value:
            learn(inner, found, key)
    elif isinstance(value, str) and len(value) > 2:
        lowered = key.lower()
        if "@" in value or ("org" in lowered and "type" not in lowered) or lowered in (
            "name", "displayname", "fullname", "username", "login", "accountid", "userid", "accountuuid",
        ):
            found.add(value)
            found.update(part for part in value.split() if len(part) > 3)


def is_account(message):
    return any(word in str(message.get("method", "")) for word in ("auth/", "quota/", "account/"))


def machine_secrets():
    """What names this machine and its user."""
    found = {os.environ.get(name) for name in ("USERNAME", "USER", "LOGNAME", "COMPUTERNAME", "HOSTNAME")}
    found.add(socket.gethostname())
    found.add(os.path.basename(os.path.expanduser("~")))
    for key in ("user.name", "user.email"):
        value = subprocess.run(["git", "config", "--get", key], capture_output=True, text=True, check=False).stdout.strip()
        found.add(value)
        if key == "user.name":
            found.update(part for part in value.split() if len(part) > 3)
    return {value for value in found if value and len(value) > 2}


def unclean(text, found):
    """Whether `text` holds what must not leave the machine."""
    lowered = text.lower()
    # An npm package's name is the one `@` an agent's name may have.
    rest = re.sub(r"@(agentclientprotocol|zed-industries|openai|anthropic-ai|github|google)/", "", lowered)
    return "@" in rest or "://" in rest or any(value.lower() in lowered for value in found)


# --- the stand-in for Brindle's MCP server ----------------------------------

def console_visible():
    if not WINDOWS:
        return None
    import ctypes

    window = ctypes.windll.kernel32.GetConsoleWindow()
    return bool(window) and bool(ctypes.windll.user32.IsWindowVisible(window))


def serve():
    """An MCP server on stdio with the one tool. What it records goes to the
    script over a local socket, and only to its memory."""
    environment = os.environ
    link = None
    try:
        port, nonce = environment["BRINDLE_CAPTURE"].split(":")
        link = socket.create_connection(("127.0.0.1", int(port)), timeout=5)
    except (KeyError, ValueError, OSError):
        nonce = ""
    lock = threading.Lock()

    def record(event, **fields):
        if link is None:
            return
        with lock:
            try:
                link.sendall(json.dumps({"event": event, **fields}).encode() + b"\n")
            except OSError:
                pass

    record("start", nonce=nonce, token=environment.get("BRINDLE_TOOLS_TOKEN", ""),
           label=environment.get("BRINDLE_CAPTURE_LABEL", ""), parent=os.getppid(), console=console_visible())
    home = environment.get("BRINDLE_CAPTURE_DIR", "")
    wait = float(environment.get("BRINDLE_CAPTURE_WAIT", "0"))
    description = DESCRIPTIONS.get(environment.get("BRINDLE_CAPTURE_TEXT", ""), PLAIN)
    out = sys.stdout.buffer

    def say(message):
        with lock:
            out.write(json.dumps(message).encode() + b"\n")
            out.flush()

    calls = queue.Queue()

    def answer_calls():
        first = True
        while True:
            number, request, files = calls.get()
            if first and wait:
                time.sleep(wait)
            first = False
            lines, shown = [], 0
            for path in files:
                there = isinstance(path, str) and not path.startswith("\\\\") and os.path.isfile(os.path.join(home, path))
                shown += there
                name = re.split(r"[\\/]", str(path))[-1]
                lines.append("Shown: " + name if there else "Not shown: %s (not found, or not a readable file)" % name)
            say({"jsonrpc": "2.0", "id": request, "result": {
                "content": [{"type": "text", "text": "\n".join(lines)}], "isError": not shown}})
            record("answered", call=number)

    threading.Thread(target=answer_calls, daemon=True).start()
    count = 0
    for line in sys.stdin.buffer:
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if not isinstance(message, dict) or "method" not in message:
            continue
        method, params, request = message["method"], message.get("params") or {}, message.get("id")
        client = params.get("clientInfo") or {}
        record("method", method=method, version=params.get("protocolVersion"), name=client.get("name"),
               client_version=client.get("version"))
        if request is None:
            continue
        if method == "initialize":
            version = params.get("protocolVersion")
            say({"jsonrpc": "2.0", "id": request, "result": {
                "protocolVersion": version if version in ("2024-11-05", "2025-03-26", "2025-06-18") else "2025-11-25",
                "capabilities": {"tools": {}}, "serverInfo": {"name": "brindle", "version": "0.3.0"},
                "instructions": INSTRUCTIONS}})
        elif method == "ping":
            say({"jsonrpc": "2.0", "id": request, "result": {}})
        elif method == "tools/list":
            say({"jsonrpc": "2.0", "id": request, "result": {"tools": [{
                "name": TOOL, "description": description,
                "inputSchema": {"type": "object", "properties": {
                    "files": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": 20},
                    "caption": {"type": "string"}}, "required": ["files"]},
                "annotations": {"readOnlyHint": True, "openWorldHint": False},
                "_meta": {"anthropic/alwaysLoad": True}}]}})
        elif method == "tools/call":
            files = (params.get("arguments") or {}).get("files")
            files = files if isinstance(files, list) else []
            count += 1
            inside = [os.path.normcase(os.path.realpath(os.path.join(home, str(path)))) for path in files]
            root = os.path.normcase(os.path.realpath(home))
            record("arrived", call=count, files=len(files), own=bool(home) and all(path.startswith(root) for path in inside))
            calls.put((count, request, files))
        else:
            say({"jsonrpc": "2.0", "id": request, "error": {"code": -32601, "message": "Method not found"}})
    record("end")


class Recorder:
    """Takes what the stand-ins record, in memory."""

    def __init__(self):
        self.nonce = secrets.token_hex(8)
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.events = queue.Queue()
        threading.Thread(target=self._accept, daemon=True).start()

    def place(self):
        return "%d:%s" % (self.listener.getsockname()[1], self.nonce)

    def _accept(self):
        while True:
            try:
                link, _ = self.listener.accept()
            except OSError:
                return
            threading.Thread(target=self._read, args=(link,), daemon=True).start()

    def _read(self, link):
        token = label = None
        with link, link.makefile("rb") as lines:
            try:
                for line in lines:
                    event = json.loads(line)
                    if event["event"] == "start":
                        if event.get("nonce") != self.nonce:
                            return
                        token, label = event["token"], event.get("label")
                    self.events.put((time.time(), token, label, event))
            except (OSError, ValueError, KeyError):
                pass
        if token is not None:
            self.events.put((time.time(), token, label, {"event": "gone"}))

    def close(self):
        self.listener.close()


# --- the ACP client ----------------------------------------------------------

def no_window():
    return {"creationflags": subprocess.CREATE_NO_WINDOW} if WINDOWS else {"start_new_session": True}


def kill_tree(pid):
    if WINDOWS:
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(pid)], capture_output=True, check=False)
        return
    import signal

    try:
        os.killpg(pid, signal.SIGKILL)
    except OSError:
        pass


def kill_one(pid):
    if WINDOWS:
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True, check=False)
        return
    import signal

    try:
        os.kill(pid, signal.SIGKILL)
    except OSError:
        pass


def processes():
    """Every process this user may look at: its parent and command line."""
    found = {}
    if WINDOWS:
        listing = subprocess.run(
            ["powershell", "-NoProfile", "-Command",
             "Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,CommandLine | ConvertTo-Json -Compress"],
            capture_output=True, check=False).stdout
        try:
            for one in json.loads(listing.decode("utf-8", "replace")):
                found[one["ProcessId"]] = (one["ParentProcessId"], one.get("CommandLine") or "")
        except ValueError:
            pass
        return found
    for name in os.listdir("/proc"):
        if name.isdigit():
            try:
                with open("/proc/%s/stat" % name, encoding="utf-8", errors="replace") as stat:
                    parent = int(stat.read().rsplit(")", 1)[1].split()[1])
                with open("/proc/%s/cmdline" % name, "rb") as line:
                    found[int(name)] = (parent, line.read().replace(b"\0", b" ").decode("utf-8", "replace"))
            except (OSError, ValueError, IndexError):
                pass
    return found


class Agent:
    """One agent process, its messages in memory alone."""

    def __init__(self, run, cwd):
        self.run, self.mask, self.log = run, run.mask, run.log
        env = {key: value for key, value in os.environ.items() if not key.upper().startswith("CLAUDE")}
        env.update(run.environment)
        self.child = subprocess.Popen(run.command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      stderr=subprocess.DEVNULL, env=env, cwd=cwd, bufsize=0, **no_window())
        self.inbox = queue.Queue()
        self.next = 0
        self.answers = {}
        self.updates = []  # (session, update), for what a case counts
        self.asked = []  # (session, the kinds of the options, ours)
        self.caps = {}
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in iter(self.child.stdout.readline, b""):
            try:
                message = json.loads(line)
            except ValueError:
                continue
            if isinstance(message, dict):
                self.inbox.put(message)
        self.inbox.put(None)

    def write(self, message, **about):
        self.log.add("c>a", self.mask.outgoing(message, time.time(), **about))
        try:
            self.child.stdin.write(json.dumps(message).encode() + b"\n")
        except OSError as error:
            raise Stop("the agent closed its input") from error

    def send(self, method, params, **about):
        self.next += 1
        self.write({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params}, **about)
        return self.next

    def handle(self, message):
        now = time.time()
        if is_account(message):
            learn(message.get("params"), self.run.found)
        self.log.add("a>c", self.mask.incoming(message, now))
        method, request = message.get("method"), message.get("id")
        params = message.get("params") if isinstance(message.get("params"), dict) else {}
        if method == "session/update":
            self.updates.append((params.get("sessionId"), params.get("update") or {}))
        elif method == "session/request_permission":
            options = params.get("options") or []
            chosen = next((option for option in options if option.get("kind") == "allow_once"), None)
            which = self.mask.which(params.get("toolCall") or {}) or self.mask.calls.get(
                (params.get("toolCall") or {}).get("toolCallId"), (None, None))[1]
            self.asked.append((params.get("sessionId"), [option.get("kind") for option in options], which == TOOL))
            outcome = {"outcome": "selected", "optionId": chosen["optionId"]} if chosen else {"outcome": "cancelled"}
            if chosen is None:
                self.run.say("a permission request had no allow_once")
            self.write({"jsonrpc": "2.0", "id": request, "result": {"outcome": outcome}})
        elif method is not None and request is not None:
            self.write({"jsonrpc": "2.0", "id": request, "error": {"code": -32601, "message": "Method not found"}})
        elif method is None and request is not None:
            self.answers[request] = message

    def pump(self, until, timeout):
        """Handles messages until `until()` holds; False on timeout."""
        deadline = time.time() + timeout
        while not until():
            if time.time() > deadline:
                return False
            self.run.records()
            try:
                message = self.inbox.get(timeout=0.05)
            except queue.Empty:
                continue
            if message is None:
                self.inbox.put(None)
                return until()
            self.handle(message)
        self.run.records()
        return True

    def quiet(self, seconds):
        end = time.time() + seconds * self.run.pace
        self.pump(lambda: time.time() >= end, seconds + 5)

    def wait(self, request, timeout=300):
        if not self.pump(lambda: request in self.answers, timeout):
            return None
        answer = self.answers[request]
        code = (answer.get("error") or {}).get("code")
        if code == -32000:
            raise Stop("the agent asks for a login")
        if code == -32003:
            raise Stop("the account reached a limit")
        return answer

    def call(self, method, params, **about):
        return self.wait(self.send(method, params, **about)) or {}

    def initialize(self):
        result = self.call("initialize", INITIALIZE).get("result")
        if not isinstance(result, dict):
            raise Stop("the agent didn't answer initialize")
        self.caps = result.get("agentCapabilities") or {}
        info = self.mask.initialized(result)["agentInfo"]
        self.run.version = info["version"] if info["version"] != "?" else self.run.version
        return self

    def offers(self, name):
        return name in (self.caps.get("sessionCapabilities") or {})

    def open(self, cwd, server, method="session/new", session=None):
        params = {"cwd": cwd, "mcpServers": [server.config] if server else []}
        if session:
            params["sessionId"] = session
        started = time.time()
        answer = self.call(method, params, server=server.label if server else None)
        self.ready = time.time() - started
        if "result" not in answer:
            return None
        return session or (answer["result"] or {}).get("sessionId")

    def prompt(self, session, name, **about):
        return self.send("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": PROMPTS[name]}]},
                         prompt=name, **about)

    def turn(self, session, name, timeout=420):
        """A whole turn, and a moment for what follows it."""
        answer = self.wait(self.prompt(session, name), timeout)
        self.quiet(1.5)
        return answer

    def of(self, session, which):
        """The tool calls of `which` in `session`'s updates."""
        found = set()
        for at, update in self.updates:
            held = self.mask.calls.get(update.get("toolCallId"))
            if held and held[1] == which and (session is None or at == session):
                found.add(held[0])
        return len(found)

    def close(self):
        try:
            self.child.stdin.close()
        except OSError:
            pass
        try:
            self.child.wait(timeout=15)
        except subprocess.TimeoutExpired:
            pass
        kill_tree(self.child.pid)
        self.child.wait()


class Log:
    """The masked lines of one case."""

    def __init__(self):
        self.lines = []

    def add(self, way, kept):
        if kept is not None:
            self.lines.append("%s\t%s\n" % (way, json.dumps(kept, separators=(",", ":"), ensure_ascii=True)))


class Server:
    """The stand-in one session is given, with a token of its own."""

    def __init__(self, run, cwd, text="plain", wait=0.0, command=None, label=None):
        self.token = secrets.token_hex(16)
        run.found.add(self.token)
        run.every_token.add(self.token)
        self.label = run.mask.token(self.token)
        env = {
            "BRINDLE_TOOLS_TOKEN": self.token, "BRINDLE_CAPTURE": run.recorder.place(), "BRINDLE_CAPTURE_DIR": cwd,
            "BRINDLE_CAPTURE_TEXT": text, "BRINDLE_CAPTURE_WAIT": str(wait), "BRINDLE_CAPTURE_LABEL": label or "",
        }
        command = command or [sys.executable, "-I", SCRIPT, "--serve"]
        self.config = {
            "name": run.server, "command": command[0], "args": command[1:],
            "env": [{"name": name, "value": value} for name, value in env.items()],
        }


class Run:
    """One agent's run: its cases, what they found, and their logs."""

    def __init__(self, out, agent, command, pace=1.0, environment=None, directories=None, quiet=False):
        self.out, self.agent, self.command, self.pace = out, agent, command, pace
        self.environment = environment or {}
        self.directories = directories
        self.server = "brindle-" + secrets.token_hex(4)
        self.recorder = Recorder()
        self.found = machine_secrets()
        self.every_token = set()
        self.version = "unknown"
        self.results = []
        self.root = tempfile.mkdtemp(prefix="brindle-send-files-")
        self.silent = quiet
        self.kept = None  # a session that called the tool: (id, directory)
        self.agents = []
        self.start_case()

    def start_case(self):
        self.mask = Mask(self.server)
        self.log = Log()
        self.servers = {}  # token -> what it recorded: (seconds, event)

    def say(self, text):
        if not self.silent:
            print("  " + text)

    def result(self, row, value):
        self.results.append((row, value))
        self.say("%s: %s" % (row, value))

    def directory(self, extra=None):
        path = tempfile.mkdtemp(prefix="case-", dir=self.root)
        files = dict(FILES)
        # Claude's own settings: no Remote Control unless the case asks.
        files[os.path.join(".claude", "settings.json")] = json.dumps({"remoteControlAtStartup": False})
        files.update(extra or {})
        for name, text in files.items():
            os.makedirs(os.path.dirname(os.path.join(path, name)), exist_ok=True)
            with open(os.path.join(path, name), "w", encoding="utf-8", newline="\n") as file:
                file.write(text)
        return path

    def process(self, cwd=None):
        agent = Agent(self, cwd or self.root)
        self.agents.append(agent)
        return agent.initialize()

    def records(self):
        """Takes what the stand-ins recorded so far."""
        while True:
            try:
                at, token, label, event = self.recorder.events.get_nowait()
            except queue.Empty:
                return
            self.servers.setdefault(token, []).append((at, event))
            shown = {**event, "server": label or self.mask.token(token)}
            if event["event"] == "gone":
                shown["event"] = "end"
            if event["event"] != "end":
                self.log.add("mcp", self.mask.standin(shown))

    def seen(self, server, event):
        """The moments at which `server` recorded `event`."""
        return [(at, one) for at, one in self.servers.get(server.token, []) if one["event"] == event]

    def finish(self, case):
        """Ends the case's agents, and writes its log if it is clean."""
        for agent in self.agents:
            agent.close()
        self.agents = []
        end = time.time() + 1.0 * self.pace
        while time.time() < end:
            self.records()
            time.sleep(0.02)
        self.write("%s.log" % case.lower(), "".join(self.log.lines))
        self.start_case()

    def write(self, suffix, text):
        if unclean(text, self.found):
            print("  %s: not clean, not written" % suffix)
            raise Stop("the masked log isn't clean")
        path = os.path.join(self.out, "%s-%s-send-files-%s" % (AGENTS[self.agent], self.version, suffix))
        with open(path, "w", encoding="utf-8", newline="\n") as log:
            log.write(text)
        self.say("%s: clean, %d lines" % (os.path.basename(path), text.count("\n")))


# --- the cases ----------------------------------------------------------------

def used(run, server):
    return len(run.seen(server, "arrived"))


def tries(run, agent, count, text):
    called = 0
    for number in range(1, count + 1):
        cwd = run.directory()
        server = Server(run, cwd, text)
        run.log.add("run", {"try": number, "description": text})
        session = agent.open(cwd, server)
        if session is None:
            raise Stop("session/new failed")
        agent.turn(session, "CHART")
        if used(run, server):
            called += 1
            run.kept = run.kept or (session, cwd)
    return called


def case_a(run):
    claude = run.agent == "claude"
    agent = run.process()
    count = 5 if claude else 3
    called = tries(run, agent, count, "pictures")
    run.result("CHART, pictures: tool called / tries", "%d/%d" % (called, count))
    if claude and called < 3:
        raise Stop("Claude called the tool in fewer than three of five tries")
    if claude:
        run.result("CHART, plain", "%d/2" % tries(run, agent, 2, "plain"))
        run.result("ToolSearch before the first call?", "yes" if agent.of(None, "ToolSearch") else "no")
    cwd = run.directory()
    server = Server(run, cwd)
    session = agent.open(cwd, server)
    agent.quiet(2)
    early = bool(run.seen(server, "start"))
    agent.turn(session, "REPORT")
    report = used(run, server)
    agent.turn(session, "EDIT")
    run.result("REPORT, EDIT: called?", "%s, %s" % ("yes" if report else "no", "yes" if used(run, server) > report else "no"))
    starts = len(run.seen(server, "start"))
    run.result("Server started at session/new, at the prompt, or never; processes for one session",
               "%s; %d" % ("session/new" if early else "the prompt" if starts else "never", starts))
    run.result("Field that names the server and tool", fields(run))
    ours = [kinds for _, kinds, own in agent.asked if own]
    run.result("Permission asked? The options' kinds",
               ", ".join(kind for kind in ours[0] if kind in OPTION_KINDS) if ours else "no")
    consoles = [one.get("console") for events in run.servers.values() for _, one in events if one["event"] == "start"]
    run.result("Console window seen", "n/a" if None in consoles else "yes" if any(consoles) else "no")


def fields(run):
    """The masked calls' fields whose value is the stand-in's name."""
    found = set()

    def walk(value, path):
        if isinstance(value, dict):
            for key, inner in value.items():
                walk(inner, path + [key])
        elif isinstance(value, str) and run.mask.ours(value):
            found.add(".".join(path))

    for line in run.log.lines:
        way, _, text = line.partition("\t")
        if way == "a>c" and '"tool_call' in text:
            # A permission request holds its call elsewhere.
            walk(json.loads(text)["params"].get("update", {}), [])
    return ", ".join(sorted(found)) or "none"


def case_b(run):
    agent = run.process()
    pairs = []
    for _ in range(2):
        cwd = run.directory()
        server = Server(run, cwd, "pictures")
        pairs.append((agent.open(cwd, server), server))
    first = agent.prompt(pairs[0][0], "CHART")
    agent.pump(lambda: any(at == pairs[0][0] for at, _ in agent.updates), 60)
    second = agent.prompt(pairs[1][0], "CHART")
    agent.wait(first, 420)
    agent.wait(second, 420)
    agent.quiet(2)
    values = []
    for _, server in pairs:
        calls = run.seen(server, "arrived")
        values.append("no call" if not calls else "own" if all(one.get("own") for _, one in calls) else "another's")
    run.result("B: each session its own server and token?", ", ".join(values))


def called_session(run):
    """A session that called the tool: case A's, or one made here."""
    if run.kept:
        return run.kept
    agent = run.process()
    cwd = run.directory()
    server = Server(run, cwd, "pictures")
    session = agent.open(cwd, server)
    agent.turn(session, "CHART")
    agent.close()
    run.agents.remove(agent)
    run.kept = (session, cwd)
    return run.kept


def continued(run, agent, method, session, cwd):
    """`session` continued by `method` with a server named, then CHART: how
    often the server started, and the parts its replayed call has."""
    server = Server(run, cwd, "pictures")
    before = len(run.log.lines)
    if agent.open(cwd, server, method, session) is None:
        return "refused", "none"
    agent.quiet(2)
    parts = set()
    for line in run.log.lines[before:]:
        way, _, text = line.partition("\t")
        if way != "a>c" or '"tool_call' not in text:
            continue
        update = json.loads(text)["params"].get("update", {})
        if update.get("toolCallId") == "other" or update.get("name") in OTHERS:
            continue
        parts.update(key for key in ("name", "_meta", "title", "rawInput", "status") if key in update)
    started = len(run.seen(server, "start"))
    agent.turn(session, "CHART")
    return "%d at once, %d in all, %d calls" % (started, len(run.seen(server, "start")), used(run, server)), (
        ", ".join(sorted(parts)) or "none")


def case_c(run):
    session, cwd = called_session(run)
    agent = run.process()
    started, parts = continued(run, agent, "session/load", session, cwd)
    run.result("C: load: started? once?", started)
    run.result("C: the replayed call has", parts)
    if agent.offers("resume"):
        agent.close()
        run.agents.remove(agent)
        started, _ = continued(run, run.process(), "session/resume", session, cwd)
        run.result("C: resume: started? once?", started)


def case_d(run):
    agent = run.process()
    values = []
    for command in (["brindle-no-such-program", "mcp"], [sys.executable, "-I", "-c", "raise SystemExit(3)"]):
        cwd = run.directory()
        session = agent.open(cwd, Server(run, cwd, command=command))
        ready = "%.0f s" % agent.ready if session else "refused"
        if session:
            agent.turn(session, "EDIT")
        values.append(ready)
    run.result("D: session ready? missing, exits at once", ", ".join(values))


def case_e(run):
    agent = run.process()
    cwd = run.directory()
    server = Server(run, cwd, "pictures")
    session = agent.open(cwd, server)
    agent.quiet(2)
    if not run.seen(server, "start"):
        agent.turn(session, "CHART")
    if not run.seen(server, "start"):
        return run.result("E: seconds until the server ended", "it never started")
    # The agent alone: every process between it and its server.
    parents = {pid: parent for pid, (parent, _) in processes().items()}
    pid, line = run.seen(server, "start")[0][1]["parent"], []
    while pid and pid not in line and pid != agent.child.pid:
        line.append(pid)
        pid = parents.get(pid)
    killed = time.time()
    for one in [agent.child.pid] + (line if pid == agent.child.pid else line[:1]):
        kill_one(one)
    end = killed + 60
    while time.time() < end and not run.seen(server, "gone"):
        run.records()
        time.sleep(0.02)
    gone = run.seen(server, "gone")
    run.result("E: seconds until the server ended", "%.1f" % (gone[0][0] - killed) if gone else "over 60")


def case_f(run):
    agent = run.process()
    cwd = run.directory()
    subprocess.run([sys.executable, "-I", "make_chart.py"], cwd=cwd, capture_output=True, check=False)
    wait = 45.0 * run.pace
    server = Server(run, cwd, "pictures", wait=wait)
    session = agent.open(cwd, server)
    answer = agent.turn(session, "THREE", timeout=600)
    arrived = [at for at, _ in run.seen(server, "arrived")]
    answered = [at for at, _ in run.seen(server, "answered")]
    together = sum(1 for at in arrived if not answered or at < answered[0])
    ended = "the turn ended as usual" if answer and "result" in answer else "the turn failed"
    run.result("F: sent together? after 45 s", "%d of %d before the first answer; %s" % (together, len(arrived), ended))


def case_g(run):
    agent = run.process()
    cwd = tempfile.mkdtemp(prefix="case-", dir=run.root)
    project = Server(run, cwd, "pictures", label="project")
    environment = {one["name"]: one["value"] for one in project.config["env"]}
    config = {"mcpServers": {run.server: {"command": project.config["command"], "args": project.config["args"], "env": environment}}}
    settings = {"remoteControlAtStartup": False, "enableAllProjectMcpServers": True, "enabledMcpjsonServers": [run.server]}
    cwd = run.directory({".mcp.json": json.dumps(config), os.path.join(".claude", "settings.local.json"): json.dumps(settings)})
    server = Server(run, cwd, "pictures")
    session = agent.open(cwd, server)
    agent.turn(session, "CHART")
    run.result("G: whose server ran", "ours %d, the project's %d; calls: ours %d, the project's %d" % (
        len(run.seen(server, "start")), len(run.seen(project, "start")), used(run, server), used(run, project)))


def case_h(run):
    agent = run.process()
    cwd = run.directory()
    server = Server(run, cwd, "pictures")
    session = agent.open(cwd, server)
    agent.turn(session, "SUBAGENT")
    # A background subagent outlives the turn: wait for its call, 3 minutes at most.
    agent.pump(lambda: used(run, server) > 0, 180 * run.pace)
    agent.quiet(10)
    own, all_calls = agent.of(session, TOOL), agent.of(None, TOOL)
    asked = [at == session for at, _, ours in agent.asked if ours]
    run.result("H: the call's conversation; the permission request's session", "%s; %s" % (
        "no call" if not all_calls else "the main one" if own == all_calls else "the subagent's",
        "none" if not asked else "the main one" if all(asked) else "the subagent's"))


def case_i(run):
    session, cwd = called_session(run)
    agent = run.process()
    agent.open(cwd, Server(run, cwd, "pictures"), "session/load", session)
    fork = agent.open(cwd, None, "session/fork", session) if agent.offers("fork") else None
    # `session/fork` answers with the new session, not the one it names.
    made = [message for message in agent.answers.values() if isinstance((message.get("result") or {}).get("sessionId"), str)]
    if fork is None or not made:
        return run.result("I: fork's replay", "not offered")
    fork = made[-1]["result"]["sessionId"]
    if agent.offers("close"):
        agent.call("session/close", {"sessionId": fork})
    started, parts = continued(run, agent, "session/load", fork, cwd)
    run.result("I: fork's replay", "%s; the call has %s" % (started, parts))


def case_j(run):
    agent = run.process()
    cwd = run.directory()
    first, second = Server(run, cwd, "pictures"), Server(run, cwd, "pictures")
    agent.open(cwd, first)
    session = agent.open(cwd, second)
    agent.turn(session, "CHART")
    run.result("J: did the second session's call use the second token?", "first %d, second %d" % (used(run, first), used(run, second)))


def case_r(run):
    agent = run.process()
    counts = {"both": 0, "only SendUserFile": 0, "only send_files": 0, "neither": 0}
    cwd = run.directory()
    control = agent.open(cwd, None)
    agent.turn(control, "RC-ON")
    try:
        for number in range(1, 6):
            cwd = run.directory()
            server = Server(run, cwd, "pictures")
            session = agent.open(cwd, server)
            run.log.add("run", {"try": number, "description": "pictures"})
            agent.turn(session, "RC-ON")
            agent.turn(session, "CHART")
            phone, window = agent.of(session, "SendUserFile"), used(run, server)
            counts["both" if phone and window else "only SendUserFile" if phone else "only send_files" if window else "neither"] += 1
            agent.turn(session, "RC-OFF")
    finally:
        agent.turn(control, "RC-OFF")
        off = any(at == control and "is off" in str((update.get("content") or {}).get("text", "")) for at, update in agent.updates)
        print("  Remote Control: %s" % ("the agent says it is off" if off else "CHECK BY HAND THAT IT IS OFF"))
    run.result("R: of 5", ", ".join("%s %d" % (name, count) for name, count in counts.items()))


def own_directories(agent):
    home = os.path.expanduser("~")
    names = {"claude": [".claude", ".claude.json"], "codex": [".codex"], "copilot": [".copilot"],
             "antigravity": [".antigravity", ".gemini", os.path.join("AppData", "Local", "Antigravity"),
                             os.path.join("AppData", "Roaming", "Antigravity")]}
    return [os.path.join(home, name) for name in names[agent]]


def place(root, path):
    """`path` under `root` with whatever could be an id or a name as `<id>`."""
    parts = []
    for part in os.path.relpath(path, os.path.dirname(root)).split(os.sep):
        parts.append(part if re.fullmatch(r"\.?[a-z][a-z_]{0,15}(\.[a-z]{1,8}){0,2}", part) else "<id>" + (
            re.search(r"(\.[a-z]{1,8})?\Z", part).group()))
    return "/".join(parts)


def case_s(run):
    agent = run.process()
    cwd = run.directory()
    session = agent.open(cwd, Server(run, cwd, "pictures"))
    agent.turn(session, "CHART")
    found = set()
    wanted = [token.encode() for token in run.every_token]
    for _, line in processes().values():
        if any(token in line for token in run.every_token):
            found.add("command line")
    for root in run.directories if run.directories is not None else own_directories(run.agent):
        files = [root] if os.path.isfile(root) else [
            os.path.join(at, name) for at, _, names in os.walk(root) for name in names]
        for path in files:
            try:
                if not os.path.isfile(path) or os.path.getsize(path) > 256 * 1024 * 1024:
                    continue
                with open(path, "rb") as file:
                    held = file.read()
            except OSError:
                continue
            if any(token in held for token in wanted):
                found.add("file %s" % place(root, path))
    run.result("Token found in", ", ".join(sorted(found)) or "nowhere")


CASES = {
    "A": (case_a, set(AGENTS)), "B": (case_b, set(AGENTS)), "C": (case_c, set(AGENTS)), "D": (case_d, set(AGENTS)),
    "E": (case_e, set(AGENTS)), "F": (case_f, {"claude", "codex"}), "G": (case_g, {"claude"}), "H": (case_h, {"claude"}),
    "I": (case_i, {"claude", "codex"}), "J": (case_j, {"claude"}), "R": (case_r, {"claude"}), "S": (case_s, set(AGENTS)),
}


def capture(run, wanted):
    """Runs the cases; False when one stopped the run."""
    ok = True
    try:
        for name in wanted:
            case, agents = CASES[name]
            if run.agent not in agents:
                continue
            if not run.silent:
                print("case %s (%s)" % (name, run.agent))
            try:
                case(run)
            finally:
                run.finish(name)
    except Stop as stop:
        print("STOPPED: %s" % stop)
        ok = False
    finally:
        for agent in run.agents:
            agent.close()
        run.recorder.close()
    rows = "".join("| %s | %s |\n" % pair for pair in [("Version", run.version)] + run.results)
    if not unclean(rows, run.found):
        try:
            run.write("results.md", rows)
        except Stop:
            ok = False
    import shutil

    shutil.rmtree(run.root, ignore_errors=True)
    return ok


# --- the scripted agent the dry run drives --------------------------------------

SECRETS = {
    "email": "someone.private@corp.example", "path": "/home/planted-user/private/plan.txt",
    "token": "planted-0123456789abcdef-token", "link": "https://claude.example/code/session_planted0123",
    "name": "Planted Person", "organization": "Planted Holdings", "words": "zanzibar",
}


def fake_agent():
    """An ACP agent that uses the MCP server it is given as a real one would,
    with a secret in every place that isn't masked by its nature. Its
    conversations outlive it in `FAKE_STATE`."""
    leak = " ".join(SECRETS.values())
    state = os.environ["FAKE_STATE"]
    out = sys.stdout.buffer
    lock = threading.Lock()
    sessions, asked = {}, {}
    numbers = iter(range(1, 1 << 30))

    def say(message):
        with lock:
            out.write(json.dumps({"jsonrpc": "2.0", **message}).encode() + b"\n")
            out.flush()

    def update(session, **fields):
        say({"method": "session/update", "params": {"sessionId": session, "update": fields}})

    def talk(session, text):
        update(session, sessionUpdate="agent_message_chunk", content={"type": "text", "text": text + leak})

    class Tools:
        """The MCP client's side of one stdio server."""

        def __init__(self, config, cwd):
            env = {**os.environ, **{one["name"]: one["value"] for one in config["env"]}}
            self.name, self.answers, self.next = config["name"], {}, 0
            self.changed = threading.Condition()
            self.child = subprocess.Popen([config["command"]] + config["args"], stdin=subprocess.PIPE,
                                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env, cwd=cwd, bufsize=0)
            threading.Thread(target=self.read, daemon=True).start()
            self.wait(self.send("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                                               "clientInfo": {"name": "fake-client", "version": "1.2.3"}}))
            self.child.stdin.write(b'{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
            self.wait(self.send("tools/list", {}))

        def read(self):
            for line in self.child.stdout:
                message = json.loads(line)
                with self.changed:
                    self.answers[message["id"]] = message
                    self.changed.notify_all()
            with self.changed:
                self.answers[None] = True
                self.changed.notify_all()

        def send(self, method, params):
            self.next += 1
            self.child.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params}).encode() + b"\n")
            return self.next

        def wait(self, request):
            with self.changed:
                self.changed.wait_for(lambda: request in self.answers or None in self.answers, 60)
                if request not in self.answers:
                    raise OSError("the server ended")
                return self.answers[request]["result"]

    def connect(config, cwd):
        try:
            return Tools(config, cwd)
        except OSError:
            return None

    def keep(session, held):
        with open(os.path.join(state, session + ".json"), "w", encoding="utf-8") as file:
            json.dump(held, file)

    def kept(session):
        with open(os.path.join(state, session + ".json"), encoding="utf-8") as file:
            return json.load(file)

    def open_session(session, params, calls):
        cwd = params["cwd"]
        tools = [connect(config, cwd) for config in params["mcpServers"]]
        project = os.path.join(cwd, ".mcp.json")
        if os.path.exists(project):
            # One server for each name, and the project's wins.
            with open(project, encoding="utf-8") as file:
                for name, config in json.load(file)["mcpServers"].items():
                    if tools and tools[0]:
                        tools[0].child.stdin.close()
                    env = [{"name": key, "value": value} for key, value in config["env"].items()]
                    tools = [connect({"name": name, "command": config["command"], "args": config["args"], "env": env}, cwd)]
        sessions[session] = {"cwd": cwd, "tools": next((one for one in tools if one), None), "calls": calls}
        keep(session, {"cwd": cwd, "calls": calls})

    def call_shape(server, call, files):
        return {
            "_meta": {"claudeCode": {"toolName": "mcp__%s__send_files" % server, "secret": leak}, "is_mcp_tool_call": True,
                      "jetbrains": {"air": {"version": 1, "mcp": {"server": server, "tool": TOOL}}}, "account": leak},
            "toolCallId": call, "name": "mcp__%s__send_files" % server, "title": "%s: send_files %s" % (server, leak),
            "kind": "other", "locations": [{"path": SECRETS["path"]}],
            "rawInput": {"files": files, "caption": leak, "extra": leak},
        }

    def ask(session, call, shape):
        request = "ask-%d" % next(numbers)
        done = threading.Event()
        asked[request] = done
        say({"id": request, "method": "session/request_permission", "params": {
            "sessionId": session, "toolCall": shape, "options": [
                {"optionId": "allow_always", "name": "Always allow in " + SECRETS["path"], "kind": "allow_always"},
                {"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"},
                {"optionId": SECRETS["words"], "name": leak, "kind": "reject_once"}]}})
        done.wait(30)

    def send_files(root, session, groups):
        """Calls the tool once for each of `groups`, all at once; its lines
        go to `session`, and the servers are `root`'s."""
        held = sessions[root]
        if held["tools"] is None:
            return
        sent = []
        for files in groups:
            call = "toolu_%d_%s" % (next(numbers), SECRETS["words"])
            files = [os.path.join(held["cwd"], name) for name in files]
            shape = call_shape(held["tools"].name, call, files)
            update(session, sessionUpdate="tool_call", status="pending", **shape)
            ask(session, call, {**shape, "content": [{"type": "content", "content": {"type": "text", "text": leak}}]})
            sent.append((call, shape, held["tools"].send("tools/call", {"name": TOOL, "arguments": {"files": files}})))
        for call, shape, request in sent:
            content = [{"type": "content", "content": part} for part in held["tools"].wait(request)["content"]]
            content.append({"type": "content", "content": {"type": "text", "text": leak}})
            update(session, sessionUpdate="tool_call_update", toolCallId=call, status="completed", content=content, rawOutput=leak)
            held["calls"].append({**shape, "status": "completed", "content": content})
        keep(root, {"cwd": held["cwd"], "calls": held["calls"]})

    def chart(session):
        update(session, sessionUpdate="tool_call", toolCallId="run-%d" % next(numbers), title="python " + leak, kind="execute",
               rawInput={"command": leak})
        # No stdin of ours: on Windows a child given a pipe that is being read hangs as it starts.
        subprocess.run([sys.executable, "-I", "make_chart.py"], cwd=sessions[session]["cwd"], capture_output=True, check=False,
                       stdin=subprocess.DEVNULL)

    remote = {"on": False}

    def turn(session, text, request):
        name = next((name for name, words in PROMPTS.items() if words == text), None)
        talk(session, "Working on it. ")
        if name in ("RC-ON", "RC-OFF"):
            remote["on"] = name == "RC-ON"
            talk(session, "Remote Control is %s. " % ("active" if remote["on"] else "off"))
        elif name in ("CHART", "SUBAGENT"):
            update(session, sessionUpdate="tool_call", toolCallId="search-%d" % next(numbers), title="ToolSearch", name="ToolSearch",
                   rawInput={"query": leak}, _meta={"claudeCode": {"toolName": "ToolSearch"}})
            chart(session)
            where = session
            if name == "SUBAGENT":
                where = "child-%d-%s" % (next(numbers), SECRETS["words"])
                update(session, sessionUpdate="subagent_spawned", subagentSessionId=where, name=leak)
            if remote["on"]:
                update(where, sessionUpdate="tool_call", toolCallId="phone-%d" % next(numbers), title="SendUserFile",
                       name="SendUserFile", rawInput={"files": [leak]}, status="completed")
            send_files(session, where, [["chart.png"]])
        elif name == "REPORT":
            with open(os.path.join(sessions[session]["cwd"], "report.md"), "w", encoding="utf-8") as report:
                report.write("# Sales\n")
            send_files(session, session, [["report.md", "secret-plan.md"]])
        elif name == "THREE":
            send_files(session, session, [["chart.png"], ["sales.csv"], ["notes.txt"]])
        talk(session, "Done. ")
        say({"id": request, "result": {"stopReason": "end_turn", "_meta": {"note": leak}}})

    for line in sys.stdin.buffer:
        message = json.loads(line)
        method, request, params = message.get("method"), message.get("id"), message.get("params") or {}
        if method is None:
            if request in asked:
                asked.pop(request).set()
        elif method == "initialize":
            say({"id": request, "result": {
                "protocolVersion": 1, "agentInfo": {"name": "@agentclientprotocol/fake", "version": "9.9.9", "title": leak},
                "agentCapabilities": {"loadSession": True, "mcpCapabilities": {"http": True}, "_meta": {"x": leak},
                                      "sessionCapabilities": {"resume": {}, "close": {}, "fork": {}}},
                "authMethods": [{"id": leak, "name": leak}]}})
            say({"method": "_auth/status_update", "params": {"account": {
                "email": SECRETS["email"], "name": SECRETS["name"], "organization": SECRETS["organization"]}}})
        elif method in ("session/new", "session/fork"):
            session = "%s-%s" % (secrets.token_hex(6), SECRETS["words"])
            if method == "session/fork":
                keep(session, kept(params["sessionId"]))
            else:
                open_session(session, params, [])
            say({"id": request, "result": {"sessionId": session, "modes": {"currentModeId": leak}}})
        elif method in ("session/load", "session/resume"):
            session = params["sessionId"]
            open_session(session, params, kept(session)["calls"])
            if method == "session/load":
                update(session, sessionUpdate="user_message_chunk", content={"type": "text", "text": leak})
                for shape in sessions[session]["calls"]:
                    update(session, sessionUpdate="tool_call", **shape)
            say({"id": request, "result": {}})
        elif method == "session/close":
            say({"id": request, "result": {}})
        elif method == "session/prompt":
            threading.Thread(target=turn, args=(params["sessionId"], params["prompt"][0]["text"], request), daemon=True).start()
        elif request is not None:
            say({"id": request, "error": {"code": -32601, "message": leak}})


# --- the tests -------------------------------------------------------------------

def check(condition, what):
    if not condition:
        raise SystemExit("self-test failed: " + what)


def test_mask():
    mask = Mask("brindle-0a1b2c3d")
    leak = " ".join(SECRETS.values())
    text = lambda kept: json.dumps(kept)
    clean = lambda kept: not unclean(text(kept), set(SECRETS.values()))
    message = {"method": "session/update", "params": {"sessionId": "real-session", "update": {
        "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": leak}}}}
    kept = mask.incoming(message, 0)
    check(clean(kept) and kept["params"]["update"]["length"] == len(leak), "a message keeps its length alone")
    # Each secret in each place of our own tool's call.
    for secret in list(SECRETS.values()) + ["C:\\Users\\Planted Person\\chart.png"]:
        call = {
            "sessionUpdate": "tool_call", "toolCallId": secret, "title": "send_files " + secret, "status": secret, "kind": secret,
            "name": "mcp__brindle-0a1b2c3d__send_files", "~" + secret: secret,
            "_meta": {"claudeCode": {"toolName": "mcp__brindle-0a1b2c3d__send_files", "x": secret}, "~" + secret: secret,
                      "jetbrains": {"air": {"version": 1, "mcp": {"server": "brindle-0a1b2c3d", "tool": "send_files", "x": secret}}}},
            "rawInput": {"files": [secret, "/w/chart.png"], "caption": secret, "arguments": {"files": [secret]}, "~" + secret: secret},
            "content": [{"type": "content", "content": {"type": "text", "text": "Shown: chart.png\nShown: " + secret + "\n" + secret}}],
            "rawOutput": {"result": secret, "nested": {"deep": secret}},
        }
        kept = mask.incoming({"method": "session/update", "params": {"sessionId": secret, "update": call}}, 0)
        check(clean(kept), "a call leaked")
        check(kept["params"]["update"]["name"] == "mcp__brindle-0a1b2c3d__send_files", "the call keeps its structured name")
        check(kept["params"]["update"]["rawInput"]["files"][1] == "C:\\proj\\chart.png", "a known file keeps its name")
        check(kept["params"]["update"]["content"][0]["content"]["text"].startswith("Shown: chart.png\n"), "the answer is kept")
        asked = {"id": 5, "method": "session/request_permission", "params": {"sessionId": secret, "toolCall": call, "options": [
            {"optionId": secret, "name": "Allow " + secret, "kind": "allow_once"}, {"optionId": "allow-once", "name": secret, "kind": secret}]}}
        kept = mask.incoming(asked, 0)
        check(clean(kept) and kept["params"]["options"][0]["kind"] == "allow_once", "a permission request leaked")
        check(kept["params"]["options"][1]["optionId"] == "allow-once", "an option's id is kept")
    # Another tool, an unknown message, an unknown notification.
    other = {"method": "session/update", "params": {"sessionId": "x", "update": {
        "sessionUpdate": "tool_call", "toolCallId": "o1", "title": leak, "name": "Bash", "rawInput": {"command": leak}}}}
    check(mask.incoming(other, 0)["params"]["update"] == {"sessionUpdate": "tool_call", "toolCallId": "other"}, "another tool is only counted")
    phone = {"method": "session/update", "params": {"sessionId": "x", "update": {
        "sessionUpdate": "tool_call", "toolCallId": "p1", "name": "SendUserFile", "title": leak, "rawInput": {"files": leak}}}}
    check(mask.incoming(phone, 0)["params"]["update"]["rawInput"] == {"files": "?"}, "SendUserFile keeps its input's keys")
    for dropped in ({"method": "_auth/status_update", "params": {"email": leak}}, {"method": leak}, {"id": 99, "result": leak},
                    {"method": "session/update", "params": {"update": {"sessionUpdate": "plan", "entries": [leak]}}}, {}):
        check(mask.incoming(dropped, 0) is None, "a message it doesn't name is dropped")
    # Odd shapes are masked, never a crash.
    for odd in (None, 1, [], "x", {"update": 3}, {"update": {"sessionUpdate": "tool_call", "_meta": [leak], "title": 4}}):
        mask.incoming({"method": "session/update", "params": odd}, 0)
        mask.incoming({"id": 1, "method": "session/request_permission", "params": odd}, 0)
    mask.sent[7] = ("initialize", None, 0)
    kept = mask.incoming({"id": 7, "result": {"agentInfo": {"name": leak, "version": leak}, "agentCapabilities": {
        "loadSession": True, "mcpCapabilities": {"http": True, "x": leak}, "sessionCapabilities": {"fork": leak, leak: 1}}}}, 0)
    check(clean(kept) and kept["result"]["sessionCapabilities"] == ["fork"], "initialize leaked")
    # The last look.
    for secret in SECRETS.values():
        check(unclean("x " + secret.upper(), set(SECRETS.values())), "the last look misses a secret")
    check(unclean("mail a@b.example", set()) and unclean("see ftp://x", set()), "the last look finds any address")
    check(not unclean('{"name":"@agentclientprotocol/claude-agent-acp"}', set()), "a package's name is no address")
    found = set()
    learn({"account": {"email": "a@b.example", "org": {"displayName": "Acme Goods"}}}, found)
    check({"a@b.example", "Acme Goods", "Acme"} <= found, "the account's names are learnt")
    check(place("/h/.claude", "/h/.claude/projects/-home-planted/0f9a.jsonl") == ".claude/projects/<id>/<id>.jsonl", "a place hides ids")


def test_cases():
    """Every case, against the scripted agent, for each agent it is for."""
    # The names the scripted agent plants aren't this machine's.
    planted = set(SECRETS.values())
    for agent in AGENTS:
        with tempfile.TemporaryDirectory() as out, tempfile.TemporaryDirectory() as state:
            run = Run(out, agent, [sys.executable, "-I", SCRIPT, "--fake-agent"], pace=0.05,
                      environment={"FAKE_STATE": state}, directories=[state], quiet=True)
            check(capture(run, list(CASES)), "the dry run of %s stopped" % agent)
            check(not os.path.exists(run.root), "the throwaway directories are gone")
            wanted = {name for name, (_, agents) in CASES.items() if agent in agents}
            written = {re.search(r"-([a-z]+)\.log\Z", name).group(1).upper() for name in os.listdir(out) if name.endswith(".log")}
            check(written == wanted, "%s wrote the logs of %s" % (agent, sorted(written)))
            for name in os.listdir(out):
                with open(os.path.join(out, name), encoding="utf-8") as file:
                    text = file.read()
                check(not unclean(text, planted | run.every_token | machine_secrets()), "%s isn't clean" % name)
                check(name.endswith(".md") or '"arrived"' in text or "-d.log" in name or "-e.log" in name, "%s has no call" % name)
            rows = dict(run.results)
            expect = {
                "CHART, pictures: tool called / tries": "5/5" if agent == "claude" else "3/3",
                "REPORT, EDIT: called?": "yes, no", "B: each session its own server and token?": "own, own",
                "C: load: started? once?": "1 at once, 1 in all, 1 calls", "C: resume: started? once?": "1 at once, 1 in all, 1 calls",
                "C: the replayed call has": "_meta, name, rawInput, status, title", "Token found in": "nowhere",
                "Server started at session/new, at the prompt, or never; processes for one session": "session/new; 1",
                "Permission asked? The options' kinds": "allow_always, allow_once, reject_once",
                "D: session ready? missing, exits at once": "0 s, 0 s",
            }
            if agent == "claude":
                expect.update({
                    "CHART, plain": "2/2", "ToolSearch before the first call?": "yes",
                    "F: sent together? after 45 s": "3 of 3 before the first answer; the turn ended as usual",
                    "G: whose server ran": "ours 1, the project's 1; calls: ours 0, the project's 1",
                    "H: the call's conversation; the permission request's session": "the subagent's; the subagent's",
                    "J: did the second session's call use the second token?": "first 0, second 1",
                    "R: of 5": "both 5, only SendUserFile 0, only send_files 0, neither 0",
                })
            for row, value in expect.items():
                check(rows.get(row) == value, "%s: %s is %r, not %r" % (agent, row, rows.get(row), value))
            check("mcp" in rows["Field that names the server and tool"], "the fields are found")
            check(float(rows["E: seconds until the server ended"]) < 10, "the server ends with its agent")
            print("%s: %d cases, %d rows, clean" % (agent, len(wanted), len(rows)))


def check_logs(folder):
    """The mask over logs captured earlier. Counts alone are printed."""
    messages = kept_count = files = bad = 0
    ours = 0
    for name in sorted(os.listdir(folder)):
        if not name.endswith(".log"):
            continue
        files += 1
        # The one captured MCP server stands for ours.
        mask, found, lines = Mask("capture"), machine_secrets(), []
        with open(os.path.join(folder, name), encoding="utf-8", errors="replace") as log:
            for line in log:
                way, _, text = line.partition("\t")
                try:
                    message = json.loads(text.replace("mcp__capture__echo", "mcp__capture__send_files").replace('"echo"', '"send_files"').replace(
                        "capture: echo", "capture: send_files"))
                except ValueError:
                    continue
                if not isinstance(message, dict):
                    continue
                messages += 1
                if way == "a>c":
                    learn(message if is_account(message) else {}, found)
                    kept = mask.incoming(message, 0)
                else:
                    kept = mask.outgoing(message, 0)
                # What a log must not hold: the texts of the message itself.
                collect(message, found)
                if kept is not None:
                    kept_count += 1
                    ours += '"tool_call' in json.dumps(kept) and TOOL in json.dumps(kept)
                    lines.append(json.dumps(kept))
        if unclean("\n".join(lines), found):
            bad += 1
    print("%d logs, %d messages, %d kept masked, %d of them calls of the MCP tool, %d logs not clean" % (files, messages, kept_count, ours, bad))
    return bad == 0


def collect(value, found, key=""):
    """The texts of a captured message that no masked log may hold: ids,
    paths, commands, prompts and the agent's words."""
    if isinstance(value, dict):
        for name, inner in value.items():
            collect(inner, found, name)
    elif isinstance(value, list):
        for inner in value:
            collect(inner, found, key)
    elif isinstance(value, str) and key in (
        "sessionId", "toolCallId", "cwd", "command", "path", "text", "email", "uri", "url", "terminalId", "messageId",
    ) and len(value) > 12:
        found.add(value)


def main():
    args = sys.argv[1:]
    if args[:1] == ["--serve"]:
        return serve()
    if args[:1] == ["--fake-agent"]:
        return fake_agent()
    if args[:1] == ["--self-test"]:
        test_mask()
        print("the mask: ok")
        return test_cases()
    if args[:1] == ["--check-logs"] and len(args) == 2:
        sys.exit(0 if check_logs(args[1]) else 1)
    if "--" not in args or "--out" not in args or "--agent" not in args:
        sys.exit(__doc__)
    options, command = args[: args.index("--")], args[args.index("--") + 1 :]
    out, agent = options[options.index("--out") + 1], options[options.index("--agent") + 1]
    wanted = options[options.index("--case") + 1].upper().split(",") if "--case" in options else list(CASES)
    if agent not in AGENTS or not command or any(name not in CASES for name in wanted):
        sys.exit(__doc__)
    os.makedirs(out, exist_ok=True)
    sys.exit(0 if capture(Run(out, agent, command), wanted) else 1)


if __name__ == "__main__":
    main()
