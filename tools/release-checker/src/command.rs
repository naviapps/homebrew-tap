use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::Path,
    process::{Command, Stdio},
};

use roxmltree::Document;

const PLIST_DOCTYPE: &str = "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n";

fn curl_command(release: &str, name: &str, maximum: usize) -> Command {
    let mut command = Command::new("/usr/bin/curl");
    command
        .args([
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
        ])
        .arg((maximum + 1).to_string())
        .args(["--", &format!("{release}/{name}")]);
    command
}

fn read_download(command: &mut Command, name: &str, maximum: usize) -> Result<Vec<u8>, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not download published {name}: {error}"))?;
    let stdout = child.stdout.take().expect("download output is piped");
    let mut bytes = Vec::new();
    let read = stdout.take(maximum as u64 + 1).read_to_end(&mut bytes);
    let oversized = bytes.len() > maximum;
    if oversized || read.is_err() {
        let _ = child.kill();
    }
    let status = child
        .wait()
        .map_err(|error| format!("Could not finish downloading published {name}: {error}"))?;
    if oversized || status.code() == Some(63) {
        return Err(format!("Published {name} exceeds the size limit"));
    }
    if status.code() == Some(1) {
        return Err(format!("Published {name} must be transferred over HTTPS"));
    }
    read.map_err(|error| format!("Could not read published {name}: {error}"))?;
    if !status.success() {
        return Err(format!("Could not download published {name}: {status}"));
    }
    Ok(bytes)
}

pub(crate) fn download(release: &str, name: &str, maximum: usize) -> Result<Vec<u8>, String> {
    read_download(&mut curl_command(release, name, maximum), name, maximum)
}

pub(crate) fn plist_strings(path: &Path) -> Result<HashMap<String, String>, String> {
    let source =
        File::open(path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let output = Command::new("/usr/bin/plutil")
        .args(["-convert", "xml1", "-o", "-", "--", "-"])
        .stdin(source)
        .stderr(Stdio::null())
        .output()
        .map_err(|error| format!("Could not read bundle metadata: {error}"))?;
    if !output.status.success() {
        return Ok(HashMap::new());
    }
    let xml = std::str::from_utf8(&output.stdout).map_err(|_| "Bundle metadata is not UTF-8")?;
    // plutil emits the standard plist DTD. The XML parser does not process DTDs.
    let plist = xml
        .split_once('\n')
        .and_then(|(_, plist)| plist.strip_prefix(PLIST_DOCTYPE))
        .unwrap_or(xml);
    let document =
        Document::parse(plist).map_err(|error| format!("Invalid bundle metadata: {error}"))?;
    let root = document.root_element();
    let Some(dict) = root
        .first_element_child()
        .filter(|dict| root.has_tag_name("plist") && dict.has_tag_name("dict"))
    else {
        return Ok(HashMap::new());
    };

    Ok(dict
        .children()
        .filter(|node| node.has_tag_name("key"))
        .filter_map(|key| {
            let value = key.next_sibling_element()?;
            value.has_tag_name("string").then(|| {
                (
                    key.text().unwrap_or_default().to_owned(),
                    value.text().unwrap_or_default().to_owned(),
                )
            })
        })
        .collect())
}

pub(crate) fn architectures(binary: &Path) -> Result<String, String> {
    let output = Command::new("/usr/bin/lipo")
        .arg("-archs")
        .arg(binary)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| {
            format!("Could not inspect installed executable architectures: {error}")
        })?;
    if !output.status.success() {
        return Err(format!(
            "Could not inspect installed executable architectures: {}",
            output.status
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|_| "Installed executable architectures are not UTF-8".to_owned())
}

pub(crate) fn verify_bundle<'a>(
    fields: &'a HashMap<String, String>,
    version: &str,
    build: &str,
) -> Result<&'a str, String> {
    let key = fields
        .get("SUPublicEDKey")
        .map(String::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or("The signed bundle must provide a Sparkle public key in SUPublicEDKey")?;
    if fields.get("CFBundleShortVersionString").map(String::as_str) != Some(version) {
        return Err(format!(
            "Signed bundle marketing version must match cask version {version}"
        ));
    }
    if fields.get("CFBundleVersion").map(String::as_str) != Some(build) {
        return Err(format!(
            "Signed bundle build must match appcast build {build}"
        ));
    }
    Ok(key)
}

#[cfg(test)]
mod tests;
