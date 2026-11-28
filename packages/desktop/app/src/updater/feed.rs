//! The release feed: the latest release's tag, its `alloy-update.yml`, and
//! the installer that file names.

use std::path::Path;

use anyhow::{Context as _, Result, anyhow, bail};
use futures::StreamExt;
use serde::Deserialize;
use tokio::io::AsyncWriteExt;
use url::Url;

const RELEASES: &str = "https://github.com/zekurio/alloy/releases";
/// The release asset that describes the update. Electron installs read
/// `latest.yml`, which releases no longer publish, so they are not offered the
/// native installer.
const FEED: &str = "alloy-update.yml";

/// A release newer than the running app.
#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    /// The installer's file name, which the signature names too.
    pub file: String,
    /// The installer's minisign signature (`alloySignature`), if the
    /// release has one.
    pub signature: Option<String>,
    pub url: Url,
}

pub fn client() -> Result<reqwest::Client> {
    alloy_desktop::server::install_crypto_provider();
    Ok(reqwest::Client::builder()
        .user_agent(format!(
            "Alloy-Desktop/{} ({}; {})",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        ))
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()?)
}

/// Where the feed and the installer live. Debug builds can point it at
/// another folder with `ALLOY_DEV_UPDATE_FEED`.
async fn release_folder(client: &reqwest::Client) -> Result<Url> {
    #[cfg(debug_assertions)]
    if let Some(feed) = super::dev::feed() {
        return Ok(feed);
    }
    #[derive(Deserialize)]
    struct Latest {
        tag_name: String,
    }
    // github.com answers this with the latest release that is neither a
    // draft nor a prerelease.
    let latest: Latest = client
        .get(format!("{RELEASES}/latest"))
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let mut url = Url::parse(&format!("{RELEASES}/download/"))?;
    url.path_segments_mut()
        .map_err(|()| anyhow!("The release URL has no path."))?
        .pop_if_empty()
        .push(&latest.tag_name)
        .push("");
    Ok(url)
}

/// The latest release when it is newer than `current`, else None.
pub async fn latest(client: &reqwest::Client, current: &str) -> Result<Option<Release>> {
    let folder = release_folder(client).await?;
    let text = client
        .get(folder.join(FEED)?)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let info = UpdateInfo::parse(&text);
    let version = info
        .version
        .with_context(|| format!("{FEED} names no version"))?;
    let file = info
        .path
        .with_context(|| format!("{FEED} names no installer"))?;
    // The file name ends up in a local path and in the signature check.
    if file.is_empty() || file.contains(['/', '\\']) || file.starts_with('.') {
        bail!("{FEED} names an invalid installer: {file:?}");
    }
    if !is_newer(&version, current) {
        return Ok(None);
    }
    let mut url = folder.clone();
    url.path_segments_mut()
        .map_err(|()| anyhow!("The release URL has no path."))?
        .pop_if_empty()
        .push(&file);
    Ok(Some(Release {
        version,
        file,
        signature: info.signature.filter(|signature| !signature.is_empty()),
        url,
    }))
}

/// Downloads `release` to `path`, reporting the downloaded share from 0 to 1.
pub async fn download(
    client: &reqwest::Client,
    release: &Release,
    path: &Path,
    progress: impl Fn(f32),
) -> Result<()> {
    let response = client
        .get(release.url.clone())
        .send()
        .await?
        .error_for_status()?;
    let total = response.content_length().filter(|total| *total > 0);
    let mut file = tokio::fs::File::create(path).await?;
    let mut received: u64 = 0;
    let mut body = response.bytes_stream();
    while let Some(chunk) = body.next().await {
        let chunk = chunk?;
        file.write_all(&chunk).await?;
        received += chunk.len() as u64;
        if let Some(total) = total {
            progress((received as f64 / total as f64).clamp(0., 1.) as f32);
        }
    }
    file.flush().await?;
    file.sync_all().await?;
    Ok(())
}

/// The fields of the feed the app reads: top-level `key: value` lines,
/// written plainly or single-quoted.
#[derive(Default)]
struct UpdateInfo {
    version: Option<String>,
    path: Option<String>,
    signature: Option<String>,
}

impl UpdateInfo {
    fn parse(text: &str) -> Self {
        let mut info = Self::default();
        for line in text.lines() {
            // Only top-level keys count; nested ones are indented.
            if line.starts_with([' ', '\t', '-']) {
                continue;
            }
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let value = unquote(value.trim());
            match key.trim() {
                "version" => info.version = Some(value),
                "path" => info.path = Some(value),
                "alloySignature" => info.signature = Some(value),
                _ => {}
            }
        }
        info
    }
}

fn unquote(value: &str) -> String {
    if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    if let Some(inner) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        return inner.to_owned();
    }
    value.to_owned()
}

/// `X.Y.Z` without a prerelease part; prereleases are never offered.
fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    let version = version.trim().trim_start_matches('v');
    let mut parts = version.split('.');
    let parsed = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    parts.next().is_none().then_some(parsed)
}

/// Downgrades and prereleases are never offered.
fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(candidate), Some(current)) => candidate > current,
        _ => false,
    }
}
