#!/usr/bin/env python3
"""Research capture for the feedback batch: per agent, (A) can the working
directory change mid-session and (B) what usage/quota does the agent expose.

    capture-feedback-batch.py --out DIR NAME -- COMMAND [ARGS...]

Scratch dirs C:/bcap/{A,B,C,D} must exist. Writes redacted raw traffic to
DIR/NAME-<step>.jsonl and a summary to DIR/NAME-summary.json. Prompt text is
replaced by "<prompt>"; the user name by "<user>".
"""
import json, os, queue, subprocess, sys, threading, time, re

HOME = os.path.expanduser("~")
SECRET = re.compile(r"(authorization|cookie|token|api[-_]?key|secret|password|email)", re.I)


def scrub(v, key=None):
    if isinstance(v, dict):
        return {k: ("<redacted>" if SECRET.search(k) and isinstance(x, str) else scrub(x, k)) for k, x in v.items()}
    if isinstance(v, list):
        return [scrub(x, key) for x in v]
    if isinstance(v, str):
        s = v.replace(HOME, "<home>").replace(HOME.replace("\\", "/"), "<home>").replace("scmcc", "<user>")
        s = re.sub(r"[\w.+-]+@[\w-]+\.[\w.-]+", "<email>", s)
        return s
    return v


class Conn:
    def __init__(self, cmd, cwd):
        env = {k: x for k, x in os.environ.items() if not k.upper().startswith("CLAUDE")}
        self.p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, cwd=cwd, env=env, bufsize=0)
        self.q = queue.Queue()
        self.raw = []  # (t, dir, msg)
        self.n = 0
        threading.Thread(target=self._r, daemon=True).start()

    def _r(self):
        for line in iter(self.p.stdout.readline, b""):
            try:
                m = json.loads(line)
            except ValueError:
                continue
            self.raw.append((time.time(), "<-", m))
            self.q.put(m)
        self.q.put(None)

    def send(self, m):
        self.raw.append((time.time(), "->", m))
        self.p.stdin.write(json.dumps(m).encode() + b"\n")

    def call(self, method, params, timeout=300, settle=2):
        self.n += 1
        i = self.n
        self.send({"jsonrpc": "2.0", "id": i, "method": method, "params": params})
        end = time.time() + timeout
        ans = None
        quiet = None
        while time.time() < end:
            try:
                m = self.q.get(timeout=0.5)
            except queue.Empty:
                if ans and time.time() >= quiet:
                    return ans
                continue
            if m is None:
                return ans or {"error": "agent closed"}
            if "method" in m and "id" in m:
                self.handle(m)
            elif m.get("id") == i:
                ans = m
                quiet = time.time() + settle
            if ans:
                quiet = time.time() + settle
        return ans or {"error": "timeout"}

    def handle(self, m):
        if m["method"] == "session/request_permission":
            opts = m["params"].get("options", [])
            pick = next((o for o in opts if o.get("kind") == "allow_once"), opts[0] if opts else None)
            res = {"outcome": {"outcome": "selected", "optionId": pick["optionId"]}} if pick else {"outcome": {"outcome": "cancelled"}}
            self.send({"jsonrpc": "2.0", "id": m["id"], "result": res})
        else:
            self.send({"jsonrpc": "2.0", "id": m["id"], "error": {"code": -32601, "message": "not supported"}})

    def mark(self):
        return len(self.raw)

    def dump(self, path, start=0):
        with open(path, "w", encoding="utf-8") as f:
            for t, d, m in self.raw[start:]:
                if d == "->" and m.get("method") == "session/prompt":
                    m = json.loads(json.dumps(m))
                    m["params"]["prompt"] = "<prompt>"
                f.write(json.dumps({"dir": d, "msg": scrub(m)}) + "\n")

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(timeout=10)
        except Exception:
            subprocess.run(["taskkill", "/F", "/T", "/PID", str(self.p.pid)], capture_output=True)


