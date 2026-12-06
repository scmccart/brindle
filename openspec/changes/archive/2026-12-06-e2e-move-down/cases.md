# Cases by group

Generated from `docs/reference/e2e-audit-ledger.md` (2026-12-05). A case sits in the group of the last harness it needs in build order, so a group can be worked once the harnesses before it exist. Seconds are one CI run's time for the case across every e2e job. The ledger entry for each case says what its lower test must assert.

## A. Existing harnesses only

40 cases, 993 s.

### A/agent.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-multiline` | MOVE | view-fixture | 17 |
| `agent-cancel` | MOVE | view-fixture | 9 |
| `agent-client-terminal-off` | MOVE | unit | 5 |
| `agent-permission-detail` | MOVE | unit | 28 |
| `agent-scroll` | MOVE | view-fixture | 10 |
| `agent-markdown-copy` | MOVE | view-fixture | 53 |
| `agent-markdown-links` | MOVE | unit | 5 |

### A/agent_options.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-command-completion` | MOVE | view-fixture | 114 |

### A/agent_plans.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-plan-settings` | MOVE | view-fixture | 26 |

### A/images.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-image-attach` | MOVE | view-fixture | 9 |

### A/input.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `input-palette` | MOVE | workspace-terminal | 12 |
| `input-palette-run` | MOVE | workspace-terminal | 16 |
| `input-select-all` | MOVE | workspace-terminal | 14 |
| `input-prompt-preselected` | MOVE | workspace-terminal | 9 |

### A/clipboard.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `clipboard-right-click-paste` | MOVE | workspace-terminal | 22 |
| `clipboard-right-click-off` | MOVE | workspace-terminal | 15 |
| `clipboard-right-click-selection` | MOVE | workspace-terminal | 58 |
| `clipboard-right-click-empty` | MOVE | workspace-terminal | 10 |

### A/palette.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `palette-lists-for-tab` | MOVE | workspace-terminal | 8 |
| `palette-tab-stays` | MOVE | workspace-terminal | 14 |
| `palette-wrap` | MOVE | workspace-terminal | 50 |
| `palette-home-end` | MOVE | workspace-terminal | 23 |
| `palette-prompt-focus` | MOVE | workspace-terminal | 23 |

### A/tabs.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `tabs-strip-keys` | MOVE | workspace-terminal | 48 |

### A/profile_menu.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `profile-menu-items` | MOVE | workspace-terminal | 30 |

### A/tab_menu.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `tab-menu-items` | MOVE | workspace-terminal | 59 |
| `tab-menu-exclusive` | MOVE | workspace-terminal | 31 |

### A/zone_menu.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `zone-menu-too-small` | MOVE | zone-tree | 30 |

### A/restore.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `restore-merge-windows` | MOVE | unit | 9 |
| `tmux-legacy-config` | MOVE | workspace-terminal | 12 |

### A/local_server.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `local-server-reattach-failed-listing` | SPLIT | n/a | 16 |
| `local-server-manage` | MOVE | real-process, unit | 13 |
| `local-server-inbox-host` | MOVE | real-process, unit | 24 |

### A/launch.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `profile-shortcut-missing` | MOVE | workspace-terminal | 4 |

### A/links.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `links-refused` | MOVE | workspace-terminal | 31 |
| `links-notice-dismissed` | MOVE | workspace-terminal | 55 |

### A/search.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `search-input-selection` | SPLIT | zone-tree | 22 |

### A/win.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `windows-conpty-fallback` | MOVE | real-process, unit | 29 |
| `windows-glyph-width` | MOVE | real-process | 5 |
| `windows-tab-menu-background` | MOVE | workspace-terminal | 20 |


## B. Client against a real core

57 cases, 2435 s.

