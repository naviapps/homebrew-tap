# Maintaining the tap

## Local checks

On macOS, install mise, Homebrew and the Xcode command-line tools. Review
`mise.toml`, then run from this checkout:

```sh
mise trust mise.toml
mise install --include-task-tools
mise run check
mise run lint:cask
```

These check formatting, workflows, Clippy, verifier fixtures and cask style
without installing the tap or app. Use `mise run format` to apply formatting.

## Pin a stable release

After publishing a stable Kiseki release, pass its exact version without the
`v` prefix and the final DMG to `cask:pin`.

```sh
mise run cask:pin -- X.Y.Z --dmg /absolute/path/to/Kiseki.dmg
git diff -- Casks/kiseki.rb
```

The pin command checks the published `SHA256SUMS` and versioned appcast before
updating the cask's version and SHA-256. The optional `--dmg` checks the local
file's checksum and length. Publish changed artifacts under a new release
version to preserve existing release assets and pins.

Review the diff, run the [local checks](#local-checks), and use
[Cask CI](#cask-ci) to validate the proposed cask before advertising the update.

## Verify a published cask

Run `brew tap naviapps/tap` if needed and
`brew trust --cask naviapps/tap/kiseki` if Homebrew requires trust.

```sh
mise run cask:verify-tapped
```

The task compares the tapped cask with this checkout, then checks the DMG URL
and checksum reported by Homebrew against the exact release and verifies the
versioned appcast. The task disables Homebrew's automatic update. If the cask
files differ, confirm this checkout contains the current published cask, run
`brew update` to refresh the installed tap, and rerun the task.

Use `brew livecheck --cask naviapps/tap/kiseki` to check for a newer stable
release.

To verify the DMG's checksum and length too, append
`-- --dmg /path/to/Kiseki.dmg` to `mise run cask:verify-tapped`. If you need a
local copy of the disk image, audit the cask with Homebrew and use the printed
cache path.

```sh
HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_DEVELOPER=1 \
  brew audit --strict --online --skip-style --cask naviapps/tap/kiseki &&
  HOMEBREW_NO_AUTO_UPDATE=1 brew --cache --cask naviapps/tap/kiseki
```

With `--dmg`, add `--sparkle-bundle /path/to/Kiseki.app` to check the bundle
metadata, executable architectures, and Sparkle signature over the DMG. Use the
app from the same release after verifying its macOS code signature. Run
`mise run cask:verify -- --help` for verifier options.

## Cask CI

The [Cask workflow](.github/workflows/cask.yml) runs on a disposable macOS host.
It audits the checkout, verifies the DMG and installed app (checksum, signatures,
notarization and Gatekeeper), then checks removal with isolated fixtures.

Run cleanup checks only on a disposable runner. Ordinary uninstall must keep
every fixture. Zap must trash only the
[reviewed production paths](src/cleanup_fixtures.rs). Review `brew generate-zap`
suggestions against actual app storage. Preserve QA data, exported presets,
shared directories and the Keychain.
