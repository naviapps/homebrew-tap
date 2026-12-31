use super::*;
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

pub(crate) fn universal_executable_fixture() -> Vec<u8> {
    const CPU_ARM64: u32 = 0x0100_000c;
    const CPU_X86_64: u32 = 0x0100_0007;

    // The big-endian fat header is followed by two little-endian MH_EXECUTE headers.
    #[rustfmt::skip]
    let table = [
        0xcafe_babe, 2,
        CPU_ARM64, 0, 48, 32, 2,
        CPU_X86_64, 3, 80, 32, 2,
    ];
    let mut binary: Vec<u8> = table.into_iter().flat_map(u32::to_be_bytes).collect();
    for (cpu_type, cpu_subtype) in [(CPU_ARM64, 0), (CPU_X86_64, 3)] {
        let header = [0xfeed_facf, cpu_type, cpu_subtype, 2, 0, 0, 0, 0];
        binary.extend(header.into_iter().flat_map(u32::to_le_bytes));
    }
    binary
}

struct Fixture {
    root: tempfile::TempDir,
    contents: PathBuf,
    cask_info: serde_json::Value,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let contents = root.path().join("Kiseki.app/Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        let fixture = Self {
            root,
            contents,
            cask_info: json!({"casks": [Self::cask()]}),
        };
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

    fn write_plist(&self, metadata: &str) {
        fs::write(self.contents.join("Info.plist"), metadata).unwrap();
    }

    fn executable(&self) -> PathBuf {
        self.contents.join("MacOS/Kiseki")
    }

    fn verify(&self) -> Result<String, String> {
        let cask = VersionedCask::read(&self.cask_info)?;
        verify(&self.root.path().join("Kiseki.app"), &cask).map(|_| cask.version.to_owned())
    }

    fn assert_rejected(&self, diagnostic: &str) {
        let error = self.verify().unwrap_err();
        assert!(error.contains(diagnostic), "{error:?}");
    }
}

#[test]
fn equivalent_minimum_versions_accept_declared_universal_executable() {
    let fixture = Fixture::new();
    fs::write(fixture.executable(), universal_executable_fixture()).unwrap();
    for minimum in ["26", "26.0", "26.0.0", "00026.000.0"] {
        let revised = METADATA.replace("26.0", minimum);
        fixture.write_plist(&revised);
        assert_eq!(fixture.verify().unwrap(), "1.2.3");
    }
}

#[test]
fn mismatched_casks_and_minimum_metadata_fail_before_executable_checks() {
    let mut fixture = Fixture::new();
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
        fixture.cask_info = json!({"casks": [cask]});
        fixture.assert_rejected(error);
    }
    fixture.cask_info = json!({"casks": [Fixture::cask(), Fixture::cask()]});
    fixture.assert_rejected("one Homebrew cask");
}

#[test]
fn wrong_or_untyped_plist_metadata_fails_before_executable_checks() {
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
        fixture.assert_rejected(error);
    }
    for (invalid, error) in [
        ("<plist", "Invalid bundle metadata"),
        (
            "<plist><array><string>Kiseki</string></array></plist>",
            "property-list dictionary",
        ),
    ] {
        fixture.write_plist(invalid);
        fixture.assert_rejected(error);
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
fn rejects_missing_or_invalid_declared_executable() {
    let fixture = Fixture::new();
    let binary = fixture.executable();
    let mut image = universal_executable_fixture();
    fs::write(binary.with_file_name("Other"), &image).unwrap();
    fixture.assert_rejected("bundle executable is missing");
    image[80..84].fill(0); // Corrupt only the x86_64 Mach-O magic.
    fs::write(&binary, image).unwrap();
    fixture.assert_rejected("x86_64: Expected a 64-bit Mach-O executable");
}

#[test]
#[cfg(target_os = "macos")]
fn native_check_requires_a_universal_linked_executable() {
    use std::process::Command;

    let fixture = Fixture::new();
    let c = fixture.root.path().join("fixture.c");
    fs::write(&c, "int main(void) { return 0; }\n").unwrap();
    let binary = fixture.executable();
    let compile = |arguments: &[&str]| {
        assert!(
            Command::new("/usr/bin/clang")
                .args(arguments)
                .arg(&c)
                .arg("-o")
                .arg(&binary)
                .status()
                .unwrap()
                .success()
        );
    };
    compile(&["-arch", "arm64"]);
    fixture.assert_rejected("Invalid installed executable");
    compile(&["-arch", "arm64", "-arch", "x86_64", "-c"]);
    fixture.assert_rejected("Invalid installed executable");
    compile(&["-arch", "arm64", "-arch", "x86_64"]);
    assert_eq!(fixture.verify().unwrap(), "1.2.3");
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
    let verify = || Metadata::read(&info)?.sparkle_key("42").map(str::to_owned);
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
