# Accessibility checks by hand

These rows need a real screen reader. The view and `Workspace` tests read
the accessibility tree gpui builds (`src/test_support/a11y.rs`), but they
can't run Orca or Narrator, hear what they announce, or send an assistive
action, so these stay manual (OpenSpec change `ui-accessibility`; the
`accessibility` spec gives the names, roles and states).

Try a build without touching your saved session or terminal server:

- Linux: `scripts/run-throwaway.sh`, with `--config FILE`, `--keep` and
  `-- <brindle args>`.
- Windows: `scripts/run-throwaway.ps1`, with `-Config FILE`, `-Keep` and
  `-BrindleArgs`.

Run each round with Orca on GNOME under Wayland, Orca on GNOME under X11,
and Narrator on Windows 11. Start the screen reader before Brindle, then
once with Brindle already open (the tree starts when it connects).

## Moving through the window

- [ ] Tab strip: with three tabs, the second ringing its bell, moving
      through the strip announces each tab by its title, `tab`, its place
      (`2 of 3`), selected or not, and the bell in its description. A
      running or failed program's tab says `running` or `failed`.
- [ ] Switching tabs: the content is announced as a tab panel named by the
      new tab's title.
- [ ] Tab menu: the screen reader's context-menu command on a tab (its
      "show context menu" or "secondary action" command, in object or
      scan mode) opens that tab's menu below it, and its items are read
      with their places.
- [ ] Terminal: focus in a terminal announces `Terminal` and its title as
      a region, with `running` when its program reports so.
- [ ] Split: in a tab split side by side, the zones are read as groups
      named by their titles with a vertical splitter between them; each
      zone header's buttons are read as `Split right`, `Split down` and
      `Close zone`.

## Agent zone

- [ ] Prompt: focus in an agent zone's prompt announces a multi-line edit
      named `Prompt`, its placeholder `Message the agent` while empty.
- [ ] Conversation: reading the conversation gives `You` then the prompt's
      text, then the agent's name then its reply's text, in order.
- [ ] Permission: a pending permission is announced as an alert naming the
      request; its buttons are read by their labels.

## Palettes and dialogs

- [ ] Command palette: opening it announces a dialog named
      `Run a command…` and a combo box; arrowing through the rows reads
      each row with its place (`3 of 40`) as it is highlighted.
- [ ] Settings: the tab is read as `Settings`; its sections are the
      buttons of a list, each with its place (`3 of 7`), the shown one
      selected; choosing Fonts selects its button and the main region is
      read as `Fonts`; the header's trigger is read as `Toggle Sidebar`
      and ctrl-shift-b announces the list collapsing and returning.
      Tabbing through the fields reads each by its
      label; on Clipboard, `Copy on select` is a switch reading on or off,
      and `Right-click pastes` reads its note.
- [ ] Close confirmation: closing a tab with a working agent announces a
      dialog named `Close a working agent?` with `Cancel` focused.
- [ ] Find bar: the search field is read as `Find`; stepping matches reads
      the count as `3 of 12`.

## Acting from the screen reader

- [ ] A button (the find bar's `Next match`), a switch (`Copy on select`)
      and a select (a profile's `Shell` select in Settings) each act from
      the screen reader's activate command, as a click does; the select
      opens its options from the expand command.

## Cost

- [ ] With no screen reader running, Brindle's idle CPU is what it was
      before this change (the tree isn't built; compare `top` over a
      minute against the previous release with the same tabs open).
