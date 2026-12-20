# Navi Apps Homebrew Tap

Official Navi Apps packaging for [Kiseki](https://kisekiapp.com), a gesture app
for mouse and trackpad. Requires macOS 26 or later on Apple silicon or Intel Macs.

## Install

With [Homebrew](https://brew.sh) installed:

```sh
brew install --cask naviapps/tap/kiseki
```

Open Kiseki from Applications and follow its in-app setup to allow gesture
recognition.
Homebrew installs the same signed and notarized disk image available on the
[Kiseki releases page](https://github.com/naviapps/kiseki/releases).

For plans, license activation, and purchases, see [Kiseki billing help](https://kisekiapp.com/billing).

## Updates and removal

Kiseki checks for updates through Sparkle. Homebrew marks it as `auto_updates`,
so ordinary `brew upgrade` does not also update it. To explicitly update through
Homebrew:

```sh
brew update
brew upgrade --cask --greedy naviapps/tap/kiseki
```

Before uninstalling, turn off Launch at Login in Kiseki if enabled. To free a Pro
activation, deactivate the license in Kiseki before uninstalling.
To uninstall the app while keeping its settings and Keychain license record:

```sh
brew uninstall --cask naviapps/tap/kiseki
```

To also move Kiseki's stored gesture configuration, recovery backups, preferences,
caches, cookies and saved window state to the Trash:

```sh
brew uninstall --cask --zap naviapps/tap/kiseki
```

Both commands ask a running Kiseki to quit normally so it can save pending edits.
`--zap` leaves exported preset files, the Keychain license record, macOS permission
grants and other apps' data alone. It does not deactivate a license or release an
activation. To clean up after an ordinary uninstall, use the same zap command with
`--force`. If Homebrew supports tap trust, run `brew trust --cask naviapps/tap/kiseki`
first because uninstall removes the cask's individual trust.

If you already installed Kiseki manually, keep using its built-in updater, or quit
Kiseki and remove only its application bundle before installing through Homebrew.
Do not force-install over an existing copy.

## Support

For app issues, use [Kiseki support](https://github.com/naviapps/kiseki/issues).
For billing or private account details, email support@kisekiapp.com.

## Packaging maintenance

After publishing a new stable Kiseki release, run the pin command with its exact
version, for example `mise run cask:pin -- 1.2.3`. It verifies the published
`SHA256SUMS` and versioned appcast before updating `version` and `sha256` in
`Casks/kiseki.rb`. Add `--dmg /path/to/Kiseki.dmg` to check the final local DMG's
checksum and length before updating. Review the diff and run the Tap checks.
Do not replace existing release assets. `brew livecheck --cask naviapps/tap/kiseki`
checks the latest stable release.

Run the pinned checks from this checkout with mise, Homebrew and the macOS
Xcode command-line tools.

```sh
mise trust mise.toml
mise run check
mise run lint:cask
```

If automatic tool installation is disabled in mise, run
`mise install dprint actionlint shellcheck rust` before the checks.

`check` runs formatting, workflow lint with ShellCheck, Clippy and the
verifier's fixture tests. `lint:cask` checks the local cask file with Homebrew
style. Both checks run without installing the tap or Kiseki. To run only the
Rust fixture tests, use `cargo test --locked` from the repository root.

The reusable checksum and appcast parsers and signature verifier live in the
[`sparkle-release` Rust library](https://github.com/naviapps/sdk-tooling/tree/main/crates/sparkle-release).

To verify published release metadata without downloading the disk image, use a
tap whose cask definition matches this checkout. Run `brew tap naviapps/tap` if
needed. If Homebrew requires trust, use `brew trust --cask naviapps/tap/kiseki`.
For an edited cask, the pull request workflow audits the proposed checkout.

```sh
(
  export HOMEBREW_NO_AUTO_UPDATE=1
  cask=naviapps/tap/kiseki
  tap_dir=$(brew --repository naviapps/tap) || exit
  cmp ./Casks/kiseki.rb "$tap_dir/Casks/kiseki.rb" || exit
  cask_info=$(brew info --json=v2 --cask "$cask") || exit
  printf '%s\n' "$cask_info" |
    mise run cask:verify
)
```

To check the disk image too, add `--dmg /path/to/Kiseki.dmg` to the last
command. To audit and cache the disk image for the same cask, run:

```sh
HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_DEVELOPER=1 \
  brew audit --strict --online --skip-style --cask naviapps/tap/kiseki &&
  HOMEBREW_NO_AUTO_UPDATE=1 brew --cache --cask naviapps/tap/kiseki
```

Use the printed cache path as the `--dmg` argument.

`cask:verify` checks the published checksums and Sparkle feed for the cask's
versioned DMG. It retrieves metadata over HTTPS with response size and time
limits. `--dmg` checks the local file's checksum and length. With `--dmg`, add
`--sparkle-bundle /path/to/Kiseki.app` to verify the bundle metadata, architectures
and Sparkle signature over the DMG. Use the app from that release after verifying
its code signature.
Inspect `brew generate-zap naviapps/tap/kiseki` suggestions against the app's actual storage
before changing cleanup paths: name matches can include QA apps, tests and CI
workers. Keep paths specific to the production bundle ID; do not use bundle-prefix
wildcards, remove shared directories or delete Keychain records with a script.

The [Cask workflow](.github/workflows/cask.yml) checks the disk image's notarization
and Gatekeeper acceptance before installing. Homebrew checks the cached DMG against
the cask SHA-256 during installation. The workflow then checks the installed
bundle's signature and Gatekeeper acceptance. One Rust verification step checks
the published checksums, appcast and Sparkle signature against the original DMG
and installed bundle before the cleanup tests.
On disposable GitHub-hosted runners, that same verification step checks the
cleanup list and seeds fixtures once the release checks pass. Ordinary uninstall
must preserve all fixtures. Zap must remove only the reviewed production paths.
The verifier refuses existing or symlinked
fixture destinations and never launches Kiseki. Do not run zap against an existing
installation as a packaging test.
The MIT license covers this tap's packaging metadata and verification tool. See
the [Kiseki terms](https://kisekiapp.com/terms) for the application.
