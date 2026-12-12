use std::{fs::File, io::BufReader, path::Path};

use crate::release::{VersionedCask, decimal};

const UPDATE_FEED: &str = "https://github.com/naviapps/kiseki/releases/latest/download/appcast.xml";
const INVALID_MINIMUM: &str = "Expected a macOS version with one to three numeric components";
const CONTENTS: &str = "kiseki-apps/Kiseki.app/Contents";
const EXECUTABLE: &str = "Kiseki";

pub(crate) struct Metadata(plist::Dictionary);

impl Metadata {
    pub(crate) fn read(path: &Path) -> Result<Self, String> {
        let file = File::open(path)
            .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
        let value = plist::Value::from_reader(BufReader::new(file))
            .map_err(|error| format!("Invalid bundle metadata: {error}"))?;
        value
            .into_dictionary()
            .map(Self)
            .ok_or_else(|| "Bundle metadata must be a property-list dictionary".into())
    }

    fn string(&self, name: &str) -> Option<&str> {
        self.0.get(name).and_then(plist::Value::as_string)
    }

    pub(crate) fn sparkle_key(&self, version: &str, build: &str) -> Result<&str, String> {
        let key = self
            .string("SUPublicEDKey")
            .filter(|text| !text.trim().is_empty())
            .ok_or("The signed bundle must provide a Sparkle public key in SUPublicEDKey")?;
        if self.string("CFBundleShortVersionString") != Some(version) {
            return Err(format!(
                "Signed bundle marketing version must match cask version {version}"
            ));
        }
        if self.string("CFBundleVersion") != Some(build) {
            return Err(format!(
                "Signed bundle build must match appcast build {build}"
            ));
        }
        Ok(key)
    }
}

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

pub(crate) fn verify_installed(
    root: &Path,
    cask: &VersionedCask<'_>,
    inspect_binary: impl FnOnce(&Path) -> Result<String, String>,
) -> Result<Metadata, String> {
    let version = cask.version;
    let Some([minimum]) = cask.entry["depends_on"]["macos"][">="]
        .as_array()
        .map(Vec::as_slice)
    else {
        return Err("Expected one minimum macOS version in the cask".into());
    };

    let contents = root.join(CONTENTS);
    let metadata = Metadata::read(&contents.join("Info.plist"))?;
    let string = |key| metadata.string(key);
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
    Ok(metadata)
}

#[cfg(test)]
mod tests;
