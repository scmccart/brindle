# Spec Delta

## MODIFIED Requirements

### Requirement: Remote programs get the endpoint's environment
A remote program SHALL get its endpoint's environment with the profile's variables over it. Over SSH, a program Brindle runs directly (a profile's command, an agent, a login zone's program, an agent started again) SHALL get the user's login shell's environment, and a session with no command SHALL run the login shell with the SSH environment. In a container, programs SHALL get the `exec` environment. A missing working directory SHALL become the user's home there.

#### Scenario: Missing directory
- **WHEN** a restored remote zone recorded `/srv/old`, which no longer exists on its host
- **THEN** its new shell starts in the user's home directory on that host

#### Scenario: Host environment
- **WHEN** `ubuntu`'s environment over SSH on `A8` has `LANG=en_GB.UTF-8`, the profile sets `env = { FOO = "1" }`, and the user runs `env` in a new tab
- **THEN** the output has `LANG=en_GB.UTF-8` and `FOO=1`, and no variable that exists only in Brindle's own environment

#### Scenario: A command gets the login shell's environment
- **WHEN** `~/.profile` on `A8` adds `~/.local/bin` to `PATH` and exports `EDITOR=vim`, `agy` is installed only in `~/.local/bin`, and the user opens an agent profile on `A8` whose command is `agy acp`
- **THEN** the agent starts, and its environment has `EDITOR=vim` and a `PATH` that includes `~/.local/bin`

#### Scenario: Interactive startup files count
- **WHEN** `~/.bashrc` on `A8` loads nvm below its "not interactive, return" guard, and a terminal profile on `A8` runs `node --version`
- **THEN** the version printed is nvm's Node

#### Scenario: An agent started again gets a fresh start's environment
- **WHEN** an agent on `A8` is started again in its session, after a terminal login or by Continue session
- **THEN** it runs with the same `HOME`, `USER`, `PATH` and login variables as the same profile's agent in a new tab, and it doesn't fail for want of `HOME`

#### Scenario: A login shell session builds on the SSH environment
- **WHEN** `~/.profile` on `A8` prepends `~/.local/bin` to `PATH`, and the user opens a terminal profile on `A8` with no command and runs `echo $PATH`
- **THEN** `~/.local/bin` appears in it once

#### Scenario: The profile's variables win
- **WHEN** `~/.profile` on `A8` exports `MODEL=large`, and an agent profile on `A8` sets `env = { MODEL = "small" }`
- **THEN** the agent runs with `MODEL=small`

#### Scenario: A container keeps its image's environment
- **WHEN** a container's image sets `PATH` to include `/usr/local/go/bin`, its `/etc/profile` resets `PATH`, and a container profile runs `go version`
- **THEN** `go` is found, and nothing from `/etc/profile` or `~/.profile` is in the program's environment

#### Scenario: A container with no HOME
- **WHEN** a container's `exec` sets no `HOME` for the profile's user, whose passwd entry has home `/home/dev` and shell `/bin/bash`
- **THEN** a program run there has `HOME=/home/dev`, `USER` and `LOGNAME` set to the user's name, and `SHELL=/bin/bash`
