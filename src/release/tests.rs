use super::*;
use serde_json::json;
use std::{fmt::Write as _, fs, mem};

const SPARKLE: &str = "http://www.andymatuschak.org/xml-namespaces/sparkle";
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
            "depends_on": {"macos": {">=": ["26"]}},
        }]
    })
}

fn feed() -> String {
    format!(
        r#"<rss xmlns:s="{SPARKLE}"><channel><item>
<s:version>42</s:version>
<s:shortVersionString>{VERSION}</s:shortVersionString>
<enclosure url="{URL}" length="{}" s:edSignature="{SIGNATURE}"/>
</item></channel></rss>"#,
        IMAGE.len()
    )
}

fn manifest(feed: Option<&[u8]>) -> Vec<u8> {
    let mut manifest = format!("{DIGEST}  {DMG}\n");
    if let Some(feed) = feed {
        let digest = format_sha256(&Sha256::digest(feed).into());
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

fn verify(
    info: &Value,
    image: Option<LocalImage<'_>>,
    download: impl FnMut(&str, &str, usize) -> Result<Vec<u8>, String>,
) -> Result<String, String> {
    super::verify(VersionedCask::read(info)?, image, download)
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
        check_error(verify(&info, None, no_download), expected);
    }
    for info in [
        json!(null),
        json!({}),
        json!({"casks":[]}),
        json!({"casks":["kiseki"]}),
        json!({"casks":[cask_info()["casks"][0], cask_info()["casks"][0]]}),
    ] {
        check_error(verify(&info, None, no_download), "one Homebrew cask");
    }
}

#[test]
fn verifies_the_versioned_appcast_without_a_local_image() {
    let info = cask_info();
    let feed = feed().into_bytes();
    let mut calls = Vec::new();
    let actual = verify(&info, None, fetch(&mut calls, manifest(Some(&feed)), feed)).unwrap();
    assert_eq!(actual, DIGEST);
    assert_eq!(calls, [MANIFEST, APPCAST]);
}

#[test]
fn verifies_published_manifests_with_unordered_entries_and_crlf() {
    let feed = feed().into_bytes();
    let appcast_digest = format_sha256(&Sha256::digest(&feed).into());
    let checksums =
        format!("{appcast_digest}  {APPCAST}\r\n{DIGEST}  release notes\r\n{DIGEST}  {DMG}");
    let mut calls = Vec::new();
    let actual = verify(
        &cask_info(),
        None,
        fetch(&mut calls, checksums.into_bytes(), feed),
    )
    .unwrap();
    assert_eq!(actual, DIGEST);
    assert_eq!(calls, [MANIFEST, APPCAST]);
}

#[test]
fn manifest_requires_one_well_formed_entry_per_release_asset() {
    let valid = manifest(Some(feed().as_bytes()));
    let dmg_only = manifest(None);
    for (contents, expected) in [
        (Vec::new(), "exactly one Kiseki.dmg entry"),
        (dmg_only.repeat(2), "exactly one Kiseki.dmg entry"),
        (dmg_only.clone(), "exactly one appcast.xml entry"),
        (
            dmg_only
                .iter()
                .copied()
                .chain(valid[dmg_only.len()..].repeat(2))
                .collect(),
            "exactly one appcast.xml entry",
        ),
        (
            dmg_only
                .iter()
                .copied()
                .chain(b"invalid unrelated".iter().copied())
                .collect(),
            "Malformed published SHA256SUMS",
        ),
        (
            dmg_only.iter().copied().chain([0xff]).collect(),
            "Malformed published SHA256SUMS",
        ),
        (
            String::from_utf8(valid.clone())
                .unwrap()
                .replacen(DIGEST, &"a".repeat(64), 1)
                .into_bytes(),
            "Cask checksum differs",
        ),
    ] {
        let mut calls = Vec::new();
        check_error(
            verify(&cask_info(), None, fetch(&mut calls, contents, Vec::new())),
            expected,
        );
        assert_eq!(calls, [MANIFEST]);
    }
    for invalid in [
        format!("{DIGEST}\tKiseki.dmg\n"),
        format!("{}  Kiseki.dmg\n", DIGEST.to_ascii_uppercase()),
    ] {
        assert!(manifest_digests(invalid.as_bytes()).is_err());
    }
}

fn reject_appcast(manifest: Vec<u8>, xml: Vec<u8>, expected: &str) {
    let mut calls = Vec::new();
    check_error(
        verify(&cask_info(), None, fetch(&mut calls, manifest, xml)),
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
        ("<rss".into(), "Malformed appcast XML"),
        (format!("<!DOCTYPE rss>{feed}"), "Malformed appcast XML"),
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
            "numeric Sparkle build number",
        ),
        (
            feed.replace(">42<", "> 42<"),
            "numeric Sparkle build number",
        ),
        (feed.replace(">42<", ">0<"), "numeric Sparkle build number"),
        (
            feed.replace(">42<", ">042<"),
            "numeric Sparkle build number",
        ),
        (
            feed.replace(">42<", ">4.2<"),
            "numeric Sparkle build number",
        ),
        (
            feed.replace("<s:version>", "<s:version>8</s:version><s:version>"),
            "numeric Sparkle build number",
        ),
        (
            feed.replace(
                "<enclosure ",
                "<enclosure xmlns=\"https://example.invalid\" ",
            ),
            "expected artifact URL",
        ),
        (
            feed.replace("<enclosure ", "<enclosure/><enclosure "),
            "expected artifact URL",
        ),
        (
            feed.replace("download/v1.2.3/", "download/v1.2.4/"),
            "expected artifact URL",
        ),
        (
            feed.replace(&format!(" s:edSignature=\"{SIGNATURE}\""), ""),
            "signature metadata",
        ),
        (
            feed.replace(" s:edSignature=", " edSignature="),
            "signature metadata",
        ),
        (feed.replace(SIGNATURE, "fixture"), "signature metadata"),
        (
            feed.replace(&format!("length=\"{}\"", IMAGE.len()), "length=\"0\""),
            "positive artifact length",
        ),
        (
            feed.replace(
                &format!("length=\"{}\"", IMAGE.len()),
                "length=\"18446744073709551616\"",
            ),
            "positive artifact length",
        ),
    ] {
        reject_appcast(manifest(Some(xml.as_bytes())), xml.into_bytes(), expected);
    }
}

