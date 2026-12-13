#!/usr/bin/env python3
"""Captures form elicitations (`elicitation/create`) from claude-agent-acp
and codex-acp, with no window (OpenSpec change `agents-form-elicitation`,
task 1.1).

    capture-elicitation.py --out DIR --version V --name N [--only S1,S2] -- AGENT [ARGS...]

`initialize` carries Brindle's declaration (`acp/v1/encode.rs`: AIR with
`planContentDelta`) plus `"elicitation":{"form":{}}`, so Claude marks its
custom-answer fields. Each scenario runs its own agent and writes
DIR/N-V-elicitation-SCENARIO.log. The scenarios:

  single    Claude: AskUserQuestion, one single-select with option previews;
            answered with an "Other" text, then declined, then the turn
            cancelled while it waits
  multi     Claude: one multi-select; two picks and an "Other" text, then
            declined, then cancelled
  two       Claude: two questions in one call; a pick with a note and a pick,
            then declined, then cancelled
  codex-plan  Codex in plan mode: request_user_input answered, then one left
            unanswered past its `_meta.codex.autoResolutionMs`, watching for
            `$/cancel_request` on the elicitation's id
  codex-default  the same in Codex's default collaboration mode
  late-cancel    Codex default mode: a form answered after its turn ended, then
                 session/cancel once the agent's own turn is active
  late-prompt    the same, with a session/prompt sent during that turn instead
  two-forms      two forms waiting at once, answered in reverse order

A cancelled turn sends `session/cancel` while the form waits, watches 10 s
for a `$/cancel_request`, then answers the form `cancel` (or the JSON-RPC
error -32800 if it was withdrawn), as Brindle answers a waiting question on
a cancel. Claude's refusal-fallback form needs a model refusal with a
fallback, which a benign prompt doesn't give, so it isn't attempted.
"""

import json
import os
import queue
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402

# Brindle's `initialize` (acp/v1/encode.rs), with the form mode declared.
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
HOLD = object()  # a policy's answer: leave the request unanswered for now


class Client(acpclient.Client):
    """Keeps every answer by id and every message from the agent in order,
    and lets `policy` hold an elicitation unanswered."""

    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self.answered = {}
        self.seen = []  # (time, message) of every message from the agent
        self.held = {}  # id -> elicitation/create params
        self.policy = lambda message: None

    def handle(self, message):
        self.seen.append((time.time(), message))
        method = message.get("method")
        if method and "id" in message:
            self.requests.append((method, message.get("params")))
            if method == "elicitation/create":
                outcome = self.policy(message)
                if outcome is HOLD:
                    self.held[message["id"]] = message.get("params")
                    print("  elicitation id=%r held" % message["id"])
                    return
            elif method == "session/request_permission":
                options = (message.get("params") or {}).get("options") or []
                pick = next((o for o in options if "allow" in str(o.get("kind", ""))), None)
                outcome = ("result", {"outcome": {"outcome": "selected", "optionId": pick["optionId"]}} if pick
                           else {"outcome": {"outcome": "cancelled"}})
            else:
                outcome = None
            key, value = outcome if outcome else ("error", {"code": -32601, "message": "not here"})
            self.reply(message["id"], key, value)
        elif method:
            if method == "session/update":
                self.updates.append((message.get("params") or {}).get("update") or {})
            elif method != "session/update":
                print("  notification %s %s" % (method, json.dumps(message.get("params"))[:200]))
        elif "id" in message:
            self.answered[message["id"]] = message

    def reply(self, rid, key, value):
        print("  answer id=%r: %s" % (rid, json.dumps({key: value})[:300]))
        self._send({"jsonrpc": "2.0", "id": rid, key: value})

    def pump(self, until=None, timeout=240, quiet=None):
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

    def cancels_for(self, rid, since=0):
        """The `$/cancel_request`s naming `rid` (seen after `since`)."""
        return [m for t, m in self.seen if t >= since and m.get("method") == "$/cancel_request"
                and (m.get("params") or {}).get("requestId") == rid]


