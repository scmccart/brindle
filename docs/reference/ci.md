# CI, release and dependency automation

Every job in `.github/workflows/`, what it checks and what it uploads. Keep this page in step with any change to the workflows (`.agents/rules/workflows.md`). The commit and PR title rules the `commits` and title jobs enforce are in `AGENTS.md`, "Commits and PRs"; the e2e cases the e2e jobs run are in [`e2e.md`](e2e.md).

## `ci.yml`

CI (`.github/workflows/ci.yml`, `ubuntu-26.04` runners, no containers) runs on pushes to `main` and on pull requests, except pull requests that change only docs (`**.md`, `openspec/**`, `LICENSE-*`; `paths-ignore`, safe because no CI job is a required check).

- `commits`: `scripts/lint-commits` from the PR's base or the push's `before`, else from `origin/main`; `scripts/lint-workflows`, actionlint and shellcheck through Docker, configured by `.github/actionlint.yaml`, plus shellcheck on the installer scripts (`scripts/get.sh`, `install.sh`, `uninstall.sh`) and `scripts/e2e-bundle`; and a check that the `.ico` is no older than the SVG.
- `test`: a check that the six workspace crates share one version, `cargo test` and both harness self-tests. `cargo test` runs with `BRINDLE_TEST_REQUIRE=fault-switches,built-helpers`, so a test that would skip for a fault switch or for the helper and fake agent built beside it fails instead; the job prints `target/tmp/skipped.log`, the tests that skipped for anything else.
- `clippy`: `cargo clippy --locked --workspace --all-targets -- -D warnings`, with the crate roots' `cfg_attr(not(test), warn(…))` restriction lints: the wildcard lint on all six crates, `unwrap_used` and `expect_used` on `brindle-remote-protocol`, `brindle-term-core` and `brindle-transcript`. It runs on release pull requests too.
- `release` and `windows`: the reusable `build-linux.yml` and `build-windows.yml`, which releases call too (below).
- The e2e jobs (below).

## Reusable build workflows

