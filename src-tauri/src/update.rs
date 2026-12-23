//! Offering and installing new Velora versions. Checking is a daily request to GitHub that the user can
//! switch off; installing only happens on their click.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};
use velora_engine::tools::ToolSetup;
use velora_engine::update::Update;
use velora_engine::ErrorInfo;

use crate::commands::CmdResult;
use crate::state::AppState;

const EVENT: &str = "app://update";
const FIRST_CHECK: Duration = Duration::from_secs(60);
const INTERVAL: Duration = Duration::from_secs(24 * 3600);

static FOUND: Mutex<Option<Update>> = Mutex::new(None);

fn folder(app: &AppHandle) -> std::path::PathBuf {
    app.state::<AppState>().paths.data_dir.join("updates")
}

async fn check(app: &AppHandle) -> CmdResult<Option<Update>> {
    let engine = app.state::<AppState>().engine.clone();
    let found = engine.check_update(env!("CARGO_PKG_VERSION")).await?;
    let news = {
        let mut current = FOUND.lock().unwrap();
        let news = found.is_some() && *current != found;
        *current = found.clone();
        news
    };
    if news {
        let _ = app.emit(EVENT, &found);
    }
    Ok(found)
}

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // The installer that brought us here is no longer needed.
        let _ = tokio::fs::remove_dir_all(folder(&app)).await;
        tokio::time::sleep(FIRST_CHECK).await;
        let mut last = None::<Instant>;
        loop {
            let wanted = app.state::<AppState>().prefs.read().unwrap().check_updates;
            if wanted && last.is_none_or(|t| t.elapsed() >= INTERVAL) {
                last = Some(Instant::now());
                match check(&app).await {
                    Ok(Some(u)) => tracing::info!(version = %u.version, "a newer Velora is available"),
                    Ok(None) => {}
                    Err(e) => tracing::info!(error = %e.message, "update check failed"),
                }
            }
            tokio::time::sleep(Duration::from_secs(600)).await;
        }
    });
}

/// What the last check found.
#[tauri::command]
pub fn get_update() -> Option<Update> {
    FOUND.lock().unwrap().clone()
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> CmdResult<Option<Update>> {
    check(&app).await
}

#[tauri::command]
pub fn update_progress(app: AppHandle) -> Option<ToolSetup> {
    app.state::<AppState>().engine.update_progress()
}

/// Download, verify and start the installer, then quit. It opens the new version when it is done.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> CmdResult<()> {
    let update = get_update().ok_or_else(|| ErrorInfo::new("update", "There is no update to install."))?;
    let engine = app.state::<AppState>().engine.clone();
    if engine.update_progress().is_some() {
        return Ok(());
    }
    let installer = engine.download_update(&update, &folder(&app)).await?;
    tracing::info!(version = %update.version, "installing update");
    // /P: progress only, no questions. /R: open Velora afterwards.
    std::process::Command::new(&installer).args(["/P", "/R", "/UPDATE"]).spawn().map_err(|e| {
        let blocked = e.raw_os_error() == Some(4551);
        let reason = if blocked { "Windows Smart App Control blocked it because it isn't code-signed.".to_string() } else { e.to_string() };
        ErrorInfo::new("update", format!("The installer didn't start: {reason}"))
    })?;
    crate::request_quit(&app);
    Ok(())
}
