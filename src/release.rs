use appcast::{Appcast, MAX_APPCAST_BYTES, PublicKey, Release};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

use crate::bundle::Metadata;

pub(crate) const DMG: &str = "Kiseki.dmg";
pub(crate) const APPCAST: &str = "appcast.xml";
pub(crate) const MANIFEST: &str = "SHA256SUMS";
const RELEASES: &str = "https://github.com/naviapps/kiseki/releases/download";
const MAXIMUM_MANIFEST_BYTES: usize = 64 * 1024;

pub(crate) struct VersionedCask<'a> {
    pub(crate) entry: &'a Value,
    pub(crate) version: &'a str,
}

impl<'a> VersionedCask<'a> {
    pub(crate) fn read(info: &'a Value) -> Result<Self, String> {
        let Some([entry @ Value::Object(_)]) = info["casks"].as_array().map(Vec::as_slice) else {
            return Err("Expected one Homebrew cask in brew info JSON".into());
        };
        if entry["full_token"].as_str() != Some("naviapps/tap/kiseki") {
            return Err("Expected the naviapps/tap/kiseki cask".into());
        }
        let version = entry["version"]
            .as_str()
            .filter(|text| version_number(text))
            .ok_or("Expected a stable Kiseki version in X.Y.Z form")?;
        Ok(Self { entry, version })
    }
}

pub(crate) struct LocalImage<'a> {
    pub(crate) path: &'a Path,
    pub(crate) bundle: Option<&'a Metadata>,
}

pub(crate) fn decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

pub(crate) fn version_number(text: &str) -> bool {
    text.splitn(3, '.')
        .filter(|part| *part == "0" || positive_decimal(part))
        .count()
        == 3
}

fn positive_decimal(text: &str) -> bool {
    !text.starts_with('0') && decimal(text)
}

pub(crate) fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn manifest_digests(contents: &[u8]) -> Result<(&str, &str), String> {
    let malformed = "Malformed published SHA256SUMS entry";
    let contents = str::from_utf8(contents).map_err(|_| malformed)?;
    let mut dmg = ("", 0);
    let mut appcast = ("", 0);
    for line in contents.lines() {
        let (digest, name) = line
            .split_once("  ")
            .filter(|(digest, name)| is_sha256(digest) && !name.is_empty())
            .ok_or(malformed)?;
        let record = match name {
            DMG => &mut dmg,
            APPCAST => &mut appcast,
            _ => continue,
        };
        record.0 = digest;
        record.1 += 1;
    }
    let one = |(digest, count), name| {
        (count == 1)
            .then_some(digest)
            .ok_or_else(|| format!("Published SHA256SUMS must contain exactly one {name} entry"))
    };
    Ok((one(dmg, DMG)?, one(appcast, APPCAST)?))
}

fn read_release(appcast: &[u8], version: &str) -> Result<Release, String> {
    let appcast = Appcast::read(appcast).map_err(|error| error.to_string())?;
    let [release] = appcast.releases() else {
        return Err("expected one release".into());
    };
    let problem = if !positive_decimal(release.build().as_str()) {
        "expected a numeric build number"
    } else if release.version() != version {
        "expected the version of the cask"
    } else if release.channel().is_some() {
        "expected a release on the default channel"
    } else if release.url() != Some(&dmg_url(version)) {
        "expected the URL of the DMG"
    } else if release.length().is_none() {
        "expected the length of the DMG"
    } else if release.signature().is_none() {
        "expected a Sparkle signature"
    } else {
        return Ok(release.clone());
    };
    Err(problem.into())
}

fn verify_image(image: &LocalImage<'_>, release: &Release, digest: &str) -> Result<(), String> {
    let path = image.path;
    let read_error = |error: io::Error| format!("Could not read {}: {error}", path.display());
    let length = fs::metadata(path).map_err(read_error)?.len();
    if release.length() != Some(length) {
        return Err("Local DMG length differs from the published appcast enclosure".into());
    }
    let contents = fs::read(path).map_err(read_error)?;
    if sha256(&contents) != digest {
        return Err("Local DMG checksum differs from published SHA256SUMS".into());
    }
    if let Some(bundle) = image.bundle {
        let failed = "Sparkle update signature verification failed";
        let key: PublicKey = bundle
            .sparkle_key(release.build().as_str())?
            .parse()
            .map_err(|error| format!("{failed}: {error}"))?;
        release
            .verify(contents.as_slice(), &key)
            .map_err(|error| format!("{failed}: {error}"))?;
    }
    Ok(())
}

fn release_directory(version: &str) -> String {
    format!("{RELEASES}/v{version}")
}

pub(crate) fn dmg_url(version: &str) -> String {
    format!("{}/{DMG}", release_directory(version))
}

pub(crate) fn verify(
    VersionedCask { entry, version }: VersionedCask<'_>,
    image: Option<LocalImage<'_>>,
    download: impl FnMut(&str, &str, usize) -> Result<Vec<u8>, String>,
) -> Result<String, String> {
    if entry["url"].as_str() != Some(&dmg_url(version)) {
        return Err("Cask URL must point to Kiseki.dmg on its exact GitHub release tag".into());
    }
    let expected_digest = entry["sha256"]
        .as_str()
        .filter(|text| is_sha256(text))
        .ok_or("Cask must declare a lowercase SHA-256 digest")?;
    verify_release(version, Some(expected_digest), image, download)
}

pub(crate) fn verify_release(
    version: &str,
    expected_digest: Option<&str>,
    image: Option<LocalImage<'_>>,
    mut download: impl FnMut(&str, &str, usize) -> Result<Vec<u8>, String>,
) -> Result<String, String> {
    let directory = release_directory(version);
    let manifest = download(&directory, MANIFEST, MAXIMUM_MANIFEST_BYTES)?;
    let (digest, appcast_digest) = manifest_digests(&manifest)?;
    if expected_digest.is_some_and(|expected| expected != digest) {
        return Err("Cask checksum differs from published SHA256SUMS".into());
    }
    let contents = download(&directory, APPCAST, MAX_APPCAST_BYTES)?;
    if sha256(&contents) != appcast_digest {
        return Err("Published appcast.xml checksum differs from SHA256SUMS".into());
    }
    let release = read_release(&contents, version)
        .map_err(|error| format!("Could not verify published {APPCAST}: {error}"))?;
    if let Some(image) = image {
        verify_image(&image, &release, digest)?;
    }
    Ok(digest.to_owned())
}

#[cfg(test)]
mod tests;
