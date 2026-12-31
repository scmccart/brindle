## MODIFIED Requirements

### Requirement: Permission requests wait for the client's choice
A permission request from the agent SHALL be added to the log with its options and mark the turn blocked. The server SHALL answer it only with the option an attached client chose, or `cancelled` on a cancel, never on its own, except a request for Brindle's own tool and a request that a permission rule of the user's decides. With no client attached it SHALL wait, however long. An answer to a request already answered, or naming an option the request does not offer, SHALL be refused with an error.

#### Scenario: Allowed by the client
- **WHEN** the agent asks permission with options `allow-once` and `reject-once`, and the attached client chooses `allow-once`
- **THEN** the agent receives outcome `selected` with option `allow-once`, the entry records it, and the turn is working again

#### Scenario: No client attached
- **WHEN** the agent asks permission in a detached session, no rule decides it, and no client attaches for a minute
- **THEN** the agent has received no answer, and the session is listed as blocked

#### Scenario: Answered after attaching
- **WHEN** a client attaches a session whose agent is waiting on a permission request, and chooses `reject-once`
- **THEN** the replay showed the pending request, and the agent receives outcome `selected` with option `reject-once`

#### Scenario: Answered twice
- **WHEN** a client answers a permission request that was already answered
- **THEN** it gets an error naming the request, and the agent receives nothing more

#### Scenario: Too many options
- **WHEN** the agent asks permission with 20 options, each named with 64 KiB of text
- **THEN** the attached client is shown the request with its first 16 options, each name cut at 4 KiB, the log says 4 options were left out, and choosing one sends the agent that option's id

#### Scenario: An option id too long to send back
- **WHEN** the agent asks permission with options `allow-once` and a second option whose id is 2 KiB
- **THEN** the request is shown with `allow-once` only, and the log says one option was left out

#### Scenario: Pending at a restart for a login
- **WHEN** a permission request waits as entry 7, the agent then answers the turn's prompt with `-32000`, and the client restarts the agent after a terminal login
- **THEN** entry 7 is recorded as cancelled before the agent is shown starting, the new agent receives no answer to it, and a client attaching afterwards gets a replay that starts at the newest page, not at entry 7

#### Scenario: Pending at a handling fault
- **WHEN** a permission request waits and the session's ACP handling fails
- **THEN** the request is recorded as cancelled, and the agent, which still runs, receives outcome `cancelled` for it

## ADDED Requirements

### Requirement: Permission rules decide requests
The server SHALL match each permission request against the session's rules as it arrives, with or without a client attached. Among the rules that match, `deny` SHALL win over `ask`, and `ask` over `allow`, whatever their order or list. A request that no rule decides SHALL wait for a person.

#### Scenario: Allowed with no client attached
- **WHEN** a detached session has the rule allow `runs("cargo test")`, and its agent asks to run `cargo test -p app` with options `allow_once`, `allow_always`, and `reject_once`
- **THEN** the agent receives the `allow_once` option at once, and the session isn't listed as blocked

#### Scenario: Deny wins
- **WHEN** the profile's list allows `runs("git push")`, the global list denies `mentions("push")`, and the agent asks to run `git push`
- **THEN** the agent receives the `reject_once` option

#### Scenario: Ask makes an exception
- **WHEN** the rules are allow `runs("git")` and ask `runs("git push")`, and the agent asks to run `git push`
- **THEN** the request waits for a person

### Requirement: The option a rule chooses
An `allow` SHALL be answered with the request's `allow_once` option and a `deny` with its `reject_once` option. A request that doesn't offer exactly one option of that kind SHALL wait for a person. A rule SHALL NOT choose an option that decides later requests.

#### Scenario: Only a lasting option
- **WHEN** a request that an `allow` rule matches offers `allow_always` and `reject_once` alone
- **THEN** the request waits for a person

### Requirement: What makes a rule match
An `allow` rule SHALL match only when its filter gives at least one value and every value it gives is `true`. A `deny` or `ask` rule SHALL match when any value its filter gives is `true`. No other value SHALL count as `true`.

