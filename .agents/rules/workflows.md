---
paths:
  - ".github/**"
  - "scripts/lint-workflows"
  - "scripts/lint-commits"
  - "scripts/package-*"
  - "scripts/e2e-bundle"
  - "scripts/get.*"
  - "release-please-config.json"
  - ".release-please-manifest.json"
  - "rust-toolchain.toml"
trigger: glob
globs: ".github/**, scripts/lint-workflows, scripts/lint-commits, scripts/package-*, scripts/e2e-bundle, scripts/get.*, release-please-config.json, .release-please-manifest.json, rust-toolchain.toml"
description: "Rules for GitHub Actions CI and release workflows, packaging and the pins they read."
---
# GitHub Actions workflows

You are editing CI or release plumbing. `docs/reference/ci.md` lists every job, what it checks and what it uploads; keep it in step with the change.

- Run `scripts/lint-workflows` (actionlint and shellcheck, through Docker) before committing. Name the script in commands, not `.github/` paths: this repo's worktree guard refuses some commands that name `.github`.
- `build-linux.yml` and `build-windows.yml` are called by both `ci.yml` and `release.yml`. A called workflow gets no permission its caller didn't grant, and GitHub checks that when the workflow loads, even for a job that would be skipped. So anything that needs `id-token: write`, `attestations: write` or `contents: write` goes in `release.yml`'s own jobs (`attest`, `publish`), not in the reusable workflows. The called workflows set no concurrency group, since one matching the caller's would cancel it.
- Give each job only the permissions it uses, at job level; the workflow's own stays `contents: read`.
- Pass `${{ }}` values a script reads through `env:`, never inline in `run:`.
- Cite GitHub's docs, or the action's README or `action.yml`, for any claim about permissions, triggers or an action's inputs. Don't rely on memory: actions move major versions often.
- The archives' contents steps ("Release archive contents", "Release zip contents") fail unless an archive holds exactly its expected files: a file added to a package is added to its list, and the fake ACP agent never is.
- Only `pr-title.yml` is a required check; e2e jobs are advisory, and docs-only pull requests skip CI through `paths-ignore`. A shard count lives in the matrix, the job name and the command together.
- Move the pins by hand (`COMMITLINT_VERSION` in `scripts/lint-commits`, the Rust version in `rust-toolchain.toml`), and clear the lints a bump adds in the same change. Don't edit the crate versions or `CHANGELOG.md` by hand: release-please owns them.
- `release.yml`'s build, attest and publish jobs run only when release-please creates a release. Say in the PR what that leaves untested, and what to check after the next release.
