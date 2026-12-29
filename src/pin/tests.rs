use sha2::{Digest, Sha256};
use sparkle_release::format_sha256;

use super::*;
use crate::CASK_SOURCE;

const VERSION: &str = "1.2.3";
const RELEASE: &str = "https://github.com/naviapps/kiseki/releases/download/v1.2.3";
const IMAGE: &[u8] = b"owned DMG fixture";
const IMAGE_DIGEST: &str = "d380130e372cd3c980076117a5f81044950bb72e73bfcc42144a02a45d6951d8";
const OLD_VERSION: &str = "1.1.0";
const OLD_DIGEST: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const SIGNATURE: &str =
    "kqAJqfDUyrhyDoILX2QlQKKye1QWUD+Ps3YiI+vbadoIWsHkPhWZbkWPNhPQ8R2MOHsurrQwKu6wDSkWErsMAA==";

fn cask(version: &str, digest: &str) -> String {
    format!(
        "cask \"kiseki\" do\r\n  version \"{version}\"\r\n  sha256 \"{digest}\"\r\n\r\n  url \"{}\"\
         \r\n  name \"Kiseki\"\r\n  livecheck do\r\n    url :url\r\n  end\r\nend\r\n",
        "https://github.com/naviapps/kiseki/releases/download/v#{version}/Kiseki.dmg",
    )
}

fn appcast(version: &str, length: usize) -> String {
    format!(
        r#"<rss xmlns:s="http://www.andymatuschak.org/xml-namespaces/sparkle"><channel><item>
<s:version>42</s:version>
<s:shortVersionString>{version}</s:shortVersionString>
<enclosure url="{RELEASE}/Kiseki.dmg" length="{length}" s:edSignature="{SIGNATURE}"/>
</item></channel></rss>"#
    )
}

fn download<'a>(
    digest: &str,
    checksummed_feed: &str,
    feed: &'a str,
) -> impl FnMut(&str, &str, usize) -> Result<Vec<u8>, String> + 'a {
    let appcast_digest = format_sha256(&Sha256::digest(checksummed_feed).into());
    let manifest = format!("{digest}  Kiseki.dmg\n{appcast_digest}  appcast.xml\n");
    move |release, name, _| {
        assert_eq!(release, RELEASE);
        Ok(match name {
            "SHA256SUMS" => manifest.as_bytes().to_vec(),
            "appcast.xml" => feed.as_bytes().to_vec(),
            _ => panic!("unexpected asset: {name}"),
        })
    }
}

#[test]
fn checked_in_cask_uses_the_supported_layout() {
    assert!(cask_fields(CASK_SOURCE).is_some());
}

#[test]
fn verified_update_preserves_cask_layout_permissions_and_is_idempotent() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("kiseki.rb");
    let image = directory.path().join("final signed.dmg");
    fs::write(&path, cask(OLD_VERSION, OLD_DIGEST)).unwrap();
    fs::write(&image, IMAGE).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, Permissions::from_mode(0o640)).unwrap();
    }
    let permissions = fs::metadata(&path).unwrap().permissions();
    let feed = appcast(VERSION, IMAGE.len());
    let install = || {
        update(
            &path,
            VERSION,
            Some(&image),
            download(IMAGE_DIGEST, &feed, &feed),
        )
    };
    assert_eq!(install(), Ok(true));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        cask(VERSION, IMAGE_DIGEST)
    );
    let (_, updated_permissions) = read_cask(&path).unwrap();
    assert_eq!(updated_permissions, permissions);
    assert_eq!(install(), Ok(false));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        cask(VERSION, IMAGE_DIGEST)
    );
    assert_eq!(directory.path().read_dir().unwrap().count(), 2);
}

#[test]
fn invalid_release_metadata_and_images_leave_the_cask_untouched() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("kiseki.rb");
    let image = directory.path().join("Kiseki.dmg");
    let source = cask(OLD_VERSION, OLD_DIGEST);
    fs::write(&path, &source).unwrap();
    fs::write(&image, IMAGE).unwrap();
    let feed = appcast(VERSION, IMAGE.len());
    let wrong_version = appcast("1.2.4", IMAGE.len());
    let wrong_length = appcast(VERSION, IMAGE.len() + 1);
    for (digest, expected_feed, actual_feed, expected) in [
        (IMAGE_DIGEST, &feed, &wrong_version, "appcast.xml checksum"),
        (
            IMAGE_DIGEST,
            &wrong_version,
            &wrong_version,
            "Could not verify published",
        ),
        (
            IMAGE_DIGEST,
            &wrong_length,
            &wrong_length,
            "Local DMG length",
        ),
        (OLD_DIGEST, &feed, &feed, "Local DMG checksum"),
    ] {
        let error = update(
            &path,
            VERSION,
            Some(&image),
            download(digest, expected_feed, actual_feed),
        )
        .unwrap_err();
        assert!(error.contains(expected), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
        assert_eq!(directory.path().read_dir().unwrap().count(), 2);
    }
}

#[test]
fn malformed_casks_fail_before_any_download() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("kiseki.rb");
    let original = cask(OLD_VERSION, OLD_DIGEST);
    for source in [
        original.replace("cask \"kiseki\"", "cask \"other\""),
        original.replace("sha256", "different"),
        original.replace(OLD_DIGEST, "no_check"),
        original.replace(OLD_VERSION, "1.1.0-beta"),
        original.replace("v#{version}", "latest"),
        original.replace(
            "  version \"1.1.0\"",
            "  version \"1.1.0\"\r\n  version(\"9.9.9\")",
        ),
    ] {
        fs::write(&path, &source).unwrap();
        let error = update(&path, VERSION, None, |_, _, _| {
            panic!("unexpected download")
        })
        .unwrap_err();
        assert!(error.contains("Expected the Kiseki cask"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
    }
}

#[test]
fn changed_cask_is_never_overwritten() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("kiseki.rb");
    let original = cask(OLD_VERSION, OLD_DIGEST);
    let edited = original.replace("name \"Kiseki\"", "name \"An ongoing edit\"");
    fs::write(&path, original).unwrap();
    let feed = appcast(VERSION, IMAGE.len());
    let mut fetch = download(IMAGE_DIGEST, &feed, &feed);
    let error = update(&path, VERSION, None, |release, name, limit| {
        fs::write(&path, &edited).unwrap();
        fetch(release, name, limit)
    })
    .unwrap_err();
    assert!(
        error.contains("cask changed during release verification"),
        "{error}"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
    assert_eq!(directory.path().read_dir().unwrap().count(), 1);
}

#[test]
fn same_version_requires_the_pinned_digest() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("kiseki.rb");
    let original = cask(VERSION, OLD_DIGEST);
    fs::write(&path, &original).unwrap();
    let feed = appcast(VERSION, IMAGE.len());
    let error = update(&path, VERSION, None, download(IMAGE_DIGEST, &feed, &feed)).unwrap_err();
    assert!(error.contains("Cask checksum differs"), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
}