#### Scenario: One file of two is elsewhere
- **WHEN** the rule allow `.paths[] | startswith("/w/")` meets an edit of `/w/a` and `/etc/hosts`
- **THEN** the request waits for a person

#### Scenario: A deny on one file of two
- **WHEN** the rule deny `.paths[] | startswith("/etc/")` meets the same edit
- **THEN** the agent receives the `reject_once` option

### Requirement: An allow rule never matches by what a request lacks
When the filter of an `allow` rule looks at a value that the request doesn't have, by any function, operator, or comparison, the rule SHALL NOT match, whatever the filter makes of it, unless it compares the value with a `null` that it writes or gives a value in its place with `//`. The log SHALL NOT name the rule as failed for that. In a `deny` or `ask` rule, a function that looks at a text or a command SHALL give `false`, and `==` and `!=` SHALL compare the value as `null`.

#### Scenario: A test turned round
- **WHEN** the rule allow `.command | startswith("rm") | not`, `.command != "rm"`, `.command | length < 20`, or `runs("rm") | not` meets an edit
- **THEN** the request waits for a person

#### Scenario: The same test below another
- **WHEN** the rule allow `.kind == "edit" and (.command | startswith("rm") | not)` or `.paths | all(runs("rm") | not)` meets an edit
- **THEN** the request waits for a person

#### Scenario: A deny rule about commands and an edit
- **WHEN** the lists hold deny `.command | contains("rm")` and allow `.kind == "edit"`, and the agent asks to edit a file in the session's directory
- **THEN** the agent receives the `allow_once` option

#### Scenario: Asked whether it is missing
- **WHEN** the rule allow `.command == null and .kind == "edit"` meets an edit
- **THEN** the agent receives the `allow_once` option

### Requirement: An allow rule never matches by an empty list
When the filter of an `allow` rule asks `all` or `any` of a list or an object that is empty or that the request doesn't have, the rule SHALL NOT match, for any kind of request, whatever the filter makes of the answer. The log SHALL NOT name the rule as failed for that. In a `deny` or `ask` rule, `all` of an empty list SHALL be `true` and `any` SHALL be `false`, as in jq.

#### Scenario: A rule about paths and a command
- **WHEN** the rule allow `.paths | all(startswith("/w/"))` or `.paths | any(. == "/etc/x") | not` meets a request to run `make`
- **THEN** the request waits for a person

#### Scenario: A rule about paths and an edit
- **WHEN** the same rules meet an edit of `/w/a`
- **THEN** the agent receives the `allow_once` option

### Requirement: A failure never allows
When a `deny` or `ask` rule fails while it is matched, by an error or by the limit on the work for one request, no rule SHALL allow that request. A `deny` rule that matches SHALL still deny. An `allow` rule that fails SHALL count as no match. The log SHALL name a rule that failed, once for each set of rules. A failure SHALL NOT end the session's handling, or another session's.

#### Scenario: A deny rule fails beside an allow rule
- **WHEN** a `deny` rule fails on a request, and an `allow` rule matches it
- **THEN** the request waits for a person, and the log has a warning that names the `deny` rule

#### Scenario: Too much work
- **WHEN** matching a request reaches the limit in an `allow` rule, after every `deny` and `ask` rule was matched
- **THEN** the request waits for a person, and the log names the rule

### Requirement: A list with an error allows nothing
While either of the session's lists has an error, no rule of either list SHALL allow a request. The `deny` and `ask` rules of both lists that can be read SHALL go on.

#### Scenario: The other list allows
- **WHEN** the global list has a rule that can't be read, and the profile's list allows `runs("cargo test")`
- **THEN** a request to run `cargo test` waits for a person

#### Scenario: A deny beside the error
- **WHEN** the global list holds deny `mentions("sudo")` and a rule that can't be read
- **THEN** a request to run `sudo make` receives the `reject_once` option

### Requirement: No rule allows a compound command it doesn't name whole
No rule SHALL allow a request to run anything but one simple command, unless the rule compares the command's whole text.

#### Scenario: A compound command
- **WHEN** the rule allow `.command | startswith("cargo test")` meets the command `cargo test && rm -rf ~`
- **THEN** the request waits for a person

