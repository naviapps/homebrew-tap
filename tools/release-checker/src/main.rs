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

const CASK_INFO_FILE: &str = "kiseki-cask.json";

const USAGE: &str = "Usage: kiseki-cask-release-checker [--cask-info PATH] [--dmg PATH] [--verify-appcast] [--sparkle-bundle PATH]\n\
       kiseki-cask-release-checker --verify-installed [--dmg PATH]\n\
       kiseki-cask-release-checker --cleanup-fixtures STAGE\n\
Verify the cask against its exact public release or a disposable installation.\n\n\
  --cask-info PATH       JSON from brew info --json=v2 --cask naviapps/tap/kiseki\n\
                         Defaults to kiseki-cask.json in RUNNER_TEMP\n\
  --dmg PATH             Also verify an already downloaded DMG\n\
  --verify-appcast       Also verify the release's Sparkle appcast metadata\n\
  --sparkle-bundle PATH  Match the appcast to the signed bundle and verify the signature. Requires --dmg.\n\
  --verify-installed     Check the bundle and cask metadata in RUNNER_TEMP. With --dmg, also verify the Sparkle update.\n\
  --cleanup-fixtures    Run seed, verify-uninstall, or verify-zap for a disposable runner";

#[derive(Default)]
struct Arguments {
    cask_info: PathBuf,
    dmg: Option<PathBuf>,
    verify_appcast: bool,
    bundle: Option<PathBuf>,
}

enum Invocation {
    Help,
    VerifyRelease(Arguments),
    VerifyInstalled(Option<PathBuf>),
    Cleanup(cleanup::Stage),
}

fn parse_arguments(
    mut args: std::iter::Peekable<impl Iterator<Item = OsString>>,
    runner_temp: Option<&Path>,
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
    if args
        .next_if(|argument| argument == "--verify-installed")
        .is_some()
    {
        let dmg = match (args.next(), args.next(), args.next()) {
            (None, None, None) => None,
            (Some(flag), Some(path), None)
                if flag == "--dmg" && !path.as_encoded_bytes().starts_with(b"-") =>
            {
                Some(PathBuf::from(path))
            }
            _ => return Err("--verify-installed accepts only an optional --dmg PATH".into()),
        };
        return Ok(Invocation::VerifyInstalled(dmg));
    }

    let mut arguments = Arguments::default();
    let mut cask_info = None;
    while let Some(argument) = args.next() {
        if argument == "-h" {
            return Ok(Invocation::Help);
        }
        let Some(arg) = argument.to_str() else {
            return Err(format!("Unrecognized argument: {:?}", argument));
        };
        let (name, inline) = arg
            .split_once('=')
            .map_or((arg, None), |(name, value)| (name, Some(value)));
        match name {
            "--help" if inline.is_none() => return Ok(Invocation::Help),
            "--cask-info" | "--dmg" | "--sparkle-bundle" => {
                let argument = inline
                    .map(OsString::from)
                    .or_else(|| args.next_if(|next| !next.as_encoded_bytes().starts_with(b"-")))
                    .ok_or_else(|| format!("{name} requires a path"))?;
                let path = PathBuf::from(argument);
                match name {
                    "--cask-info" => cask_info = Some(path),
                    "--dmg" => arguments.dmg = Some(path),
                    _ => arguments.bundle = Some(path),
                }
            }
            "--verify-appcast" if inline.is_none() => arguments.verify_appcast = true,
            _ => return Err(format!("Unrecognized argument: {arg}")),
        }
    }
    arguments.cask_info = cask_info
        .or_else(|| runner_temp.map(|root| root.join(CASK_INFO_FILE)))
        .ok_or("pass --cask-info or set RUNNER_TEMP")?;
    Ok(Invocation::VerifyRelease(arguments))
}

fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("Could not read {}: {error}", path.display()))
}

fn read_cask(path: &Path) -> Result<serde_json::Value, String> {
    serde_json::from_slice(&read_file(path)?)
        .map_err(|error| format!("Could not parse Homebrew cask JSON: {error}"))
}

fn verify_release(
    info: release::VersionedCask<'_>,
    proof: release::Proof<'_>,
) -> Result<(), String> {
    let verify_signature = matches!(proof, release::Proof::Signature(_, _));
    let verify_appcast = proof.includes_appcast();
    let artifact = if proof.includes_dmg() {
        " and local DMG"
    } else {
        ""
    };
    let version = info.version;
    let digest = release::verify(info, proof, command::download)?;
    println!("Verified Kiseki {version} cask{artifact} against published SHA256SUMS ({digest}).");
    if verify_appcast {
        println!(
            "Verified published {} checksum and release metadata.",
            release::APPCAST
        );
    }
    if verify_signature {
        println!(
            "Verified the Sparkle update signature over the DMG using the supplied bundle's public key."
        );
    }
    Ok(())
}

fn run(arguments: Arguments) -> Result<(), String> {
    let info = read_cask(&arguments.cask_info)?;
    let dmg = arguments.dmg.as_deref();
    let proof = match arguments.bundle.as_deref() {
        Some(bundle) => release::Proof::Signature(
            dmg.ok_or("Sparkle signature verification requires a local DMG")?,
            release::SigningBundle::App(bundle),
        ),
        None if arguments.verify_appcast => release::Proof::Appcast(dmg),
        None => release::Proof::Manifest(dmg),
    };
    verify_release(release::VersionedCask::read(&info)?, proof)
}

fn verify_installed(runner_temp: Option<&Path>, dmg: Option<&Path>) -> Result<(), String> {
    let root =
        runner_temp.ok_or("RUNNER_TEMP must hold the cask metadata and test app directory")?;
    let diagnose = |error| format!("Installed bundle verification failed: {error}");
    let info = read_cask(&root.join(CASK_INFO_FILE)).map_err(diagnose)?;
    let cask = release::VersionedCask::read(&info).map_err(diagnose)?;
    let metadata =
        bundle::verify_installed(root, &cask, command::architectures).map_err(diagnose)?;
    println!(
        "Verified installed Kiseki {} metadata and universal executable.",
        cask.version
    );
    if let Some(dmg) = dmg {
        verify_release(
            cask,
            release::Proof::Signature(dmg, release::SigningBundle::Metadata(&metadata)),
        )?;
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
    let runner_temp = env::var_os("RUNNER_TEMP").filter(|path| !path.is_empty());
    let runner_temp = runner_temp.as_deref().map(Path::new);
    match parse_arguments(args, runner_temp) {
        Ok(Invocation::VerifyRelease(arguments)) => finish(run(arguments)),
        Ok(Invocation::VerifyInstalled(dmg)) => {
            finish(verify_installed(runner_temp, dmg.as_deref()))
        }
        Ok(Invocation::Cleanup(stage)) => finish(cleanup::run(stage, runner_temp)),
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