def fields(params):
    return ((params or {}).get("requestedSchema") or {}).get("properties") or {}


def describe(params):
    print("  form: message=%r" % (params or {}).get("message"))
    for key, field in fields(params).items():
        options = field.get("oneOf") or (field.get("items") or {}).get("anyOf") or (field.get("items") or {}).get("enum") or []
        previews = sum(1 for o in options if isinstance(o, dict) and "_claude/askUserQuestionOption" in (o.get("_meta") or {}))
        print("    %s: type=%s title=%r options=%d previews=%d meta=%s" % (
            key, field.get("type"), field.get("title"), len(options), previews, json.dumps(field.get("_meta"))[:160]))
    if (params or {}).get("_meta"):
        print("    _meta:", json.dumps(params["_meta"])[:300])


def option_values(field):
    options = field.get("oneOf") or (field.get("items") or {}).get("anyOf") or []
    values = [o.get("const") for o in options if isinstance(o, dict)]
    return values or (field.get("items") or {}).get("enum") or field.get("enum") or []


class Run:
    def __init__(self, opts, agent, scenario):
        self.opts, self.agent, self.scenario = opts, agent, scenario
        self.cwd = tempfile.mkdtemp(prefix="brindle-capture-elicit-")
        open(os.path.join(self.cwd, "notes.txt"), "w").write(NOTES)
        name = "%s-%s-elicitation-%s" % (opts["name"], opts["version"], scenario)
        self.log = os.path.join(opts["out"], name + ".log")
        if os.path.exists(self.log):
            os.remove(self.log)
        self.stderr = os.path.join(opts["out"], "agent-stderr-%s.txt" % name)
        self.client = Client(self.log, agent, self.stderr)
        self.session = None
        self.new_result = {}

    def start(self):
        answer = self.client.call("initialize", DECLARATION)
        print("[%s] agent:" % self.scenario, (answer.get("result") or {}).get("agentInfo"))
        new = self.client.call("session/new", {"cwd": self.cwd, "mcpServers": []}, settle=3)
        self.new_result = new.get("result") or {}
        self.session = self.new_result.get("sessionId")
        if not self.session:
            raise SystemExit("session/new failed")

    def turn(self, text, answer, timeout=420):
        """A prompt whose form is answered by `answer(params)`: a response
        ("accept" content dict, "decline"), or "cancel-turn"."""
        print("-- turn: %s" % text[:90])
        state = {"forms": 0}

        def policy(message):
            state["forms"] += 1
            params = message.get("params") or {}
            describe(params)
            what = answer(params)
            if what == "cancel-turn":
                state["cancel"] = message["id"]
                return HOLD
            if what == "decline":
                return ("result", {"action": "decline"})
            return ("result", {"action": "accept", "content": what})

        self.client.policy = policy
        rid = self.client.request("session/prompt", {"sessionId": self.session, "prompt": [{"type": "text", "text": text}]})
        done = lambda: rid in self.client.answered or "cancel" in state  # noqa: E731
        if not self.client.pump(done, timeout=timeout):
            raise SystemExit("timed out")
        if "cancel" in state:
            eid = state["cancel"]
            sent = time.time()
            print("  session/cancel while form id=%r waits" % eid)
            self.client.notify("session/cancel", {"sessionId": self.session})
            self.client.pump(lambda: self.client.cancels_for(eid, sent), timeout=10)
            withdrawn = self.client.cancels_for(eid, sent)
            print("  $/cancel_request for the form within 10 s:", bool(withdrawn))
            if withdrawn:
                self.client.reply(eid, "error", {"code": -32800, "message": "Request cancelled"})
            else:
                self.client.reply(eid, "result", {"action": "cancel"})
            self.client.held.pop(eid, None)
        answer = self.client.wait(rid, timeout=timeout, settle=6)
        print("  prompt -> %s (forms: %d)" % (json.dumps(answer.get("result") or answer.get("error"))[:200], state["forms"]))
        return answer

    def finish(self):
        self.client.close()
        print("  log:", self.log)