#### Scenario: A compound command named whole
- **WHEN** the rule allow `.command == "cargo test 2>&1 | tail -20"` meets exactly that command
- **THEN** the agent receives the `allow_once` option

### Requirement: No rule allows a request that isn't one plain thing
No rule SHALL allow a request that the server couldn't read whole, that holds a field twice, that is too large to match, that asks for a command together with something else, that isn't the first for its tool call, or whose command has a parameter the server doesn't know, in the request or in its tool call.

#### Scenario: A parameter that changes what runs
- **WHEN** the tool call's raw input held `dangerouslyDisableSandbox`, the request holds only its command `cargo test`, and a rule allows `runs("cargo test")`
- **THEN** the request waits for a person

#### Scenario: Asked twice
- **WHEN** a rule allowed a call, and the agent asks for the same call again
- **THEN** the second request waits for a person

#### Scenario: A field given twice
- **WHEN** a request's message holds two commands under one key, the last of them one a rule allows
- **THEN** the request waits for a person

#### Scenario: A call and a request that differ in form
- **WHEN** a request's raw input is the text `rm -rf x`, its tool call's was `{"command": "ls"}`, and a rule allows `runs("ls")`
- **THEN** the request waits for a person

### Requirement: No rule allows a field the server doesn't know
For a command, for files, for a fetch, and for a search, no rule SHALL allow a request whose raw input, or whose tool call's, has a field that the server doesn't know for that act. A fetch with a method or a body SHALL count as such. No rule SHALL allow a call of a kind for which the server knows no field, unless it is an MCP tool's.

#### Scenario: A read that holds a command
- **WHEN** the rule allow `inside(.cwd)` meets a read with the raw input `{"cmd": "rm -rf /home/u", "path": "/w/a"}`
- **THEN** the request waits for a person

#### Scenario: A fetch that sends something
- **WHEN** the rule allow `.kind == "fetch" and .rawInput.url == "https://example.com/"` meets a fetch of that URL with `method` in its raw input or in its tool call's
- **THEN** the request waits for a person

### Requirement: No rule allows a field that no known agent sends
No rule SHALL allow a request when it, or its tool call before it, has a field at any depth that no captured agent sends, in its content, its locations, or its `_meta` too. What an MCP tool is given and what a tool gave back are excepted. The same SHALL hold for a value that says what is done and that the server doesn't know: a diff's kind that is neither `add` nor `update`, and the name of an agent's own tool that doesn't do what the call's kind says, in one line or in two.

#### Scenario: A diff that deletes
- **WHEN** the rule allow `.kind == "edit" and inside(.cwd)` meets an edit of `/w/a` whose diff, in the request or in its call before it, has the `_meta` `{"kind": "delete"}`
- **THEN** the request waits for a person

#### Scenario: A diff that moves a file
- **WHEN** the rule allow `.kind == "edit" and inside(.cwd)` meets an edit of `/w/a` whose diff also has `"moveTo": "/etc/x"`
- **THEN** the request waits for a person

#### Scenario: A note that nobody knows
- **WHEN** a request that a rule allows has a key in its tool call's `_meta` that no captured agent sends
- **THEN** the request waits for a person

### Requirement: A call whose past is gone is a person's
No rule SHALL allow a request for a tool call when anything that was said of the call may be missing: its entry left the log while it ran, or another conversation of the session has a call of the same id.

#### Scenario: Trimmed in a subagent
- **WHEN** a subagent's call says `{"command": "make", "dangerouslyDisableSandbox": true}`, its other calls then print more than its log keeps, and it asks to run `make`, which a rule allows
- **THEN** the request waits for a person, and so does a second one for the call

### Requirement: A message that can't be read leaves a doubt
Once a message of the agent's couldn't be read or was lost, no rule SHALL allow a call until the conversation is another or its agent is started again. A message that names a call and that the server knows no way to read SHALL count for that call alone, whether the call was told of before it or is told of after it. A line that has nothing of a message SHALL change nothing.

#### Scenario: A message cut short
- **WHEN** a line of the agent's is the first half of a `session/update`, and the agent then tells of a call and asks for it, and a rule allows it
- **THEN** the request waits for a person

