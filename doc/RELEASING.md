# Releasing

The version bump and release pipeline follow the same pattern as darksoulseek.

## Single source of truth

`VERSION` at the repo root is the only version to edit. `yarn sync:version` propagates it to:

- `package.json`
- `src-tauri/tauri.conf.json`
- `src-tauri/Cargo.toml` (`[package] version`)
- `src-tauri/Cargo.lock` (the `yupload` package)

`yarn check:version` fails when any of them disagrees with `VERSION`. It runs in CI and in `yarn verify`.

## Shipping a release

1. Edit `VERSION` (`X.Y.Z`, or `X.Y.Z-N` for a prerelease: the Windows installer accepts nothing else), run `yarn sync:version`, and update `CHANGELOG.md`.
2. Write `.github/release-notes/<tag>.md` (for example `.github/release-notes/v0.4.0.md`). The publish job uses this
   file when it exists; otherwise it generates notes from the GitHub commits.
3. Commit the release prep: `chore: release X.Y.Z`. `yarn verify` must pass.
4. Tag the commit `v<X.Y.Z>` and push the tag:

   ```bash
   git tag v0.4.0
   git push origin v0.4.0
   ```

The `Release` workflow starts on the tag and publishes the GitHub Release. It refuses a tag that does not match
`v<VERSION>` and a missing sign-in key, runs the CI checks on that commit, builds macOS (universal) and Windows from the same commit, packages `Yupload_<version>_macOS.zip` and
`Yupload_<version>_Windows.zip`, adds `SHA256SUMS.txt`, and creates or updates the Release with the release notes.

## Rehearsing without publishing

Manual dispatch and the nightly schedule run every job except the final release creation (`publish=false`):

```bash
gh workflow run release.yml --ref master -f publish=false
```

To publish from an existing tag manually:

```bash
gh workflow run release.yml --ref master -f tag=v0.4.0 -f publish=true
```

`release-retry.yml` reruns jobs that GitHub cancelled because no runner was available, up to four times. A job that
really failed is left alone.

## Optional local arm64 runner

The macOS build runs on `macos-latest` by default. To build on this Mac instead, start the one-job runner **before**
pushing the tag or dispatching the workflow:

```bash
~/.agents/bin/release-mac-runner saint-james-fr/yupload
```

It sets the `MACOS_ARM64_RUNNER` repository variable (which selects the `release-mac` label), runs one job, and removes
the variable on exit. The repo is public, so check that the runner has exited afterwards.

## Local mirrors

```bash
yarn verify
yarn tauri build --target universal-apple-darwin
```
