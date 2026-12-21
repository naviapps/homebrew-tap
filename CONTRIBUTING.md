# Maintaining the tap

## Local checks

Work from the tap checkout on macOS with mise, Homebrew, and the Xcode command-line
tools. Run `mise trust mise.toml` once. `mise install` prepares Rust for the
release commands. If mise tool auto-installation is disabled, run
`mise install --include-task-tools` to also prepare the check and format tools.

```sh
mise run check
mise run lint:cask
```

`check` covers formatting, offline workflow lint with Arbitre and ShellCheck,
Clippy, and Rust fixture tests.
`lint:cask` checks the local cask's Homebrew style. Both run without installing
the tap or Kiseki. Use `mise run format` to format the checkout, or
`mise exec -- cargo test --locked` to run just the verifier tests.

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

The [Cask workflow](.github/workflows/cask.yml) audits the proposed checkout on a
disposable GitHub-hosted macOS runner. It checks DMG notarization and Gatekeeper
acceptance, installs into a temporary app directory with checksum enforcement,
and verifies the installed bundle's code signature, Gatekeeper acceptance, and
Sparkle signature over the DMG.

The workflow uses `--seed-cleanup-fixtures` after release verification and
`--cleanup-fixtures verify-uninstall` and `--cleanup-fixtures verify-zap` after
each removal. Ordinary uninstall must preserve every fixture. Zap must trash
only the [reviewed production paths](src/cleanup_fixtures.rs), preserving QA paths and
exported presets. Run cleanup tests on the disposable runner. Review suggestions
from `brew generate-zap naviapps/tap/kiseki` against the app's actual storage
and use explicit production paths that leave shared directories and the
Keychain intact.
