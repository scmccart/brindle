# The user's answers (2026-12-13)

The answers to design.md's "Open questions for the user", which the design was first written to as recommended (2026-12-11, while the user was away). Each is recorded there too.

1. **Where Rewind and Fork are offered:** as recommended. Icon buttons on every rewindable user message, and the palette actions `Rewind Agent Conversation…` and `Fork Agent Conversation…`.
2. **Rewind confirmation:** as recommended. Always confirm, in an AlertDialog with Cancel focused.
3. **The rewound message back in the input:** as recommended. Its text goes into an empty input; attachments aren't restored.
4. **Where a fork opens:** as recommended. The open-in question: Split Right, Split Down, New Tab.
5. **Archived conversations:** as recommended. Hidden under a last row `Archived conversations…`; opening one unarchives it.
6. **Archive and rename actions:** not the recommendation. Gap G24 is approved: a context menu on a conversations-palette row, opened by a right press or shift-F10, with `Rename…` and `Archive` (`Unarchive` on the archived stage). There are no separate `Archive Agent Conversation…` or `Rename Agent Conversation…` palette actions.
7. **A conversation open in a zone:** as recommended. Archiving it is refused ("close its zone first"); renaming it goes through the zone.
8. **Row details:** as recommended. The state word only when the agent reports one (Codex reports none); no cost or model.
9. **Gap G24:** approved, with question 6.
10. **Subscription:** as recommended. None.

The design's reading of answer 6 for the archived stage: the menu holds `Rename…` and `Unarchive` (Unarchive takes Archive's place, Rename… stays), and Codex's refusal to rename an archived thread is shown in words.
