#!/bin/sh
# Prints job, case, and seconds (TSV) for every e2e case in the newest CI run
# whose three `e2e (K/3)` shards finished. Timings say what a move would save;
# they are never a reason to move a case.
# Usage, from the repository root: .agents/skills/e2e-audit/scripts/timings.sh > timings.tsv
set -eu

run=""
for id in $(gh run list --workflow ci.yml --status completed --limit 40 --json databaseId,conclusion \
    -q '.[]|select(.conclusion=="success" or .conclusion=="failure")|.databaseId'); do
    shards=$(gh run view "$id" --json jobs \
        -q '[.jobs[]|select((.name|startswith("e2e (")) and (.conclusion=="success" or .conclusion=="failure"))]|length')
    if [ "$shards" = 3 ]; then
        run=$id
        break
    fi
done
[ -n "$run" ] || { echo "timings: no recent CI run has all three e2e shards" >&2; exit 1; }
echo "timings: run $run" >&2

gh run view "$run" --log 2>/dev/null |
    grep -E '(ok|FAILED) +[a-z0-9-]+ \([0-9.]+s\)' |
    sed -E 's/^([^\t]*)\t.*(ok|FAILED) +([a-z0-9-]+) \(([0-9.]+)s\).*/\1\t\3\t\4/'
