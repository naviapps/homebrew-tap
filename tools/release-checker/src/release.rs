use base64::{Engine, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signature, StreamVerifier, VerifyingKey};
use roxmltree::{Document, Node};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fmt::Write, fs::File, io::Read, path::Path};

use crate::command;

pub(crate) const DMG: &str = "Kiseki.dmg";
pub(crate) const APPCAST: &str = "appcast.xml";
pub(crate) const MANIFEST: &str = "SHA256SUMS";
const RELEASES: &str = "https://github.com/naviapps/kiseki/releases/download";
const SPARKLE: &str = "http://www.andymatuschak.org/xml-namespaces/sparkle";
const MAXIMUM_MANIFEST_BYTES: usize = 64 * 1024;
const MAXIMUM_APPCAST_BYTES: usize = 1024 * 1024;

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

struct Enclosure {
    length: u64,
    signature: String,
    build: String,
}

pub(crate) enum SigningBundle<'a> {
    App(&'a Path),
    Fields(&'a HashMap<String, String>),
}

pub(crate) enum Proof<'a> {
    Manifest(Option<&'a Path>),
    Appcast(Option<&'a Path>),
    Signature(&'a Path, SigningBundle<'a>),
}

impl Proof<'_> {
    pub(crate) fn includes_appcast(&self) -> bool {
        !matches!(self, Self::Manifest(_))
    }

    pub(crate) fn includes_dmg(&self) -> bool {
        !matches!(self, Self::Manifest(None) | Self::Appcast(None))
    }
}

pub(crate) fn decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn version_number(text: &str) -> bool {
    text.splitn(3, '.')
        .filter(|part| *part == "0" || positive_decimal(part))
        .count()
        == 3
}

fn positive_decimal(text: &str) -> bool {
    !text.starts_with('0') && decimal(text)
}

fn lowercase_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn cask_entry(info: &Value) -> Result<&Value, String> {
    let Some([entry @ Value::Object(_)]) = info["casks"].as_array().map(Vec::as_slice) else {
        return Err("Expected one Homebrew cask in brew info JSON".into());
    };
    if entry["full_token"].as_str() != Some("naviapps/tap/kiseki") {
        return Err("Expected the naviapps/tap/kiseki cask".into());
    }
    Ok(entry)
}

fn manifest_digests(
    contents: &[u8],
    include_appcast: bool,
) -> Result<(&str, Option<&str>), String> {
    let malformed = "Malformed published SHA256SUMS entry";
    let contents = str::from_utf8(contents).map_err(|_| malformed)?;
    let mut dmg = ("", 0);
    let mut appcast = ("", 0);
    for line in contents.lines() {
        let (digest, name) = line.split_once("  ").ok_or(malformed)?;
        if !lowercase_sha256(digest) || name.is_empty() {
            return Err(malformed.into());
        }
        let record = match name {
            DMG => &mut dmg,
            APPCAST if include_appcast => &mut appcast,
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
    let dmg = one(dmg, DMG)?;
    let appcast = include_appcast.then(|| one(appcast, APPCAST)).transpose()?;
    Ok((dmg, appcast))
}

fn plain(node: Node<'_, '_>, name: &str) -> bool {
    node.is_element()
        && node.tag_name().name() == name
        && node.tag_name().namespace().is_none_or(str::is_empty)
}

fn only_child<'a, 'input>(
    node: Node<'a, 'input>,
    condition: impl Fn(Node<'a, 'input>) -> bool,
) -> Option<Node<'a, 'input>> {
    let mut matches = node.children().filter(|node| condition(*node));
    match (matches.next(), matches.next()) {
        (Some(child), None) => Some(child),
        _ => None,
    }
}

fn leading_text(node: Node<'_, '_>) -> String {
    node.children()
        .take_while(|child| !child.is_element())
        .filter(Node::is_text)
        .filter_map(|child| child.text())
        .collect()
}

fn appcast_enclosure(contents: &[u8], version: &str, url: &str) -> Result<Enclosure, String> {
    let malformed = "Malformed published appcast.xml";
    let text = str::from_utf8(contents).map_err(|_| malformed)?;
    if text.contains("<!DOCTYPE") {
        return Err("Published appcast.xml must not contain a document type declaration".into());
    }
    let feed = Document::parse(text).map_err(|_| malformed)?;
    let root = feed.root_element();
    let channel = only_child(root, |node| plain(node, "channel"))
        .filter(|_| plain(root, "rss"))
        .ok_or("Published appcast.xml must contain one RSS channel")?;
    let item = only_child(channel, |node| plain(node, "item"))
        .ok_or("Published appcast.xml must contain one release item")?;
    if only_child(item, |node| {
        node.has_tag_name((SPARKLE, "shortVersionString"))
    })
    .is_none_or(|node| leading_text(node) != version)
    {
        return Err(format!(
            "Appcast marketing version must match cask version {version}"
        ));
    }
    let build = only_child(item, |node| node.has_tag_name((SPARKLE, "version")))
        .map(leading_text)
        .filter(|value| positive_decimal(value))
        .ok_or("Appcast must contain one numeric Sparkle build number")?;
    let enclosure = only_child(item, |node| plain(node, "enclosure"))
        .filter(|node| node.attribute("url") == Some(url))
        .ok_or("Appcast must reference Kiseki.dmg on its exact GitHub release tag")?;
    let signature = enclosure
        .attribute((SPARKLE, "edSignature"))
        .unwrap_or("")
        .trim();
    if signature.is_empty() {
        return Err("Appcast must include Sparkle update signature metadata".into());
    }
    let length = enclosure
        .attribute("length")
        .filter(|value| positive_decimal(value))
        .and_then(|value| value.parse().ok())
        .ok_or("Appcast must declare a positive disk-image length")?;
    Ok(Enclosure {
        length,
        signature: signature.into(),
        build,
    })
}

fn hex_digest(digest: &[u8]) -> String {
    let mut text = String::with_capacity(digest.len() * 2);
    for byte in digest {
        write!(text, "{byte:02x}").expect("writing to a String succeeds");
    }
    text
}

fn check_image(
    dmg: &Path,
    digest: &str,
    length: Option<u64>,
    mut signed_chunk: impl FnMut(&[u8]),
) -> Result<(), String> {
    let (actual, size) = File::open(dmg)
        .and_then(|mut file| {
            let mut hasher = Sha256::new();
            let mut buffer = [0; 64 * 1024];
            let mut size = 0;
            loop {
                let count = file.read(&mut buffer)?;
                if count == 0 {
                    return Ok((hasher.finalize(), size));
                }
                let chunk = &buffer[..count];
                hasher.update(chunk);
                size += count as u64;
                if length.is_some_and(|expected| size <= expected) {
                    signed_chunk(chunk);
                }
            }
        })
        .map_err(|error| format!("Could not read {}: {error}", dmg.display()))?;
    if hex_digest(&actual) != digest {
        return Err("Local DMG checksum differs from published SHA256SUMS".into());
    }
    if length.is_some_and(|expected| size != expected) {
        return Err("Local DMG length differs from the published appcast enclosure".into());
    }
    Ok(())
}

fn strict_verifier(key: &VerifyingKey, signature: &Signature) -> Option<StreamVerifier> {
    // The streaming constructor checks scalar encoding. Match verify_strict's
    // additional checks on the public key and the signature point.
    key.verify_stream(signature).ok().filter(|_| {
        !key.is_weak()
            && VerifyingKey::from_bytes(signature.r_bytes()).is_ok_and(|point| !point.is_weak())
    })
}

fn verify_signed_dmg(
    dmg: &Path,
    digest: &str,
    key: &str,
    enclosure: &Enclosure,
) -> Result<(), String> {
    let key = STANDARD
        .decode(key.trim())
        .ok()
        .and_then(|bytes| VerifyingKey::try_from(bytes.as_slice()).ok())
        .ok_or("The bundle does not contain a valid Ed25519 public key")?;
    let signature = STANDARD
        .decode(enclosure.signature.trim())
        .ok()
        .and_then(|bytes| Signature::from_slice(&bytes).ok())
        .ok_or("The appcast does not contain a valid Ed25519 signature")?;
    let mut verifier = strict_verifier(&key, &signature);
    check_image(dmg, digest, Some(enclosure.length), |chunk| {
        if let Some(verifier) = &mut verifier {
            verifier.update(chunk);
        }
    })?;
    verifier
        .and_then(|verifier| verifier.finalize_and_verify().ok())
        .ok_or_else(|| "The Sparkle signature does not match the DMG and bundle public key".into())
}

pub(crate) fn verify<'a>(
    VersionedCask { entry, version }: VersionedCask<'a>,
    proof: Proof<'_>,
    mut download: impl FnMut(&str, &str, usize) -> Result<Vec<u8>, String>,
) -> Result<&'a str, String> {
    let release = format!("{RELEASES}/v{version}");
    let url = format!("{release}/{DMG}");
    if entry["url"].as_str() != Some(&url) {
        return Err("Cask URL must point to Kiseki.dmg on its exact GitHub release tag".into());
    }
    let expected_digest = entry["sha256"]
        .as_str()
        .filter(|text| lowercase_sha256(text))
        .ok_or("Cask must declare a lowercase SHA-256 digest")?;
    let manifest = download(&release, MANIFEST, MAXIMUM_MANIFEST_BYTES)?;
    let (digest, appcast_digest) = manifest_digests(&manifest, proof.includes_appcast())?;
    if digest != expected_digest {
        return Err("Cask checksum differs from published SHA256SUMS".into());
    }
    let mut enclosure = None;
    if let Some(expected) = appcast_digest {
        let contents = download(&release, APPCAST, MAXIMUM_APPCAST_BYTES)?;
        if hex_digest(&Sha256::digest(&contents)) != expected {
            return Err("Published appcast.xml checksum differs from SHA256SUMS".into());
        }
        enclosure = Some(appcast_enclosure(&contents, version, &url)?);
    }
    match proof {
        Proof::Signature(dmg, bundle) => {
            let enclosure =
                enclosure.ok_or("Sparkle signature verification requires an appcast")?;
            let loaded;
            let fields = match bundle {
                SigningBundle::App(path) => {
                    loaded = command::plist_strings(&path.join("Contents/Info.plist"))?;
                    &loaded
                }
                SigningBundle::Fields(fields) => fields,
            };
            let key = command::verify_bundle(fields, version, &enclosure.build)?;
            verify_signed_dmg(dmg, digest, key, &enclosure).map_err(|error| {
                format!("Sparkle update signature verification failed: {error}")
            })?;
        }
        Proof::Manifest(Some(dmg)) | Proof::Appcast(Some(dmg)) => {
            check_image(
                dmg,
                digest,
                enclosure.map(|enclosure| enclosure.length),
                |_| {},
            )?;
        }
        Proof::Manifest(None) | Proof::Appcast(None) => {}
    }
    Ok(expected_digest)
}

#[cfg(test)]
mod tests;
