use super::*;
use serde_json::json;
use std::{fmt::Write as _, fs};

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
        let digest = sha256(feed);
        writeln!(manifest, "{digest}  {APPCAST}").unwrap();
    }
    manifest.into_bytes()
}

fn verify(
    info: &Value,
    image: Option<LocalImage<'_>>,
    checksums: Option<Vec<u8>>,
    feed: Option<Vec<u8>>,
) -> Result<String, String> {
    let mut assets = checksums
        .into_iter()
        .map(|data| (MANIFEST, 64 * 1024, data))
        .chain(feed.map(|data| (APPCAST, 8 * 1024 * 1024, data)));
    let result = VersionedCask::read(info).and_then(|cask| {
        super::verify(cask, image, |release, name, limit| {
            let (asset, size_limit, data) = assets.next().expect("unexpected download");
            assert_eq!((release, name, limit), (RELEASE, asset, size_limit));
            Ok(data)
        })
    });
    assert!(assets.next().is_none(), "missing download");
    result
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
        check_error(verify(&info, None, None, None), expected);
    }
    for info in [
        json!(null),
        json!({}),
        json!({"casks":[]}),
        json!({"casks":["kiseki"]}),
        json!({"casks":[cask_info()["casks"][0], cask_info()["casks"][0]]}),
    ] {
        check_error(verify(&info, None, None, None), "one Homebrew cask");
    }
}

#[test]
fn verifies_the_versioned_appcast_without_a_local_image() {
    let info = cask_info();
    let feed = feed().into_bytes();
    let actual = verify(&info, None, Some(manifest(Some(&feed))), Some(feed)).unwrap();
    assert_eq!(actual, DIGEST);
}

#[test]
fn verifies_published_manifests_with_unordered_entries_and_crlf() {
    let feed = feed().into_bytes();
    let appcast_digest = sha256(&feed);
    let checksums =
        format!("{appcast_digest}  {APPCAST}\r\n{DIGEST}  release notes\r\n{DIGEST}  {DMG}");
    let actual = verify(&cask_info(), None, Some(checksums.into_bytes()), Some(feed)).unwrap();
    assert_eq!(actual, DIGEST);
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
        check_error(verify(&cask_info(), None, Some(contents), None), expected);
    }
    for invalid in [
        format!("{DIGEST}\tKiseki.dmg\n"),
        format!("{}  Kiseki.dmg\n", DIGEST.to_ascii_uppercase()),
    ] {
        assert!(manifest_digests(invalid.as_bytes()).is_err());
    }
}

fn reject_appcast(manifest: Vec<u8>, xml: Vec<u8>, expected: &str) {
    check_error(
        verify(&cask_info(), None, Some(manifest), Some(xml)),
        expected,
    );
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
fn appcast_must_describe_exactly_the_cask_release() {
    let feed = feed();
    for (xml, expected) in [
        ("<rss".into(), "not valid XML"),
        (
            feed.replace("</channel>", "</channel><channel/>"),
            "one channel",
        ),
        (
            feed.replace(
                "<item>",
                "<item><s:version>41</s:version><link>/</link></item><item>",
            ),
            "expected one release",
        ),
        (
            feed.replace("<enclosure ", "<enclosure s:os=\"windows\" "),
            "expected one release",
        ),
        (
            feed.replace("<item>", "<item><s:channel>beta</s:channel>"),
            "default channel",
        ),
        (feed.replace(">1.2.3<", ">1.2.4<"), "version of the cask"),
        (
            feed.replace(SPARKLE, "https://example.invalid"),
            "expected one sparkle:version",
        ),
        (feed.replace(">42<", ">0<"), "numeric build number"),
        (feed.replace(">42<", ">042<"), "numeric build number"),
        (feed.replace(">42<", ">4.2<"), "numeric build number"),
        (feed.replace(">42<", ">42b1<"), "numeric build number"),
        (
            feed.replace("download/v1.2.3/", "download/v1.2.4/"),
            "URL of the DMG",
        ),
        (
            feed.replace(&format!(" s:edSignature=\"{SIGNATURE}\""), ""),
            "Sparkle signature",
        ),
        (feed.replace(SIGNATURE, "fixture"), "Sparkle signature"),
        (
            feed.replace(&format!("length=\"{}\"", IMAGE.len()), "length=\"0\""),
            "length of the DMG",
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
    let digest = sha256(b"r");
    let mut info = cask_info();
    info["casks"][0]["sha256"] = json!(digest);
    let xml = feed().replace(&format!("length=\"{}\"", IMAGE.len()), "length=\"1\"");
    let appcast_digest = sha256(xml.as_bytes());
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
        let result = verify(
            &info,
            Some(LocalImage {
                path: &dmg,
                bundle: Some(&metadata),
            }),
            Some(manifest.as_bytes().to_vec()),
            Some(xml.as_bytes().to_vec()),
        );
        if candidate == PUBLIC_KEY {
            assert!(result.is_ok());
        } else {
            check_error(result, "Sparkle update signature verification failed");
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
    check_error(
        verify(
            &info,
            Some(LocalImage {
                path: &dmg,
                bundle: None,
            }),
            Some(manifest(Some(wrong_size.as_bytes()))),
            Some(wrong_size.into_bytes()),
        ),
        "Local DMG length differs",
    );
    fs::write(&dmg, b"other DMG fixture").unwrap();
    check_error(
        verify(
            &info,
            Some(LocalImage {
                path: &dmg,
                bundle: None,
            }),
            Some(manifest(Some(feed.as_bytes()))),
            Some(feed.into_bytes()),
        ),
        "Local DMG checksum differs",
    );
}
