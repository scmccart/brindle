# configuration Specification

## Purpose
Give users one TOML file controlling fonts, themes, profiles, cursor, clipboard behaviour and keybindings. The file is safe to edit while Brindle is running, and mistakes never prevent startup.

## Requirements

### Requirement: Config location and first run
The config SHALL be read from `$BRINDLE_CONFIG` when set. Otherwise it SHALL be read from `brindle/config.toml` in the platform's user config directory:
- `$XDG_CONFIG_HOME` on Linux;
- `%APPDATA%` on Windows.

If the file does not exist, a commented default config SHALL be written there on first launch. If that write fails, Brindle SHALL still start with the defaults, and the window's config line SHALL name the path and the cause.

#### Scenario: First launch
- **WHEN** Brindle starts and no config file exists
- **THEN** a commented default config is written and Brindle starts with those settings

#### Scenario: Config on Windows
- **WHEN** Brindle starts on Windows with `BRINDLE_CONFIG` unset
- **THEN** it reads, or on first launch writes, `%APPDATA%\brindle\config.toml`

#### Scenario: Default config can't be written
- **WHEN** `BRINDLE_CONFIG` names a file in a directory Brindle can't create, and Brindle starts
- **THEN** the window opens with the defaults, and its config line says the default config could not be written to that path, and why

