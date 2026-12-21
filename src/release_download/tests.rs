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
