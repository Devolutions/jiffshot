//! The GitHub release a portable copy updates to: its version and the two
//! assets the updater downloads (the architecture's zip and SHA256SUMS.txt).

use serde::Deserialize;
use std::fmt;

/// Where release assets may be downloaded from. GitHub redirects these to
/// its download host; the WinHTTP client refuses HTTPS-to-HTTP redirects.
const DOWNLOAD_PREFIX: &str = "https://github.com/Devolutions/jiffshot/releases/download/";
/// The checksum list every release carries.
const CHECKSUMS: &str = "SHA256SUMS.txt";

/// A release version, `X.Y.Z` (the release workflow allows nothing else).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Version {
    major: u32,
    minor: u32,
    patch: u32,
}

impl Version {
    /// Parses `X.Y.Z` or a `vX.Y.Z` tag.
    pub(crate) fn parse(text: &str) -> Option<Version> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let parts: Vec<&str> = text.split('.').collect();
        let [major, minor, patch] = parts.as_slice() else {
            return None;
        };
        let number = |part: &str| -> Option<u32> {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            part.parse().ok()
        };
        Some(Version {
            major: number(major)?,
            minor: number(minor)?,
            patch: number(patch)?,
        })
    }

    /// This build's version.
    pub(crate) fn current() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).expect("the package version is X.Y.Z")
    }

    /// Whether a file version's first three fields are this version.
    pub(crate) fn matches(&self, file: [u16; 3]) -> bool {
        [self.major, self.minor, self.patch] == file.map(u32::from)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// One downloadable file of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

/// The latest release, as far as the portable updater needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Release {
    pub version: Version,
    /// The architecture's portable zip.
    pub archive: Asset,
    /// SHA256SUMS.txt, listing the zip's hash.
    pub checksums: Asset,
}

