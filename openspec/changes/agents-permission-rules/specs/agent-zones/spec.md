## MODIFIED Requirements

### Requirement: Nothing is answered for the user
An agent zone SHALL NOT answer a permission request or a question on its own, by a timeout, or by opening. Only a permission rule the user wrote SHALL decide a permission request without them, and only as the request arrives. A pending request or a waiting question SHALL NOT take keyboard focus from where it is when it arrives.

#### Scenario: Typing when a request arrives
- **WHEN** the user is typing in the prompt input and a permission request arrives
- **THEN** the typed text goes on into the prompt input, and the request stays pending

#### Scenario: Typing when a question arrives
- **WHEN** the user is typing in the prompt input and the agent asks a question
- **THEN** the typed text goes on into the prompt input, and the question stays waiting

#### Scenario: A rule added while a request waits
- **WHEN** a request to run `make` is pending, and the user saves a rule that allows `make`
- **THEN** the request stays pending until the user answers it

## ADDED Requirements

### Requirement: A permission a rule decided
A tool call whose permission a rule decided SHALL show no permission row and SHALL NOT mark the zone or its tab as needing attention. The call's line SHALL say, in place of an option's name, that it was allowed or denied by a rule, with the rule's name, or its number and list when it has none, in words that nothing the agent sends can change. A denied call SHALL look as one the user rejected.

#### Scenario: Allowed by a named rule
- **WHEN** the rule named `cargo test` allowed the call `cargo test -p app`
- **THEN** the call's line reads `cargo test -p app` and `Allowed by rule "cargo test"`

#### Scenario: Denied by a rule with no name
- **WHEN** the third rule of the profile `Claude`, which has no name, denied a call
- **THEN** the call's line says `Denied by rule 3 (Claude)`, with the look of a rejected call

#### Scenario: Asked again
- **WHEN** the rule named `tests` allowed a call, and a second request for the call is cancelled
- **THEN** the call's line says `Allowed by rule "tests"` and `Cancelled`

### Requirement: The rules button
While its session's rules hold at least one rule, an agent zone SHALL show a `Rules` button in its prompt input after the session's options, with a dot while the rules decide, and muted, reading `Rules paused` or `Rules off`, while they are paused or can't be used. Its menu SHALL say how many rules of each kind there are, or why they can't be used, and SHALL offer to open the config.

#### Scenario: Active
- **WHEN** a session has four `allow` rules, one `ask`, and two `deny`
- **THEN** its zone shows `Rules` with the dot, and its menu is headed `4 allow, 1 ask, 2 deny`

#### Scenario: No rules
- **WHEN** the config has no rule for the zone's profile and none for every profile
- **THEN** the zone shows no `Rules` button

#### Scenario: A list with an error
- **WHEN** the global list has a rule that can't be read
- **THEN** the button reads `Rules off`, and its menu says that the global list has an error, so nothing is allowed

#### Scenario: An older server
- **WHEN** the config has rules, and the zone's session runs on a server that doesn't take them
- **THEN** the button reads `Rules off`, and its menu says so

### Requirement: Pausing the rules from a zone
The `Rules` menu and the command palette SHALL offer to pause the rules of the conversation while they are active, and to resume them while they are paused. The button SHALL show what the server reports, never what was pressed.

#### Scenario: Paused
- **WHEN** the user chooses Pause Rules, and the agent then asks for something a rule allows
- **THEN** the button reads `Rules paused`, and the request is shown and waits

#### Scenario: After opening it again
- **WHEN** the user pauses the rules, closes the zone so that its session is detached, and opens the session again
- **THEN** the button reads `Rules paused`

### Requirement: Always allow in Brindle
A pending permission row SHALL offer `Yes, and always allow in Brindle` as an option of its own after the agent's own options, on a server that takes rules, with the look of an option that allows. It SHALL open the rule editor and answer nothing by itself. The editor SHALL open with suggestions made from the request, the narrowest first, none of them chosen, and an empty filter.

