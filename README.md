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

After publishing a new stable Kiseki release, update `version` and `sha256` in
`Casks/kiseki.rb` using the final, stapled public DMG. Keep a versioned URL and
verify it against the published `SHA256SUMS`. Do not replace existing release
assets. `brew livecheck --cask naviapps/tap/kiseki` checks the latest stable release.

Run the pinned checks from this checkout with mise, Homebrew and the macOS
Xcode command-line tools:

```sh
mise trust mise.toml
mise install dprint actionlint shellcheck rust
mise run check
mise run lint:cask
```

`check` runs formatting, workflow lint, Clippy and the verifier's fixture tests.
Cargo uses the checked-in lockfile and downloads dependencies on first use.
The verifier's tests cover the Ed25519 signature, disk image and enclosure metadata.
Neither task needs the tap or Kiseki installed.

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
    mise run cask:verify -- --cask-info /dev/stdin --verify-appcast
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

`cask:verify` runs the pinned Rust verifier. It retrieves the checksums and appcast
over HTTPS, including redirects, and enforces response size and time limits.
`--verify-appcast` checks the same tag's Sparkle feed against the release manifest
and verifies that its update points to the Cask's versioned DMG. With `--dmg`, it
also compares the downloaded file size with the update enclosure. Omit both
options to check the cask's release URL and published checksum alone.
With `--dmg`, add `--sparkle-bundle /path/to/Kiseki.app` to match the appcast
version and build to the bundle before verifying the update signature. Use an
app from the same release whose code signature has been verified. The Rust verifier
checks the Ed25519 signature against the original DMG bytes.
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
On disposable GitHub-hosted runners, it checks that ordinary uninstall preserves
fixture data and zap removes only reviewed production paths. It refuses existing
or symlinked fixture destinations and never launches Kiseki. Do not run zap
against an existing installation as a packaging test.
This repository contains packaging metadata only. Its MIT license does not apply
to the Kiseki application, which is covered by [its own terms](https://kisekiapp.com/terms).