SINGLE = ("Use the AskUserQuestion tool to ask me one single-select question: which logging library this project "
          "should use, with the options `log`, `tracing` and `slog`. Give every option a short description and a "
          "`preview` holding a three-line Rust code snippet that uses it. After I answer, reply in one sentence "
          "saying what I chose. Don't use any other tool.")
MULTI = ("Use the AskUserQuestion tool to ask me one multi-select question (multiSelect true): which fruits to add to "
         "the shopping list, with the options apples, pears, plums and figs, each with a short description. After I "
         "answer, reply in one sentence saying what I chose. Don't edit any file or use any other tool.")
TWO = ("Use the AskUserQuestion tool once, with two questions in that one call: first a single-select 'Which "
       "editor?' with options vim, emacs and helix, each with a `preview` showing a two-line config snippet; second "
       "a single-select 'Which shell?' with options bash, zsh and fish. After I answer, reply in one sentence saying "
       "what I chose. Don't use any other tool.")


def claude(run, prompt, accept):
    run.start()
    run.turn(prompt, lambda params: accept(fields(params)))
    run.turn("Ask me the same thing again with AskUserQuestion, the same way.", lambda params: "decline")
    run.turn("Ask me the same thing once more with AskUserQuestion, the same way.", lambda params: "cancel-turn")
    run.turn("In one sentence, what happened to your last question?", lambda params: "decline")
    run.finish()


def single(run):
    # "Other" alone: no pick, the custom field typed.
    claude(run, SINGLE, lambda f: {k: "env_logger, actually" for k in f if k.endswith("_custom")})


def multi(run):
    def accept(f):
        content = {}
        for key, field in f.items():
            if key.endswith("_custom"):
                content[key] = "quinces"
            else:
                content[key] = option_values(field)[:2]
        return content
    claude(run, MULTI, accept)


def two(run):
    def accept(f):
        content = {}
        keys = [k for k in f if not k.endswith("_custom")]
        for i, key in enumerate(keys):
            content[key] = option_values(f[key])[-1]
            if i == 0:
                content[key + "_custom"] = "with the default keymap"
        return content
    claude(run, TWO, accept)


def codex(run, plan=True):
    run.start()
    configs = [c.get("id") for c in run.new_result.get("configOptions") or []]
    print("  config options:", configs)
    if not plan:
        print("  collaboration mode left at default")
    elif "collaboration_mode" in configs:
        run.client.call("session/set_config_option", {"sessionId": run.session, "configId": "collaboration_mode", "value": "plan"},
                        "set collaboration_mode=plan", settle=3)
    else:
        run.client.call("session/set_mode", {"sessionId": run.session, "modeId": "plan"}, "set_mode plan")

    def accept(params):
        content = {}
        for key, field in fields(params).items():
            values = option_values(field)
            if values:
                content[key] = values[0]
        print("  accept with", content)
        return content

    ask = ("Before you plan anything, use your request_user_input tool to ask me which fruit to add to notes.txt, "
           "offering apples, pears and plums. Then give a two-line plan.")
    run.turn(ask, accept)

    # The second one is held until well past its autoResolutionMs.
    print("-- turn: left unanswered")
    state = {}

    def hold(message):
        params = message.get("params") or {}
        describe(params)
        state["id"] = message["id"]
        state["at"] = time.time()
        state["ms"] = ((params.get("_meta") or {}).get("codex") or {}).get("autoResolutionMs")
        print("  autoResolutionMs:", state["ms"])
        return HOLD

    run.client.policy = hold
    rid = run.client.request("session/prompt", {"sessionId": run.session, "prompt": [{"type": "text", "text":
        "Ask me again with request_user_input which fruit to add, offering figs, kiwis and limes. Then give a two-line plan."}]})
    if not run.client.pump(lambda: "id" in state or rid in run.client.answered, timeout=420):
        raise SystemExit("timed out")
    if "id" not in state:
        print("  no form came:", shown(run.client.answered.pop(rid)))
        run.finish()
        return
    ms = state["ms"]
    limit = (ms / 1000.0 if isinstance(ms, (int, float)) else 120) + 60
    run.client.pump(lambda: rid in run.client.answered, timeout=limit)
    cancels = run.client.cancels_for(state["id"])
    if cancels:
        print("  $/cancel_request for the form %.1f s after it came" % (
            next(t for t, m in run.client.seen if m in cancels) - state["at"]))
    else:
        print("  no $/cancel_request for the form after %.0f s" % (time.time() - state["at"]))
    if rid in run.client.answered:
        print("  prompt ended %.1f s after the form came: %s" % (
            next(t for t, m in run.client.seen if m.get("id") == rid and "method" not in m) - state["at"],
            shown(run.client.answered[rid])[:200]))
    # The late answer, as Brindle would send it if the user answered now.
    run.client.reply(state["id"], "result", {"action": "accept", "content": {k: option_values(f)[0] for k, f in
                                                                             fields(run.client.held[state["id"]]).items() if option_values(f)}})
    run.client.pump(quiet=5, timeout=30)
    if rid not in run.client.answered:
        run.client.wait(rid, timeout=300, settle=6)
    run.turn("In one sentence, which fruit did I pick, if any?", accept)
    run.finish()