#### Scenario: A command
- **WHEN** a request to run `cargo test -p app` waits, and the user chooses `Yes, and always allow in Brindle`
- **THEN** the editor offers this exact command in this directory, and `cargo test` with any arguments but long options and paths, neither is chosen, its filter is empty, saving is disabled, and the request still waits

### Requirement: Only its own option saves a rule
Choosing one of the agent's own options SHALL neither open the rule editor nor save a rule. Cancelling the editor SHALL save nothing and answer nothing.

#### Scenario: Rejected
- **WHEN** a request waits, and the user chooses the agent's `No`
- **THEN** the request is rejected, no editor opens, and no rule is saved

#### Scenario: The editor cancelled
- **WHEN** the user chooses `Yes, and always allow in Brindle`, and then cancels the editor
- **THEN** no rule is saved, and the request still waits with all its options

### Requirement: Any arguments are offered only where none does harm
A suggestion SHALL allow a command with other arguments than the request's only when no argument that it allows can name a program to run or a file to write. For any other command, the exact one SHALL be offered only.

#### Scenario: A program that takes another as an argument
- **WHEN** the request is to run `python build.py`, `make`, `go test ./...`, `npm test`, or `git status`
- **THEN** the editor offers the exact command only

#### Scenario: Another project's manifest
- **WHEN** the user saved the suggestion for `cargo test` with other arguments, and the agent asks to run `cargo test --config x.toml`, `cargo test -qm ../x/Cargo.toml`, or `cargo test -- --logfile x`
- **THEN** the request waits for the user

### Requirement: A suggestion hides nothing
A suggestion's filter SHALL show every character of the request that it holds. One that shows nothing, or that changes the order of the text after it, SHALL be written by its number, and where that can't be, the suggestion SHALL be left out.

#### Scenario: A command with a character that turns the text round
- **WHEN** the request's command holds U+202E
- **THEN** the filter offered for it shows `\u202e` there, and allows that command

### Requirement: A suggestion allows no more than its label says
What the agent picks for a request, and a suggestion doesn't pin, SHALL be in the suggestion's label. A suggestion for an exact command SHALL allow it in that directory only, and one for a relative path in the session's directory only.

#### Scenario: The same command elsewhere
- **WHEN** the user saved this exact command for `./build.sh` in `/w`, and the agent then asks to run `./build.sh` in `/tmp/x`, or a session in `/w2` asks to run it
- **THEN** the request waits for the user

#### Scenario: A page fetched
- **WHEN** the user saved this exact URL, and the agent asks to send something to it
- **THEN** the request waits for the user

### Requirement: Always allow is off when no rule fits
`Yes, and always allow in Brindle` SHALL be disabled, and say why, for a request that no rule may allow and for one that Brindle has nothing to suggest for.

#### Scenario: A request that can't be read whole
- **WHEN** a request's raw input names its command as a list of arguments
- **THEN** `Yes, and always allow in Brindle` is disabled, and says that Brindle can't read all of the request

### Requirement: The rule editor
The rule editor SHALL show the rule's name, its filter in the code font, and the list it is saved in: the zone's profile, or every agent. As the user types, it SHALL say whether the filter matches the request it was opened from. A filter that can't be read SHALL show where and why, and SHALL NOT be saved. A filter that allows more than it seems to, or that reads words the agent chose, SHALL show a warning and MAY be saved.

#### Scenario: The server restarted meanwhile
- **WHEN** the terminal server's core restarted while the request waited, and the user opens the editor
- **THEN** it says that the request can't be read again, offers no suggestion, and a filter that is typed can be saved

#### Scenario: A suggestion chosen
- **WHEN** the user chooses `ls` with any arguments
- **THEN** the filter is `runs("ls")`, and saving is enabled

#### Scenario: A filter that only the server refuses
- **WHEN** the user types a filter that Brindle can read, and the session's server says that it can't
- **THEN** the editor shows the server's reason, and doesn't say whether the filter matches

#### Scenario: A filter typed without a choice
- **WHEN** no suggestion is chosen, and the user types `.kind == "execute"`
- **THEN** saving is enabled, and no suggestion is marked as chosen