INIT = {"protocolVersion": 1, "clientCapabilities": {}, "clientInfo": {"name": "capture", "version": "0"}}
P1 = ("Remember the codeword PELICAN-7. Using your shell tool run the working-directory command (pwd, or Get-Location on Windows) "
      "and tell me the result. Then, in a separate shell tool call, run `cd ..`; then in a third separate call run the working-directory command again. Report all outputs.")
P2 = ("What codeword did I give you earlier (say NONE if you do not know)? Run the working-directory command and list the file names in "
      "the current directory using your shell tool, then create a file named written.txt containing hi. Report the results.")
P3 = "Reply with the single word OK."


def text_of(upds):
    return "".join((u.get("content") or {}).get("text", "") for u in upds if u.get("sessionUpdate") == "agent_message_chunk")


def updates_since(c, mark):
    return [m["params"]["update"] for _, d, m in c.raw[mark:] if d == "<-" and m.get("method") == "session/update"]


def pick_model(res, want):
    for co in (res or {}).get("configOptions") or []:
        if co.get("id") == "model" or co.get("category") == "model":
            for o in co.get("options", []):
                for oo in ([o] + o.get("options", [])):
                    if any(w in (str(oo.get("value", "")) + str(oo.get("name", ""))).lower() for w in want):
                        return co["id"], oo["value"]
    return None


def files(d):
    return sorted(os.listdir(d))


