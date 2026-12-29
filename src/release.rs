use serde_json::Value;
use sha2::{Digest, Sha256};
use sparkle_release::{
    ArtifactError, Enclosure, MAXIMUM_APPCAST_BYTES, format_sha256, parse_sha256,
    parse_sha256sum_line,
};
use std::{fs::File, path::Path};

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
        let entry = cask_entry(info)?;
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

fn cask_entry(info: &Value) -> Result<&Value, String> {
    let Some([entry @ Value::Object(_)]) = info["casks"].as_array().map(Vec::as_slice) else {
        return Err("Expected one Homebrew cask in brew info JSON".into());
    };
    if entry["full_token"].as_str() != Some("naviapps/tap/kiseki") {
        return Err("Expected the naviapps/tap/kiseki cask".into());
    }
    Ok(entry)
}

fn manifest_digests(contents: &[u8]) -> Result<([u8; 32], [u8; 32]), String> {
    let malformed = "Malformed published SHA256SUMS entry";
    let contents = str::from_utf8(contents).map_err(|_| malformed)?;
    let mut dmg = ([0; 32], 0);
    let mut appcast = ([0; 32], 0);
    for line in contents.lines() {
        let (digest, name) = parse_sha256sum_line(line).ok_or(malformed)?;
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

fn image_error(path: &Path, error: ArtifactError) -> String {
    match error {
        ArtifactError::Read(error) => format!("Could not read {}: {error}", path.display()),
        ArtifactError::Checksum => "Local DMG checksum differs from published SHA256SUMS".into(),
        ArtifactError::Length => {
            "Local DMG length differs from the published appcast enclosure".into()
        }
        ArtifactError::SignatureMismatch => {
            "The Sparkle signature does not match the DMG and bundle public key".into()
        }
        error => error.to_string(),
    }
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
        .filter(|text| parse_sha256(text).is_some())
        .ok_or("Cask must declare a lowercase SHA-256 digest")?;
    verify_release(version, Some(expected_digest), image, download)
}

pub(crate) fn verify_release(
    version: &str,
    expected_digest: Option<&str>,
    image: Option<LocalImage<'_>>,
    mut download: impl FnMut(&str, &str, usize) -> Result<Vec<u8>, String>,
) -> Result<String, String> {
    let release = release_directory(version);
    let manifest = download(&release, MANIFEST, MAXIMUM_MANIFEST_BYTES)?;
    let (digest, appcast_digest) = manifest_digests(&manifest)?;
    let digest = format_sha256(&digest);
    if expected_digest.is_some_and(|expected| expected != digest) {
        return Err("Cask checksum differs from published SHA256SUMS".into());
    }
    let contents = download(&release, APPCAST, MAXIMUM_APPCAST_BYTES)?;
    if Sha256::digest(&contents).as_slice() != appcast_digest {
        return Err("Published appcast.xml checksum differs from SHA256SUMS".into());
    }
    let enclosure = Enclosure::parse(&contents, version, &dmg_url(version))
        .map_err(|error| format!("Could not verify published {APPCAST}: {error}"))?;
    if !positive_decimal(enclosure.build()) {
        return Err(format!(
            "Could not verify published {APPCAST}: Appcast must contain one numeric Sparkle build number"
        ));
    }
    if let Some(image) = image {
        let key = image
            .bundle
            .map(|bundle| bundle.sparkle_key(enclosure.build()))
            .transpose()?;
        let file = File::open(image.path)
            .map_err(|error| image_error(image.path, ArtifactError::Read(error)))?;
        match key {
            Some(key) => enclosure.verify_signed_artifact(file, key, Some(&digest)),
            None => enclosure.verify_checksum(file, &digest),
        }
        .map_err(|error| {
            let error = image_error(image.path, error);
            if key.is_some() {
                format!("Sparkle update signature verification failed: {error}")
            } else {
                error
            }
        })?;
    }
    Ok(digest)
}

#[cfg(test)]
mod tests;