#### Scenario: A suggestion changed
- **WHEN** the user chooses a suggestion and then changes the filter, and then empties it
- **THEN** no suggestion is marked as chosen from the first change on, and saving is disabled once the filter is empty

#### Scenario: It doesn't match
- **WHEN** the editor was opened from a request to run `cargo test`, and the user changes the filter to `runs("cargo build")`
- **THEN** the editor says that the filter doesn't match this request

#### Scenario: A word rules don't have
- **WHEN** the user types `def f: f; f`
- **THEN** the editor says that `def` isn't something a rule can use, and saving is disabled

#### Scenario: A loose filter
- **WHEN** the user types `.command | startswith("cargo test")`
- **THEN** the editor warns that it reads only the start of the command, and names `runs`

### Requirement: The rule editor links to the rule language
The rule editor SHALL show a link by the filter to the document of the rule language and the fields of a request, in Brindle's repository on GitHub. Opening it SHALL keep the editor open with what it holds, and answer nothing.

#### Scenario: Looking up a field
- **WHEN** the user has typed `.kind ==` and opens the link
- **THEN** the document opens in the browser, the editor still holds `.kind ==`, and the request still waits

### Requirement: The rule editor saves only what the user chose
Saving SHALL be disabled until the filter holds one that can be read, whether the user chose a suggestion or typed it. Choosing a suggestion SHALL put its text in the filter, in place of what is there. A suggestion SHALL be marked as chosen only while the filter is its text.

#### Scenario: Nothing chosen
- **WHEN** the editor opens and the user presses Enter in the name
- **THEN** nothing is written or answered, and the editor stays open

### Requirement: Enter in the filter never saves
Enter in the filter SHALL add a line, as in any text area, and SHALL NOT save or answer. Saving SHALL take the button, or Enter in the name.

#### Scenario: Going on to a second line
- **WHEN** the user has typed `.kind == "execute"` in the filter and presses Enter
- **THEN** the filter has a new line, no rule is written, the request still waits, and the editor stays open

### Requirement: The rule's name starts as what the request is about
The editor SHALL open with the name filled in as the request's command, else the path of the file it names, written as the request's row writes it, on one line, and cut to 80 characters. It SHALL NOT take the request's title. With neither, the name SHALL be empty. Choosing a suggestion SHALL NOT change the name.

#### Scenario: A command
- **WHEN** the editor opens on a request to run `cargo test`
- **THEN** its name is `cargo test`, which the user can change or empty

#### Scenario: Neither a command nor a file
- **WHEN** the editor opens on a request that names no command and no file
- **THEN** its name is empty

### Requirement: Saving a rule from a request
Saving SHALL write the rule at the end of the chosen list in the config file, and then answer the request it was opened from with its `allow_once` option, as the user's own choice. The button SHALL say both. When the request no longer waits, saving SHALL only write the rule, and the button SHALL say that. When the rule can't be written, the editor SHALL stay open and say why, and nothing SHALL be answered.

#### Scenario: Saved and allowed
- **WHEN** the user saves `runs("cargo test")` for the profile `Claude`, opened from a request to run `cargo test`
- **THEN** the config's `Claude` profile has the rule, the request is answered with its `allow_once` option and the line says that option's name, and the next request to run `cargo test` is decided by the rule

#### Scenario: The config can't be written
- **WHEN** the config file has a syntax error, and the user saves a rule
- **THEN** the editor shows the error, the file is unchanged, and the request still waits

#### Scenario: Answered meanwhile
- **WHEN** the turn is stopped while the editor is open
- **THEN** its button reads `Save`, and saving answers nothing

#### Scenario: Another conversation shown by then
- **WHEN** the user saves from a request of the main conversation, and a subagent's conversation with a request of the same number is shown before the answer goes
- **THEN** the main conversation's request is answered, and the subagent's still waits

#### Scenario: The config can't be read as the editor opens
- **WHEN** the config file has a syntax error as the editor opens, and is put right before the rule is saved
- **THEN** the rule is in the profile's list, which the editor showed chosen

#### Scenario: The link is down
- **WHEN** the link to the session's server is down as the user saves
- **THEN** the rule is written, the request isn't answered, and the notice line says so
