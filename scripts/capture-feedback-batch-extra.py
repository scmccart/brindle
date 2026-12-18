#!/usr/bin/env python3
"""Follow-up to capture-feedback-batch.py: session/load of a session from a
fresh process with another cwd (for agents that refuse it in the same
process), and the agent's own cwd slash commands.

    capture-feedback-batch-extra.py --out DIR NAME CWDCMD ADDDIRCMD -- COMMAND...
"""
import importlib.util, json, os, sys
spec = importlib.util.spec_from_file_location("cfb", os.path.join(os.path.dirname(os.path.abspath(__file__)), "capture-feedback-batch.py"))
cfb = importlib.util.module_from_spec(spec); spec.loader.exec_module(cfb)

a = sys.argv[1:]
out = a[1]; name = a[2]; cwdcmd = a[3]; adddir = a[4]; cmd = a[a.index("--") + 1:]
D = {k: "C:\\bcap\\" + k for k in "ABCD"}
S = {"agent": name}


def prompt(c, sid, text, tag):
    m = c.mark()
    ans = c.call("session/prompt", {"sessionId": sid, "prompt": [{"type": "text", "text": text}]}, timeout=420, settle=4)
    ups = cfb.updates_since(c, m)
    c.dump(os.path.join(out, "%s-extra-%s.jsonl" % (name, tag)), m)
    return {"stop": ans.get("result") or ans.get("error"), "reply": cfb.scrub(cfb.text_of(ups))[:1200]}


c = cfb.Conn(cmd, D["A"])
try:
    c.call("initialize", cfb.INIT, timeout=120)
    sid = c.call("session/new", {"cwd": D["A"], "mcpServers": []}, timeout=120)["result"]["sessionId"]
    S["p1"] = prompt(c, sid, cfb.P1, "p1")
finally:
    c.close()
c = cfb.Conn(cmd, D["A"])
try:
    c.call("initialize", cfb.INIT, timeout=120)
    m = c.mark()
    r = c.call("session/load", {"sessionId": sid, "cwd": D["B"], "mcpServers": []}, timeout=120)
    S["fresh_process_load_B"] = {"answer": cfb.scrub(str(r.get("result") or r.get("error"))[:300]), "replayed": len(cfb.updates_since(c, m))}
    if "result" in r:
        S["fresh_p2"] = prompt(c, sid, cfb.P2, "load-p2")
        S["fresh_files_B"] = cfb.files(D["B"])
finally:
    c.close()
c = cfb.Conn(cmd, D["A"])
try:
    c.call("initialize", cfb.INIT, timeout=120)
    sid = c.call("session/new", {"cwd": D["A"], "mcpServers": []}, timeout=120)["result"]["sessionId"]
    S["slash_cwd"] = prompt(c, sid, cwdcmd.replace("DIR", D["B"]), "slash-cwd")
    S["after_slash_cwd"] = prompt(c, sid, "Run the working-directory command in your shell tool and report only the path.", "slash-cwd-pwd")
    if adddir != "-":
        S["slash_adddir"] = prompt(c, sid, adddir.replace("DIR", D["C"]), "slash-adddir")
        S["after_adddir"] = prompt(c, sid, "Create a file named adddir.txt containing hi in " + D["C"] + " using your shell tool, then report the result.", "slash-adddir-write")
        S["adddir_files_C"] = cfb.files(D["C"])
finally:
    c.close()
json.dump(cfb.scrub(S), open(os.path.join(out, "%s-extra-summary.json" % name), "w", encoding="utf-8"), indent=1)
print(json.dumps(cfb.scrub(S), indent=1, ensure_ascii=True)[:5000])
