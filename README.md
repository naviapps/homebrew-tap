# Navi Apps Homebrew Tap

Install [Kiseki](https://kisekiapp.com), a mouse and trackpad gesture app, with
Homebrew. Kiseki requires macOS 26 or later on Apple silicon or Intel Macs.

## Install

Install the cask with [Homebrew](https://brew.sh).

```sh
brew install --cask naviapps/tap/kiseki
```

If Homebrew asks you to trust the cask, run `brew trust --cask naviapps/tap/kiseki`
and retry. Homebrew installs the signed and notarized disk image from the
[Kiseki releases page](https://github.com/naviapps/kiseki/releases).

To switch from a manual install, quit Kiseki and remove only the existing app
bundle before running the install command.

Open Kiseki from Applications, [set up gesture permissions](https://kisekiapp.com/getting-started#permissions)
and [try your first gesture](https://kisekiapp.com/getting-started#first-action).

## Verify the installation

```sh
brew list --cask --versions kiseki
```

This shows the version Homebrew recorded. To see the current app version,
including updates installed by Kiseki, select Kiseki in Applications and choose
**File > Get Info**.

## Update

Kiseki can update itself through Sparkle. You can also request an update through
Homebrew.

```sh
brew update
brew upgrade --cask --greedy naviapps/tap/kiseki
```

## Uninstall

Turn off **Launch at login** in Kiseki if enabled. To free a Pro activation,
deactivate the license in Kiseki before uninstalling.

An ordinary uninstall removes the app and keeps your settings and license record.

```sh
brew uninstall --cask naviapps/tap/kiseki
```

Add `--zap` to also move stored gestures, recovery backups, preferences, caches,
cookies, and saved window state to the Trash.

```sh
brew uninstall --cask --zap naviapps/tap/kiseki
```

Both commands ask Kiseki to quit normally so it can save pending edits. Zap
preserves exported presets, the Keychain license record, macOS permissions, and
other apps' data. To zap after an ordinary uninstall, add `--force`. If your
Homebrew version supports cask trust, run `brew trust --cask naviapps/tap/kiseki`
first to restore trust removed by uninstall.

## Support

Report app issues through [Kiseki support](https://github.com/naviapps/kiseki/issues).
See [billing help](https://kisekiapp.com/billing) for plans and activation, or
email [support@kisekiapp.com](mailto:support@kisekiapp.com) about private account
details.

See [Maintaining the tap](CONTRIBUTING.md) for cask updates, release verification,
and CI. The [MIT license](LICENSE) covers the tap and its verification tool. The
[Kiseki terms](https://kisekiapp.com/terms) cover the app.