def shown(answer):
    return json.dumps({k: v for k, v in answer.items() if k in ("result", "error")})


def codex_default(run):
    codex(run, plan=False)


def thread_status(message):
    """The `_meta.codex.threadStatus.type` a session update carries, if any."""
    update = ((message.get("params") or {}).get("update") or {}) if message.get("method") == "session/update" else {}
    return (((update.get("_meta") or {}).get("codex") or {}).get("threadStatus") or {}).get("type")


def timeline(run, since):
    """What came after `since`: thread status changes, prompt results, notices
    and the agent's text, with seconds from `since`."""
    text = ""
    for t, m in run.client.seen:
        if t < since:
            continue
        at = "%6.1fs" % (t - since)
        status = thread_status(m)
        update = (m.get("params") or {}).get("update") or {}
        kind = update.get("sessionUpdate")
        if kind == "agent_message_chunk":
            text += (update.get("content") or {}).get("text") or ""
            continue
        if text:
            print("    text: %r" % text[:200])
            text = ""
        if status:
            print("  %s threadStatus %s" % (at, status))
        elif "method" not in m and "id" in m:
            print("  %s answer id=%r %s" % (at, m["id"], shown(m)[:200]))
        elif m.get("method") and m.get("method") != "session/update":
            print("  %s %s %s" % (at, m["method"], json.dumps(m.get("params"))[:160]))
        elif kind not in ("usage_update", "agent_thought_chunk", None):
            print("  %s %s" % (at, kind))
    if text:
        print("    text: %r" % text[:200])


ASYNC_ASK = ("Use your request_user_input tool to ask me which fruit to add to notes.txt, offering apples, pears and "
             "plums. Once I answer, run `ping -n 25 127.0.0.1` in your shell, then write a five-line plan for adding "
             "that fruit. Don't edit any file.")


