//! Finding, downloading and verifying a newer Velora on GitHub Releases. Running the installer is up to
//! the app, and only happens when the user asks for it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::Client;
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::model::ErrorInfo;
use crate::tools::{fetch_to_file, Progress};

const API: &str = "https://api.github.com/repos/ShahzaibAnwar/velora/releases?per_page=20";
/// Installers are only ever taken from here.
const DOWNLOADS: &str = "https://github.com/ShahzaibAnwar/velora/releases/download/";
const INSTALLER_SUFFIX: &str = "_x64-setup.exe";
const MAX_INSTALLER: u64 = 200 * 1024 * 1024;
const MAX_NOTES: usize = 6000;

/// A newer version that can be installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub version: String,
    /// Release notes as published (Markdown).
    pub notes: String,
    pub page_url: String,
    pub size: u64,
    #[serde(skip)]
    pub(crate) installer_url: String,
    #[serde(skip)]
    pub(crate) sha256: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
    browser_download_url: String,
}

fn failed(detail: impl std::fmt::Display) -> ErrorInfo {
    ErrorInfo::new("update", format!("Couldn't check for updates: {detail}"))
}

/// The newest version above `current`. Stable versions are never offered a pre-release.
pub(crate) async fn check(client: &Client, current: &str) -> Result<Option<Update>, ErrorInfo> {
    check_at(client, API, current).await
}

async fn check_at(client: &Client, api: &str, current: &str) -> Result<Option<Update>, ErrorInfo> {
    let fetch = async {
        let resp = client.get(api).header("Accept", "application/vnd.github+json").send().await.map_err(failed)?;
        match resp.status().as_u16() {
            200 => serde_json::from_str::<Vec<Release>>(&resp.text().await.map_err(failed)?).map_err(failed),
            403 | 429 => Err(failed("GitHub is limiting requests from your internet connection. Try again in an hour.")),
            s => Err(failed(format!("GitHub returned HTTP {s}"))),
        }
    };
    let releases = tokio::time::timeout(Duration::from_secs(30), fetch).await.map_err(|_| failed("GitHub didn't respond"))??;
    let current = Version::parse(current).map_err(failed)?;
    Ok(newest(releases, &current))
}

fn newest(releases: Vec<Release>, current: &Version) -> Option<Update> {
    releases
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let version = Version::parse(r.tag_name.trim_start_matches('v')).ok()?;
            if version <= *current || (current.pre.is_empty() && !version.pre.is_empty()) {
                return None;
            }
            // Without a published checksum there is nothing to verify the installer against.
            let (asset, sha256) = r.assets.iter().find_map(|a| {
                let hash = a.digest.as_deref()?.strip_prefix("sha256:")?.to_ascii_lowercase();
                let valid = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
                (valid && a.name.ends_with(INSTALLER_SUFFIX) && a.browser_download_url.starts_with(DOWNLOADS)).then_some((a, hash))
            })?;
            let update = Update {
                version: version.to_string(),
                notes: r.body.as_deref().unwrap_or("").trim().chars().take(MAX_NOTES).collect(),
                page_url: r.html_url.clone(),
                size: asset.size,
                installer_url: asset.browser_download_url.clone(),
                sha256,
            };
            Some((version, update))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, u)| u)
}