def main():
    a = sys.argv[1:]
    out = a[a.index("--out") + 1]
    name = a[2] if a[0] == "--out" else a[0]
    name = a[a.index("--") - 1]
    cmd = a[a.index("--") + 1:]
    os.makedirs(out, exist_ok=True)
    S = {"agent": name}
    D = {k: "C:\\bcap\\" + k for k in "ABCD"}

    def run_prompt(c, sid, text, tag):
        m = c.mark()
        ans = c.call("session/prompt", {"sessionId": sid, "prompt": [{"type": "text", "text": text}]}, timeout=420, settle=4)
        ups = updates_since(c, m)
        c.dump(os.path.join(out, "%s-%s.jsonl" % (name, tag)), m)
        return {"stop": (ans.get("result") or ans.get("error")), "reply": scrub(text_of(ups))[:1500],
                "tools": [scrub({k: u.get(k) for k in ("title", "kind", "status", "rawInput", "locations")}) for u in ups if u.get("sessionUpdate") == "tool_call"][:12]}

    # ---- Job A ----
    c = Conn(cmd, D["A"])
    try:
        ini = c.call("initialize", INIT, timeout=120)
        S["initialize"] = scrub(ini.get("result") or ini)
        caps = (ini.get("result") or {}).get("agentCapabilities", {})
        c.dump(os.path.join(out, "%s-initialize.jsonl" % name))
        new = c.call("session/new", {"cwd": D["A"], "mcpServers": []}, timeout=120)
        if "result" not in new:
            S["session_new_error"] = scrub(new)
            return finish(out, name, S, c)
        res = new["result"]
        sid = res["sessionId"]
        S["session_new_result_keys"] = list(res)
        S["session_new_cwd_fields"] = scrub({k: res.get(k) for k in res if k in ("cwd", "modes", "_meta")})
        pm = pick_model(res, ["haiku"] if "claude" in name else ["mini", "flash", "low"])
        if pm:
            S["set_model"] = scrub(c.call("session/set_config_option", {"sessionId": sid, "configId": pm[0], "value": pm[1]}, timeout=60))
        c.dump(os.path.join(out, "%s-new.jsonl" % name))
        cmds = [u for u in updates_since(c, 0) if u.get("sessionUpdate") == "available_commands_update"]
        S["slash_commands"] = [x.get("name") for u in cmds for x in u.get("availableCommands", [])]
        S["p1"] = run_prompt(c, sid, P1, "A-p1")
        S["files_after_p1"] = {k: files(D[k]) for k in "AB"}
        # a set_cwd probe
        S["probe_set_cwd"] = scrub(c.call("session/set_cwd", {"sessionId": sid, "cwd": D["B"]}, timeout=30))
        # load in same process with cwd=B
        if caps.get("loadSession"):
            m = c.mark()
            ld = c.call("session/load", {"sessionId": sid, "cwd": D["B"], "mcpServers": []}, timeout=120)
            S["load_B"] = {"answer": scrub(ld.get("result") or ld.get("error")), "replayed_updates": len(updates_since(c, m))}
            c.dump(os.path.join(out, "%s-A-load.jsonl" % name), m)
            if "result" in ld:
                S["p2_after_load"] = run_prompt(c, sid, P2, "A-p2-load")
                S["files_after_load"] = {k: files(D[k]) for k in "AB"}
        else:
            S["load_B"] = "loadSession not advertised"
    finally:
        c.close()
    # resume / fork in fresh processes
    sc = caps.get("sessionCapabilities") or {}
    for mode, d in (("resume", "C"), ("fork", "D")):
        if mode in sc or caps.get(mode):
            c2 = Conn(cmd, D["A"])
            try:
                c2.call("initialize", INIT, timeout=120)
                m = c2.mark()
                r = c2.call("session/" + mode, {"sessionId": sid, "cwd": D[d], "mcpServers": []}, timeout=120)
                S[mode] = {"answer": scrub(r.get("result") or r.get("error"))}
                c2.dump(os.path.join(out, "%s-A-%s.jsonl" % (name, mode)), m)
                if "result" in r:
                    sid2 = (r["result"] or {}).get("sessionId", sid)
                    S[mode]["p2"] = run_prompt(c2, sid2, P2, "A-p2-" + mode)
                    S[mode]["files"] = files(D[d])
            finally:
                c2.close()
        else:
            S[mode] = "not advertised"
    # ---- Job B ----
    c3 = Conn(cmd, D["A"])
    try:
        c3.call("initialize", INIT, timeout=120)
        new = c3.call("session/new", {"cwd": D["A"], "mcpServers": []}, timeout=120)
        sid = (new.get("result") or {}).get("sessionId")
        if sid:
            pm = pick_model(new["result"], ["haiku"] if "claude" in name else ["mini", "flash", "low"])
            if pm:
                c3.call("session/set_config_option", {"sessionId": sid, "configId": pm[0], "value": pm[1]}, timeout=60)
            S["B_new_meta"] = scrub({k: new["result"].get(k) for k in ("_meta",) if k in new["result"]})
            S["B_prompt"] = run_prompt(c3, sid, P3, "B-prompt")
            inband = [m for _, d, m in c3.raw if d == "<-" and (m.get("method") == "session/update") and
                      (m["params"]["update"].get("sessionUpdate") in ("usage_update", "session_info_update") or "_meta" in m["params"]["update"] or "_meta" in m["params"])]
            S["B_inband"] = scrub(inband[:20])
            S["B_prompt_result_meta"] = scrub(c3.raw and [m.get("result") for _, d, m in c3.raw if d == "<-" and (m.get("result") or {}).get("stopReason")][:2])
            for slash in ("/usage", "/status", "/cost", "/quota", "/stats"):
                nm = slash[1:]
                S.setdefault("B_slash", {})[slash] = ({"advertised": nm in (S.get("slash_commands") or [])} | run_prompt(c3, sid, slash, "B-slash-" + nm))
    finally:
        c3.close()
    finish(out, name, S, None)


def finish(out, name, S, c):
    if c:
        c.close()
    with open(os.path.join(out, "%s-summary.json" % name), "w", encoding="utf-8") as f:
        json.dump(scrub(S), f, indent=1)
    print(json.dumps(scrub(S), indent=1)[:6000])


if __name__ == "__main__":
    main()
