use std::{collections::HashMap, path::Path};

use crate::{
    command,
    release::{VersionedCask, decimal},
};

const UPDATE_FEED: &str = "https://github.com/naviapps/kiseki/releases/latest/download/appcast.xml";
const INVALID_MINIMUM: &str = "Expected a macOS version with one to three numeric components";
const CONTENTS: &str = "kiseki-apps/Kiseki.app/Contents";
const EXECUTABLE: &str = "Kiseki";

fn macos_version(value: Option<&str>) -> Result<[u32; 3], String> {
    let mut components = value.ok_or(INVALID_MINIMUM)?.split('.');
    let mut normalized = [0; 3];
    for part in &mut normalized {
        let Some(component) = components.next() else {
            break;
        };
        if !decimal(component) {
            return Err(INVALID_MINIMUM.into());
        }
        *part = component.parse().map_err(|_| INVALID_MINIMUM)?;
    }
    if components.next().is_some() {
        return Err(INVALID_MINIMUM.into());
    }
    Ok(normalized)
}

pub(crate) fn verify(
    root: &Path,
    cask: &VersionedCask<'_>,
    inspect_binary: impl FnOnce(&Path) -> Result<String, String>,
) -> Result<HashMap<String, String>, String> {
    let version = cask.version;
    let Some([minimum]) = cask.entry["depends_on"]["macos"][">="]
        .as_array()
        .map(Vec::as_slice)
    else {
        return Err("Expected one minimum macOS version in the cask".into());
    };

    let contents = root.join(CONTENTS);
    let fields = command::plist_strings(&contents.join("Info.plist"))?;
    let string = |key| fields.get(key).map(String::as_str);
    if string("CFBundleIdentifier") != Some("com.naviapps.Kiseki") {
        return Err(
            "Installed Info.plist must declare the bundle identifier com.naviapps.Kiseki".into(),
        );
    }
    if string("CFBundleShortVersionString") != Some(version) {
        return Err(format!(
            "Installed bundle version must match cask version {version}"
        ));
    }
    if string("SUFeedURL") != Some(UPDATE_FEED) {
        return Err(format!(
            "Installed SUFeedURL must match the public update feed {UPDATE_FEED}"
        ));
    }
    let observed = macos_version(string("LSMinimumSystemVersion"))?;
    let minimum = minimum.as_str().ok_or(INVALID_MINIMUM)?;
    if observed != macos_version(Some(minimum))? {
        return Err(format!(
            "Installed bundle must match the cask's macOS {minimum} minimum"
        ));
    }
    if string("CFBundleExecutable") != Some(EXECUTABLE) {
        return Err("Installed CFBundleExecutable must be Kiseki".into());
    }
    let binary = contents.join("MacOS").join(EXECUTABLE);
    if !binary.is_file() {
        return Err("Installed bundle executable is missing".into());
    }
    let architectures = inspect_binary(&binary)?;
    if !["arm64", "x86_64"].into_iter().all(|required| {
        architectures
            .split_ascii_whitespace()
            .any(|arch| arch == required)
    }) {
        return Err("Installed Kiseki executable must contain arm64 and x86_64 slices".into());
    }
    Ok(fields)
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
