#!/usr/bin/env python3
"""Checks an audit ledger against the suite, mechanically.

Usage, from the repository root:
  python3 -I .agents/skills/e2e-audit/scripts/check_ledger.py LEDGER.md [--stale]

Fails when an entry is malformed, names a case twice, cites a lower-tier test
function that doesn't exist in the file it gives, or is a PARTS whose join
isn't held by another case with a verdict that stays (KEEP or SPLIT). `--stale` instead prints the cases that need judging: those
with no entry, or whose body changed since the entry's hash.

It can't check that a verdict is right; it catches the cheap ways one is wrong.
"""
import os
import re
import subprocess
import sys

VERDICTS = {"KEEP", "DUPLICATE", "PARTS", "MOVE", "SPLIT", "UNSURE"}
FIELDS = ("Asserts", "Verdict", "Why", "Lower tier", "Harness", "Join held by", "Confidence", "Hash")
HARNESSES = {"unit", "view-fixture", "workspace-terminal", "zone-tree", "real-process", "settings-dialog",
             "workspace-agent", "workspace-session", "config-path", "terminal-feed", "client-real-core", "clock", "cli-process"}
# The verdicts whose case stays in the suite, so may hold another case's join.
STAYING = {"KEEP", "SPLIT"}
HERE = os.path.dirname(os.path.abspath(__file__))
# `path/to/file.rs::fn_name`, the form a ledger cites an existing test in.
CITED = re.compile(r'`([\w./-]+\.rs)::(\w+)`')


def inventory():
    out = subprocess.run([sys.executable, "-I", os.path.join(HERE, "inventory.py")],
                         capture_output=True, text=True, check=False).stdout
    rows = [line.split("\t") for line in out.splitlines()[1:]]
    return {r[0]: r for r in rows}


def parse(path):
    entries, current = {}, None
    errors = []
    for n, line in enumerate(open(path, encoding="utf-8"), 1):
        head = re.match(r'^### (\S+)', line)
        if head:
            name = head.group(1)
            if name in entries:
                errors.append(f"{path}:{n}: {name} has two entries")
            current = entries.setdefault(name, {"line": n})
            continue
        field = re.match(r'^- (' + "|".join(FIELDS) + r'): ?(.*)', line)
        if field and current is not None:
            current[field.group(1)] = field.group(2).strip()
    return entries, errors


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    stale_only = "--stale" in sys.argv
    if len(args) != 1:
        print(__doc__, file=sys.stderr)
        return 2
    cases = inventory()
    entries, errors = parse(args[0]) if os.path.exists(args[0]) else ({}, [])

    stale = [name for name, row in cases.items()
             if name not in entries or entries[name].get("Hash") != row[4]]
    if stale_only:
        for name in stale:
            row = cases[name]
            print("\t".join([name, row[1], row[2], row[5], "new" if name not in entries else "changed"]))
        return 0

    for name, entry in entries.items():
        where = f"{args[0]}:{entry['line']}: {name}"
        if name not in cases:
            errors.append(f"{where}: no such case (deleted or renamed: drop the entry)")
            continue
        for field in FIELDS:
            if not entry.get(field):
                errors.append(f"{where}: no `{field}`")
        verdict = entry.get("Verdict", "")
        if verdict and verdict not in VERDICTS:
            errors.append(f"{where}: verdict {verdict!r} is not one of {sorted(VERDICTS)}")
        cited = CITED.findall(entry.get("Lower tier", ""))
        if verdict == "MOVE":
            tags = [t.strip().strip("`") for t in entry.get("Harness", "").split(",")]
            if not any(t in HARNESSES or t.startswith("other:") for t in tags):
                errors.append(f"{where}: MOVE names no harness tag ({', '.join(sorted(HARNESSES))}, or `other: …`)")
        if verdict in ("DUPLICATE", "PARTS") and not cited:
            errors.append(f"{where}: {verdict} cites no `file.rs::test_fn`")
        if verdict == "PARTS":
            # The join must rest on a case that exists, isn't this one, and stays.
            held = [c for c in re.findall(r'[a-z0-9]+(?:-[a-z0-9]+)+', entry.get("Join held by", ""))
                    if c in cases and c != name]
            if not held:
                errors.append(f"{where}: PARTS names no other e2e case in `Join held by`")
            for other in held:
                theirs = entries.get(other, {}).get("Verdict")
                if theirs not in STAYING:
                    errors.append(f"{where}: its join is held by {other}, whose verdict is "
                                  f"{theirs or 'missing'}, not one that stays")
        for file, fn in cited:
            if not os.path.exists(file):
                errors.append(f"{where}: cites {file}, which doesn't exist")
            else:
                text = open(file, encoding="utf-8").read()
                at = re.search(r'\bfn\s+' + re.escape(fn) + r'\b', text)
                if not at:
                    errors.append(f"{where}: cites {file}::{fn}, but that file has no such fn")
                elif verdict in ("DUPLICATE", "PARTS"):
                    # A part must run where the case runs: the attributes just above the test say.
                    # A platform pair has one fn of the name per platform, so look at each.
                    aboves = ["\n".join(text[:m.start()].split("\n")[-7:])
                              for m in re.finditer(r'\bfn\s+' + re.escape(fn) + r'\b', text)]
                    platform = cases[name][6]
                    if all("#[ignore" in a for a in aboves):
                        errors.append(f"{where}: its part {file}::{fn} is #[ignore]d, so nothing runs it")
                    if all("cfg(unix)" in a for a in aboves) and platform != "unix":
                        errors.append(f"{where}: its part {file}::{fn} is cfg(unix), but the case runs on {platform}")
                    if all("cfg(windows)" in a for a in aboves) and platform != "windows":
                        errors.append(f"{where}: its part {file}::{fn} is cfg(windows), but the case runs on {platform}")
    for name in stale:
        errors.append(f"{name}: {'no entry' if name not in entries else 'changed since its entry (hash differs)'}")

    for e in errors:
        print(e)
    counts = {}
    for entry in entries.values():
        counts[entry.get("Verdict", "?")] = counts.get(entry.get("Verdict", "?"), 0) + 1
    print("verdicts: " + ", ".join(f"{k} {v}" for k, v in sorted(counts.items())), file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