### Requirement: Invalid config falls back to defaults
Unknown keys, wrong types and malformed TOML SHALL be reported. Brindle SHALL still start, using the defaults, and show a banner (the window's config line) describing the error until the config is fixed. Out-of-range font sizes and line heights SHALL be clamped. Where Brindle uses something other than what a valid file says (a clamped value, an unknown theme, a rejected keybinding, a removed key it ignores), the window's config line SHALL name each one and what was used instead, until the file is fixed.

#### Scenario: Typo in a key
- **WHEN** the config contains `fontsize = 3`
- **THEN** Brindle starts with defaults and shows a config error banner naming the problem

#### Scenario: Font size out of range
- **WHEN** the config sets `font.size = 200` and is saved while Brindle runs
- **THEN** the terminals use size 96, and the config line says `font.size` 200 is out of range and 96 is used

#### Scenario: Fixed
- **WHEN** the config line names a clamped `font.size`, and the user sets `font.size = 14` and saves
- **THEN** the config line goes away

#### Scenario: Removed tool detail keys
- **WHEN** the config sets `tool_details = "open"` and `tool_details_when_done = "open"` under `[agent]`
- **THEN** Brindle loads the rest of the config with no error banner, its config line names `agent.tool_details` and `agent.tool_details_when_done` as removed and ignored, saying a tool call's detail now opens in a sheet, and no tool call opens on its own

### Requirement: Live reload
Saving the config file SHALL reload it automatically, within about a second, and apply the result to open windows:
- theme changes;
- profile theme and font-size changes;
- keybindings;
- fonts, the terminal font (`[font]`) and the UI font (`[ui_font]`).

ctrl-shift-r SHALL force a reload, and ctrl-, SHALL open the config in `$VISUAL` or `$EDITOR` in a new tab. That tab SHALL run on this machine, where the config file is, whatever endpoint the default profile targets.

#### Scenario: Theme change while attached
- **WHEN** the user changes `theme` and saves while tabs are open
- **THEN** all of them redraw with the new theme without being restarted

#### Scenario: UI font change
- **WHEN** the user changes `ui_font.family` and saves
- **THEN** the chrome redraws in the new family without a restart, and the terminals are unchanged

#### Scenario: Default profile on a remote host
- **WHEN** the default profile targets SSH host `A8`, another profile is local, and the user presses ctrl-,
- **THEN** a new tab runs the editor on this machine with this machine's config file, and nothing is started on `A8`

### Requirement: Themes
Brindle SHALL ship the themes `brindle-dark`, `brindle-light`, `tokyo-night`, `gruvbox-dark` and `solarized-dark`. Users SHALL be able to define themes under `[themes.<name>]`; any color a custom theme leaves out SHALL be inherited from `brindle-dark`. Colors SHALL accept `#rrggbb` and `#rgb`. An unknown theme name SHALL fall back to `brindle-dark`, and the window's config line SHALL name the unknown theme and the profile that names it, if any. Window chrome colors SHALL be derived from the active theme.

#### Scenario: Partial custom theme
- **WHEN** a custom theme sets only `background = "#000000"`
- **THEN** the background is black and every other color matches `brindle-dark`

#### Scenario: Misspelled theme
- **WHEN** the config sets `theme = "tokyonight"`
- **THEN** the window uses `brindle-dark`, and its config line says theme `tokyonight` is unknown and `brindle-dark` is used

#### Scenario: Misspelled profile theme
- **WHEN** profile `Work` sets `theme = "gruvbox"`
- **THEN** `Work`'s tabs use `brindle-dark`, and the config line names theme `gruvbox` and profile `Work`

### Requirement: Behaviour settings
The config SHALL control:
- scrollback length;
- grid padding;
- cursor shape and blinking;
- `copy_on_select`;
- `right_click`: `"none"` (the default) or `"paste"` (a right-click clears any selection and pastes the clipboard, as defined by `terminal-emulation`);
- `osc52_paste` (whether programs may read the clipboard);
- `mark_failed_commands` (whether failed commands get a gutter mark; on by default).

A reload SHALL apply `copy_on_select` and `right_click` to open tabs as well as new ones.

Session restore is always on (see `session-restore`). A config that still sets `restore_session` SHALL load, with the key ignored and a warning logged that it no longer has an effect.

Brindle has no tmux support. A config that still sets `tmux_session_end` at the top level SHALL load, with the key ignored and a warning logged that tmux support was removed, whatever its value.

#### Scenario: Blinking disabled
- **WHEN** `cursor.blink = false`
- **THEN** the focused cursor never blinks

#### Scenario: Right-click paste enabled
- **WHEN** the config contains `right_click = "paste"`
- **THEN** a right-click in a terminal that isn't reporting the mouse clears any selection and pastes the clipboard

#### Scenario: Unknown right-click value
- **WHEN** the config contains `right_click = "menu"`
- **THEN** Brindle starts with defaults and shows a config error banner saying `menu` isn't one of `none` or `paste`

#### Scenario: Session restore enabled
- **WHEN** the config contains `restore_session = true`
- **THEN** Brindle loads the config without an error banner, logs that `restore_session` is ignored, and a launch restores as it always does

#### Scenario: Old restore setting
- **WHEN** the config contains `restore_session = false`
- **THEN** Brindle loads the config without an error banner, logs that `restore_session` is ignored, and a launch still restores

#### Scenario: Failed-command marks disabled
- **WHEN** `mark_failed_commands = false` and the config is reloaded
- **THEN** existing failed-command marks disappear from every terminal

#### Scenario: Unknown session-end value
- **WHEN** the config contains `tmux_session_end = "ask"` or `tmux_session_end = "shell"`
- **THEN** Brindle loads the config without an error banner and logs that `tmux_session_end` is ignored because tmux support was removed

#### Scenario: Other unknown keys still fail
- **WHEN** the config contains a top-level key that no version of Brindle defined, such as `tmux_sesion_end`
- **THEN** Brindle starts with defaults and shows a config error banner naming the key

### Requirement: Keybinding overrides
`[keybindings]` SHALL map key combinations to named actions. User bindings SHALL take precedence over the defaults, and binding a key to `"none"` SHALL disable the default binding so the key reaches the program. A binding to an unknown action name, or with keys that can't be parsed, SHALL be ignored, and the window's config line SHALL name it and why. The set of bindable actions SHALL be listable.

A user binding SHALL act where the action's own default binding acts. For an action whose default key works anywhere in the window (such as `new_tab`, `next_tab`, and `toggle_sidebar`), the user's key SHALL work anywhere in the window too: in a terminal, an agent zone, and a settings tab. A key bound to `"none"` SHALL be disabled everywhere its default binding acts. A key that types text on its own (one with no ctrl, alt, or platform modifier, function keys aside) SHALL act only while a terminal has focus, so that it can still be typed in a text field.

#### Scenario: Free a key for the program
- **WHEN** the user binds `"ctrl-shift-t" = "none"`
- **THEN** pressing ctrl-shift-t no longer opens a tab and the key is sent to the program

#### Scenario: Unknown action
- **WHEN** the config binds `"ctrl-shift-y" = "split_zone_rihgt"`
- **THEN** every other binding works, and the config line says `ctrl-shift-y` is bound to an unknown action `split_zone_rihgt`

#### Scenario: A window-wide action's key outside a terminal
- **WHEN** the config binds `"ctrl-alt-n" = "new_tab"`, and the user presses ctrl-alt-n in the settings tab, and then again with focus in an agent zone's prompt
- **THEN** each press opens a new tab

#### Scenario: A window-wide key turned off
- **WHEN** the config binds `"ctrl-shift-b" = "none"` and the user presses ctrl-shift-b in the settings tab
- **THEN** the section list stays as it was

#### Scenario: A key that types text
- **WHEN** the config binds `"b" = "toggle_sidebar"` and the user types `b` in the settings tab's font size field or an agent zone's prompt
- **THEN** the `b` is typed and no sidebar toggles

#### Scenario: A terminal action's key
- **WHEN** the config binds `"ctrl-alt-c" = "copy"` and the user presses ctrl-alt-c in the settings tab
- **THEN** the terminal's copy doesn't run

### Requirement: Writes from Brindle preserve the file
When Brindle writes the config file itself, for example from the settings dialog, it SHALL write to the same path it reads (`$BRINDLE_CONFIG` when set). It SHALL change only the keys and tables the write concerns, keeping comments, ordering, formatting and every other key as they were. It SHALL NOT write a file that is not valid TOML. A write SHALL replace the file in one step, so a failed or interrupted write never leaves a partial file.

#### Scenario: Comments survive
- **WHEN** the config has comments and a `[keybindings]` table, and the user applies `tokyo-night` from the settings dialog
- **THEN** only the `theme` value changes; the comments and `[keybindings]` are unchanged

#### Scenario: Malformed file left alone
- **WHEN** the config file has a TOML syntax error and Brindle is asked to write it
- **THEN** the write is refused with the parse error and the file is unchanged

#### Scenario: First write with no file
- **WHEN** the config file does not exist and the user applies a theme
- **THEN** the file is created with the default config contents and the new `theme` value

### Requirement: Search highlight colors
Themes SHALL accept `search_match_background`, `search_match_foreground`, `search_focused_match_background` and `search_focused_match_foreground`. When a theme leaves one out, it SHALL be derived from that theme's own colors: matches on a background halfway between its yellow and its background, in its foreground; the focused match in its background color on its yellow.

#### Scenario: Theme sets the colors
- **WHEN** a custom theme sets `search_focused_match_background = "#ff00ff"`
- **THEN** the current search match is drawn on magenta

#### Scenario: Derived colors
- **WHEN** a custom theme sets `ansi` with yellow `#c4a000` and no search colors
- **THEN** the current search match is drawn on `#c4a000`, in the theme's background color

### Requirement: UI font
The config SHALL accept a `[ui_font]` table whose `family` is a list of font families in order of preference. The window chrome (the tab strip, zone headers, find bar, overlays and dialogs) SHALL use the first installed family from `ui_font.family`. `ui_font` SHALL have no size. The terminal font SHALL remain `[font]`, unaffected by `[ui_font]`.

#### Scenario: Chosen UI font installed
- **WHEN** the config has `ui_font.family = ["Inter", "Segoe UI"]` and Inter is installed
- **THEN** the tab strip, menus and dialogs are drawn in Inter, and the terminals keep the `[font]` family

### Requirement: UI font fallback
When `ui_font.family` is empty or none of its families is installed, the chrome SHALL use the first family of the built-in list (Inter, Cantarell, Ubuntu Sans, Ubuntu, Noto Sans, DejaVu Sans, Liberation Sans, Segoe UI Variable Text, Segoe UI) that is installed and loads, else the first of IBM Plex Sans, Lilex, Helvetica, Adwaita Sans, and Arial that does, else a proportional family that does, else any. A family that can't draw text, such as an emoji or symbol font, SHALL NOT be chosen.

#### Scenario: Chosen UI font missing
- **WHEN** the config has `ui_font.family = ["Nonexistent"]`
- **THEN** the chrome uses the first installed family from the built-in list, and no error is shown

#### Scenario: None of the built-in list installed
- **WHEN** the installed families are Lato and DejaVu Sans Mono, and the config names no UI font
- **THEN** the chrome is drawn in Lato

#### Scenario: Script fonts beside a UI font
- **WHEN** the installed families are Abyssinica SIL, Adwaita Sans, and Noto Sans Arabic, and the config names no UI font
- **THEN** the chrome is drawn in Adwaita Sans

#### Scenario: Only a monospace family installed
- **WHEN** the only installed family is DejaVu Sans Mono
- **THEN** Brindle starts, and the chrome and the terminal are drawn in DejaVu Sans Mono

#### Scenario: A family that can't be used
- **WHEN** the config has `ui_font.family = ["Noto Color Emoji"]`, Noto Color Emoji and DejaVu Sans are installed, and GPUI can't load Noto Color Emoji
- **THEN** the chrome is drawn in DejaVu Sans, and no error is shown

#### Scenario: Unknown key in ui_font
- **WHEN** the config has `ui_font.size = 12`
- **THEN** Brindle starts with defaults and shows a config error banner naming the unknown key

### Requirement: Transient window notices
Besides config errors and findings, the window's config line SHALL show transient notices, such as a link Brindle didn't open. Each SHALL go away 10 seconds after it was shown, or when the user dismisses it with the config line's dismiss button or the `dismiss_notices` action, whichever comes first. Dismissing SHALL leave config errors and findings shown.

#### Scenario: Notice expires
- **WHEN** a link refusal is shown on the config line and the user does nothing
- **THEN** 10 seconds later the config line no longer shows it

#### Scenario: Dismiss keeps config errors
- **WHEN** the config names an unknown theme and a link refusal is shown, and the user runs `dismiss_notices`
- **THEN** the config line still names the unknown theme, and no longer shows the refusal

#### Scenario: Repeated and many notices
- **WHEN** the user ctrl-clicks the same refused link twice, then three other refused links
- **THEN** the first link's refusal shows once, and after the fourth different refusal only the three latest show

### Requirement: Where a local agent's attachments are kept
The config SHALL control, with `attachments_dir` in the `[agent]` table, the directory that keeps the text attached to the prompts of agents that run on this machine. Unset, it SHALL be `attachments` under Brindle's cache directory. A leading `~` SHALL mean the user's home directory.

#### Scenario: Default
- **WHEN** the config sets no `attachments_dir`
- **THEN** a local agent's attached text is kept under `~/.cache/brindle/attachments/`

#### Scenario: A directory for this machine
- **WHEN** the config sets `attachments_dir = "~/agent-files"` under `[agent]` and the user attaches a command's output to a local agent's prompt and sends it
- **THEN** the text is kept under `agent-files` in the user's home directory

### Requirement: How long attachments are kept
The config SHALL control, with `attachments_keep_days` in the `[agent]` table, how many days kept text stays after its agent session ends: 14 by default, with 0 removing it when the session ends. A value outside 0 to 3650 SHALL be clamped, and the window's config line SHALL say so, as for an out-of-range font size. It SHALL apply to agents on every host.

#### Scenario: Default
- **WHEN** the config sets no `attachments_keep_days`
- **THEN** a session's attached text stays 14 days after it ends

#### Scenario: A keep time
- **WHEN** the config sets `attachments_keep_days = 2` under `[agent]`
- **THEN** sessions started from then on keep their attached text for 2 days after they end

#### Scenario: Out of range
- **WHEN** the config sets `attachments_keep_days = 100000`
- **THEN** 3650 is used, and the config line says `agent.attachments_keep_days` 100000 is out of range and 3650 is used

### Requirement: Attachment settings apply to sessions started afterwards
A reload SHALL apply the attachment settings to agent sessions started after it. A session that is already running SHALL keep the directory and the keep time it was started with.

#### Scenario: Changed while a session runs
- **WHEN** an agent session is running, and the user sets `attachments_dir` to another directory and saves
- **THEN** that session's attached text is still kept where it was, and a new agent session keeps its text in the new directory

### Requirement: Agent plan setting
The config SHALL control, with `plan_details` in the `[agent]` table, whether an agent zone's plan starts as one line (`"closed"`, the default) or with its items showing (`"open"`). Another value SHALL be reported as an invalid config is. A reload SHALL apply it to open agent zones as well as new ones, leaving a zone whose plan the user opened or closed by hand as it is.

#### Scenario: Default
- **WHEN** the config sets no `plan_details` and an agent reports a plan
- **THEN** the plan shows as one line

#### Scenario: Open by default
- **WHEN** the config sets `plan_details = "open"` under `[agent]` and an agent reports a plan
- **THEN** the plan's items show

#### Scenario: Reload
- **WHEN** an agent zone shows a closed plan the user hasn't touched, and the user sets `plan_details = "open"` and saves
- **THEN** the plan opens without a restart

#### Scenario: A value that isn't one of the two
- **WHEN** the config sets `plan_details = "auto"` under `[agent]`
- **THEN** Brindle starts with the defaults and its config line names `agent.plan_details` and the values it takes

### Requirement: Agent transcript setting
The `[agent]` table SHALL accept `transcript`, one of `quiet`, `normal` or `verbose`, defaulting to `normal`. Any other value SHALL be a config error, reported as every other config error is.

#### Scenario: Default
- **WHEN** the config has no `transcript` key
- **THEN** agent zones draw notices as `normal` says

#### Scenario: Unknown value
- **WHEN** the config has `[agent] transcript = "loud"`
- **THEN** Brindle reports the config error naming `transcript` and its allowed values

### Requirement: Agent prompt suggestion setting
The `[agent]` table SHALL accept `prompt_suggestions`, a boolean, defaulting to `true`. At `false`, agent sessions started or continued after the setting takes effect SHALL ask their agent for no predicted prompts, and every agent zone SHALL show none, open zones included. Any other type SHALL be a config error, reported as every other config error is.

#### Scenario: Default
- **WHEN** the config has no `prompt_suggestions` key
- **THEN** Claude zones show the predicted prompt's button after a turn

#### Scenario: Codex's own switch follows a written value
- **WHEN** the config writes `[agent] prompt_suggestions = false` (or `true`), and Brindle starts a Codex agent whose profile's `env` doesn't set `CODEX_ACP_PROMPT_SUGGESTIONS`
- **THEN** the agent's environment holds `CODEX_ACP_PROMPT_SUGGESTIONS=false` (or `true`)

#### Scenario: Codex's own switch untouched when the key is absent
- **WHEN** the config has no `prompt_suggestions` key, and Brindle starts an agent
- **THEN** Brindle adds no `CODEX_ACP_PROMPT_SUGGESTIONS` to the agent's environment

#### Scenario: Turned off with a zone open
- **WHEN** the user sets `[agent] prompt_suggestions = false` while a Claude zone shows a predicted prompt, and the config reloads
- **THEN** the zone no longer shows its button, and the next Claude session Brindle starts asks for no predictions

### Requirement: Background indicator setting
The config SHALL control, with `tray` in the `[server]` table, whether Brindle shows the indicator of background sessions described by `background-indicator` (`true`, the default) or not (`false`). Another value SHALL be reported as an invalid config is. A reload SHALL apply it: turning it off withdraws a shown indicator and ends its process, and turning it on starts one when local sessions run.

#### Scenario: Default
- **WHEN** the config sets no `[server]` table, and Brindle quits leaving a local session
- **THEN** the indicator shows the session

#### Scenario: Turned off
- **WHEN** the config sets `tray = false` under `[server]`, and Brindle quits leaving a local session
- **THEN** no indicator shows, and no indicator process runs

#### Scenario: Turned off while shown
- **WHEN** the indicator shows, and the user saves `tray = false` under `[server]`
- **THEN** within a few seconds the indicator is gone and its process has exited

#### Scenario: Turned on again
- **WHEN** Brindle runs with local tabs and `tray = false`, and the user saves `tray = true`
- **THEN** an indicator process runs, showing nothing while every session is attached

#### Scenario: A value that isn't a boolean
- **WHEN** the config sets `tray = "auto"` under `[server]`
- **THEN** Brindle starts with the defaults and its config line names `server.tray`

### Requirement: An inline remote table is named on the config line
A profile whose `remote` is an inline `{ … }` table SHALL NOT make the config invalid, and its keys SHALL NOT be read: the rest of the file SHALL load, and the window's config line SHALL name the profile, say its inline remote table is no longer read, and say to move it under `[remotes.<name>]` and name it with `remote = "<name>"`, until the file no longer has it. Brindle SHALL NOT rewrite the file on its own.

#### Scenario: An inline table
- **WHEN** profile `Work` sets `remote = { type = "ssh", host = "A8" }`
- **THEN** the other profiles and settings load, the config line says profile `Work`'s inline remote table is no longer read and to move it under `[remotes.<name>]`, and the file is unchanged

#### Scenario: Edited by hand
- **WHEN** the config line names `Work`'s inline remote table, and the user moves its keys to `[remotes.A8]`, sets `remote = "A8"` on `Work`, and saves the file
- **THEN** the config line no longer names `Work`

### Requirement: An unknown remote is named on the config line
A profile whose `remote` names no `[remotes.<name>]` table SHALL NOT make the config invalid: the rest of the file SHALL load, and the window's config line SHALL name the remote and the profile until the file is fixed.

#### Scenario: Misspelled remote
- **WHEN** profile `Lab` sets `remote = "lba"` and the config defines only `[remotes.lab]`
- **THEN** the other profiles and settings load, and the config line says remote `lba` of profile `Lab` isn't defined

### Requirement: Secret mappings take precedence by scope
A program's environment SHALL be built from the global secrets, then its remote's `secrets`, then its profile's `env` and `secrets`, a later scope's variable replacing an earlier one's. A variable named in both `env` and `secrets` of one scope SHALL be a config error naming the scope and the variable.

#### Scenario: Profile wins
- **WHEN** `global_secrets` lists `OPENAI_API_KEY`, and the profile `home` maps `OPENAI_API_KEY` to `openai-personal`
- **THEN** a tab of `home` gets `openai-personal`'s value

#### Scenario: Plain value in a later scope wins
- **WHEN** `global_secrets` lists `MODEL_KEY`, and the profile `test` sets `env = { MODEL_KEY = "fake" }`
- **THEN** a tab of `test` has `MODEL_KEY=fake`, and no secret is looked up for it

#### Scenario: Both in one scope
- **WHEN** the profile `codex` sets `env = { OPENAI_API_KEY = "x" }` and `secrets = { OPENAI_API_KEY = "openai" }`
- **THEN** the config line reports an error naming `OPENAI_API_KEY` in the profile `codex`

### Requirement: Global secrets
The config SHALL accept a top-level `global_secrets`, a list of secret names (see `secrets`), each given to every program Brindle starts as the variable of the same name. An entry that isn't a string, isn't a valid secret name, or isn't a valid variable name SHALL be a config error naming the entry. A name listed twice SHALL count once. The config SHALL hold no secret values.

#### Scenario: Global secret
- **WHEN** the config writes `global_secrets = ["GITHUB_TOKEN"]`, the store holds `GITHUB_TOKEN`, and the user opens any tab
- **THEN** the tab's program has `GITHUB_TOKEN` set to that secret's value

#### Scenario: Name that isn't a variable
- **WHEN** the config writes `global_secrets = ["openai-work"]`
- **THEN** the config line reports an error naming `openai-work` in `global_secrets`, saying a global secret's name must be a variable name

### Requirement: The old global mappings table is refused
A top-level `[secrets]` table SHALL be reported on the config line, saying global secrets are now listed in `global_secrets` under their own names. The rest of the config SHALL still load, and no mapping in the table SHALL apply.

#### Scenario: Old table
- **WHEN** the config writes `[secrets]` with `GITHUB_TOKEN = "github"`
- **THEN** the config line reports an error naming `[secrets]` and `global_secrets`, the profiles and settings load, and no program gets `GITHUB_TOKEN` from it

### Requirement: Start with no usable font
When no installed family can be loaded as a text font, Brindle SHALL print one line on standard error that says so and names the packages that provide one (fonts-dejavu-core, dejavu-sans-fonts, ttf-dejavu), and SHALL exit with status 1 before it opens a window or starts a terminal server. It SHALL NOT panic.

#### Scenario: No fonts at all
- **WHEN** Brindle starts on a machine with no fonts installed
- **THEN** standard error has the one line, the exit status is 1, and no window opened, no terminal server started, and no panic was printed

#### Scenario: Only a font that can't draw text
- **WHEN** the only installed family is Noto Color Emoji
- **THEN** Brindle ends as with no fonts at all

### Requirement: Permission rules for every agent
The config SHALL accept `[[agent.rules]]`, a list of permission rules for every agent profile, local and remote. A rule SHALL have a `decision` of `allow`, `ask`, or `deny` and a filter `when`, and MAY have a `name`. A filter SHALL be written in jq's syntax and use only the parts Brindle documents for rules. A list SHALL hold at most 256 rules, 4 KiB for each filter, and 64 KiB in all.

#### Scenario: A rule
- **WHEN** the config has `[[agent.rules]]` with `decision = "allow"` and `when = 'runs("cargo test")'`
- **THEN** no config error shows, and each agent session Brindle starts has the rule

#### Scenario: Part of jq that rules don't have
- **WHEN** a rule's `when` is `[range(1e12)]`
- **THEN** the config line names the list, the rule, its line, and `range` as something a rule can't use

### Requirement: A permission rule that can't be used
A rule with an unknown decision, an unknown key, or a filter that can't be read, and a list past its bounds, SHALL be named on the config line, with the list, the rule's number or name, and its line. The rest of the config SHALL load. Until the config is fixed, no rule of any list SHALL allow a request in a session that has that list. Its `deny` and `ask` rules that can be read SHALL apply.

#### Scenario: One bad rule
- **WHEN** the second of three rules in `[[agent.rules]]` has a filter with a missing bracket
- **THEN** the config line names rule 2 of `agent.rules`, the theme, fonts, and profiles of the file are used, and every permission request that no `deny` rule denies is shown to the user

#### Scenario: The config can't be read at all
- **WHEN** the user saves a config with a syntax error while an agent session with rules is attached
- **THEN** the session's rules count as broken, and its next request is shown to the user

### Requirement: Permission rules reload
Saving the config SHALL give the agent sessions the new rules when they differ, the ones attached and the detached ones on every server Brindle is connected to, for later requests only. The window SHALL say that the rules changed on its notice line.

#### Scenario: A rule removed
- **WHEN** the user removes an `allow` rule from the config and saves
- **THEN** the next request it would have allowed is shown to the user, without a restart

#### Scenario: Something else changed
- **WHEN** the user changes only the theme and saves
- **THEN** no session is given rules, and no notice speaks of them

### Requirement: Detached sessions follow the config
Once Brindle is connected to a server that takes permission rules, every agent session there that no client has SHALL end with the rules the config gives its profile now, whatever happened to a connection, a server, or Brindle since they last changed. When the config has no such profile, or doesn't have that remote, no rule SHALL allow a request of the session.

#### Scenario: A rule removed while the connection is lost
- **WHEN** the user removes an `allow` rule while Brindle has lost its connection to a remote with a detached session of the profile, and the connection comes back
- **THEN** the next request that the rule would have allowed waits for a person

#### Scenario: Changed while Brindle was closed
- **WHEN** a profile with an `allow` rule is taken out of the config while Brindle is closed, and Brindle then starts and connects to a server with a detached session of that profile
- **THEN** no rule allows a request of that session any more

#### Scenario: A remote taken out of the config
- **WHEN** the user takes a remote out of the config while a tab is still open on it, and changes a rule later
- **THEN** no rule allows a request of a detached session on that remote

### Requirement: Warnings about a permission rule
When a config is read with an `allow` rule that reads only a part of a command, that goes by a word anywhere in one, that goes by `runs` being false, that names a command and no directory, that reads words the agent chooses, or that allows everything, the window's notice line SHALL say so once, naming the rule. The rule SHALL apply.

#### Scenario: The start of a command
- **WHEN** the config is saved with the rule allow `.command | startswith("git ")`
- **THEN** the notice line names the rule and suggests `runs`

#### Scenario: Any command but one
- **WHEN** the config is saved with the rule allow `runs("rm") | not`
- **THEN** the notice line names the rule, and says that another name of the program passes it

### Requirement: Warnings about a rule that denies or asks
When a config is read with a `deny` or `ask` rule that fails on some requests, or whose `inside` misses or matches requests it seems not to, the window's notice line SHALL say so once, naming the rule. The rule SHALL apply. What a warning advises in its place SHALL do what the warning says of it.

#### Scenario: A deny that fails on an edit
- **WHEN** the config is saved with the rule deny `.command | ascii_downcase | contains("rm")`
- **THEN** the notice line names the rule, and says that it fails on a request with no command

#### Scenario: A deny that misses one file of two
- **WHEN** the config is saved with the rule deny `inside("/w/secret")`
- **THEN** the notice line names the rule, and says that it misses a request with only some of its paths inside

#### Scenario: What is advised instead
- **WHEN** the config is saved with the rule deny `.paths[] | ascii_downcase | contains("secret")`
- **THEN** no warning is shown, and an edit of `secret/x`, `/w//secret/x`, or `/w/a` and `/w/secret/x` together receives the `reject_once` option

### Requirement: The warning about a deny rule with runs
When a config is read with a `deny` rule that goes by `runs`, the window's notice line SHALL say that another way to start the program is asked about and not denied, and name `mentions`. It SHALL NOT say so of a joined command, whose parts the rule is tried on.

#### Scenario: What the warning says
- **WHEN** the config is saved with the rule deny `runs("rm")`
- **THEN** the notice line names the rule and `mentions`, and gives `env rm` as an example

#### Scenario: What it says holds
- **WHEN** an agent asks to run `cd x && rm y`, and then `env rm y`, with that rule
- **THEN** the first is denied, and the second waits for a person

### Requirement: The warning about what a joined command's parts don't show
When a config is read with an `allow` rule that goes by what a command's text must not hold or be, or by its length, and by no `runs` that must hold with it, the window's notice line SHALL say that a joined command is tried part by part and may pass such a test, and name `runs`. It SHALL NOT say so of `mentions` alone, since a word of the whole is a word of a part.

#### Scenario: A text that must not be there
- **WHEN** the config is saved with the rule allow `.kind == "execute" and (.command | contains("| sh") | not)`
- **THEN** the notice line names the rule, says that `a | sh` passes such a test, and names `runs`

#### Scenario: Beside runs
- **WHEN** the config is saved with the rule allow `runs("cargo test") and (.command | contains("--") | not)`
- **THEN** there is no such warning