### B/agent.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-turn` | MOVE | client-real-core, view-fixture | 25 |
| `agent-tool-diff` | SPLIT | client-real-core, view-fixture | 70 |
| `agent-tool-output` | MOVE | client-real-core | 35 |
| `agent-client-terminal` | MOVE | client-real-core | 5 |
| `agent-tool-review` | MOVE | client-real-core, view-fixture | 17 |
| `agent-tool-bounds` | MOVE | client-real-core | 5 |
| `agent-thoughts` | MOVE | client-real-core, view-fixture | 6 |
| `agent-markdown-render` | MOVE | client-real-core, view-fixture | 5 |
| `agent-markdown-stream` | MOVE | client-real-core | 24 |
| `agent-markdown-long-table` | MOVE | client-real-core | 13 |
| `agent-no-command` | MOVE | client-real-core | 16 |
| `agent-first-prompt-login` | MOVE | client-real-core | 24 |
| `agent-login` | MOVE | client-real-core, view-fixture | 69 |
| `agent-login-methods` | MOVE | client-real-core, view-fixture | 30 |
| `agent-login-fails` | MOVE | client-real-core, view-fixture | 37 |
| `agent-login-cancel` | MOVE | client-real-core, view-fixture | 101 |
| `agent-login-prompt` | MOVE | client-real-core, view-fixture | 30 |
| `agent-first-prompt-after-login` | MOVE | client-real-core, view-fixture | 25 |
| `agent-acp-version` | MOVE | client-real-core | 5 |
| `agent-exit` | MOVE | client-real-core, view-fixture | 54 |
| `agent-queue` | MOVE | client-real-core, view-fixture | 187 |
| `agent-usage` | MOVE | client-real-core | 29 |
| `agent-limits` | MOVE | view-fixture, client-real-core | 13 |
| `agent-broken` | MOVE | client-real-core | 3 |
| `agent-first-prompt-before-the-session-runs` | MOVE | client-real-core | 8 |
| `agent-prompt-before-the-attached-session-runs` | MOVE | client-real-core, view-fixture | 23 |
| `agent-continue-resume` | MOVE | client-real-core, view-fixture | 61 |
| `agent-continue-load` | MOVE | client-real-core | 49 |
| `agent-continue-held` | MOVE | client-real-core, view-fixture | 17 |
| `agent-continue-holder-lost` | MOVE | client-real-core, real-process | 61 |
| `agent-continue-lost` | MOVE | client-real-core, real-process | 104 |
| `agent-continue-refused` | MOVE | client-real-core | 13 |
| `windows-agent-turn` | MOVE | client-real-core, view-fixture | 26 |
| `windows-agent-tool-diff` | MOVE | unit, client-real-core | 34 |

### B/agent_options.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `windows-agent-command-completion` | MOVE | view-fixture, client-real-core | 116 |
| `agent-option-command` | MOVE | view-fixture, client-real-core | 141 |
| `agent-option-modes` | MOVE | view-fixture, client-real-core | 5 |
| `agent-option-restore` | MOVE | client-real-core | 6 |
| `agent-option-continue` | MOVE | client-real-core, view-fixture | 97 |
| `agent-option-defaults` | MOVE | client-real-core | 27 |
| `agent-option-defaults-refused` | MOVE | client-real-core | 5 |

### B/agent_plans.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-plan-progress` | MOVE | client-real-core | 21 |
| `agent-plan-restore` | MOVE | client-real-core | 5 |
| `windows-agent-plan` | MOVE | client-real-core | 48 |

### B/attach.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-file-mention` | MOVE | client-real-core, view-fixture | 84 |
| `windows-agent-file-mention` | MOVE | client-real-core, view-fixture | 85 |
| `agent-attach-queue` | MOVE | client-real-core | 110 |
| `agent-attach-settings` | MOVE | client-real-core | 78 |

### B/images.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `windows-agent-image-attach` | MOVE | client-real-core, view-fixture | 11 |
| `agent-image-queue` | MOVE | client-real-core, real-process | 57 |

### B/local_server.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `local-server-env` | MOVE | unit, client-real-core | 58 |
| `local-server-holder-lost` | MOVE | client-real-core | 43 |
| `local-server-session-error` | MOVE | client-real-core | 17 |

### B/win.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `windows-conpty-host` | MOVE | real-process, client-real-core | 9 |
| `windows-agent-batch-hint` | MOVE | client-real-core, view-fixture | 17 |
| `windows-agent-continue` | MOVE | client-real-core, real-process | 85 |
| `windows-agent-login` | MOVE | client-real-core | 81 |


## C. Agent zone in a `Workspace` test

24 cases, 1509 s.

