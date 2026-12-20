use std::{fs, process::Command};

fn verifier() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kiseki-cask-release-checker"));
    command.env_remove("RUNNER_TEMP");
    command
}

#[test]
fn help_and_missing_or_malformed_options_use_the_cli_contract() {
    let help = verifier().arg("--help").output().unwrap();
    assert!(help.status.success());
    let stdout = String::from_utf8(help.stdout).unwrap();
    for expected in [
        "standard input",
        "--pin",
        "--dmg",
        "--sparkle-bundle",
        "--cleanup-fixtures",
        "--seed-cleanup-fixtures",
    ] {
        assert!(stdout.contains(expected));
    }
    for (arguments, message) in [
        (vec!["--cask-info", "cask.json"], "Unrecognized argument"),
        (vec!["--dmg", "--sparkle-bundle"], "requires a path"),
        (vec!["--pin"], "stable Kiseki version"),
        (vec!["--pin", "v1.2.3"], "stable Kiseki version"),
        (vec!["--pin", "1.2.3-beta.1"], "stable Kiseki version"),
        (vec!["--pin", "1.2.3", "--dmg"], "--dmg requires a path"),
        (
            vec!["--pin", "1.2.3", "--sparkle-bundle", "Kiseki.app"],
            "--pin takes a version and optional --dmg PATH",
        ),
        (
            vec!["--sparkle-bundle", "Kiseki.app"],
            "Sparkle signature verification requires a local DMG",
        ),
        (
            vec!["--cleanup-fixtures"],
            "--cleanup-fixtures requires one stage",
        ),
        (
            vec!["--cleanup-fixtures", "unknown"],
            "--cleanup-fixtures requires one stage",
        ),
        (
            vec!["--cleanup-fixtures", "verify-uninstall", "verify-zap"],
            "--cleanup-fixtures requires one stage",
        ),
        (
            vec!["--cleanup-fixtures", "seed"],
            "--cleanup-fixtures requires one stage",
        ),
    ] {
        let result = verifier().args(arguments).output().unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(String::from_utf8(result.stderr).unwrap().contains(message));
    }
}

#[test]
fn cleanup_seed_checks_the_runner_before_writing_to_home_or_temp() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path().join("home");
    let runner = directory.path().join("runner");
    let cask = directory.path().join("cask.json");
    fs::create_dir(&runner).unwrap();
    fs::write(
        &cask,
        r#"{"casks":[{"full_token":"naviapps/tap/kiseki","version":"1.0.0"}]}"#,
    )
    .unwrap();
    let result = verifier()
        .stdin(fs::File::open(cask).unwrap())
        .arg("--seed-cleanup-fixtures")
        .env("HOME", &home)
        .env("RUNNER_TEMP", &runner)
        .env("RUNNER_ENVIRONMENT", "self-hosted")
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(result.stderr).unwrap().trim(),
        "Requires a disposable runner",
    );
    assert!(!home.exists());
    assert_eq!(runner.read_dir().unwrap().count(), 0);
}

#[test]
fn invalid_release_input_leaves_cleanup_fixtures_unwritten() {
    let root = tempfile::tempdir().unwrap();
    let cask_info = root.path().join("cask.json");
    let home = root.path().join("home");
    for (info, error) in [
        ("", "Could not parse Homebrew cask JSON"),
        ("{", "Could not parse Homebrew cask JSON"),
        ("{}", "Expected one Homebrew cask in brew info JSON"),
        (
            r#"{"casks":[{"full_token":"example/tap/kiseki","version":"1.0.0"}]}"#,
            "Expected the naviapps/tap/kiseki cask",
        ),
        (
            r#"{"casks":[{"full_token":"naviapps/tap/kiseki","version":"1.0.0","artifacts":[]}]}"#,
            "Expected one explicit cask cleanup list",
        ),
    ] {
        fs::write(&cask_info, info).unwrap();
        let result = verifier()
            .stdin(fs::File::open(&cask_info).unwrap())
            .arg("--seed-cleanup-fixtures")
            .env("HOME", &home)
            .env("RUNNER_TEMP", root.path())
            .env("RUNNER_ENVIRONMENT", "github-hosted")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(String::from_utf8(result.stderr).unwrap().starts_with(error));
        assert!(!home.exists());
        assert!(!root.path().join("exported-gestures.kiseki").exists());
    }
}
