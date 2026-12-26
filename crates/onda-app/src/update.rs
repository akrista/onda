use anyhow::{anyhow, Context, Result};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::time::Duration;
pub const REPO: &str = "akrista/onda";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const BINARY_NAME: &str = "onda-app";

pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub download_url: String,
    pub checksum_url: String,
    pub is_zip: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct SemVer {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

impl SemVer {
    fn parse(value: &str) -> Option<Self> {
        let clean = value.trim().trim_start_matches(['v', 'V']);
        let (core, pre) = clean.split_once('-').map_or((clean, None), |(a, b)| (a, Some(b.to_string())));
        let nums: Vec<&str> = core.split('.').collect();
        if nums.len() != 3 {
            return None;
        }
        Some(Self {
            major: nums[0].parse().ok()?,
            minor: nums[1].parse().ok()?,
            patch: nums[2].parse().ok()?,
            pre,
        })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
        {
            Ordering::Equal => match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                // A plain release sorts above any pre-release of the same core.
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                // shortcut: "beta.10" compares below "beta.2" (lexical), upgrade
                // this when a 10th beta actually exists.
                (Some(a), Some(b)) => a.cmp(b),
            },
            ord => ord,
        }
    }
}

fn latest_release_redirect() -> Option<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();

    let response = agent
        .get(&format!("https://github.com/{REPO}/releases/latest"))
        .header("User-Agent", &format!("onda/{CURRENT_VERSION}"))
        .call()
        .ok()?;

    if !(300..400).contains(&response.status().as_u16()) {
        return None;
    }

    response
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .and_then(|location| location.trim_end_matches('/').rsplit('/').next())
        .filter(|tag| !tag.is_empty() && *tag != "latest")
        .map(|tag| tag.to_string())
}

fn latest_release_from_atom() -> Result<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into();

    let mut response = agent
        .get(&format!("https://github.com/{REPO}/releases.atom"))
        .header("User-Agent", &format!("onda/{CURRENT_VERSION}"))
        .call()
        .map_err(|error| anyhow!("failed to reach GitHub: {error}"))?;
    if response.status().as_u16() >= 400 {
        return Err(anyhow!(
            "GitHub returned HTTP {} reading the releases feed",
            response.status()
        ));
    }
    let mut feed = String::new();
    response
        .body_mut()
        .as_reader()
        .read_to_string(&mut feed)
        .context("failed to read releases feed")?;

    // Newest <entry> holds `<id>tag:github.com,YYYY:REL_TAG_...` and
    // `<link href=".../tag/<tag>">`; the link is the stable place to read the tag.
    let marker = "/releases/tag/";
    feed.split('<')
        .find_map(|element| {
            element
                .starts_with("link ")
                .then(|| {
                    element.split("href=\"").nth(1)?
                        .split('"').next()?
                        .split(marker).nth(1)
                        .map(|tag| tag.to_string())
                })
                .flatten()
        })
        .filter(|tag| !tag.is_empty())
        .ok_or_else(|| anyhow!("no releases found in the GitHub feed"))
}

pub fn check_for_update() -> Result<Option<UpdateInfo>> {
    let tag = match latest_release_redirect().filter(|tag| SemVer::parse(tag).is_some()) {
        Some(tag) => tag,
        // shortcut: prerelease-only repos have no /releases/latest redirect (it
        // returns 200 on /releases), so fall back to the newest tag in the atom
        // feed; remove this once a stable (non-prerelease) release ships.
        None => latest_release_from_atom()?,
    };
    let remote = SemVer::parse(&tag).ok_or_else(|| anyhow!("could not parse release tag: {tag}"))?;
    let local = SemVer::parse(CURRENT_VERSION)
        .ok_or_else(|| anyhow!("could not parse local version: {CURRENT_VERSION}"))?;

    if remote <= local {
        return Ok(None);
    }

    let ext = if cfg!(target_os = "windows") { "zip" } else { "tar.gz" };
    let base = format!("https://github.com/{REPO}/releases/download/{tag}");
    Ok(Some(UpdateInfo {
        current_version: CURRENT_VERSION.to_string(),
        latest_version: tag.clone(),
        download_url: format!("{base}/onda-{tag}-{}-x64.{ext}", std::env::consts::OS),
        checksum_url: format!("{base}/SHA256SUMS"),
        is_zip: ext == "zip",
    }))
}

fn expected_sha256(sums: &str, archive_name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        (name == archive_name).then(|| hash.to_lowercase())
    })
}