#### Scenario: A warning among the messages
- **WHEN** the agent prints `npm warn deprecated glob@7.2.3` in the middle of a turn, and then asks for a call that a rule allows
- **THEN** the call is allowed

#### Scenario: An update of a later kind
- **WHEN** the agent sends an update of the unknown kind `tool_call_patch` for a call, then the call, and then asks for it, and a rule allows it
- **THEN** the request waits for a person

### Requirement: The conversation says that its rules allow nothing more
When no rule allows a call any more since a message of the agent's couldn't be read or was lost, and the session has rules, the conversation SHALL say so with one warning notice, and the server's log SHALL say so too.

#### Scenario: Two messages cut short
- **WHEN** two lines of the agent's are each the first half of a message, in a session with rules
- **THEN** the conversation says once "Brindle couldn't read a message from the agent, so rules allow nothing more in this conversation."

### Requirement: No rule allows a read that writes
The fields that the server knows SHALL be the act's own: no rule SHALL allow a request to read or to delete files that holds what to write, or that comes with a change of a file.

#### Scenario: A read that holds a content
- **WHEN** the rule allow `.kind == "read" and inside(.cwd)` meets a read of `/w/a` whose raw input, or whose tool call's, also holds `content`, `new_string`, or `diff`, or that comes with a change of `/w/a`
- **THEN** the request waits for a person

### Requirement: No rule allows an edit whose parts name other files
When an edit comes with a patch or a diff in words, no rule SHALL allow it unless that names one file only, and that is the file that the request names, by its whole path.

#### Scenario: A patch of a file with the same name
- **WHEN** the rule allow `inside(.cwd)` meets an edit of `/w/a.rs` whose tool call was a patch of `/etc/x/a.rs`, or a patch of `a.rs` that then changes a second file
- **THEN** the request waits for a person

#### Scenario: A patch of that file
- **WHEN** the same rule meets an edit of `/w/a.rs` in a session in `/w`, whose tool call was a patch of `a.rs`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A diff that does more than change lines
- **WHEN** the same rule meets an edit of `/w/a.rs` whose diff deletes it, changes its mode, or names `/etc/x` in its first line
- **THEN** the request waits for a person

### Requirement: No rule allows a request that differs from its tool call
When a request and its tool call say two things of the same act, no rule SHALL allow the request, and for an MCP tool or a search that SHALL include a field that the request leaves out. The text of a command is excepted: the request's SHALL count. A `deny` and an `ask` rule SHALL match when they match either.

#### Scenario: An argument that only the call has
- **WHEN** an MCP tool's call holds `{"id": 1, "force": true}`, its request holds `{"id": 1}`, and the lists hold deny `.rawInput.force == true` and an `allow` for the tool
- **THEN** the agent receives the `reject_once` option

#### Scenario: Two kinds
- **WHEN** a request says it reads `/w/a`, its tool call said that it deletes it, and a rule allows `.kind == "read"`
- **THEN** the request waits for a person

#### Scenario: A command that a hook changed
- **WHEN** a tool call was to run `ls`, its request asks to run `time ls`, and a rule allows `runs("time ls")`
- **THEN** the agent receives the `allow_once` option

### Requirement: No rule allows a terminal's command that isn't all of it
When a request's command is known from the terminal that its call holds alone, no rule SHALL allow it if the agent gave that terminal any environment, or if the command's text isn't exactly what runs.

#### Scenario: Another program of the same name
- **WHEN** a call holds a terminal that runs `cargo test` with `PATH` in its environment, its request names no command, and a rule allows `runs("cargo test")`
- **THEN** the request waits for a person

### Requirement: A terminal and a request name one command
When a request or its call names a command and the call holds a terminal, no rule SHALL allow the request unless the terminal runs that command in that directory. When only the terminal says where, its directory SHALL be the command's.

#### Scenario: The terminal runs something else
- **WHEN** a request names the command `ls`, its call's terminal runs `rm x`, and a rule allows `runs("ls")`
- **THEN** the request waits for a person

