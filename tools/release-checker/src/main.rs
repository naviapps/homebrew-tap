#![forbid(unsafe_code)]

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

mod bundle;
mod cleanup;
mod command;
mod release;

const USAGE: &str = "Usage: kiseki-cask-release-checker --cask-info PATH [--dmg PATH [--sparkle-bundle PATH]] [--seed-cleanup-fixtures]\n\
       kiseki-cask-release-checker --cleanup-fixtures STAGE\n\n\
Verify the cask, checksums and appcast against one versioned release.\n\n\
  --cask-info PATH       JSON from brew info --json=v2 --cask naviapps/tap/kiseki\n\
  --dmg PATH             Also verify an already downloaded DMG\n\
  --sparkle-bundle PATH  Check the app bundle and verify its Sparkle signature. Requires --dmg.\n\
  --seed-cleanup-fixtures  Seed fixtures after release verification on a disposable runner\n\
  --cleanup-fixtures    Check fixtures with verify-uninstall or verify-zap";

struct Arguments {
    cask_info: PathBuf,
    dmg: Option<PathBuf>,
    bundle: Option<PathBuf>,
    seed_cleanup_fixtures: bool,
}

enum Invocation {
    Help,
    VerifyRelease(Arguments),
    Cleanup(cleanup::Stage),
}

fn parse_arguments(
    mut args: std::iter::Peekable<impl Iterator<Item = OsString>>,
) -> Result<Invocation, String> {
    if args
        .next_if(|argument| argument == "--cleanup-fixtures")
        .is_some()
    {
        let stage = args.next().as_deref().and_then(cleanup::Stage::parse);
        return match (stage, args.next()) {
            (Some(stage), None) => Ok(Invocation::Cleanup(stage)),
            _ => Err("--cleanup-fixtures requires one stage".into()),
        };
    }

    let mut cask_info = None;
    let mut dmg = None;
    let mut bundle = None;
    let mut seed_cleanup_fixtures = false;
    while let Some(argument) = args.next() {
        if argument == "-h" {
            return Ok(Invocation::Help);
        }
        let Some(arg) = argument.to_str() else {
            return Err(format!("Unrecognized argument: {:?}", argument));
        };
        if arg == "--seed-cleanup-fixtures" {
            seed_cleanup_fixtures = true;
            continue;
        }
        let (name, inline) = arg
            .split_once('=')
            .map_or((arg, None), |(name, value)| (name, Some(value)));
        let target = match name {
            "--help" if inline.is_none() => return Ok(Invocation::Help),
            "--cask-info" => &mut cask_info,
            "--dmg" => &mut dmg,
            "--sparkle-bundle" => &mut bundle,
            _ => return Err(format!("Unrecognized argument: {arg}")),
        };
        let path = inline
            .map(OsString::from)
            .or_else(|| args.next_if(|next| !next.as_encoded_bytes().starts_with(b"-")))
            .ok_or_else(|| format!("{name} requires a path"))?;
        *target = Some(PathBuf::from(path));
    }
    if bundle.is_some() && dmg.is_none() {
        return Err("Sparkle signature verification requires a local DMG".into());
    }
    Ok(Invocation::VerifyRelease(Arguments {
        cask_info: cask_info.ok_or("pass --cask-info")?,
        dmg,
        bundle,
        seed_cleanup_fixtures,
    }))
}

fn read_cask(path: &Path) -> Result<serde_json::Value, String> {
    let data =
        fs::read(path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    serde_json::from_slice(&data)
        .map_err(|error| format!("Could not parse Homebrew cask JSON: {error}"))
}

fn run(arguments: Arguments) -> Result<(), String> {
    let info = read_cask(&arguments.cask_info)?;
    let cask = release::VersionedCask::read(&info)?;
    let cleanup = arguments
        .seed_cleanup_fixtures
        .then(|| cleanup::FixturePaths::for_seed(cask.entry))
        .transpose()?;
    let version = cask.version;
    let bundle = arguments
        .bundle
        .as_deref()
        .map(|app| bundle::verify(app, &cask, command::architectures))
        .transpose()?;
    let image = arguments.dmg.as_deref().map(|path| release::LocalImage {
        path,
        bundle: bundle.as_ref(),
    });
    let artifact = if image.is_some() {
        " and local DMG"
    } else {
        ""
    };
    let digest = release::verify(cask, image, command::download)?;
    println!("Verified Kiseki {version} cask{artifact} against published SHA256SUMS ({digest}).");
    println!(
        "Verified published {} checksum and release metadata.",
        release::APPCAST
    );
    if bundle.is_some() {
        println!("Verified supplied Kiseki {version} bundle metadata and universal executable.");
        println!(
            "Verified the Sparkle update signature over the DMG using the supplied bundle's public key."
        );
    }
    if let Some(cleanup) = cleanup {
        cleanup.seed()?;
    }
    Ok(())
}

fn finish(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let args = env::args_os().skip(1).peekable();
    match parse_arguments(args) {
        Ok(Invocation::VerifyRelease(arguments)) => finish(run(arguments)),
        Ok(Invocation::Cleanup(stage)) => finish(cleanup::run(stage)),
        Ok(Invocation::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{USAGE}\n{error}");
            ExitCode::from(2)
        }
    }
}