- `build-linux.yml` does the release build, the static musl helper (uploaded as `brindle-remote-linux-x86_64`) and the Linux archive (`scripts/package-linux.sh`, uploaded as `brindle-linux-x64`; its "Release archive contents" step fails unless the archive holds exactly its expected files, so the fake ACP agent, or anything else in `target/`, can't slip in), which it installs through a stamped copy of the one-command installer `scripts/get.sh` (read from stdin, a `file://` `BRINDLE_DOWNLOAD_BASE`, a private `PREFIX` and `XDG_DATA_HOME`), then runs a tampered-`SHA256SUMS` install that must fail and change nothing, and `--uninstall`.
- `build-windows.yml` runs on `windows-latest`: `scripts/fetch-conpty.ps1`, the release build, `cargo test` (with `test`'s `BRINDLE_TEST_REQUIRE` plus `packaged-conpty`, since `remote-agent/build.rs` copies the fetched ConPTY beside the helper, and its skipped-tests log printed), the same clippy command (Linux clippy never sees `cfg(windows)` code), both self-tests, the exe's version resource, icon and PerMonitorV2 manifest, the helper's version resource and `--version`, `--install-desktop`/`--uninstall-desktop`, and the release zip (`scripts/package-windows.ps1`: `brindle.exe` with `brindle-remote.exe` beside it, which must embed the pinned ConPTY; uploaded as `brindle-windows-x64`; "Release zip contents" checks it holds exactly its expected files, as the Linux archive's step does), and the same install, tampered install and uninstall of that zip through `scripts/get.ps1`, run through `iex` in child `powershell.exe` (5.1) and `pwsh` sessions that must still be open afterwards, into a private prefix, the uninstall removing the Start Menu shortcut and `PATH` entry again. When its `winget-validate` input is true (CI, not releases), it also writes the WinGet manifest (`scripts/winget-manifest.ps1`; both exes are portable commands, `brindle` and `brindle-remote`, since Brindle finds the helper beside the WinGet link it was started through) and checks it with `winget validate`. `GPUI_FXC_PATH` is set from the runner's newest SDK.
- The called workflows set no concurrency group, since one matching the caller's would cancel it.

## e2e jobs

- On Linux they run from one build job, `e2e-build`, which builds the debug `brindle`, `brindle-remote` and fake ACP agent, the static musl fake ACP agent (for `remote-agent-ssh`) and the suite (`cargo test -p brindle --test e2e --no-run`, its path read from `--message-format=json`). It packs them with `scripts/e2e-bundle pack` into one tarball (an artifact's zip loses the executable bit), debug info stripped (`objcopy --strip-debug`, about 20 MB gzipped), the suite as `target/debug/brindle-e2e-suite` and a stamp (`target/e2e-bundle.txt`: commit, workspace, OS), and uploads it as `e2e-build-linux`, kept 1 day.
- Each Linux e2e job needs `e2e-build`, so a failed build skips them, and installs no toolchain: it checks out, downloads the artifact, runs `scripts/e2e-bundle unpack` (which refuses a bundle whose stamp names another commit, workspace or OS, since the suite's paths are compiled in, then extracts it with new mtimes so the harness's freshness checks pass) and runs `target/debug/brindle-e2e-suite` with the arguments `cargo test … --` took.
- The Windows e2e jobs build what they run themselves, through `cargo test`: run from such a bundle, the debug Brindle opened no working window there (the `ci-share-e2e-builds` change's design.md, "As built (2026-11-26)").
- `windows-e2e`: the suite's Windows cases on the runner's desktop, advisory, uploading `target/tmp/e2e/` as `e2e-windows` on failure.
- The archive checks run e2e cases with `BRINDLE_E2E_BIN` naming what the builds uploaded and no helper variable, so the packaged helpers are what runs (advisory; fault-switch cases skip, since the archives hold release builds):
  - `windows-e2e-archive` (after `windows`): the ConPTY host and fallback, PowerShell integration and `windows-agent-*` cases from the unpacked `brindle-windows-x64` zip, with a release `brindle-fake-acp-agent` built there and named by `BRINDLE_FAKE_ACP_AGENT`, uploading `e2e-windows-archive` on failure.
  - `e2e-archive` (after `release` and `e2e-build`): the `local-server-*`, `remote-*`, `agent-*` and `terminal-to-agent-*` cases under `scripts/with-xvfb` with `BRINDLE_REMOTE_E2E_REQUIRED=1` and the bundle's static musl `brindle-fake-acp-agent`, named by `BRINDLE_FAKE_ACP_AGENT` and copied into `remote-agent-ssh`'s container, against `brindle-linux-x64` installed through a stamped `scripts/get.sh` into a private prefix, in 3 shards (`--shard K/3` after those filters, each shard installing the archive itself; the count is in the matrix, the job name and the command; one job outgrew its 90 minutes), a failed shard uploading `e2e-archive-shard-<k>`. It is in `ci.yml` rather than `build-linux.yml` so releases don't run it.
- `e2e`: the suite under `scripts/with-xvfb` with `BRINDLE_E2E_SLOW=2`, `BRINDLE_E2E_SWITCHES_REQUIRED=1` and `BRINDLE_E2E_CLIPBOARD_REQUIRED=1`, with `xclip` installed for the clipboard cases, in 3 shards (`--shard K/3`, round-robin after filters; the count is in the matrix, the job name and the command). e2e is advisory: red on failure, not a required check. A failed shard uploads `target/tmp/e2e/` as `e2e-shard-<k>`; rerun it locally with `cargo test --test e2e -- --shard K/3`.
- Re-running a lone e2e job after the 1-day retention finds no artifact: use "Re-run all jobs", which rebuilds.

## Pins

Move the pins by hand: `COMMITLINT_VERSION` in `scripts/lint-commits` and the Rust version in `rust-toolchain.toml` (the one pin for local builds and every CI job, which run `rustup toolchain install`). A toolchain or dependency bump clears the lints it adds in the same change, since `-D warnings` turns each into a red build.

## `pr-title.yml`

`pr-title.yml` runs `scripts/lint-commits --title` on every PR's title (opened, edited, reopened, synchronized), with the script and rules taken from the base commit. It is a required check, and squash merges default to the PR title (repository settings).

On a Dependabot PR its `retitle` job (shown as "Dependabot title") runs first: it lowercases a leading `Bump` or `Update` in the subject and hands the new title to the check, since an edit made with `GITHUB_TOKEN` starts no run of its own. It is the only job with `pull-requests: write`, and it checks nothing out. On every other PR it is skipped.

## `release.yml`

`release.yml` runs release-please (`release-please-config.json`, `.release-please-manifest.json`) on every push to `main`. It keeps a release PR, `chore(release): X.Y.Z`, open: the `rust` release type bumps all six crates and only their `Cargo.lock` entries, and writes `CHANGELOG.md` with `feat`/`fix`/`perf`/`revert` sections. Before 1.0, breaking changes bump the minor version.

- Merging that PR tags `vX.Y.Z` and creates a draft release. The same run builds both platforms at the tag through the reusable workflows, signs the Windows executables (the `sign` job, below), attests build provenance (`actions/attest`, in its own `attest` job, after `sign`) for the archives and the four binaries unpacked from them, attaches the Linux archive, the Windows zip, the one-command installers (`scripts/get.sh` and `get.ps1` with `@VERSION@` stamped, as `install.sh` and `install.ps1`) and `SHA256SUMS` (which lists them), and publishes the release. The signing and attestation live in `release.yml`, not the reusable build workflows, because CI calls those too and a called workflow gets `id-token: write` only if every caller grants it. A failed build, signing or attestation leaves the draft; rerun the failed jobs.
- The `sign` job (`windows-latest`, GitHub environment `release`, restricted to `main`) unpacks the Windows zip, signs `brindle.exe` and `brindle-remote.exe` with Azure Artifact Signing (`azure/artifact-signing-action`: account `scmccart-signing`, certificate profile `public-trust`, endpoint `https://eus.codesigning.azure.net/`, timestamped by `http://timestamp.acs.microsoft.com`), checks both signatures are `Valid`, and re-uploads the re-zipped result over the `brindle-windows-x64` artifact, so `attest`, `SHA256SUMS` and the release see only signed files. It signs in with `azure/login` over OIDC as a managed identity whose federated credential trusts `repo:scmccart/brindle:environment:release`, using the environment's secrets `AZURE_CLIENT_ID`, `AZURE_TENANT_ID` and `AZURE_SUBSCRIPTION_ID`. The account, identity and role assignments are defined in the shared-infrastructure repository. CI builds are not signed.
- On release PRs (branches `release-please--…`), CI runs only `commits`, `test` and the title check. The builds and e2e jobs skip, since the code is unchanged and the release run builds again.
- release-please acts as a GitHub App (secrets `RELEASE_APP_ID` and `RELEASE_APP_PRIVATE_KEY`), because PRs opened with `GITHUB_TOKEN` trigger no workflows.
- Don't edit the crate versions or `CHANGELOG.md` by hand.

## Dependabot

Dependabot (`.github/dependabot.yml`) opens monthly PRs for the actions; Cargo gets security PRs only (its entry sets `open-pull-requests-limit: 0`), which are lockfile bumps to review against the `Cargo.lock` rule in `AGENTS.md`. Both entries set `commit-message` so subjects read `chore(deps): bump …`.

Dependabot decides the capital of `bump` itself: it copies its own last commit among the newest 100 on `main`, and with none there it reads the other commits, where a squash merge's `Co-authored-by: Name` trailer looks like a capitalised subject. So a PR can arrive as `chore(deps): Bump …`. `pr-title.yml` lowercases the title, which is the subject the squash merge keeps. The branch's own commit keeps the capital, so the `commits` job (not required) fails on that PR.

## Reading a failed run

Filter a CI log to the failure before reading it: `gh run view --log-failed | grep -E '\.\.\. FAILED|panicked at|##\[error\]'`. Name an unrelated failure's test and message, and rerun it only with the user's go-ahead.
