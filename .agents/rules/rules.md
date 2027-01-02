---
paths:
  - "rules/**"
trigger: glob
globs: "rules/**"
description: "Rules for brindle-rules: permission rules' filters, read within bounds and run in counted steps."
---
# brindle-rules: permission rules for agent zones

You are editing the code that decides, with nobody there, whether an agent's request is answered. The rule is a person's text and the request is an agent's, and the terminal server runs one over the other for every session. Read `docs/architecture/functional-core-imperative-shell.md`, `docs/architecture/railway-oriented-programming.md`, and `docs/architecture/illegal-states-unrepresentable.md` before non-trivial changes.

- Whatever fails, is missing, or isn't understood ends with the person asked. So a failure is a value (`Refusal`, `Failure`), never a default, and never `false` where jq has an error, but for the one case `lib.rs` names.
- An `allow` rule runs in `Mode::Strict`. Whatever looks at a value goes through `present`, `tested`, or `answered`, so that a missing one has no answer there. A new function or operator gets a line in `every_part_that_looks_at_a_missing_value_leaves_an_allow_rule_unanswered`, and joins the filters of `a_field_taken_away_never_makes_an_allow`. That is `Unanswered`, never a `Failure`: a `Failure` is a broken rule, and the log names it.
- In `decide`, an `allow` is the last thing looked at. A new way to be unsure is a new `Unclear` or a new line of the table before it, with a case in `nothing_uncertain_is_ever_allowed`.
- What an agent sends is read in `request.rs` alone. Each act has a closed list of fields, and any other makes a request unclear, but for an MCP tool's arguments, which are its own. Add one to a list only with a capture that shows it, and only when it can't change what is done. The fields of a fetch and of a search, of files and of the web, are Claude's.
- An `allow` rule sees paths only where they are all there is to a request (`json_for_allow`). `deny` and `ask` see everything.
- A fact that two sources give (the request, its call, and its terminal) is compared before an `allow` goes by one of them, and a `deny` and an `ask` see both (`agree`, `each_seen`). A new field of `Facts` that both can give comes in twice.
- What a `deny` or an `ask` can't tell goes to the person: `Run::in_doubt`, never a plain `false`.
- `own.rs` is a second line of defence. The design (decision 5) says what it promises and what it doesn't: a new spelling of a path in a command is added when it is cheap and likely by accident.
- A suggestion allows no more than its label (`Allows`) says: whatever else the agent picks is pinned by the filter. A command joins `ANY_ARGUMENTS` or `SHORT_ARGUMENTS` only when no argument that the filter lets through can name a program to run or a file to write. Read its manual, short options and clusters of them too, and add its arguments to `no_argument_of_an_offered_command_names_a_program_or_a_file_to_write`. What a warning advises has a test that shows it does so.
- When in doubt whether a command is simple, it isn't: `simple_words` takes a new character only when bash, PowerShell, and `cmd` all leave it alone, in quotes and out. A `\` alone goes by the shell, and only where the agent's own program says which it is (`takes_backslashes`). `mentions` errs the other way.
- A joined command is divided (`parts.rs`) only where every shell runs the same parts. A new sign, a free part, or a word taken off its lists needs a run in the real shells (`BRINDLE_REAL_SHELLS=1 cargo test -p brindle-rules --test real_shells`, with none missing) and a row in the design. What a rule sees of a part is `Shown`'s: an `allow` has no answer for whatever tells of the whole, and a `deny` and an `ask` find the part as they would alone. `a_joined_command_is_allowed_only_if_each_part_is_alone` holds both, so a new field of the request joins its filters.
- When in doubt where a path is, it is `Place::Doubtful`, never `Elsewhere`: `inside(…) | not` allows what is elsewhere. Links aren't followed, and each doc that explains `inside` says so.
- A stack overflow or a failed allocation ends the server, and `catch_unwind` doesn't hold it. Nothing may recurse before the text is bounded, and every recursion is bounded by `NESTING` and `OPERATORS`. A larger bound or a new recursion must pass `tests/small_stack.rs` in a debug build, with room to spare.
- `bounded` must see quotes where jaq's lexer does, or brackets hide from its count. A new version of `jaq-core` means reading its `lex.rs` and `parse.rs` again: what ends a text, what calls itself, and what panics.
- jaq's interpreter is never named: a filter of 13 characters ends the process that runs it.
- All work and all memory is paid for in `Steps` before it is done, and the budget is one request's, all rules together. A new function pays for each item and each 64 bytes it looks at or makes. Never a clock.
- A filter holds only what `Filter` has a form for. A new form is a change to the design's list, `lib.rs`'s, and the tests of what is taken and left out.
- Where a filter means something else than in jq, it is in `lib.rs`'s list. Compare a new part with the real `jq`.
- Pure as a crate: no IO, no clock, no threads (`fcis R4`). A test that needs a thread goes in `tests/`. The dependencies are `jaq-core` and `serde_json`, and no other crate names `jaq-core` (`ports R3`).

Enforced by: `tests/architecture.rs` (`rules_does_no_io_and_reads_no_clock`, `only_the_rules_reader_names_jaq_and_never_its_interpreter`, `crates_below_the_app_name_only_their_allowed_dependencies`, `the_crate_roots_enable_the_restriction_lints`), clippy's restriction lints, and `rules/tests/`.
