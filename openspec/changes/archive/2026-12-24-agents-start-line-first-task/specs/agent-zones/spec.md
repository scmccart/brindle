# Spec Delta

## MODIFIED Requirements

### Requirement: A subagent's task on its start line
A subagent's start line SHALL show beneath its title the task the subagent was started with, exactly as the agent sent it, up to its first line break, cut to the line's width. A later message to the subagent SHALL NOT change it. A subagent started with no task SHALL have no second line. The zone SHALL NOT supply, change or leave out a task the agent sent.

#### Scenario: Claude's task
- **WHEN** the agent announces subagent `Explore` with the task `List the files in src`
- **THEN** its start line reads `Explore` with `List the files in src` beneath it

#### Scenario: Codex's placeholder task
- **WHEN** the agent announces subagent `List files` with the task `Delegated task for List files`
- **THEN** its start line reads `List files` with `Delegated task for List files` beneath it

#### Scenario: No task
- **WHEN** the agent announces subagent `Explore` with no task, and later resumes it with the task `Now count them`
- **THEN** its start line is one line reading `Explore`, before and after the resume

#### Scenario: Resumed with a new task
- **WHEN** subagent `lister`, started with the task `List the files`, ended, and the agent resumes it under a generation id named `List files in directory` with the task `Now count them`
- **THEN** its start line reads `lister`, in the running state, with `List the files` beneath it

#### Scenario: Loaded again
- **WHEN** that conversation is loaded again, and the agent replays `lister` with the task `List the files` and no resume
- **THEN** its start line reads `lister` with `List the files` beneath it, as before the load
