use sparkle_release::parse_sha256;
use std::{
    fs::{self, Permissions},
    io::{self, Write},
    ops::Range,
    path::Path,
};

use crate::release::{self, LocalImage};

fn cask_field(source: &str, name: &str) -> Option<Range<usize>> {
    let prefix = format!("  {name} \"");
    let mut field = None;
    let mut offset = 0;
    for raw in source.split_inclusive('\n') {
        let start = offset + prefix.len();
        offset += raw.len();
        let line = raw.trim_end_matches(['\n', '\r']);
        let directive = line
            .trim_start()
            .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
            .next();
        // The cask's livecheck refers to its download URL without declaring one.
        if directive != Some(name) || line == "    url :url" {
            continue;
        }
        let value = line.strip_prefix(&prefix)?.strip_suffix('"')?;
        if field.replace(start..start + value.len()).is_some() {
            return None;
        }
    }
    field
}

fn cask_fields(source: &str) -> Option<(Range<usize>, Range<usize>)> {
    let mut lines = source.lines();
    if lines.next() != Some("cask \"kiseki\" do") || lines.next_back() != Some("end") {
        return None;
    }
    let version = cask_field(source, "version")?;
    let checksum = cask_field(source, "sha256")?;
    let url = cask_field(source, "url")?;
    if !release::version_number(&source[version.clone()])
        || parse_sha256(&source[checksum.clone()]).is_none()
        || source[url] != release::dmg_url("#{version}")
        || version.end > checksum.start
    {
        return None;
    }
    Some((version, checksum))
}

fn read_cask(path: &Path) -> io::Result<(String, Permissions)> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    if !parent.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("expected an ordinary Casks directory"));
    }
    let info = path.symlink_metadata()?;
    if !info.is_file() {
        return Err(io::Error::other("expected an ordinary cask file"));
    }
    Ok((fs::read_to_string(path)?, info.permissions()))
}

fn replace_cask(
    path: &Path,
    source: String,
    permissions: Permissions,
    updated: &str,
) -> io::Result<bool> {
    if updated == source {
        return Ok(false);
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(updated.as_bytes())?;
    staged.as_file().set_permissions(permissions.clone())?;
    staged.as_file().sync_all()?;
    if read_cask(path)? != (source, permissions) {
        return Err(io::Error::other("cask changed during release verification"));
    }
    staged.persist(path).map_err(|error| error.error)?;
    Ok(true)
}

pub(crate) fn update(
    path: &Path,
    version: &str,
    dmg: Option<&Path>,
    download: impl FnMut(&str, &str, usize) -> Result<Vec<u8>, String>,
) -> Result<bool, String> {
    let cask_error = |error| format!("Could not update {}: {error}", path.display());
    let (source, permissions) = read_cask(path).map_err(cask_error)?;
    let (version_field, checksum_field) = cask_fields(&source)
        .ok_or("Expected the Kiseki cask with one version, SHA-256 and versioned download URL")?;
    let current_digest =
        (&source[version_field.clone()] == version).then_some(&source[checksum_field.clone()]);
    let image = dmg.map(|path| LocalImage { path, bundle: None });
    let digest = release::verify_release(version, current_digest, image, download)?;
    let updated = format!(
        "{}{version}{}{digest}{}",
        &source[..version_field.start],
        &source[version_field.end..checksum_field.start],
        &source[checksum_field.end..],
    );
    replace_cask(path, source, permissions, &updated).map_err(cask_error)
}

#[cfg(test)]
mod tests;
