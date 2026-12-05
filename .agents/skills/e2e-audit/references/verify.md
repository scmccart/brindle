# e2e audit: the verifier's brief

A judge has given verdicts on Brindle's e2e cases (`tests/e2e/cases/`). Your job is to try to **refute** the ones that would remove coverage. You are not re-judging from scratch and you are not confirming: for each entry you are given, look for the reason it is wrong.

This is read-only: change no tracked file, do not run `cargo fmt` (the repository isn't rustfmt-formatted), do not run the e2e suite or open windows, and do not start subagents. You may run a single unit test with `cargo test -p <crate> <name>` to see that it exists and passes.

Read `.agents/skills/e2e-audit/references/brief.md` first: it has the criterion and what each verdict claims. The criterion is whether a lower-tier test would fail for the same regressions the case catches. Cost and volume are not reasons for anything.

## Why refute

A wrong `PARTS`, `MOVE`, or `DUPLICATE` deletes a case nothing else replaces, and the loss shows only when a regression ships. A wrong `KEEP` costs runner time. So the errors worth finding are all on one side, and a judge that read 80 cases in one sitting will have taken some claims from a test's name or a design it assumed.

## What to check, by verdict

For each entry in your list, read the case body and every test and case the entry cites. Then:

- **`DUPLICATE`**: does the one cited test make the same assertion through the same parts? If it tests one half, it is at best `PARTS`.
- **`PARTS`**:
  - Each cited part: does the test assert what the entry says, or only something nearby? Is it `#[ignore]`d, or behind a `cfg` that keeps it off the platform the case runs on?
  - The join: read the case named in `Join held by`. Does it run the **same** path: the same kind of session, the same event or message kind, the same failure, the same process killed, the same platform? Trace it in the production code when the entry rests on "these all go through one path", and say what you traced.
  - Is there an assertion in the case that no cited part and no join holder makes? Name it.
- **`MOVE`**: does the harness or seam the entry names exist, and can it reach the assertion (dispatch that key, hold that entity, observe that state)? If the entry says a seam is missing, is that the only thing missing? You can't prove feasibility without writing the test, so say what you found in the harness's code and what remains unproven.
- **`SPLIT`**: check each share by the rule for its kind, and that the runs said to stay are the ones a named join relies on.
- **`KEEP`** (only those in your list): is the e2e-only reason real, or does a lower test or harness already reach the assertion?

## Output

Write one entry per case to the path your prompt gives:

```
### <case-name>
- Judge: <the judge's verdict>
- Finding: UPHELD | REFUTED | WEAKENED
- Should be: <the verdict you would give; the same as the judge's if UPHELD>
- Evidence: <what you read and what it showed: file and function names, and the line of reasoning that failed or held>
- Unproven: <what the verdict still rests on that you could not check; `nothing` if none>
```

`REFUTED` means the verdict is wrong and you can say why. `WEAKENED` means it rests on something you could not establish either way: say exactly what. Use `UPHELD` only when you read the evidence and it held, not when you found nothing in a quick look.

Write entries as you go. Reply with only the path, a count per finding, and up to five lines on patterns you saw across entries.