#[test]
fn appcast_enforces_unambiguous_utf8_text() {
    let feed = feed().replace(">42<", ">4<!-- ignore --><?pi x?><![CDATA[2]]><");
    for xml in [
        format!("\u{feff}{feed}"),
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{feed}"),
        format!("<?xml version=\"1.0\" encoding=\"US-ASCII\"?>\n{feed}"),
        feed.replace("<rss ", "<rss xmlns=\"\" "),
    ] {
        assert_eq!(
            Enclosure::parse(xml.as_bytes(), VERSION, URL)
                .unwrap()
                .build(),
            "42"
        );
    }
    for (xml, expected) in [
        (
            format!("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n{feed}"),
            "Malformed appcast XML",
        ),
        (
            feed.replace("</s:version>", "<nested/>99</s:version>"),
            "numeric Sparkle build number",
        ),
        (
            feed.replace(SIGNATURE, &format!(" {SIGNATURE} ")),
            "Sparkle signature metadata",
        ),
    ] {
        reject_appcast(manifest(Some(xml.as_bytes())), xml.into_bytes(), expected);
    }
}

#[test]
fn verified_bundle_provides_the_public_key_for_the_image() {
    // The first RFC 8032 test vector's public key deliberately mismatches.
    let other_key = "11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=";
    let root = tempfile::tempdir().unwrap();
    let dmg = root.path().join("Kiseki 日本語.dmg");
    let bundle = root.path().join("Kiseki 日本語.app");
    fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
    fs::write(
        bundle.join("Contents/MacOS/Kiseki"),
        crate::bundle::tests::universal_executable_fixture(),
    )
    .unwrap();
    fs::write(&dmg, b"r").unwrap();
    let digest = format_sha256(&Sha256::digest(b"r").into());
    let mut info = cask_info();
    info["casks"][0]["sha256"] = json!(digest);
    let xml = feed().replace(&format!("length=\"{}\"", IMAGE.len()), "length=\"1\"");
    let appcast_digest = format_sha256(&Sha256::digest(xml.as_bytes()).into());
    let manifest = format!("{digest}  {DMG}\n{appcast_digest}  {APPCAST}\n");
    let plist = bundle.join("Contents/Info.plist");
    for candidate in [PUBLIC_KEY, other_key] {
        fs::write(
            &plist,
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.naviapps.Kiseki</string>
<key>CFBundleShortVersionString</key><string>{VERSION}</string>
<key>CFBundleExecutable</key><string>Kiseki</string>
<key>CFBundleVersion</key><string>42</string>
<key>LSMinimumSystemVersion</key><string>26.0</string>
<key>SUFeedURL</key><string>https://github.com/naviapps/kiseki/releases/latest/download/appcast.xml</string>
<key>SUPublicEDKey</key><string>{candidate}</string>
</dict></plist>"#
            ),
        )
        .unwrap();
        let cask = VersionedCask::read(&info).unwrap();
        let metadata = crate::bundle::verify(&bundle, &cask).unwrap();
        fs::remove_file(&plist).unwrap();
        let mut calls = Vec::new();
        let result = verify(
            &info,
            Some(LocalImage {
                path: &dmg,
                bundle: Some(&metadata),
            }),
            fetch(
                &mut calls,
                manifest.as_bytes().to_vec(),
                xml.as_bytes().to_vec(),
            ),
        );
        assert_eq!(calls, [MANIFEST, APPCAST]);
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
    let info = cask_info();
    let feed = feed();

    let wrong_size = feed.replace(&format!("length=\"{}\"", IMAGE.len()), "length=\"1\"");
    let mut calls = Vec::new();
    check_error(
        verify(
            &info,
            Some(LocalImage {
                path: &dmg,
                bundle: None,
            }),
            fetch(
                &mut calls,
                manifest(Some(wrong_size.as_bytes())),
                wrong_size.into_bytes(),
            ),
        ),
        "Local DMG length differs",
    );
    fs::write(&dmg, b"other DMG fixture").unwrap();
    let mut calls = Vec::new();
    check_error(
        verify(
            &info,
            Some(LocalImage {
                path: &dmg,
                bundle: None,
            }),
            fetch(
                &mut calls,
                manifest(Some(feed.as_bytes())),
                feed.into_bytes(),
            ),
        ),
        "Local DMG checksum differs",
    );
    assert_eq!(calls, [MANIFEST, APPCAST]);
}
