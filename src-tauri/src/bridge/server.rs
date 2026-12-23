//! The app side of the browser bridge: a local named-pipe server.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::oneshot;
use velora_engine::{AddRequest, StartMode};

use super::protocol::*;
use crate::state::AppState;

pub struct BridgeState {
    token: String,
    pending: Mutex<HashMap<String, Vec<oneshot::Sender<bool>>>>,
    /// Links sent for review that the window hasn't picked up yet. Kept here rather than in the event,
    /// because the browser may have just started Velora and the window isn't listening yet.
    inbox: Mutex<Vec<BrowserAdd>>,
    /// Browser downloads on hold until the user adds or declines them, by [`BrowserAdd::id`].
    on_hold: Mutex<HashMap<String, oneshot::Sender<bool>>>,
}

/// How long a browser download stays paused waiting for the user.
const REVIEW_TIMEOUT: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRequest {
    pub origin: String,
    pub browser: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAdd {
    pub id: String,
    pub url: String,
    pub referrer: Option<String>,
    pub filename: Option<String>,
    pub page_title: Option<String>,
}

impl BridgeState {
    /// Load the bridge token, creating it (32 random bytes) on first run.
    pub fn load_or_create(token_file: &Path) -> io::Result<Self> {
        let token = match std::fs::read_to_string(token_file) {
            Ok(t) if t.trim().len() == 64 => t.trim().to_string(),
            _ => {
                use rand::RngCore;
                let mut bytes = [0u8; 32];
                rand::rngs::OsRng.fill_bytes(&mut bytes);
                let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
                if let Some(dir) = token_file.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                let tmp = token_file.with_extension("tmp");
                std::fs::write(&tmp, &token)?;
                std::fs::rename(&tmp, token_file)?;
                token
            }
        };
        Ok(Self::with_token(token))
    }

    fn with_token(token: String) -> Self {
        Self { token, pending: Default::default(), inbox: Default::default(), on_hold: Default::default() }
    }

    /// Queue a link for the Add dialog. The receiver resolves once the user has decided.
    fn review(&self, add: BrowserAdd) -> oneshot::Receiver<bool> {
        let (tx, rx) = oneshot::channel();
        self.on_hold.lock().unwrap().insert(add.id.clone(), tx);
        self.inbox.lock().unwrap().push(add);
        rx
    }

    /// Hand the waiting links to the window.
    pub fn take_inbox(&self) -> Vec<BrowserAdd> {
        std::mem::take(&mut *self.inbox.lock().unwrap())
    }

    /// The user added (`true`) or declined the link `id`.
    pub fn reviewed(&self, id: &str, added: bool) {
        if let Some(tx) = self.on_hold.lock().unwrap().remove(id) {
            let _ = tx.send(added);
        }
    }

    /// Resolve every request waiting on `origin`.
    pub fn decide(&self, origin: &str, allow: bool) {
        if let Some(waiters) = self.pending.lock().unwrap().remove(origin) {
            for w in waiters {
                let _ = w.send(allow);
            }
        }
    }
}

pub fn browser_label(origin: &str) -> String {
    if origin.starts_with("moz-extension:") {
        "Firefox".into()
    } else if origin.starts_with("chrome-extension://") {
        "Chrome or Edge".into()
    } else {
        "a browser".into()
    }
}

pub fn start(app: AppHandle, state: Arc<BridgeState>) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = serve(app, state).await {
            // Most likely another Velora instance (or a squatter) owns the pipe name.
            tracing::error!(error = %e, "browser bridge stopped");
        }
    });
}

async fn serve(app: AppHandle, state: Arc<BridgeState>) -> io::Result<()> {
    let name = pipe_name();
    // `first_pipe_instance` fails if anyone else already created this pipe, so we never share a
    // name with an impostor; `reject_remote_clients` keeps it local to this machine.
    let mut server = ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(&name)?;
    tracing::info!("browser bridge listening");
    loop {
        server.connect().await?;
        let next = ServerOptions::new().reject_remote_clients(true).create(&name)?;
        let client = std::mem::replace(&mut server, next);
        let (app, state) = (app.clone(), state.clone());
        tauri::async_runtime::spawn(async move {
            if let Err(e) = handle(client, app, state).await {
                tracing::debug!(error = %e, "bridge client error");
            }
        });
    }
}

async fn handle(mut pipe: NamedPipeServer, app: AppHandle, state: Arc<BridgeState>) -> io::Result<()> {
    let mut len = [0u8; 4];
    tokio::time::timeout(Duration::from_secs(10), pipe.read_exact(&mut len)).await.map_err(|_| io::ErrorKind::TimedOut)??;
    let len = u32::from_le_bytes(len);
    if len > MAX_MESSAGE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too large"));
    }
    let mut buf = vec![0u8; len as usize];
    pipe.read_exact(&mut buf).await?;
    let response = match serde_json::from_slice::<BridgeRequest>(&buf) {
        Ok(req) => process(req, &app, &state).await,
        Err(_) => BridgeResponse::error("Malformed request."),
    };
    let payload = serde_json::to_vec(&response)?;
    pipe.write_all(&(payload.len() as u32).to_le_bytes()).await?;
    pipe.write_all(&payload).await?;
    pipe.flush().await?;
    Ok(())
}

