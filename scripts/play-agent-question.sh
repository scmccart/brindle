#!/bin/sh
# Plays an agent's form (OpenSpec change `agents-form-elicitation`) in a
# throwaway Brindle, for the manual checks in docs/manual-checks/README.md
# that only real keys, a real pointer, an input method or a screen reader
# can make:
#
#   scripts/play-agent-question.sh             # three rounds of the form
#   scripts/play-agent-question.sh --log       # options go to run-throwaway.sh
#
# It writes a config whose `Fake` profile runs the fake ACP agent
# (`brindle-fake-acp-agent`, beside the brindle binary: cargo build builds
# it) on a script that asks the same form after each of three prompts, and
# runs `scripts/run-throwaway.sh --config` on it with `agent Fake -p`. The
# form holds a single-select with option previews and an `Other` answer, a
# multi-select with an `Other` answer, a required text field and a
# boolean, one step each (OpenSpec change `agents-question-steps`). After
# an answer, a decline (Cancel) or a stopped turn the agent says what it
# read; send any prompt for the next round.
#
# The binary is BRINDLE_BIN, else target/release/brindle, else
# target/debug/brindle, as run-throwaway.sh picks it.
#
# This opens a window on your desktop and takes focus: don't start it
# while typing elsewhere.
set -eu

root=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
bin=${BRINDLE_BIN:-}
if [ -z "$bin" ]; then
    for candidate in "$root/target/release/brindle" "$root/target/debug/brindle"; do
        [ -x "$candidate" ] && bin=$candidate && break
    done
fi
if [ -z "$bin" ] || [ ! -x "$bin" ]; then
    echo "play-agent-question: no brindle binary (cargo build, or set BRINDLE_BIN)" >&2
    exit 1
fi
agent=$(dirname -- "$bin")/brindle-fake-acp-agent
if [ ! -x "$agent" ]; then
    echo "play-agent-question: $agent is missing (cargo build builds it)" >&2
    exit 1
fi

dir=$(mktemp -d "${TMPDIR:-/tmp}/brindle-question.XXXXXX")
trap 'rm -rf "$dir"' EXIT

form() {
    printf '%s\n' "send {\"jsonrpc\":\"2.0\",\"id\":\"$1\",\"method\":\"elicitation/create\",\"params\":{\"mode\":\"form\",\"sessionId\":\"s1\",\"message\":\"Round $2: a few questions before I start\",\"requestedSchema\":{\"type\":\"object\",\"properties\":{\"db\":{\"type\":\"string\",\"title\":\"Database\",\"oneOf\":[{\"const\":\"pg\",\"title\":\"Postgres\",\"description\":\"A server, for production.\",\"_meta\":{\"_claude/askUserQuestionOption\":{\"preview\":\"\`\`\`toml\\n[database]\\nurl = \\\"postgres://localhost/app\\\"\\n\`\`\`\"}}},{\"const\":\"sqlite\",\"title\":\"SQLite\",\"description\":\"A file, for tests.\",\"_meta\":{\"_claude/askUserQuestionOption\":{\"preview\":\"\`\`\`toml\\n[database]\\nurl = \\\"sqlite://app.db\\\"\\n\`\`\`\"}}}]},\"db_custom\":{\"type\":\"string\",\"title\":\"Other\",\"description\":\"Type your own answer, or add a note to the option you chose above (optional).\",\"_meta\":{\"_askUserQuestionCustomAnswer\":{\"questionId\":\"db\",\"isCustomAnswer\":true}}},\"targets\":{\"type\":\"array\",\"title\":\"Targets\",\"items\":{\"anyOf\":[{\"const\":\"linux\",\"title\":\"Linux\"},{\"const\":\"windows\",\"title\":\"Windows\"}]}},\"targets_custom\":{\"type\":\"string\",\"title\":\"Other\",\"description\":\"Type your own answer to add to your selection above (optional).\",\"_meta\":{\"_askUserQuestionCustomAnswer\":{\"questionId\":\"targets\",\"isCustomAnswer\":true}}},\"name\":{\"type\":\"string\",\"title\":\"Project name\",\"description\":\"Type it with an input method to check composition.\",\"maxLength\":20},\"confirm\":{\"type\":\"boolean\",\"title\":\"Start now\"}},\"required\":[\"name\"]}}}"
}

says() {
    printf '%s\n' "send {\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"s1\",\"update\":{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\"$1\"}}}}"
}

{
    echo 'expect initialize'
    echo 'respond {"protocolVersion":1,"agentInfo":{"name":"Fake Agent","version":"1.0"}}'
    echo 'expect session/new'
    echo 'respond {"sessionId":"s1"}'
    for round in 1 2 3; do
        echo 'expect session/prompt'
        form "q$round" "$round"
        echo "expect-response \"q$round\""
        if [ "$round" = 3 ]; then
            says "Thanks. That was the last round."
        else
            says "Thanks. Send any prompt for round $((round + 1))."
        fi
        echo 'respond {"stopReason":"end_turn"}'
    done
} >"$dir/agent.script"

cat >"$dir/config.toml" <<EOF
[[profiles]]
name = "Shell"

[[profiles]]
name = "Fake"
type = "agent"
command = '$agent'
args = ['$dir/agent.script']
EOF

# Not exec: the trap removes the directory once Brindle exits.
"$root/scripts/run-throwaway.sh" --config "$dir/config.toml" "$@" -- agent Fake -p "Ask me"
