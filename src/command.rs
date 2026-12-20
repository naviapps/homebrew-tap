use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
};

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

#[cfg(test)]
mod tests;
