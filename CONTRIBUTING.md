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

Neither check installs the tap or the app. Use `mise run format` to apply
formatting.

## Publish a new version

1. Publish the stable Kiseki release.
2. Pin its version, without the `v` prefix:

   ```sh
   mise run cask:pin -- X.Y.Z --dmg /absolute/path/to/Kiseki.dmg
   ```

   This checks the published `SHA256SUMS` and appcast before it updates the
   cask. The optional `--dmg` also checks your local file.
3. Review the diff, run the [local checks](#local-checks) and push.
4. Wait for the [Cask workflow](.github/workflows/cask.yml) to pass before you
   announce the update.

Never replace a published DMG. If it has to change, publish a new version.

## Verify the published cask

```sh
brew tap naviapps/tap
mise run cask:verify-tapped
```

This checks that the tapped cask equals the one in this checkout, and that its
URL, checksum and appcast match the release. If the cask files differ, update
this checkout, run `brew update` and try again. If Homebrew asks you to trust the
cask, run `brew trust --cask naviapps/tap/kiseki`.

Append `-- --dmg /path/to/Kiseki.dmg` to check a downloaded DMG too, and
`--sparkle-bundle /path/to/Kiseki.app` to check its Sparkle signature with the
app of the same release. Verify the code signature of that app first.

## Cask workflow

The workflow audits the cask, verifies the DMG and the installed app, and checks
removal with test files on a disposable macOS runner. Run the removal check only
there.

An ordinary uninstall must keep every test file. Zap must move only the
[listed paths](src/cleanup_fixtures.rs) to the Trash, and never exported presets,
shared directories or the Keychain.
