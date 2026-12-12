use super::*;
#[cfg(target_os = "macos")]
use crate::command;
use crate::{CASK_INFO_FILE, read_cask};
use serde_json::json;
use std::{fs, path::PathBuf};

const METADATA: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>com.naviapps.Kiseki</string>
    <key>CFBundleShortVersionString</key><string>1.2.3</string>
    <key>CFBundleExecutable</key><string>Kiseki</string>
    <key>LSMinimumSystemVersion</key><string>26.0</string>
    <key>SUFeedURL</key><string>https://github.com/naviapps/kiseki/releases/latest/download/appcast.xml</string>
    <key>BuildDate</key><date>2026-01-01T00:00:00Z</date>
</dict>
</plist>
"#;

struct Fixture {
    root: tempfile::TempDir,
    contents: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let contents = root.path().join(CONTENTS);
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        fs::write(contents.join("MacOS").join(EXECUTABLE), b"binary fixture").unwrap();
        let fixture = Self { root, contents };
        fixture.write_cask(json!({"casks": [Self::cask()]}));
        fixture.write_plist(METADATA);
        fixture
    }

    fn cask() -> serde_json::Value {
        json!({
            "full_token": "naviapps/tap/kiseki",
            "version": "1.2.3",
            "depends_on": {"macos": {">=": ["26"]}},
        })
    }

    fn write_cask(&self, info: serde_json::Value) {
        fs::write(self.root.path().join(CASK_INFO_FILE), info.to_string()).unwrap();
    }

    fn write_plist(&self, metadata: &str) {
        fs::write(self.contents.join("Info.plist"), metadata).unwrap();
    }

    fn verify(
        &self,
        inspect: impl FnOnce(&Path) -> Result<String, String>,
    ) -> Result<String, String> {
        let info = read_cask(&self.root.path().join(CASK_INFO_FILE))?;
        let cask = VersionedCask::read(&info)?;
        verify_installed(self.root.path(), &cask, inspect).map(|_| cask.version.to_owned())
    }

    fn reject_before_lipo(&self, diagnostic: &str) {
        let error = self
            .verify(|_| panic!("lipo ran before rejecting invalid input"))
            .unwrap_err();
        assert!(error.contains(diagnostic), "{error:?}");
    }
}

#[test]
fn equivalent_minimum_versions_use_exact_declared_executable() {
    let fixture = Fixture::new();
    for minimum in ["26", "26.0", "26.0.0", "00026.000.0"] {
        let revised = METADATA.replace("26.0", minimum);
        fixture.write_plist(&revised);
        let version = fixture
            .verify(|binary| {
                assert_eq!(binary, fixture.contents.join("MacOS/Kiseki"));
                Ok("x86_64 arm64\n".into())
            })
            .unwrap();
        assert_eq!(version, "1.2.3");
    }
}

#[test]
fn mismatched_casks_and_minimum_metadata_are_rejected_before_lipo() {
    let fixture = Fixture::new();
    for (path, value, error) in [
        (
            "full_token",
            json!("example/tap/kiseki"),
            "naviapps/tap/kiseki",
        ),
        ("version", json!(""), "stable Kiseki version"),
        ("version", json!(123), "stable Kiseki version"),
        ("version", json!("local preview"), "stable Kiseki version"),
        ("depends_on", json!({}), "one minimum macOS version"),
        (
            "depends_on",
            json!({"macos": {">=": ["26", "27"]}}),
            "one minimum macOS version",
        ),
        (
            "depends_on",
            json!({"macos": {">=": [26]}}),
            "numeric components",
        ),
    ] {
        let mut cask = Fixture::cask();
        cask[path] = value;
        fixture.write_cask(json!({"casks": [cask]}));
        fixture.reject_before_lipo(error);
    }
    fixture.write_cask(json!({"casks": [Fixture::cask(), Fixture::cask()]}));
    fixture.reject_before_lipo("one Homebrew cask");
}

#[test]
fn wrong_or_untyped_plist_metadata_fails_before_lipo() {
    let fixture = Fixture::new();
    for (original, revised, error) in [
        (
            "com.naviapps.Kiseki",
            "com.naviapps.Kiseki.QA",
            "bundle identifier",
        ),
        (
            "<string>1.2.3</string>",
            "<integer>123</integer>",
            "Installed bundle version",
        ),
        ("1.2.3", "1.2.4", "Installed bundle version"),
        (
            "<string>Kiseki</string>",
            "<string>../Kiseki</string>",
            "Installed CFBundleExecutable",
        ),
        (
            "<string>Kiseki</string>",
            "<false/>",
            "Installed CFBundleExecutable",
        ),
        (
            UPDATE_FEED,
            "https://downloads.kisekiapp.com/appcast.xml",
            "Installed SUFeedURL",
        ),
        (
            "<key>SUFeedURL</key>",
            "<key>OtherFeedURL</key>",
            "Installed SUFeedURL",
        ),
        (
            "<string>26.0</string>",
            "<integer>26</integer>",
            "numeric components",
        ),
        ("26.0", "26.1", "match the cask's macOS"),
    ] {
        fixture.write_plist(&METADATA.replace(original, revised));
        fixture.reject_before_lipo(error);
    }
    for (invalid, error) in [
        ("<plist", "Invalid bundle metadata"),
        (
            "<plist><array><string>Kiseki</string></array></plist>",
            "property-list dictionary",
        ),
    ] {
        fixture.write_plist(invalid);
        fixture.reject_before_lipo(error);
    }
}

