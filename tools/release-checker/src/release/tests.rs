use super::*;
use serde_json::json;
use std::{fs, mem};

const VERSION: &str = "1.2.3";
const RELEASE: &str = "https://github.com/naviapps/kiseki/releases/download/v1.2.3";
const URL: &str = "https://github.com/naviapps/kiseki/releases/download/v1.2.3/Kiseki.dmg";
const IMAGE: &[u8] = b"owned DMG fixture";
const DIGEST: &str = "d380130e372cd3c980076117a5f81044950bb72e73bfcc42144a02a45d6951d8";
// RFC 8032 §7.1 test 2 signs the one-byte message "r".
const PUBLIC_KEY: &str = "PUAXw+hDiVqStwqnTRt+vJyYLM8uxJaMwM1V8Sr0Zgw=";
const SIGNATURE: &str =
    "kqAJqfDUyrhyDoILX2QlQKKye1QWUD+Ps3YiI+vbadoIWsHkPhWZbkWPNhPQ8R2MOHsurrQwKu6wDSkWErsMAA==";

fn cask_info() -> Value {
    json!({
        "casks": [{
            "full_token": "naviapps/tap/kiseki",
            "version": VERSION,
            "sha256": DIGEST,
            "url": URL,
        }]
    })
}

fn feed() -> String {
    format!(
        r#"<rss xmlns:s="{SPARKLE}"><channel><item>
<s:version>42</s:version>
<s:shortVersionString>{VERSION}</s:shortVersionString>
<enclosure url="{URL}" length="{}" s:edSignature="fixture"/>
</item></channel></rss>"#,
        IMAGE.len()
    )
}

fn manifest(feed: Option<&[u8]>) -> Vec<u8> {
    let mut manifest = format!("{DIGEST}  {DMG}\n");
    if let Some(feed) = feed {
        let digest = hex_digest(&Sha256::digest(feed));
        writeln!(manifest, "{digest}  {APPCAST}").unwrap();
    }
    manifest.into_bytes()
}

fn fetch(
    calls: &mut Vec<&'static str>,
    mut manifest: Vec<u8>,
    mut feed: Vec<u8>,
) -> impl FnMut(&str, &str, usize) -> Result<Vec<u8>, String> {
    move |release, name, limit| {
        assert_eq!(release, RELEASE);
        let (asset, expected_limit, contents) = match name {
            MANIFEST => (MANIFEST, 64 * 1024, &mut manifest),
            APPCAST => (APPCAST, 1024 * 1024, &mut feed),
            _ => panic!("unexpected asset: {name}"),
        };
        assert_eq!(limit, expected_limit);
        assert!(!calls.contains(&asset), "repeated download: {name}");
        calls.push(asset);
        Ok(mem::take(contents))
    }
}

fn no_download(_: &str, _: &str, _: usize) -> Result<Vec<u8>, String> {
    panic!("unexpected download");
}

fn verify<'a>(
    info: &'a Value,
    proof: Proof<'_>,
    download: impl FnMut(&str, &str, usize) -> Result<Vec<u8>, String>,
) -> Result<&'a str, String> {
    super::verify(VersionedCask::read(info)?, proof, download)
}

fn check_error<T>(result: Result<T, String>, expected: &str) {
    let Err(error) = result else {
        panic!("expected {expected}, but verification succeeded");
    };
    assert!(error.contains(expected), "expected {expected}, got {error}");
}

#[test]
fn unbound_and_ambiguous_casks_fail_before_downloading() {
    for (key, value, expected) in [
        (
            "full_token",
            "different/tap/kiseki",
            "Expected the naviapps/tap/kiseki",
        ),
        ("version", "1.2.3-beta.1", "stable Kiseki version"),
        ("version", "01.2.3", "stable Kiseki version"),
        ("version", "1.2.4", "exact GitHub release tag"),
        (
            "url",
            "https://github.com/example/kiseki/releases/download/v1.2.3/Kiseki.dmg",
            "exact GitHub release tag",
        ),
        (
            "url",
            "https://github.com/naviapps/kiseki/releases/latest/download/Kiseki.dmg",
            "exact GitHub release tag",
        ),
        ("sha256", "no_check", "lowercase SHA-256 digest"),
        (
            "sha256",
            &DIGEST.to_ascii_uppercase(),
            "lowercase SHA-256 digest",
        ),
    ] {
        let mut info = cask_info();
        info["casks"][0][key] = json!(value);
        check_error(verify(&info, Proof::Manifest(None), no_download), expected);
    }
    for info in [
        json!(null),
        json!({}),
        json!({"casks":[]}),
        json!({"casks":["kiseki"]}),
        json!({"casks":[cask_info()["casks"][0], cask_info()["casks"][0]]}),
    ] {
        check_error(
            verify(&info, Proof::Manifest(None), no_download),
            "one Homebrew cask",
        );
    }
}

