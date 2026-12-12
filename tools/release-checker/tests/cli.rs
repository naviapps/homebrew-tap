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
        "--cask-info",
        "--dmg",
        "--sparkle-bundle",
        "--cleanup-fixtures",
    ] {
        assert!(stdout.contains(expected));
    }
    for (arguments, message) in [
        (vec![], "pass --cask-info"),
        (vec!["--cask-inf", "cask.json"], "Unrecognized argument"),
        (vec!["--dmg", "--sparkle-bundle"], "requires a path"),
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
            vec!["--cleanup-fixtures", "seed", "verify-zap"],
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
    fs::create_dir(&runner).unwrap();
    let result = verifier()
        .args(["--cleanup-fixtures", "seed"])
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
fn invalid_cask_fails_before_network() {
    let root = tempfile::tempdir().unwrap();
    let cask_info = root.path().join("cask.json");
    fs::write(&cask_info, b"{}").unwrap();
    let result = verifier()
        .arg("--cask-info")
        .arg(&cask_info)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(result.stderr).unwrap().trim(),
        "Expected one Homebrew cask in brew info JSON",
    );
}
