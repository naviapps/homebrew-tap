use super::*;

#[test]
fn curl_ignores_user_configuration_and_bounds_https_redirects() {
    let command = curl_command("https://example.invalid/v1", "SHA256SUMS", 65536);
    assert_eq!(command.get_program(), "/usr/bin/curl");
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        [
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "10",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "30",
            "--max-filesize",
            "65537",
            "--",
            "https://example.invalid/v1/SHA256SUMS",
        ],
    );
}

#[test]
fn read_requires_complete_successful_response_within_the_byte_limit() {
    for (script, expected, message) in [
        ("printf 1234", Some(b"1234".as_slice()), ""),
        ("printf 12345", None, "exceeds the size limit"),
        ("printf partial; exit 63", None, "exceeds the size limit"),
        (
            "printf 1234; exit 1",
            None,
            "must be transferred over HTTPS",
        ),
        ("printf 1234; exit 22", None, "Could not download published"),
    ] {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        let output = read_download(&mut command, "SHA256SUMS", 4);
        if let Some(expected) = expected {
            assert_eq!(output.unwrap(), expected);
        } else {
            assert!(output.unwrap_err().contains(message), "{script}");
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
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
    let verify = || verify_bundle(&plist_strings(&info)?, "1.2.3", "42").map(str::to_owned);
    std::fs::write(&info, contents(valid)).unwrap();
    assert_eq!(verify(), Ok("fixture&key".into()));
    let status = Command::new("/usr/bin/plutil")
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