#[test]
fn manifest_only_and_appcast_modes_download_the_exact_assets() {
    let info = cask_info();
    for (proof, expected) in [
        (Proof::Manifest(None), [MANIFEST].as_slice()),
        (Proof::Appcast(None), &[MANIFEST, APPCAST]),
    ] {
        let feed = feed().into_bytes();
        let mut calls = Vec::new();
        let actual = verify(&info, proof, fetch(&mut calls, manifest(Some(&feed)), feed)).unwrap();
        assert_eq!(actual, DIGEST);
        assert_eq!(calls, expected);
    }
}

#[test]
fn manifest_requires_one_well_formed_entry_per_selected_asset() {
    let valid = manifest(Some(feed().as_bytes()));
    let dmg_only = manifest(None);
    for (contents, require_appcast, expected) in [
        (Vec::new(), false, "exactly one Kiseki.dmg entry"),
        (dmg_only.repeat(2), false, "exactly one Kiseki.dmg entry"),
        (dmg_only.clone(), true, "exactly one appcast.xml entry"),
        (
            dmg_only
                .iter()
                .copied()
                .chain(valid[dmg_only.len()..].repeat(2))
                .collect(),
            true,
            "exactly one appcast.xml entry",
        ),
        (
            dmg_only
                .iter()
                .copied()
                .chain(b"invalid unrelated".iter().copied())
                .collect(),
            false,
            "Malformed published SHA256SUMS",
        ),
        (
            dmg_only.iter().copied().chain([0xff]).collect(),
            false,
            "Malformed published SHA256SUMS",
        ),
        (
            format!("{}  Kiseki.dmg\n", "a".repeat(64)).into_bytes(),
            false,
            "Cask checksum differs",
        ),
    ] {
        let mut calls = Vec::new();
        check_error(
            verify(
                &cask_info(),
                if require_appcast {
                    Proof::Appcast(None)
                } else {
                    Proof::Manifest(None)
                },
                fetch(&mut calls, contents, Vec::new()),
            ),
            expected,
        );
        assert_eq!(calls, [MANIFEST]);
    }
    for invalid in [
        format!("{DIGEST}\tKiseki.dmg\n"),
        format!("{}  Kiseki.dmg\n", DIGEST.to_ascii_uppercase()),
    ] {
        assert!(manifest_digests(invalid.as_bytes(), false).is_err());
    }
}

fn reject_appcast(manifest: Vec<u8>, xml: Vec<u8>, expected: &str) {
    let mut calls = Vec::new();
    check_error(
        verify(
            &cask_info(),
            Proof::Appcast(None),
            fetch(&mut calls, manifest, xml),
        ),
        expected,
    );
    assert_eq!(calls, [MANIFEST, APPCAST]);
}

#[test]
fn appcast_bytes_must_match_before_xml_parsing() {
    reject_appcast(
        manifest(Some(feed().as_bytes())),
        b"changed bytes".to_vec(),
        "appcast.xml checksum differs",
    );
}

#[test]
fn appcast_validates_exact_structure_namespace_and_metadata() {
    let feed = feed();
    for (xml, expected) in [
        ("<rss".into(), "Malformed published appcast.xml"),
        (
            format!("<!-- <!DOCTYPE rss> -->{feed}"),
            "document type declaration",
        ),
        (
            feed.replace("<rss ", "<rss xmlns=\"https://example.invalid\" "),
            "one RSS channel",
        ),
        (
            feed.replace("</channel>", "</channel><channel/>"),
            "one RSS channel",
        ),
        (
            feed.replace("</item>", "</item><item/>"),
            "one release item",
        ),
        (feed.replace(">1.2.3<", ">1.2.4<"), "marketing version"),
        (
            feed.replace(SPARKLE, "https://example.invalid"),
            "marketing version",
        ),
        (
            feed.replace(">42<", "> 42<"),
            "numeric Sparkle build number",
        ),
        (feed.replace(">42<", ">0<"), "numeric Sparkle build number"),
        (
            feed.replace("<s:version>", "<s:version>8</s:version><s:version>"),
            "numeric Sparkle build number",
        ),
        (
            feed.replace(
                "<enclosure ",
                "<enclosure xmlns=\"https://example.invalid\" ",
            ),
            "exact GitHub release tag",
        ),
        (
            feed.replace("<enclosure ", "<enclosure/><enclosure "),
            "exact GitHub release tag",
        ),
        (
            feed.replace("download/v1.2.3/", "download/v1.2.4/"),
            "exact GitHub release tag",
        ),
        (
            feed.replace(" s:edSignature=\"fixture\"", ""),
            "signature metadata",
        ),
        (
            feed.replace(" s:edSignature=\"fixture\"", " edSignature=\"fixture\""),
            "signature metadata",
        ),
        (
            feed.replace(&format!("length=\"{}\"", IMAGE.len()), "length=\"0\""),
            "positive disk-image length",
        ),
        (
            feed.replace(
                &format!("length=\"{}\"", IMAGE.len()),
                "length=\"18446744073709551616\"",
            ),
            "positive disk-image length",
        ),
    ] {
        reject_appcast(manifest(Some(xml.as_bytes())), xml.into_bytes(), expected);
    }
}

