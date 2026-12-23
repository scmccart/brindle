# Tasks

## 1. The decoder

- [x] 1.1 `ToolDetail.steps` (`acp/forms.rs`), read by `update_steps` in `acp/v1/decode.rs` from the call's `name` and `rawInput.steps`: the whole list when every item is well-formed, else none. Tests: the three shapes in `an_update_steps_call_reads_its_whole_list_by_structure`, the odd ones in `a_call_that_differs_in_any_way_has_no_steps`, and the capture's eight calls.

## 2. The reducer

- [x] 2.1 `Step::steps_update` (`acp/reduce/plans.rs`), called from `Step::update` before a muted replay is counted and from `child_update`: sets or removes the plan `antigravity-steps` through `plan_change` or `child_plan`, only for `Antigravity ACP Server`, a call that didn't fail, and a log with no ACP plan held or dismissed; says whether the row is left out. An ACP plan that arrives removes the steps plan. Tests in `plans.rs` and `children.rs`: replacement and no row, an empty list, odd calls, another agent, a permission request, the ACP plan winning, dismissal, a checkpoint round trip, a muted replay, and a subagent.
- [x] 2.2 `PLAN_CAPTURES` holds `antigravity-steps 3/3` after four `Plan` events and no row; the capture's `BEFORE_AIR` snapshot is retired.

## 3. The view

- [x] 3.1 A view test: the plan shows above the prompt under its id, once however many lists came, and adds no row to the conversation.

## 4. Docs

- [x] 4.1 `docs/code-map.md` names the rule, and the manual checks' note that Antigravity keeps its steps in a tool row is corrected.
