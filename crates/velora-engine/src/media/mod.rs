//! Media resolvers: turn a page address into the media it shows.
//!
//! X posts are resolved natively to their MP4 files. Other video sites and HLS/DASH streams go
//! through yt-dlp ([`ytdlp`]). A resolver never logs in, never uses the browser's cookies and never
//! touches DRM-protected media.

pub mod info_cache;
pub mod x;
pub mod ytdlp;

use reqwest::Client;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::model::ErrorInfo;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaVariant {
    pub url: String,
    /// Human label, e.g. "1280×720".
    pub label: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Bits per second as reported by the site.
    pub bitrate: Option<u64>,
    pub mime: String,
    /// Suggested file name for this variant.
    pub file_name: String,
    /// yt-dlp format selector. When set, `url` is the page and yt-dlp does the download.
    #[serde(default)]
    pub format: Option<String>,
    /// Convert the audio to this format afterwards (`mp3`).
    #[serde(default)]
    pub audio_format: Option<String>,
    /// Size in bytes, exact or estimated by the site.
    #[serde(default)]
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedMedia {
    /// Site name shown to the user, e.g. "X".
    pub source: String,
    pub page_url: String,
    pub title: String,
    pub author: Option<String>,
    /// Best quality first. Empty for a playlist.
    pub variants: Vec<MediaVariant>,
    #[serde(default)]
    pub subtitles: Vec<SubtitleTrack>,
    /// Set when the link is a playlist or channel instead of one video.
    #[serde(default)]
    pub playlist: Option<Playlist>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleTrack {
    /// What to request: a language code, or `auto:<code>` for automatic captions.
    pub id: String,
    pub name: String,
    pub auto: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub entries: Vec<PlaylistEntry>,
    /// The playlist is longer than what Velora lists.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    pub url: String,
    pub title: String,
    pub duration_secs: Option<u64>,
}

impl ResolvedMedia {
    /// The variant for a remembered quality: `best`, a height such as `1080` (that or the next lower
    /// one), `audio` or `mp3`.
    pub fn preferred(&self, quality: &str) -> Option<&MediaVariant> {
        let audio = |mp3: bool| self.variants.iter().find(|v| v.mime.starts_with("audio/") && v.audio_format.is_some() == mp3);
        let picked = match quality {
            "mp3" => audio(true),
            "audio" => audio(false),
            q => q.parse::<u32>().ok().and_then(|max| {
                let video = || self.variants.iter().filter(|v| v.height.is_some());
                video().find(|v| v.height <= Some(max)).or_else(|| video().next_back())
            }),
        };
        picked.or(self.variants.first())
    }

    /// The track for a remembered subtitle language, if this video has it.
    pub fn preferred_subtitles(&self, language: &str) -> Option<&SubtitleTrack> {
        let base = |code: &str| code.trim_start_matches("auto:").split('-').next().unwrap_or("").to_string();
        // Real subtitles come before automatic captions in the list.
        self.subtitles.iter().find(|t| !language.is_empty() && base(&t.id) == base(language))
    }
}

/// Streaming services whose catalogue is DRM-protected. Velora never bypasses DRM. Only the page
/// hosts are listed; ordinary files linked from these sites are unaffected.
const UNSUPPORTED: &[(&[&str], &str)] =
    &[(&["netflix.com", "primevideo.com", "disneyplus.com", "hulu.com", "max.com", "hotstar.com"], "this streaming service")];

/// The site name if `url` is a page on a site Velora doesn't download videos from.
pub fn unsupported_site(url: &Url) -> Option<&'static str> {
    let host = url.host_str()?.to_ascii_lowercase();
    UNSUPPORTED.iter().find(|(domains, _)| domains.iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))).map(|(_, name)| *name)
}

pub fn unsupported_error(site: &str) -> ErrorInfo {
    ErrorInfo::new(
        "unsupported_site",
        format!("Velora doesn't download videos from {site}. Its videos are DRM-protected, and Velora never bypasses DRM."),
    )
}

/// Resolve `url` with the built-in resolvers. `Ok(None)` means none of them recognises the page;
/// an error means the page was recognised but its media couldn't be fetched (private, deleted, no
/// video…) or belongs to a site Velora doesn't download from.
pub async fn resolve(client: &Client, url: &Url) -> Result<Option<ResolvedMedia>, ErrorInfo> {
    if let Some(site) = unsupported_site(url) {
        return Err(unsupported_error(site));
    }
    if x::status_id(url).is_some() {
        return x::resolve(client, x::SYNDICATION_ENDPOINT, url).await.map(Some);
    }
    Ok(None)
}