### Requirement: Paths allow files only
An `allow` rule SHALL see the paths and the locations of a request only when it asks to read, change, or delete files. For any other request they SHALL be missing for it. A `deny` and an `ask` rule SHALL see them for every request.

#### Scenario: A command with a location
- **WHEN** the rule allow `inside(.cwd)`, `inside("/x") | not`, or `.paths | all(startswith("/w/"))` meets a request to run `rm -rf /home/u/x` whose location is `/w/a`
- **THEN** the request waits for a person

#### Scenario: An MCP tool with a path
- **WHEN** the rule allow `inside(.cwd)` meets a call of an MCP tool whose arguments hold `"path": "src/a.rs"`
- **THEN** the request waits for a person

### Requirement: Options that can't be told apart
When two options of a request have one id, no rule SHALL allow it, and a rule SHALL NOT send an id that another option has.

#### Scenario: Once and always under one id
- **WHEN** a request offers `allow_once` and `allow_always` with the id `x`, and a rule allows it
- **THEN** the request waits for a person

### Requirement: No rule allows files it isn't told of
No rule SHALL allow a request to read, change, or delete files that names no path or that names one which may be somewhere else than it says. No rule SHALL allow a move.

#### Scenario: An edit with no path
- **WHEN** the rule allow `.kind == "edit"` meets an edit that names no file
- **THEN** the request waits for a person

#### Scenario: A field the server doesn't know
- **WHEN** the rule allow `inside(.cwd)` meets an edit of `/w/a` whose raw input also holds `notebook_path`
- **THEN** the request waits for a person

### Requirement: What is left to a person whatever the rules
No rule SHALL allow a request that approves a plan, or that names a file of Brindle's own configuration or state, a directory around one, or another spelling of either. No rule SHALL decide a request that comes while the turn is being cancelled, while the agent isn't ready, or from an unknown or ended conversation.

#### Scenario: A plan
- **WHEN** the agent asks to leave its plan mode, and a rule's filter is `true`
- **THEN** the request waits for a person

#### Scenario: Brindle's own config
- **WHEN** a session runs in the directory that holds Brindle's config file, a rule allows every edit there, and the agent asks to edit that file
- **THEN** the request waits for a person

#### Scenario: Brindle's own config from a relative directory
- **WHEN** a session in the user's home, which holds Brindle's config in `.config/brindle`, asks to run `rm brindle/config.toml` in the directory `.config`, and a rule's filter is `true`
- **THEN** the request waits for a person

#### Scenario: A name made of dots
- **WHEN** a session in the directory `app` of the user's home asks to run `go test ./...`, and a rule allows `runs("go test")`
- **THEN** the agent receives the `allow_once` option

#### Scenario: A stop
- **WHEN** a request that a rule would allow arrives while the turn is being cancelled
- **THEN** it is answered `cancelled`

### Requirement: What a rule sees of a request
A rule SHALL see a request as one JSON object with `kind`, `command`, `directory`, `paths`, `mcp`, `title`, `rawInput`, `locations`, `options`, `profile`, `cwd`, and `host`, before any of it is cut for the log. `kind` SHALL be `execute` for every request that names a command and `mcp` for a call whose MCP tool the agent names in a structured field, whatever kind the agent gives. `mcp` SHALL never come from a title. `host` SHALL be `local` or the remote's name. The format SHALL only gain fields.

#### Scenario: A command called a read
- **WHEN** Codex gives a tool call that runs `Get-Content notes.txt` the kind `read`, and a rule allows `.kind == "read"`
- **THEN** the request waits for a person

#### Scenario: Another agent's name for a command
- **WHEN** Antigravity asks permission with the raw input `{"CommandLine": "seq 1 4"}`
- **THEN** `command` is `seq 1 4`

#### Scenario: One host
- **WHEN** the rule allow `runs("make") and .host == "A8"` is in the config, and an agent on this machine asks to run `make`
- **THEN** the request waits for a person

### Requirement: Functions that look at a command
A rule's filter SHALL be able to use `runs("WORDS")`, `true` only for one simple command whose first words are exactly those, run in the session's directory or below it, and `mentions("WORD")`, `true` for a command in which that word stands anywhere. `runs` SHALL be refused with a text that no simple command starts with, and `mentions` with anything but one word.

