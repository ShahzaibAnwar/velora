//! Moving a partial download to a new link: links from file hosts expire, and starting a large file
//! over because of that is a waste.

use std::io::{Read, Seek, SeekFrom};
use std::time::Duration;

use reqwest::header::{ACCEPT_ENCODING, RANGE, REFERER};
use reqwest::{Client, StatusCode};
use url::Url;

use super::checkpoint::{self, Checkpoint};
use crate::model::{DownloadRecord, ErrorInfo, ProbeInfo};
use crate::net::probe;
use crate::util::format_bytes;

/// How much of the data on disk is compared with what the new link serves.
const SAMPLE: u64 = 64 * 1024;

fn progress(rec: &DownloadRecord) -> Option<Checkpoint> {
    checkpoint::load(&checkpoint::checkpoint_path(&rec.target_path())).filter(|c| c.id == rec.id && c.is_consistent() && c.written() > 0)
}

/// Make sure `url` serves the same file as the data on disk. Errors that starting over would get
/// around have the code `different_file`.
pub async fn check(client: &Client, rec: &DownloadRecord, url: &Url, timeout: Duration, start_over: bool) -> Result<ProbeInfo, ErrorInfo> {
    let slow = |_| ErrorInfo::new("timeout", "The server took too long to respond.");
    let info =
        tokio::time::timeout(timeout, probe(client, url, rec.referrer.as_deref())).await.map_err(slow)?.map_err(|f| f.into_info())?;
    let is_page = |m: Option<&str>| m.is_some_and(|m| m.to_ascii_lowercase().starts_with("text/html"));
    if is_page(info.mime.as_deref()) && !is_page(rec.mime.as_deref()) {
        return Err(ErrorInfo::new("web_page", "That link opens a web page, not the file. Copy the link of the download itself."));
    }
    let Some(ck) = progress(rec).filter(|_| !start_over) else { return Ok(info) };
    let different = |message: String| ErrorInfo::new("different_file", message);
    if info.size != Some(ck.size) {
        let new = info.size.map_or("an unknown size".to_string(), format_bytes);
        return Err(different(format!("The new link leads to a different file: it has {new}, this download {}.", format_bytes(ck.size))));
    }
    if !info.resumable {
        return Err(different("The new link's server can't continue a partial download.".into()));
    }
    let Some(seg) = ck.segments.iter().max_by_key(|s| s.written) else { return Ok(info) };
    let len = seg.written.min(SAMPLE);
    let ours = read_part(rec, seg.start, len).map_err(|e| ErrorInfo::new("io", format!("Couldn't read the partial file: {e}")))?;
    let fetch = async {
        let last = seg.start + len - 1;
        let mut req = client.get(url.clone()).header(RANGE, format!("bytes={}-{last}", seg.start)).header(ACCEPT_ENCODING, "identity");
        if let Some(r) = &rec.referrer {
            req = req.header(REFERER, r.as_str());
        }
        let mut resp = req.send().await.map_err(|e| e.to_string())?;
        if resp.status() != StatusCode::PARTIAL_CONTENT {
            return Err(format!("HTTP {}", resp.status().as_u16()));
        }
        let mut theirs = Vec::with_capacity(len as usize);
        while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
            theirs.extend_from_slice(&chunk);
            if theirs.len() as u64 > len {
                break;
            }
        }
        Ok::<_, String>(theirs)
    };
    let theirs = tokio::time::timeout(timeout, fetch)
        .await
        .map_err(slow)?
        .map_err(|e| ErrorInfo::new("network", format!("Couldn't compare the new link with your partial download: {e}")))?;
    if theirs != ours {
        return Err(different("The new link leads to a different file of the same size.".into()));
    }
    Ok(info)
}

fn read_part(rec: &DownloadRecord, start: u64, len: u64) -> std::io::Result<Vec<u8>> {
    let mut f = std::fs::File::open(checkpoint::part_path(&rec.target_path()))?;
    f.seek(SeekFrom::Start(start))?;
    let mut buf = vec![0; len as usize];
    f.read_exact(&mut buf)?;
    Ok(buf)
}

/// Record the new link in the checkpoint, so the next start continues instead of reporting that the
/// file on the server changed.
pub fn adopt(rec: &DownloadRecord, info: &ProbeInfo) -> Result<(), ErrorInfo> {
    let Some(mut ck) = progress(rec) else { return Ok(()) };
    ck.url = info.url.clone();
    ck.final_url = info.final_url.clone();
    ck.etag = info.etag.clone();
    ck.last_modified = info.last_modified.clone();
    checkpoint::save(&checkpoint::checkpoint_path(&rec.target_path()), &ck)
        .map_err(|e| ErrorInfo::new("io", format!("Couldn't save the download's progress: {e}")))
}
