# Spec Delta

## ADDED Requirements

### Requirement: WinGet manifest for the signed zip
A release run SHALL write the WinGet manifest from the Windows zip it publishes, after its executables are signed, validate it with `winget validate`, and upload it as a workflow artifact of the run. It SHALL NOT attach the manifest to the release.

#### Scenario: Manifest matches the published zip
- **WHEN** release 0.5.0 is published and a maintainer downloads the run's WinGet manifest
- **THEN** its `PackageVersion` is 0.5.0, its `InstallerUrl` is the release's zip asset, and its `InstallerSha256` equals the SHA-256 `SHA256SUMS` lists for that zip

#### Scenario: Manifest fails validation
- **WHEN** `winget validate` rejects the manifest, or its hash isn't the signed zip's
- **THEN** the release run fails and the release stays a draft

## MODIFIED Requirements

### Requirement: Release assets
Each release SHALL carry these assets, built from the tagged commit:
- `brindle-<version>-x86_64-unknown-linux-gnu.tar.gz`, holding `brindle`, `brindle-remote-linux-x86_64`, `uninstall.sh`, `LICENSE-MIT` and `LICENSE-APACHE` in a top-level `brindle-<version>-x86_64-unknown-linux-gnu/` directory;
- `brindle-<version>-x86_64-pc-windows-msvc.zip`, as the desktop-integration capability describes it;
- `SHA256SUMS`, with the SHA-256 of each other asset, in the format `sha256sum -c` reads.

#### Scenario: Verify a download
- **WHEN** a user downloads a release's archives and its `SHA256SUMS` and runs `sha256sum -c SHA256SUMS`
- **THEN** every archive checks out

#### Scenario: Run from the Linux archive
- **WHEN** a user unpacks the Linux archive and runs `brindle --version` from it
- **THEN** it prints the release's version, and a remote profile from that binary deploys the helper found beside it

#### Scenario: No WinGet manifest asset
- **WHEN** a release is published
- **THEN** none of its assets is a WinGet manifest
