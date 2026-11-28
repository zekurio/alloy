//! Debug-only updater override, for trying the update flow without a
//! release: `ALLOY_DEV_UPDATE_FEED=<url>` names a folder with
//! `alloy-update.yml` and the installer it names, read instead of the latest
//! GitHub release.
//! With `ALLOY_DEV_UPDATE_PUBLIC_KEY` (the base64 public key file the release
//! would compile in) it turns updates on on any platform, and the first check
//! runs 5 seconds after launch. Installing still needs Windows.

use url::Url;

fn var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

pub fn feed() -> Option<Url> {
    let mut feed = var("ALLOY_DEV_UPDATE_FEED")?;
    if !feed.ends_with('/') {
        feed.push('/');
    }
    Url::parse(&feed).ok()
}

pub fn public_keys() -> Option<String> {
    var("ALLOY_DEV_UPDATE_PUBLIC_KEY")
}