/// Download the installer into `dir` and check it against the published SHA-256.
pub(crate) async fn download(client: &Client, update: &Update, dir: &Path, progress: &Progress) -> Result<PathBuf, ErrorInfo> {
    let failed = |e: String| ErrorInfo::new("update", format!("Couldn't download the update: {e}"));
    std::fs::create_dir_all(dir).map_err(|e| failed(e.to_string()))?;
    let part = dir.join("velora-setup.download");
    let hash = fetch_to_file(client, &update.installer_url, &part, MAX_INSTALLER, progress).await.map_err(failed)?;
    if hash != update.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(failed("the file didn't match its published checksum".into()));
    }
    // `version` is a parsed semantic version, so it is safe in a file name.
    let target = dir.join(format!("velora-{}-setup.exe", update.version));
    std::fs::rename(&part, &target).map_err(|e| failed(e.to_string()))?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sha2::{Digest, Sha256};

    fn release(tag: &str, digest: Option<&str>) -> serde_json::Value {
        let name = format!("Velora.Download.Manager_{}_x64-setup.exe", tag.trim_start_matches('v'));
        json!({
            "tag_name": tag, "draft": false, "body": "Fixes", "html_url": format!("https://github.com/x/{tag}"),
            "assets": [
                {"name": "notes.txt", "size": 1, "digest": digest, "browser_download_url": format!("{DOWNLOADS}{tag}/notes.txt")},
                {"name": name, "size": 10, "digest": digest, "browser_download_url": format!("{DOWNLOADS}{tag}/{name}")},
            ],
        })
    }

    fn pick(list: Vec<serde_json::Value>, current: &str) -> Option<String> {
        newest(serde_json::from_value(json!(list)).unwrap(), &Version::parse(current).unwrap()).map(|u| u.version)
    }

    #[test]
    fn picks_the_newest_version() {
        let sha = format!("sha256:{}", "ab".repeat(32));
        let r = |t: &str| release(t, Some(&sha));
        let all = || vec![r("v0.1.0-alpha.9"), r("v0.1.0-alpha.10"), r("v0.1.0-alpha.3"), r("not-a-version")];
        assert_eq!(pick(all(), "0.1.0-alpha.4").as_deref(), Some("0.1.0-alpha.10"), "10 is newer than 9");
        assert_eq!(pick(all(), "0.1.0-alpha.10"), None);
        assert_eq!(pick(vec![r("v0.2.0-beta.1"), r("v0.1.1")], "0.1.0").as_deref(), Some("0.1.1"), "stable stays stable");
        assert_eq!(pick(vec![r("v0.1.0")], "0.1.0-alpha.4").as_deref(), Some("0.1.0"));
    }

    #[test]
    fn needs_a_checksum_and_the_right_place() {
        let sha = format!("sha256:{}", "ab".repeat(32));
        assert_eq!(pick(vec![release("v1.0.0", None)], "0.1.0"), None);
        assert_eq!(pick(vec![release("v1.0.0", Some("sha256:zz"))], "0.1.0"), None);
        let mut draft = release("v1.0.0", Some(&sha));
        draft["draft"] = json!(true);
        assert_eq!(pick(vec![draft], "0.1.0"), None);
        let mut elsewhere = release("v1.0.0", Some(&sha));
        elsewhere["assets"][1]["browser_download_url"] = json!("https://example.com/Velora_x64-setup.exe");
        assert_eq!(pick(vec![elsewhere], "0.1.0"), None);
    }

    /// Against the real releases: `cargo test -p velora-engine update -- --ignored`.
    #[tokio::test]
    #[ignore = "uses the network"]
    async fn live_release() {
        let client = crate::net::client::build_client(&crate::Settings::default()).unwrap();
        let update = check(&client, "0.1.0-alpha.2").await.unwrap().expect("alpha.3 or newer exists");
        let dir = tempfile::tempdir().unwrap();
        let file = download(&client, &update, dir.path(), &Progress::silent()).await.unwrap();
        println!("{} {} bytes, verified", update.version, std::fs::metadata(file).unwrap().len());
    }

    #[tokio::test]
    async fn checks_downloads_and_verifies() {
        let installer = b"MZ pretend installer".to_vec();
        let sha: String = Sha256::digest(&installer).iter().map(|b| format!("{b:02x}")).collect();
        let list = json!([release("v0.2.0", Some(&format!("sha256:{sha}")))]);
        let app = axum::Router::new()
            .route("/releases", axum::routing::get(move || async move { axum::Json(list) }))
            .route("/limited", axum::routing::get(|| async { axum::http::StatusCode::FORBIDDEN }))
            .route("/setup.exe", axum::routing::get(move || async move { installer }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = Client::new();
        let mut update = check_at(&client, &format!("{base}/releases"), "0.1.0").await.unwrap().unwrap();
        assert_eq!((update.version.as_str(), update.notes.as_str()), ("0.2.0", "Fixes"));
        assert!(check_at(&client, &format!("{base}/limited"), "0.1.0").await.unwrap_err().message.contains("limiting"));

        let dir = tempfile::tempdir().unwrap();
        update.installer_url = format!("{base}/setup.exe");
        let file = download(&client, &update, dir.path(), &Progress::silent()).await.unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"MZ pretend installer");
        std::fs::remove_file(&file).unwrap();
        update.sha256 = "00".repeat(32);
        assert!(download(&client, &update, dir.path(), &Progress::silent()).await.is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "nothing unverified is left behind");
    }
}