### C/agent.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-palette-commands` | MOVE | workspace-agent, workspace-terminal | 35 |
| `agent-close-confirm` | MOVE | workspace-agent, client-real-core | 113 |
| `agent-close-idle` | MOVE | workspace-agent, client-real-core | 30 |
| `agent-working` | MOVE | workspace-agent, client-real-core | 42 |
| `agent-earlier-page` | MOVE | workspace-agent | 6 |
| `agent-split` | MOVE | workspace-agent, client-real-core | 5 |
| `agent-login-close` | MOVE | workspace-agent, client-real-core | 46 |
| `agent-notify` | SPLIT | workspace-agent | 156 |
| `agent-session-title` | MOVE | workspace-agent, client-real-core | 106 |
| `agent-session-rename` | MOVE | workspace-agent, client-real-core | 85 |
| `agent-continue-palette` | MOVE | workspace-agent, client-real-core | 21 |
| `windows-agent-close-confirm` | MOVE | workspace-agent, client-real-core | 118 |

### C/mixed.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `windows-agent-split` | MOVE | zone-tree, workspace-agent, client-real-core | 13 |

### C/conversations.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-conversations-list` | MOVE | workspace-agent, client-real-core | 40 |
| `agent-conversations-open` | MOVE | workspace-agent, client-real-core | 171 |
| `agent-conversations-stopped` | MOVE | workspace-agent, view-fixture, client-real-core | 93 |
| `agent-conversations-failures` | MOVE | workspace-agent, client-real-core | 6 |
| `windows-agent-continue-latest` | MOVE | client-real-core, workspace-agent | 8 |

### C/agent_options.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-option-set` | MOVE | workspace-agent, client-real-core | 123 |
| `agent-option-refused` | MOVE | workspace-agent, client-real-core | 43 |
| `agent-option-set-back` | MOVE | client-real-core, workspace-agent | 76 |

### C/attach.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-attach-file` | MOVE | workspace-agent, real-process | 62 |

### C/images.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-image-bounds` | MOVE | workspace-agent | 73 |

### C/win.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `windows-agent-login-withheld` | MOVE | view-fixture, workspace-agent | 37 |


## D. Output fed into a `Terminal`

42 cases, 1372 s.

### D/attach.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `terminal-to-agent-choose` | MOVE | workspace-terminal, workspace-agent, terminal-feed | 97 |
| `terminal-to-agent-nothing` | MOVE | workspace-terminal, terminal-feed, workspace-agent | 81 |
| `agent-attach-bounds` | MOVE | workspace-agent, terminal-feed | 129 |

### D/clipboard.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `clipboard-right-click-mouse-mode` | MOVE | workspace-terminal, terminal-feed | 17 |
| `clipboard-select-label` | MOVE | workspace-terminal, terminal-feed | 24 |

### D/tab_menu.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `tab-menu-choose` | MOVE | workspace-terminal, terminal-feed | 56 |

### D/remote.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `remote-container-exec` | SPLIT | terminal-feed, workspace-terminal | 95 |

### D/local_server.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `local-server-core-restart` | MOVE | client-real-core, terminal-feed | 164 |
| `local-server-replay-quiet` | MOVE | client-real-core, terminal-feed, real-process | 142 |
| `local-server-sink-panic` | MOVE | client-real-core, terminal-feed | 65 |

### D/commands.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `commands-rename-tab` | MOVE | workspace-terminal, terminal-feed | 33 |

### D/colors.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `colors-local` | MOVE | terminal-feed | 11 |
| `colors-reload` | MOVE | terminal-feed | 17 |
| `colors-palette` | MOVE | terminal-feed, real-process | 11 |
| `colors-palette-reload` | MOVE | terminal-feed, real-process | 17 |

### D/shell.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `shell-prompt-jump` | MOVE | zone-tree, terminal-feed | 15 |
| `shell-no-marks-scroll-line` | MOVE | zone-tree, terminal-feed | 10 |
| `shell-select-output` | MOVE | zone-tree, terminal-feed | 10 |
| `shell-clear-up-down` | MOVE | zone-tree, terminal-feed | 19 |
| `shell-633-marks` | MOVE | zone-tree, terminal-feed | 15 |
| `shell-633-palette` | MOVE | workspace-terminal, terminal-feed | 21 |
| `palette-output-hidden-without-integration` | MOVE | workspace-terminal, zone-tree, terminal-feed | 29 |