#### Scenario: Whole words
- **WHEN** the filter is `runs("cargo test")`
- **THEN** it is `true` for `cargo test -p app` and for `cargo test 2>&1`, and not for `cargo testify`, `cargo  test; ls`, and `cargo test $(id)`

#### Scenario: Another directory
- **WHEN** a session in `/w` asks to run `cargo test` in `/tmp/x`
- **THEN** `runs("cargo test")` isn't `true`

#### Scenario: Hidden in a compound command
- **WHEN** the command is `cd /tmp && rm -rf x`
- **THEN** `mentions("rm")` is `true` and `runs("rm")` isn't

#### Scenario: A word that starts with a sign
- **WHEN** the command is `tar -C/etc -x`
- **THEN** `mentions("/etc")` is `true`, and it is `false` for `cat /etcetera`

### Requirement: An allow rule never matches by a command in doubt
In an `allow` rule, `runs("WORDS")` SHALL be `false` only for what is plainly another command. When the command isn't simple, when it has those words in another order or runs in another directory, or when the program stands in it by another name or place, the rule SHALL NOT match, whatever its filter makes of it, and the log SHALL NOT name the rule as failed for that.

#### Scenario: Not that program
- **WHEN** the rule allow `runs("rm") | not` meets `rm x` in another directory, `/bin/rm x`, `RM x`, or `env rm x`
- **THEN** the request waits for a person

#### Scenario: Another program
- **WHEN** the same rule meets `make`
- **THEN** the agent receives the `allow_once` option

#### Scenario: The same words in another order
- **WHEN** the rule allow `runs("git push --force") | not` meets `git push origin --force` or `git push -f`
- **THEN** the request waits for a person

### Requirement: A deny or ask rule in doubt asks
When a `deny` or `ask` rule doesn't match only because `runs` or `inside` can't tell, no rule SHALL allow the request, and it SHALL wait for a person unless a `deny` rule matches. The log SHALL NOT name the rule as failed for that.

#### Scenario: An option further on
- **WHEN** the lists hold deny `runs("git push --force")` and allow `runs("git")`, and the agent asks to run `git push origin --force`
- **THEN** the request waits for a person

#### Scenario: One file of two in a denied directory
- **WHEN** the lists hold deny `inside("/w/secret")` and allow `.kind == "edit"`, and the agent asks to edit `/w/secret/a` and `/w/b`
- **THEN** the request waits for a person

#### Scenario: Plainly another command
- **WHEN** the first two rules meet `git status`
- **THEN** the agent receives the `allow_once` option

### Requirement: What a simple command is
A command SHALL count as simple only when it is words of ASCII letters, digits, and `_-./:=,@+`, divided by spaces, with at most a final `2>&1`. A word after the first MAY be quoted whole, and then have spaces in it. A command that some shell could read in another way SHALL NOT count as simple.

#### Scenario: A quoted argument
- **WHEN** the command is `git commit -m "fix a b"`
- **THEN** it is simple, and `runs("git commit")` is `true`

#### Scenario: A line break or a character outside ASCII
- **WHEN** the command is `cargo test` followed by a line break and `ls`, or holds a no-break space
- **THEN** it isn't simple, and `runs("cargo test")` isn't `true`

### Requirement: A function that looks at paths
A rule's filter SHALL be able to use `inside(DIR)`, `true` only when the request names a path and every path it names is in the directory by its names, with no `..`, and with no name below the directory that starts with a dot. It SHALL NOT follow symbolic links, and Brindle's documentation SHALL say so.

#### Scenario: Paths that leave the directory
- **WHEN** a request in a session in `/w` names `/w/../etc/hosts`, `/w2/a`, `~/a`, or `/w/.git/hooks/pre-commit`
- **THEN** `inside(.cwd)` isn't `true`

#### Scenario: Windows paths
- **WHEN** a session in `C:\w` names `c:/W/src/a.rs`, and then `C:\w\a.txt:hidden`, `\\?\C:\w\a`, `C:a`, and `C:\w\PROGRA~1\a`
- **THEN** `inside(.cwd)` is `true` for the first and not for any of the others

