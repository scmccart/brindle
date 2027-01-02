# Tasks

- [x] 1.1 Capture `Grep`, `WebSearch`, and `WebFetch` with every input field that Claude's tools have, and add the logs as fixtures.
- [x] 1.2 Add `Act::WebSearch`, the fields, and the look at the session's directory in `rules/src/request.rs`. Verify with tests of each field list with unknown fields, of a request and a call that differ, and of searches in, around, and beside Brindle's own directories.
- [x] 1.3 Add the two tools to `known::tool`. Verify that every captured request of the three tools is read whole, and that rules answer the captured ones: by folder, by any query, by one query, and not by a rule for another folder, for a URL, or for `inside(.cwd)`.
- [x] 1.4 Update `docs/permission-rules.md` and the README.
- [x] 1.5 Run clippy, the workspace's tests, and an architecture review of the diff, and archive the change.