async fn process(req: BridgeRequest, app: &AppHandle, state: &BridgeState) -> BridgeResponse {
    if !tokens_equal(&req.token, &state.token) {
        tracing::warn!("rejected bridge request with a bad token");
        return BridgeResponse::error("Not authorised.");
    }
    let engine = app.state::<AppState>().engine.clone();
    let approved = engine.settings().approved_origins.iter().any(|o| o == &req.origin);
    let version = Some(env!("CARGO_PKG_VERSION").to_string());
    match req.message {
        ExtensionMessage::Ping => BridgeResponse { ok: true, version, approved: Some(approved), ..Default::default() },
        ExtensionMessage::Status => {
            BridgeResponse { ok: true, version, approved: Some(approved), active: Some(engine.stats().active), ..Default::default() }
        }
        ExtensionMessage::Add { url, referrer, filename, page_title, source } => {
            // The browser is already downloading this file and gives up its copy when we say `ok`.
            let handoff = source.as_deref() == Some("handoff");
            if !approved && !request_approval(app, state, &req.origin).await {
                return BridgeResponse::error(
                    "Velora didn't allow this browser extension. You can approve it in Velora's Browser Integration page.",
                );
            }
            let valid = if velora_engine::torrent::is_torrent_link(&url) {
                velora_engine::torrent::parse_torrent_link(&url).map(|_| ())
            } else {
                velora_engine::security::parse_download_url(&url).map(|_| ())
            };
            if let Err(e) = valid {
                return BridgeResponse::error(e.message);
            }
            let settings = engine.settings();
            let mut media = None;
            if !settings.show_add_dialog_for_browser {
                media = Some(engine.resolve_media(&url).await);
            }
            // Which videos of a playlist to download is always the user's choice.
            let playlist = matches!(&media, Some(Ok(Some(m))) if m.playlist.is_some());
            if settings.show_add_dialog_for_browser || playlist {
                let id = format!("{:016x}", rand::random::<u64>());
                let decision = state.review(BrowserAdd { id: id.clone(), url, referrer, filename, page_title });
                crate::show_main_window(app);
                let _ = app.emit("bridge://add", ());
                if handoff {
                    let added = matches!(tokio::time::timeout(REVIEW_TIMEOUT, decision).await, Ok(Ok(true)));
                    state.reviewed(&id, added);
                    if !added {
                        return BridgeResponse::error("declined");
                    }
                }
                BridgeResponse { ok: true, version, ..Default::default() }
            } else {
                // A page with a media resolver (an X post, a video site…) downloads its best video,
                // not the page itself.
                let (url, referrer, filename, media_format, media_audio, media_subtitles) = match media.unwrap_or(Ok(None)) {
                    Ok(Some(media)) => {
                        let Some(v) = media.preferred(&settings.preferred_quality) else {
                            return BridgeResponse::error("There is nothing to download on that page.");
                        };
                        let subtitles = media.preferred_subtitles(&settings.preferred_subtitles).map(|t| t.id.clone());
                        (
                            v.url.clone(),
                            Some(media.page_url.clone()),
                            Some(v.file_name.clone()),
                            v.format.clone(),
                            v.audio_format.clone(),
                            subtitles,
                        )
                    }
                    Ok(None) => {
                        // Never silently save a web page when the browser meant to send a file.
                        if !velora_engine::torrent::is_torrent_link(&url) {
                            match engine.probe(&url, referrer.as_deref()).await {
                                Ok(info) if info.mime.as_deref().is_some_and(|m| m.to_ascii_lowercase().starts_with("text/html")) => {
                                    return BridgeResponse::error("That link opens a web page, not a downloadable file.");
                                }
                                // The browser can get this file (it may be signed in) and Velora can't.
                                Err(e) if handoff => return BridgeResponse::error(e.message),
                                _ => {}
                            }
                        }
                        (url, referrer, filename, None, None, None)
                    }
                    Err(e) => return BridgeResponse::error(e.message),
                };
                let request = AddRequest {
                    url,
                    referrer,
                    file_name: filename,
                    media_format,
                    media_audio,
                    media_subtitles,
                    start: StartMode::Now,
                    ..Default::default()
                };
                match engine.add(request) {
                    Ok(rec) => BridgeResponse { ok: true, version, download_id: Some(rec.id), ..Default::default() },
                    Err(e) => BridgeResponse::error(e.message),
                }
            }
        }
    }
}

/// Ask the user (in the app) whether `origin` may add downloads. Waits up to two minutes.
async fn request_approval(app: &AppHandle, state: &BridgeState, origin: &str) -> bool {
    let (tx, rx) = oneshot::channel();
    state.pending.lock().unwrap().entry(origin.to_string()).or_default().push(tx);
    crate::show_main_window(app);
    let _ = app.emit("bridge://approval", ApprovalRequest { origin: origin.to_string(), browser: browser_label(origin) });
    matches!(tokio::time::timeout(Duration::from_secs(120), rx).await, Ok(Ok(true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(id: &str) -> BrowserAdd {
        BrowserAdd { id: id.into(), url: format!("https://e.com/{id}.zip"), referrer: None, filename: None, page_title: None }
    }

    #[test]
    fn links_wait_for_the_window_and_for_an_answer() {
        let state = BridgeState::with_token("t".into());
        let (mut a, mut b) = (state.review(add("a")), state.review(add("b")));
        // Both sent before the window was ready: neither is lost, and each is handed over once.
        assert_eq!(state.take_inbox().iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert!(state.take_inbox().is_empty());
        // Nothing is accepted just because the window has seen it.
        assert!(a.try_recv().is_err() && b.try_recv().is_err());
        state.reviewed("a", false);
        state.reviewed("b", true);
        assert_eq!((a.try_recv(), b.try_recv()), (Ok(false), Ok(true)));
        state.reviewed("b", false);
        state.reviewed("unknown", true);
    }

    /// Velora closing while a download is on hold must not count as accepting it.
    #[test]
    fn closing_velora_declines() {
        let state = BridgeState::with_token("t".into());
        let mut waiting = state.review(add("a"));
        drop(state);
        assert!(matches!(waiting.try_recv(), Err(oneshot::error::TryRecvError::Closed)));
    }
}