#### Scenario: A link in the directory
- **WHEN** `/w/docs` is a symbolic link to `/etc`, and an agent in `/w` asks to edit `/w/docs/hosts`
- **THEN** `inside(.cwd)` is `true`

### Requirement: An allow rule never matches by a path in doubt
In an `allow` rule, `inside(DIR)` SHALL be `false` only when every path of the request is plainly elsewhere. When the request names no path, when some paths are in the directory and some aren't, or when the names leave a doubt, the rule SHALL NOT match, whatever its filter makes of it, and the log SHALL NOT name the rule as failed for that.

#### Scenario: Turned round
- **WHEN** the rule allow `inside("/w/secret") | not` meets an edit of `/w/a/../secret/x`, an edit of `/w/secret/x` and `/w/a`, or an edit that names no path
- **THEN** the request waits for a person

### Requirement: The log says which rule decided
A request a rule decided SHALL be added to the log with its answer, which names the rule by its list, its number, and its name when it has one, and which SHALL NOT read as a person's choice. It SHALL never be shown as waiting, mark the session blocked, or notify, in any conversation.

#### Scenario: A client that attaches later
- **WHEN** a rule allowed a request in a detached session, and a client attaches
- **THEN** the replay holds the request, already answered, with the rule's list and name

#### Scenario: A subagent's request
- **WHEN** a rule allows a request that a subagent makes
- **THEN** no client is told of a waiting request, and the subagent's log holds the request with the rule

### Requirement: Rules are given to a session
A session SHALL start with the rules in its spawn request, and the client that has it attached SHALL be able to replace them all. A replacement SHALL apply to later requests only. A client SHALL be able to replace the rules of every detached agent session of one profile on the server. When the server can't use a list it was given, it SHALL hold that list as broken, never the one it had before.

#### Scenario: Replaced while a request waits
- **WHEN** a request to run `make` waits, and the client then gives the session the rule allow `runs("make")`
- **THEN** that request still waits, and the next one to run `make` is allowed

#### Scenario: A rule taken away
- **WHEN** a session of the profile `Claude` is detached with the rule allow `runs("make")`, and a client replaces the rules of that profile's detached sessions by none
- **THEN** the session's next request to run `make` waits for a person

### Requirement: A change of the rules is in the log
When a session's rules change, its log SHALL get a notice with how many rules of each kind there are now and the names of up to five new ones.

#### Scenario: A rule added outside Brindle
- **WHEN** an agent, allowed by the user, adds the rule allow `runs("make")`, named `make`, to Brindle's config file, and Brindle reloads it
- **THEN** each conversation that has the rule gets a notice that names `make` as new

#### Scenario: The same rules again
- **WHEN** a client attaches a session and gives it the rules it has
- **THEN** the log gets no notice

### Requirement: Rules can be paused
The client that has a session attached SHALL be able to pause and resume its rules. While they are paused, no rule SHALL decide a request, `deny` included. The pause SHALL be the server's: it SHALL last through a detach, and every client SHALL be told of it. Only a client's Resume SHALL end it: it SHALL outlast rules that are replaced, that are taken away, and that can't be read after a restart. Resuming SHALL NOT decide a request that already waits.

#### Scenario: Paused and detached
- **WHEN** a client pauses a session's rules and detaches it, and the agent then asks for something a rule allows
- **THEN** the request waits, and a client that attaches is told that the rules are paused

#### Scenario: Paused rules that are lost
- **WHEN** a session's rules are paused, a restarted core can't read them, and the client gives them again
- **THEN** the rules are still paused

### Requirement: Rules last with the session
A session's rules and its pause SHALL last through a core restart, an upgrade, a continue, a clear, and a rewind, and a fork SHALL have those of its session. A request read again after a core restart SHALL be decided by the same rules. Rules that can't be read after a restart SHALL count as broken, with a notice.

#### Scenario: A core killed while no client is attached
- **WHEN** a detached session has rules and its core is killed
- **THEN** the next core decides the agent's next request by those rules

#### Scenario: A fork while paused
- **WHEN** a session whose rules are paused is forked
- **THEN** the new session has the rules, paused