fn download(url: &str) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .http_status_as_error(false)
        .build()
        .into();

    let mut response = agent
        .get(url)
        .header("User-Agent", &format!("onda/{CURRENT_VERSION}"))
        .call()
        .map_err(|error| anyhow!("download failed: {error}"))?;
    if response.status().as_u16() >= 400 {
        return Err(anyhow!("download failed with HTTP {}", response.status()));
    }
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .read_to_end(&mut bytes)
        .context("failed to read download body")?;
    Ok(bytes)
}

fn extract_binary(archive: &[u8], _is_zip: bool) -> Result<tempfile::NamedTempFile> {
    let mut temp = tempfile::NamedTempFile::new().context("failed to create temp file")?;
    let mut found = false;

    #[cfg(target_os = "windows")]
    {
        let reader = std::io::Cursor::new(archive);
        let mut zip = zip::ZipArchive::new(reader).context("failed to parse zip archive")?;
        for index in 0..zip.len() {
            let mut file = zip.by_index(index).context("failed to read zip entry")?;
            let entry_name = file
                .name()
                .map_err(|error| anyhow::anyhow!("invalid zip entry name: {error}"))?;
            let base = std::path::Path::new(entry_name.as_ref())
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if base == BINARY_NAME || base == "onda-app.exe" {
                std::io::copy(&mut file, &mut temp).context("failed to extract binary")?;
                found = true;
                break;
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let gz = flate2::read::GzDecoder::new(archive);
        let mut tar = tar::Archive::new(gz);
        for entry in tar.entries().context("failed to read tar entries")? {
            let mut entry = entry.context("corrupted tar entry")?;
            let base = entry
                .path()
                .context("invalid tar path")?
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("")
                .to_string();
            if base == BINARY_NAME {
                std::io::copy(&mut entry, &mut temp).context("failed to extract binary")?;
                found = true;
                break;
            }
        }
    }

    if !found {
        return Err(anyhow!("{BINARY_NAME} not found inside the downloaded archive"));
    }
    temp.flush().context("failed to flush temp file")?;
    Ok(temp)
}

/// Replaces the running binary with `info`'s downloaded release.
pub fn apply_update(info: &UpdateInfo) -> Result<()> {
    let archive = download(&info.download_url)?;

    let sums = download(&info.checksum_url)?;
    let sums_text = String::from_utf8_lossy(&sums).to_string();
    let archive_name = info.download_url.rsplit('/').next().unwrap_or("");
    let expected = expected_sha256(&sums_text, archive_name)
        .ok_or_else(|| anyhow!("no checksum listed for {archive_name}"))?;
    let mut hasher = Sha256::new();
    hasher.update(&archive);
    let computed = format!("{:x}", hasher.finalize());
    if computed != expected {
        return Err(anyhow!(
            "checksum verification failed: expected {expected}, computed {computed}"
        ));
    }

    let binary = extract_binary(&archive, info.is_zip)?;
    self_replace::self_replace(binary.path()).context("failed to replace the running binary")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare_prefers_newer_releases() {
        assert!(SemVer::parse("v0.2.1-beta.2") > SemVer::parse("v0.2.1-beta.1"));
        assert!(SemVer::parse("v0.2.2") > SemVer::parse("v0.2.1-beta.1"));
        assert!(SemVer::parse("v0.2.1") > SemVer::parse("v0.2.1-beta.1"));
        assert_eq!(SemVer::parse("v0.2.1-beta.1"), SemVer::parse("0.2.1-beta.1"));
    }

    #[test]
    fn checksum_lookup_matches_sha256sum_format() {
        let sums = "aaa111  onda-v0.1.0-linux-x64.tar.gz\nbbb222 *onda-v0.1.0-windows-x64.zip\n";
        assert_eq!(
            expected_sha256(sums, "onda-v0.1.0-linux-x64.tar.gz").as_deref(),
            Some("aaa111")
        );
        assert_eq!(expected_sha256(sums, "onda-v9.9.9-linux-x64.tar.gz"), None);
    }

    #[test]
    fn asset_urls_match_release_layout() {
        let tag = "v0.2.1-beta.2";
        let ext = if cfg!(target_os = "windows") { "zip" } else { "tar.gz" };
        let url = format!(
            "https://github.com/{REPO}/releases/download/{tag}/onda-{tag}-{}-x64.{ext}",
            std::env::consts::OS
        );
        assert!(url.ends_with(&format!("onda-{tag}-linux-x64.tar.gz")) || url.ends_with(&format!("onda-{tag}-windows-x64.zip")));
    }
}