def late_turn(run):
    """Default mode: a form left open past its turn's end, then answered;
    returns the time of the answer, once the agent's own turn is active."""
    run.start()
    held = {}

    def hold(message):
        describe(message.get("params"))
        held[message["id"]] = message.get("params")
        return HOLD

    run.client.policy = hold
    rid = run.client.request("session/prompt", {"sessionId": run.session, "prompt": [{"type": "text", "text": ASYNC_ASK}]})
    if not run.client.pump(lambda: rid in run.client.answered, timeout=420):
        raise SystemExit("timed out")
    run.client.pump(quiet=3, timeout=30)
    print("  prompt ->", shown(run.client.answered.pop(rid))[:200], "forms held:", list(held))
    if not held:
        raise SystemExit("no form came")
    eid = next(iter(held))
    since = time.time()
    run.client.reply(eid, "result", {"action": "accept", "content": {k: option_values(f)[0] for k, f in fields(held[eid]).items()
                                                                     if option_values(f)}})
    active = lambda: any(t >= since and thread_status(m) == "active" for t, m in run.client.seen)  # noqa: E731
    if not run.client.pump(active, timeout=120):
        raise SystemExit("the agent's turn never went active")
    return since


def late_cancel(run):
    since = late_turn(run)
    print("  session/cancel with no prompt out, %.1f s after the answer" % (time.time() - since))
    run.client.notify("session/cancel", {"sessionId": run.session})
    run.client.pump(quiet=20, timeout=120)
    timeline(run, since)
    run.turn("In one sentence, did you finish the ping and the plan?", lambda params: "decline")
    run.finish()


def late_prompt(run):
    since = late_turn(run)
    print("  session/prompt during the agent's turn, %.1f s after the answer" % (time.time() - since))
    rid = run.client.request("session/prompt", {"sessionId": run.session, "prompt": [{"type": "text", "text":
        "Also: in one sentence, what is 2 + 2?"}]})
    run.client.pump(lambda: rid in run.client.answered, timeout=300)
    run.client.pump(quiet=15, timeout=120)
    timeline(run, since)
    run.finish()


def two_forms(run):
    run.start()
    held = []

    def hold(message):
        describe(message.get("params"))
        held.append((message["id"], message.get("params")))
        return HOLD

    run.client.policy = hold
    rid = run.client.request("session/prompt", {"sessionId": run.session, "prompt": [{"type": "text", "text":
        "Call your request_user_input tool twice, as two separate calls without waiting for the first answer: one "
        "asking which fruit to add to notes.txt (apples, pears, plums), the other asking which vegetable (leeks, "
        "beans, kale). Then end your turn."}]})
    if not run.client.pump(lambda: rid in run.client.answered, timeout=420):
        raise SystemExit("timed out")
    run.client.pump(quiet=5, timeout=60)
    print("  prompt ->", shown(run.client.answered.pop(rid))[:200], "forms held:", [i for i, _ in held])
    since = time.time()
    for eid, params in reversed(held):
        run.client.reply(eid, "result", {"action": "accept", "content": {k: option_values(f)[-1] for k, f in fields(params).items()
                                                                         if option_values(f)}})
        run.client.pump(quiet=10, timeout=180)
    run.client.pump(quiet=15, timeout=180)
    timeline(run, since)
    run.turn("In one sentence, which fruit and which vegetable did I pick?", lambda params: "decline")
    run.finish()


SCENARIOS = {"single": single, "multi": multi, "two": two, "codex-plan": codex, "codex-default": codex_default,
             "late-cancel": late_cancel, "late-prompt": late_prompt, "two-forms": two_forms}


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    raw, agent = args[:split], args[split + 1:]
    opt = lambda name: raw[raw.index(name) + 1] if name in raw else None  # noqa: E731
    opts = {"out": opt("--out"), "version": opt("--version"), "name": opt("--name")}
    if not all(opts.values()):
        sys.exit(__doc__)
    only = (opt("--only") or ",".join(SCENARIOS)).split(",")
    os.makedirs(opts["out"], exist_ok=True)
    for scenario in only:
        run = Run(opts, agent, scenario)
        try:
            SCENARIOS[scenario](run)
        except SystemExit as stop:
            print("[%s] FAILED: %s" % (scenario, stop))
            acpclient.stop(run.client.child)
    sys.stdout.flush()
    # The readers' daemon threads can hang the interpreter's shutdown on Windows.
    os._exit(0)


if __name__ == "__main__":
    main()