#[test]
fn appcast_reads_build_text_across_xml_nodes() {
    let feed = feed().replace(">42<", ">4<!-- ignore --><?pi x?><![CDATA[2]]><");
    for xml in [
        format!("\u{feff}{feed}"),
        format!("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n{feed}"),
        feed.replace("</s:version>", "<nested/>99</s:version>"),
        feed.replace("<rss ", "<rss xmlns=\"\" "),
    ] {
        assert_eq!(
            appcast_enclosure(xml.as_bytes(), VERSION, URL)
                .unwrap()
                .build,
            "42"
        );
    }
}

#[test]
fn signed_image_rejects_changed_bytes_and_invalid_metadata() {
    let root = tempfile::tempdir().unwrap();
    let dmg = root.path().join("Kiseki 日本語.dmg");
    fs::write(&dmg, b"r").unwrap();
    let digest = hex_digest(&Sha256::digest(b"r"));
    let enclosure = Enclosure {
        length: 1,
        signature: SIGNATURE.into(),
        build: "42".into(),
    };
    verify_signed_dmg(&dmg, &digest, &format!(" \n{PUBLIC_KEY}\t"), &enclosure).unwrap();

    assert!(
        verify_signed_dmg(&dmg, DIGEST, PUBLIC_KEY, &enclosure)
            .unwrap_err()
            .contains("checksum differs")
    );
    for key in ["not base64", "cg=="] {
        assert!(
            verify_signed_dmg(&dmg, &digest, key, &enclosure)
                .unwrap_err()
                .contains("valid Ed25519 public key")
        );
    }
    for signature in ["not base64", "cg=="] {
        let invalid = Enclosure {
            signature: signature.into(),
            build: enclosure.build.clone(),
            ..enclosure
        };
        assert!(
            verify_signed_dmg(&dmg, &digest, PUBLIC_KEY, &invalid)
                .unwrap_err()
                .contains("valid Ed25519 signature")
        );
    }

    fs::write(&dmg, b"rr").unwrap();
    let digest = hex_digest(&Sha256::digest(b"rr"));
    assert!(
        verify_signed_dmg(&dmg, &digest, PUBLIC_KEY, &enclosure)
            .unwrap_err()
            .contains("length differs")
    );

    fs::write(&dmg, b"s").unwrap();
    let digest = hex_digest(&Sha256::digest(b"s"));
    assert!(
        verify_signed_dmg(&dmg, &digest, PUBLIC_KEY, &enclosure)
            .unwrap_err()
            .contains("signature does not match")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn verified_bundle_provides_the_public_key_for_the_image() {
    // The first RFC 8032 test vector's public key deliberately mismatches.
    let other_key = "11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=";
    let root = tempfile::tempdir().unwrap();
    let dmg = root.path().join("Kiseki 日本語.dmg");
    let bundle = root.path().join("Kiseki 日本語.app");
    fs::create_dir_all(bundle.join("Contents")).unwrap();
    fs::write(&dmg, b"r").unwrap();
    let digest = hex_digest(&Sha256::digest(b"r"));
    let mut info = cask_info();
    info["casks"][0]["sha256"] = json!(digest);
    let xml = feed()
        .replace(&format!("length=\"{}\"", IMAGE.len()), "length=\"1\"")
        .replace(
            "s:edSignature=\"fixture\"",
            &format!("s:edSignature=\"{SIGNATURE}\""),
        );
    let appcast_digest = hex_digest(&Sha256::digest(xml.as_bytes()));
    let manifest = format!("{digest}  {DMG}\n{appcast_digest}  {APPCAST}\n");
    let plist = bundle.join("Contents/Info.plist");
    for candidate in [PUBLIC_KEY, other_key] {
        fs::write(
            &plist,
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
<key>CFBundleShortVersionString</key><string>{VERSION}</string>
<key>CFBundleVersion</key><string>42</string>
<key>SUPublicEDKey</key><string>{candidate}</string>
</dict></plist>"#
            ),
        )
        .unwrap();
        let verify_using = |bundle| {
            let mut calls = Vec::new();
            let result = verify(
                &info,
                Proof::Signature(&dmg, bundle),
                fetch(
                    &mut calls,
                    manifest.as_bytes().to_vec(),
                    xml.as_bytes().to_vec(),
                ),
            );
            assert_eq!(calls, [MANIFEST, APPCAST]);
            result
        };
        let result = verify_using(SigningBundle::App(&bundle));
        let fields = crate::command::plist_strings(&plist).unwrap();
        fs::remove_file(&plist).unwrap();
        let from_snapshot = verify_using(SigningBundle::Fields(&fields));
        assert_eq!(result.as_ref().err(), from_snapshot.as_ref().err());
        if candidate == PUBLIC_KEY {
            assert!(result.is_ok());
        } else {
            check_error(result, "The Sparkle signature does not match the DMG");
        }
    }
}

#[test]
fn local_dmg_and_optional_signature_use_the_verified_release() {
    let root = tempfile::tempdir().unwrap();
    let dmg = root.path().join("Kiseki 日本語.dmg");
    fs::write(&dmg, IMAGE).unwrap();
    check_image(&dmg, DIGEST, Some(IMAGE.len() as u64), |_| {}).unwrap();
    let info = cask_info();
    let feed = feed();

    let wrong_size = feed.replace(&format!("length=\"{}\"", IMAGE.len()), "length=\"1\"");
    let mut calls = Vec::new();
    check_error(
        verify(
            &info,
            Proof::Appcast(Some(&dmg)),
            fetch(
                &mut calls,
                manifest(Some(wrong_size.as_bytes())),
                wrong_size.into_bytes(),
            ),
        ),
        "Local DMG length differs",
    );
    fs::write(&dmg, b"different bytes").unwrap();
    let mut calls = Vec::new();
    check_error(
        verify(
            &info,
            Proof::Manifest(Some(&dmg)),
            fetch(&mut calls, manifest(None), Vec::new()),
        ),
        "Local DMG checksum differs",
    );
    assert_eq!(calls, [MANIFEST]);
}

#[test]
fn image_proof_hashes_every_chunk_and_bounds_the_signature_input() {
    let root = tempfile::tempdir().unwrap();
    let dmg = root.path().join("Kiseki.dmg");
    let bytes = vec![0x73; 3 * 64 * 1024 + 1];
    fs::write(&dmg, &bytes).unwrap();
    let digest = hex_digest(&Sha256::digest(&bytes));
    let mut signed_bytes = Vec::new();
    check_image(&dmg, &digest, Some(bytes.len() as u64), |chunk| {
        signed_bytes.extend_from_slice(chunk)
    })
    .unwrap();
    assert_eq!(signed_bytes, bytes);

    for (digest, error) in [
        (digest.as_str(), "length differs"),
        (DIGEST, "checksum differs"),
    ] {
        let mut prefix = Vec::new();
        let result = check_image(&dmg, digest, Some(64 * 1024), |chunk| {
            prefix.extend_from_slice(chunk);
        });
        assert!(result.unwrap_err().contains(error));
        assert_eq!(prefix, bytes[..64 * 1024]);
    }
}

#[test]
fn streamed_image_keeps_strict_signature_checks_and_file_error_order() {
    use ed25519_dalek::{Signer, SigningKey};

    let root = tempfile::tempdir().unwrap();
    let dmg = root.path().join("Kiseki.dmg");
    let bytes = vec![0x73; 3 * 64 * 1024 + 1];
    fs::write(&dmg, &bytes).unwrap();
    let digest = hex_digest(&Sha256::digest(&bytes));
    let signing_key = SigningKey::from_bytes(&[7; 32]);
    let key = signing_key.verifying_key();
    let signature = signing_key.sign(&bytes);
    let weak_key = VerifyingKey::from_bytes(&[0; 32]).unwrap();
    for (candidate, signature, admitted) in [
        (key, signature, true),
        (weak_key, signature, false),
        (
            key,
            Signature::from_components([0; 32], *signature.s_bytes()),
            false,
        ),
        (
            key,
            Signature::from_components(*signature.r_bytes(), [0xff; 32]),
            false,
        ),
    ] {
        let enclosure = Enclosure {
            length: bytes.len() as u64,
            signature: STANDARD.encode(signature.to_bytes()),
            build: "42".into(),
        };
        let encoded_key = STANDARD.encode(candidate.to_bytes());
        assert_eq!(strict_verifier(&candidate, &signature).is_some(), admitted);
        let result = verify_signed_dmg(&dmg, &digest, &encoded_key, &enclosure);
        assert_eq!(
            result.is_ok(),
            candidate.verify_strict(&bytes, &signature).is_ok()
        );
        check_error(
            verify_signed_dmg(&dmg, DIGEST, &encoded_key, &enclosure),
            "Local DMG checksum differs",
        );
    }
}