### D/notify.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `notify-osc-local` | MOVE | workspace-terminal, terminal-feed | 9 |
| `notify-background-tab` | MOVE | workspace-terminal, terminal-feed | 15 |
| `notify-osc99-chunks` | MOVE | workspace-terminal, terminal-feed | 9 |
| `notify-osc99-update` | MOVE | workspace-terminal, terminal-feed | 9 |
| `notify-osc99-query` | MOVE | terminal-feed | 11 |
| `notify-osc99-alive` | MOVE | workspace-terminal, terminal-feed | 17 |
| `notify-osc99-off` | MOVE | terminal-feed | 11 |
| `notify-osc99-buttons` | MOVE | workspace-terminal, terminal-feed | 9 |
| `notify-osc99-silent` | MOVE | workspace-terminal, terminal-feed | 9 |

### D/status.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `status-local` | SPLIT | workspace-terminal, terminal-feed | 23 |
| `status-background-tab` | MOVE | workspace-terminal, terminal-feed | 15 |

### D/progress.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `progress-report` | MOVE | workspace-terminal, terminal-feed | 17 |
| `progress-zones` | SPLIT | zone-tree, terminal-feed | 16 |

### D/context.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `context-zones` | SPLIT | zone-tree, terminal-feed | 14 |

### D/pointer.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `pointer-query` | MOVE | terminal-feed | 6 |
| `pointer-current` | MOVE | terminal-feed | 16 |
| `pointer-dump` | MOVE | terminal-feed | 22 |
| `pointer-drag` | MOVE | zone-tree, terminal-feed | 31 |

### D/search.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `search-step` | MOVE | zone-tree, terminal-feed | 25 |

### D/win.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `windows-passthrough` | MOVE | real-process, terminal-feed | 5 |


## E. Session start in a `Workspace` test

27 cases, 1180 s.

### E/agent.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-login-terminal` | MOVE | workspace-session, workspace-agent, client-real-core | 92 |
| `agent-login-terminal-fails` | MOVE | workspace-session, workspace-agent, client-real-core | 37 |
| `agent-login-terminal-env` | MOVE | workspace-session, workspace-agent | 40 |
| `windows-agent-login-terminal` | MOVE | workspace-session, workspace-agent, client-real-core | 93 |
| `windows-agent-login-terminal-fails` | MOVE | workspace-session, workspace-agent, client-real-core | 37 |

### E/mixed.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `zones-split-kinds` | MOVE | zone-tree, workspace-session, workspace-agent | 71 |
| `zones-split-ask` | MOVE | workspace-terminal, workspace-session, workspace-agent | 55 |
| `zones-split-directory` | MOVE | zone-tree, workspace-session, workspace-agent, client-real-core | 28 |
| `zones-login-no-split` | MOVE | zone-tree, workspace-session | 26 |

### E/palette.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `palette-zone-action` | MOVE | workspace-session | 11 |

### E/zones.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `zones-split-and-focus` | MOVE | workspace-session, client-real-core | 29 |
| `zones-close` | MOVE | zone-tree, workspace-session | 37 |

### E/tabs.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `tabs-actions-keep-focus` | MOVE | workspace-session | 24 |

### E/profile_menu.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `profile-menu-pick` | MOVE | workspace-session | 15 |

### E/zone_menu.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `zone-menu-items` | MOVE | workspace-session, zone-tree | 32 |
| `zone-menu-choose` | MOVE | workspace-session, zone-tree | 36 |

### E/restore.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `restore-fallbacks` | MOVE | workspace-session, unit | 28 |

### E/local_server.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `local-server-close-zone` | MOVE | workspace-session, client-real-core | 58 |
| `local-server-close-command` | MOVE | workspace-session, client-real-core | 19 |
| `local-server-layout-live` | MOVE | workspace-session, client-real-core | 40 |
| `local-server-palette-highlight` | MOVE | workspace-session, client-real-core | 134 |
| `local-server-reused-id` | MOVE | workspace-session, client-real-core | 130 |

### E/colors.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `colors-split-zone` | MOVE | workspace-session, terminal-feed | 11 |

### E/shell.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `shell-633-cwd` | MOVE | workspace-session, terminal-feed | 1 |