impl Release {
    /// The release's page on GitHub (its notes).
    pub(crate) fn notes_url(&self) -> String {
        format!("https://github.com/Devolutions/jiffshot/releases/tag/v{}", self.version)
    }
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

/// The portable zip's name for `arch` (`x64` or `arm64`).
pub(crate) fn archive_name(arch: &str, version: Version) -> String {
    format!("Devolutions.Jiffshot-windows-{arch}-{version}.zip")
}

/// Reads GitHub's "latest release" JSON for the `arch` portable build.
pub(crate) fn parse(json: &str, arch: &str) -> Result<Release, String> {
    let api: ApiRelease = serde_json::from_str(json)
        .map_err(|error| format!("GitHub returned an unexpected release description: {error}"))?;
    if api.draft || api.prerelease {
        return Err("the latest GitHub release is not a final release".into());
    }
    let version = Version::parse(&api.tag_name)
        .ok_or_else(|| format!("the latest release tag {:?} is not a version", api.tag_name))?;
    let find = |name: &str| -> Result<Asset, String> {
        let asset = api
            .assets
            .iter()
            .find(|asset| asset.name == name)
            .ok_or_else(|| format!("release {version} has no {name}"))?;
        let expected = format!("{DOWNLOAD_PREFIX}v{version}/{name}");
        if asset.browser_download_url != expected {
            return Err(format!("release {version} lists {name} at an unexpected address"));
        }
        Ok(Asset {
            name: asset.name.clone(),
            url: asset.browser_download_url.clone(),
            size: asset.size,
        })
    };
    Ok(Release {
        version,
        archive: find(&archive_name(arch, version))?,
        checksums: find(CHECKSUMS)?,
    })
}

/// The SHA-256 `sums` (a `sha256sum`-style list) gives for `name`.
pub(crate) fn expected_sha256(sums: &str, name: &str) -> Result<[u8; 32], String> {
    for line in sums.lines() {
        let mut fields = line.split_whitespace();
        let (Some(hash), Some(file), None) = (fields.next(), fields.next(), fields.next()) else {
            continue;
        };
        if file.strip_prefix('*').unwrap_or(file) == name {
            return decode_sha256(hash).ok_or_else(|| format!("{CHECKSUMS} has an invalid hash for {name}"));
        }
    }
    Err(format!("{CHECKSUMS} does not list {name}"))
}

fn decode_sha256(hex: &str) -> Option<[u8; 32]> {
    let bytes = hex.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let digit = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = [0u8; 32];
    for (i, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
        out[i] = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_json(tag: &str, assets: &[(&str, &str)]) -> String {
        let assets: Vec<serde_json::Value> = assets
            .iter()
            .map(|(name, url)| serde_json::json!({ "name": name, "browser_download_url": url, "size": 42 }))
            .collect();
        serde_json::json!({ "tag_name": tag, "draft": false, "prerelease": false, "assets": assets }).to_string()
    }

    fn url(tag: &str, name: &str) -> String {
        format!("{DOWNLOAD_PREFIX}{tag}/{name}")
    }

    #[test]
    fn versions_parse_and_order_numerically() {
        let v = |s| Version::parse(s).unwrap();
        assert_eq!(v("v0.10.0").to_string(), "0.10.0");
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert!(v("0.10.1") > v("0.10.0"));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "1.2.3-beta", "v", "1..3", "+1.2.3"] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
        assert!(v("0.10.0").matches([0, 10, 0]));
        assert!(!v("0.10.0").matches([0, 9, 0]));
        assert!(!v("99.0.0").matches([0, 10, 0]));
    }

    #[test]
    fn parse_picks_the_architecture_zip_and_checksums() {
        let zip = "Devolutions.Jiffshot-windows-arm64-0.12.0.zip";
        let json = release_json(
            "v0.12.0",
            &[
                ("Devolutions.Jiffshot-windows-x64-0.12.0.zip", &url("v0.12.0", "Devolutions.Jiffshot-windows-x64-0.12.0.zip")),
                (zip, &url("v0.12.0", zip)),
                ("SHA256SUMS.txt", &url("v0.12.0", "SHA256SUMS.txt")),
            ],
        );
        let release = parse(&json, "arm64").unwrap();
        assert_eq!(release.version, Version::parse("0.12.0").unwrap());
        assert_eq!(release.archive.name, zip);
        assert_eq!(release.archive.url, url("v0.12.0", zip));
        assert_eq!(release.checksums.name, "SHA256SUMS.txt");
        assert_eq!(release.notes_url(), "https://github.com/Devolutions/jiffshot/releases/tag/v0.12.0");
    }

    #[test]
    fn parse_rejects_missing_or_foreign_assets_and_prereleases() {
        let zip = "Devolutions.Jiffshot-windows-x64-0.12.0.zip";
        let sums = ("SHA256SUMS.txt", url("v0.12.0", "SHA256SUMS.txt"));
        let missing = release_json("v0.12.0", &[(sums.0, &sums.1)]);
        assert!(parse(&missing, "x64").unwrap_err().contains("has no"));

        let foreign = release_json("v0.12.0", &[(zip, "https://example.com/evil.zip"), (sums.0, &sums.1)]);
        assert!(parse(&foreign, "x64").unwrap_err().contains("unexpected address"));

        let other_tag = release_json("v0.12.0", &[(zip, &url("v0.11.0", zip)), (sums.0, &sums.1)]);
        assert!(parse(&other_tag, "x64").is_err());

        let mut pre: serde_json::Value =
            serde_json::from_str(&release_json("v0.12.0", &[(zip, &url("v0.12.0", zip)), (sums.0, &sums.1)])).unwrap();
        pre["prerelease"] = true.into();
        assert!(parse(&pre.to_string(), "x64").is_err());

        assert!(parse(&release_json("nightly", &[]), "x64").unwrap_err().contains("not a version"));
        assert!(parse("<html>", "x64").is_err());
    }

    #[test]
    fn checksums_are_found_by_exact_name() {
        let hash = "3331940959f5806ec6bfb7d49ba56ec80f883b6c375a0f630a5b9ad79612fa99";
        let sums = format!(
            "{}  Devolutions.Jiffshot-windows-x64-0.10.0-symbols.zip\n{hash}  Devolutions.Jiffshot-windows-x64-0.10.0.zip\r\n",
            "4c257085cf1ff6dcfe6c012196a27323ee06804e19134433b9d5c4204bf967bb"
        );
        let got = expected_sha256(&sums, "Devolutions.Jiffshot-windows-x64-0.10.0.zip").unwrap();
        assert_eq!(got[0], 0x33);
        assert_eq!(got[31], 0x99);
        let binary_mode = format!("{hash} *file.zip");
        assert!(expected_sha256(&binary_mode, "file.zip").is_ok());
        assert!(expected_sha256(&sums, "Devolutions.Jiffshot-windows-x64-0.10.zip").is_err());
        assert!(expected_sha256("zz  file.zip", "file.zip").unwrap_err().contains("invalid hash"));
    }
}
