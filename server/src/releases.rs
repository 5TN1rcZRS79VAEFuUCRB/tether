//! The newest release of the apps, from GitHub. The server checks for it so
//! the apps can learn about updates by asking only their own server; asking
//! GitHub themselves would show it every user's address.

use std::{
    sync::{Arc, RwLock},
    time::Duration,
};

use serde::Deserialize;
use tether_proto::Release;

/// How often to look for a new release. GitHub answers 60 times an hour.
const EVERY: Duration = Duration::from_secs(600);

#[derive(Clone, Default)]
pub struct Releases(Arc<RwLock<Option<Release>>>);

impl Releases {
    pub fn latest(&self) -> Option<Release> {
        self.0.read().unwrap().clone()
    }

    pub fn set(&self, release: Option<Release>) {
        *self.0.write().unwrap() = release;
    }

    /// Check `repo` ("owner/name") now and then every ten minutes, for as long as
    /// the server runs. A failed check keeps what the last one found.
    pub async fn watch(self, repo: String, http: reqwest::Client) {
        let mut tick = tokio::time::interval(EVERY);
        loop {
            tick.tick().await;
            match fetch(&repo, &http).await {
                Ok(release) => {
                    if release != self.latest() {
                        tracing::info!(
                            version = release.as_ref().map(|release| release.version.as_str()),
                            "latest release"
                        );
                    }
                    self.set(release);
                }
                Err(error) => tracing::warn!("couldn't check for a new release: {error:#}"),
            }
        }
    }
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

async fn fetch(repo: &str, http: &reqwest::Client) -> anyhow::Result<Option<Release>> {
    let response = http
        .get(format!("https://api.github.com/repos/{repo}/releases/latest"))
        .header(reqwest::header::USER_AGENT, "tether-server")
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await?;
    // No release yet.
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let response = response.error_for_status()?;
    Ok(release_from(response.json().await?))
}

/// The parts the apps need; the Android download is the arm64 APK (phones)
/// when there are several.
fn release_from(github: GithubRelease) -> Option<Release> {
    if github.draft || github.prerelease {
        return None;
    }
    let find = |test: &dyn Fn(&str) -> bool| {
        github.assets.iter().find(|asset| test(&asset.name)).map(|asset| asset.browser_download_url.clone())
    };
    let apk = |name: &str| name.ends_with(".apk");
    Some(Release {
        version: github.tag_name.trim_start_matches('v').to_owned(),
        page_url: github.html_url.clone(),
        windows_url: find(&|name| name.ends_with("-setup.exe")),
        android_url: find(&|name| apk(name) && name.contains("arm64")).or_else(|| find(&apk)),
        linux_url: find(&|name| name.ends_with("-linux-x86_64.tar.gz")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_github_release() {
        let github: GithubRelease = serde_json::from_value(serde_json::json!({
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/o/r/releases/tag/v0.2.0",
            "draft": false,
            "prerelease": false,
            "assets": [
                { "name": "Tether-0.2.0-x86_64.apk", "browser_download_url": "https://d/x86.apk" },
                { "name": "Tether-0.2.0-arm64-v8a.apk", "browser_download_url": "https://d/arm.apk" },
                { "name": "Tether-0.2.0-setup.exe", "browser_download_url": "https://d/setup.exe" },
                { "name": "Tether-0.2.0-linux-x86_64.tar.gz.sig", "browser_download_url": "https://d/linux.sig" },
                { "name": "Tether-0.2.0-linux-x86_64.tar.gz", "browser_download_url": "https://d/linux.tar.gz" },
            ],
        }))
        .unwrap();
        assert_eq!(
            release_from(github),
            Some(Release {
                version: "0.2.0".into(),
                page_url: "https://github.com/o/r/releases/tag/v0.2.0".into(),
                windows_url: Some("https://d/setup.exe".into()),
                android_url: Some("https://d/arm.apk".into()),
                linux_url: Some("https://d/linux.tar.gz".into()),
            })
        );
    }
}