### E/win.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `windows-title-child` | MOVE | workspace-session, client-real-core, workspace-terminal, terminal-feed | 45 |
| `windows-zones` | MOVE | zone-tree, workspace-session, workspace-terminal | 26 |
| `windows-elevation-badge` | MOVE | workspace-session, client-real-core | 26 |


## F. Settings dialog in a test window

7 cases, 370 s.

### F/settings.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `settings-sections` | MOVE | settings-dialog | 45 |
| `settings-tab-wrap` | MOVE | settings-dialog | 37 |
| `settings-escape-menu` | MOVE | settings-dialog | 60 |
| `settings-list-stop` | SPLIT | settings-dialog | 25 |
| `settings-editor-connect-at-launch` | MOVE | settings-dialog | 55 |
| `settings-builtin-theme` | MOVE | settings-dialog | 51 |
| `settings-section-shortcuts` | MOVE | settings-dialog | 97 |


## G. Config path passed in

22 cases, 945 s.

### G/agent.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-tool-settings` | MOVE | config-path, view-fixture, client-real-core | 90 |
| `agent-settings-profiles` | MOVE | settings-dialog, config-path | 67 |
| `agent-continue-profile-gone` | MOVE | config-path, view-fixture | 55 |

### G/settings.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `settings-preview` | MOVE | settings-dialog, workspace-terminal, config-path | 11 |
| `settings-cancel` | MOVE | settings-dialog, workspace-terminal, config-path | 21 |
| `settings-apply` | MOVE | settings-dialog, workspace-terminal, config-path | 13 |
| `settings-profile-preview` | MOVE | settings-dialog, workspace-terminal, config-path | 53 |
| `settings-profile-save` | MOVE | settings-dialog, workspace-terminal, config-path | 27 |
| `settings-profile-rename` | MOVE | settings-dialog, workspace-terminal, config-path | 37 |
| `settings-enter-on-button` | MOVE | settings-dialog, workspace-terminal, config-path | 60 |
| `settings-close-button` | MOVE | settings-dialog, workspace-terminal, config-path | 112 |
| `settings-section-list` | SPLIT | settings-dialog, workspace-terminal, config-path | 70 |
| `settings-themes-not-a-table` | MOVE | settings-dialog, config-path | 8 |

### G/fonts.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `settings-fonts` | MOVE | settings-dialog, workspace-terminal, config-path | 102 |

### G/clipboard.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `settings-clipboard` | MOVE | settings-dialog, workspace-terminal, config-path | 59 |
| `clipboard-right-click-reload` | MOVE | workspace-terminal, config-path | 17 |

### G/input.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `input-settings-tab` | MOVE | settings-dialog, workspace-terminal, config-path | 14 |

### G/palette.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `palette-escape` | MOVE | workspace-terminal, config-path | 39 |

### G/profile_menu.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `profile-menu-settings` | MOVE | workspace-terminal, config-path | 21 |
| `profile-menu-palette-exclusive` | MOVE | workspace-terminal, config-path | 41 |

### G/reload.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `reload-config-findings` | SPLIT | config-path, workspace-terminal | 25 |
| `reload-config-editor-local` | MOVE | workspace-session, config-path | 4 |


## H. The binary run with no display

7 cases, 127 s.

### H/agent.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-launch-kinds` | MOVE | cli-process | 39 |
| `agent-prompt-stdin` | SPLIT | cli-process | 6 |

### H/conversations.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-conversations-cli` | MOVE | unit, workspace-agent, client-real-core, cli-process | 71 |

### H/instance.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `instance-removed-option` | MOVE | cli-process | 11 |

### H/cli.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `cli-usage-errors` | MOVE | cli-process | 0 |
| `cli-list-fault-switches` | SPLIT | cli-process | 0 |

### H/launch.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `launch-unknown-profile` | MOVE | cli-process | 0 |


## I. A clock passed in

2 cases, 207 s.

### I/local_server.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `local-server-no-core-back` | MOVE | client-real-core, clock | 160 |

### I/links.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `links-notice-expires` | MOVE | workspace-terminal, clock | 47 |


## J. Single-case seams

8 cases, 278 s.

### J/images.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `agent-text-large` | MOVE | terminal-feed, other | 18 |

### J/fonts.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `ui-font-config` | MOVE | other | 52 |

### J/remote.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `remote-palette-slow-host` | MOVE | workspace-terminal, other | 53 |