#[test]
fn rejects_invalid_minimum_version_components() {
    for value in [
        "26.0.0.0",
        "+26",
        " 26",
        "２６",
        "26.",
        "26..0",
        "4294967296",
        "",
    ] {
        assert!(macos_version(Some(value)).is_err(), "{value:?}");
    }
}

#[test]
fn requires_a_binary_with_both_named_slices() {
    let fixture = Fixture::new();
    for arches in ["arm64", "x86_64", "x86_64 arm64e"] {
        assert!(
            fixture
                .verify(|_| Ok(arches.into()))
                .unwrap_err()
                .contains("must contain arm64 and x86_64 slices"),
            "{arches}"
        );
    }
    assert_eq!(
        fixture
            .verify(|_| Err("inspection failed".into()))
            .unwrap_err(),
        "inspection failed"
    );
    fs::remove_file(fixture.contents.join("MacOS/Kiseki")).unwrap();
    fixture.reject_before_lipo("bundle executable is missing");
}

#[test]
#[cfg(target_os = "macos")]
fn native_lipo_checks_synthetic_objects_in_the_installed_bundle() {
    use std::process::Command;

    let fixture = Fixture::new();
    let c = fixture.root.path().join("fixture.c");
    fs::write(&c, "int fixture(void) { return 42; }\n").unwrap();
    let objects = ["arm64", "x86_64"].map(|architecture| {
        let object = fixture.root.path().join(format!("{architecture}.o"));
        assert!(
            Command::new("/usr/bin/clang")
                .args(["-arch", architecture, "-c"])
                .arg(&c)
                .arg("-o")
                .arg(&object)
                .status()
                .unwrap()
                .success()
        );
        object
    });
    let binary = fixture.contents.join("MacOS/Kiseki");
    fs::copy(&objects[0], &binary).unwrap();
    assert!(
        fixture
            .verify(command::architectures)
            .unwrap_err()
            .contains("must contain arm64 and x86_64 slices")
    );
    assert!(
        Command::new("/usr/bin/lipo")
            .arg("-create")
            .args(&objects)
            .arg("-output")
            .arg(&binary)
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(fixture.verify(command::architectures).unwrap(), "1.2.3");
}

#[test]
#[cfg(target_os = "macos")]
fn signed_bundle_checks_exact_string_types_in_xml_and_binary_plists() {
    let root = tempfile::tempdir().unwrap();
    let bundle = root.path().join("Kiseki 日本語.app");
    std::fs::create_dir_all(bundle.join("Contents")).unwrap();
    let info = bundle.join("Contents/Info.plist");
    let valid = r#"<key>CFBundleShortVersionString</key><string>1.2.3</string>
<key>CFBundleVersion</key><string>42</string>
<key>Metadata</key><dict><key>SUPublicEDKey</key><string>nested-key</string></dict>
<key>SUPublicEDKey</key><string>fixture&amp;key</string>"#;
    let contents = |body: &str| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>{body}</dict></plist>"#
        )
    };
    let verify = || {
        Metadata::read(&info)?
            .sparkle_key("1.2.3", "42")
            .map(str::to_owned)
    };
    std::fs::write(&info, contents(valid)).unwrap();
    assert_eq!(verify(), Ok("fixture&key".into()));
    let status = std::process::Command::new("/usr/bin/plutil")
        .args(["-convert", "binary1", "--"])
        .arg(&info)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(verify(), Ok("fixture&key".into()));

    for (from, to, error) in [
        (
            "<string>42</string>",
            "<integer>42</integer>",
            "bundle build must match",
        ),
        (
            "<string>1.2.3</string>",
            "<string>1.2.4</string>",
            "marketing version must match",
        ),
        (
            "<string>fixture&amp;key</string>",
            "<integer>1</integer>",
            "provide a Sparkle public key",
        ),
        (
            "<string>fixture&amp;key</string>",
            "<string> \n </string>",
            "provide a Sparkle public key",
        ),
        (
            "<key>SUPublicEDKey</key><string>fixture&amp;key</string>",
            "",
            "provide a Sparkle public key",
        ),
    ] {
        std::fs::write(&info, contents(&valid.replace(from, to))).unwrap();
        assert!(verify().unwrap_err().contains(error));
    }
}