### J/local_server.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `local-server-palette-unlisted` | MOVE | workspace-terminal, other | 37 |
| `local-server-no-helper` | MOVE | workspace-session, client-real-core, other | 64 |

### J/links.rs

| Case | Verdict | Harnesses | Seconds |
| --- | --- | --- | --- |
| `links-local-click` | SPLIT | zone-tree, other | 16 |
| `links-mouse-mode` | MOVE | zone-tree, terminal-feed, other | 12 |
| `links-opener-fails` | MOVE | workspace-terminal, other | 27 |


## K. Covered in parts

23 cases, 740 s.

### K/agent.rs

| Case | Verdict | Harnesses | Seconds | Join held by |
| --- | --- | --- | --- | --- |
| `agent-permission-keys` | PARTS | n/a | 10 | `agent-permission-style` |
| `agent-tool-raw` | PARTS | n/a | 5 | `agent-ai-elements` |
| `agent-tool-restore` | PARTS | n/a | 15 | `agent-quit-restore` |
| `agent-tool-page` | PARTS | n/a | 6 | `agent-earlier-scroll` |
| `agent-earlier-reattach` | PARTS | n/a | 246 | `agent-earlier-scroll` |
| `agent-copy` | PARTS | n/a | 29 | `agent-first-prompt` |
| `agent-continue-none` | PARTS | n/a | 28 | `agent-continue-not-restored` |

### K/mixed.rs

| Case | Verdict | Harnesses | Seconds | Join held by |
| --- | --- | --- | --- | --- |
| `zones-agent-beside-shell` | PARTS | n/a | 14 | `zones-mixed-restore` |

### K/agent_plans.rs

| Case | Verdict | Harnesses | Seconds | Join held by |
| --- | --- | --- | --- | --- |
| `agent-plan-markdown` | PARTS | n/a | 46 | `agent-plan-dismiss` |

### K/attach.rs

| Case | Verdict | Harnesses | Seconds | Join held by |
| --- | --- | --- | --- | --- |
| `terminal-to-agent-output` | PARTS | n/a | 26 | `agent-attach-restore` |

### K/local_server.rs

| Case | Verdict | Harnesses | Seconds | Join held by |
| --- | --- | --- | --- | --- |
| `local-server-session` | PARTS | n/a | 40 | `local-server-reattach-quit` |
| `local-server-close` | PARTS | n/a | 70 | `local-server-reattach-closed-tab` |
| `local-server-quit` | PARTS | n/a | 46 | `local-server-reattach-quit` |
| `local-server-crash` | PARTS | n/a | 30 | `local-server-reattach-crash` |

### K/instance.rs

| Case | Verdict | Harnesses | Seconds | Join held by |
| --- | --- | --- | --- | --- |
| `instance-terminal-tab` | PARTS | n/a | 13 | `instance-second-launch` |

### K/dump.rs

| Case | Verdict | Harnesses | Seconds | Join held by |
| --- | --- | --- | --- | --- |
| `dump-wait-for-timeout` | PARTS | n/a | 17 | `dump-wait-for-dump` |
| `dump-wait-for-pending` | PARTS | n/a | 13 | `dump-when-timeout` |
| `dump-wait-for-clean` | PARTS | n/a | 15 | `shell-script-line-bash` |

### K/shell.rs

| Case | Verdict | Harnesses | Seconds | Join held by |
| --- | --- | --- | --- | --- |
| `shell-633-copy-line` | PARTS | n/a | 10 | `shell-script-line-bash` |

### K/progress.rs

| Case | Verdict | Harnesses | Seconds | Join held by |
| --- | --- | --- | --- | --- |
| `progress-clears-at-prompt` | PARTS | n/a | 22 | `progress-bar-colour` |

### K/context.rs

| Case | Verdict | Harnesses | Seconds | Join held by |
| --- | --- | --- | --- | --- |
| `context-run0-session` | PARTS | n/a | 15 | `context-badge` |
| `context-end` | PARTS | n/a | 16 | `context-badge` |

### K/win.rs

| Case | Verdict | Harnesses | Seconds | Join held by |
| --- | --- | --- | --- | --- |
| `windows-agent-markdown` | PARTS | n/a | 7 | `windows-agent-prompt-stdin` |

