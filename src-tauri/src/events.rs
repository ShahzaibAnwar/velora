//! Forward engine events to the webview and drive OS integration (notifications, taskbar, tray).
//!
//! The sink runs on engine threads and must never call back into the engine synchronously.

use std::sync::{Arc, Mutex, RwLock};

use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::{Action, ActionType, NotificationExt};
use velora_engine::{ChecksumState, DownloadStatus, EngineEvent, EventSink, ProgressUpdate, Settings};

pub const ENGINE_EVENT: &str = "engine://event";

// Which buttons a notification has.
const KIND_DONE: &str = "done";
const KIND_FAILED: &str = "failed";
pub const KIND_COUNTDOWN: &str = "countdown";

pub fn make_sink(app: AppHandle, prefs: Arc<RwLock<Settings>>) -> EventSink {
    let last_taskbar: Arc<Mutex<Option<u64>>> = Arc::new(Mutex::new(None));
    Arc::new(move |event: EngineEvent| {
        match &event {
            EngineEvent::Progress { items, total_speed } => {
                crate::system::keep_awake::set(!items.is_empty());
                update_taskbar(&app, items, &last_taskbar);
                update_tray_tooltip(&app, items.len(), *total_speed);
            }
            EngineEvent::Upserted { record } if record.status == DownloadStatus::Paused => crate::system::when_done::paused(),
            EngineEvent::Completed { record } => {
                crate::system::when_done::finished();
                if record.checksum_state == ChecksumState::Mismatch {
                    // Worth knowing even with notifications off: the file isn't what was expected.
                    let body = format!("{} may be damaged or a different version.", record.file_name);
                    notify_with(&app, "Checksum doesn't match", &body, KIND_DONE, Some(&record.id));
                } else if prefs.read().unwrap().notify_on_complete {
                    notify_with(&app, "Download complete", &record.file_name, KIND_DONE, Some(&record.id));
                }
            }
            EngineEvent::Failed { record } => {
                crate::system::when_done::finished();
                if prefs.read().unwrap().notify_on_failure {
                    let reason = record.error.as_ref().map(|e| e.message.as_str()).unwrap_or("Unknown error");
                    notify_with(&app, "Download failed", &format!("{} — {}", record.file_name, reason), KIND_FAILED, Some(&record.id));
                }
            }
            _ => {}
        }
        let _ = app.emit(ENGINE_EVENT, &event);
    })
}

pub(crate) fn notify(app: &AppHandle, title: &str, body: &str) {
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        tracing::debug!(error = %e, "notification failed");
    }
}

/// A notification with buttons. Windows reports a click only while the notification is on screen, not
/// from the notification centre later.
pub(crate) fn notify_with(app: &AppHandle, title: &str, body: &str, kind: &str, id: Option<&str>) {
    let mut n = app.notification().builder().title(title).body(body).action_type_id(kind);
    if let Some(id) = id {
        n = n.extra("id", id);
    }
    if let Err(e) = n.show() {
        tracing::debug!(error = %e, "notification failed");
    }
}

/// Define the notification buttons and what they do.
pub fn setup_notifications(app: &AppHandle) {
    let kind = |id: &str, buttons: &[(&str, &str)]| {
        ActionType::builder(id).actions(buttons.iter().map(|(id, title)| Action::builder(*id, *title).build()).collect()).build()
    };
    let kinds = vec![
        kind(KIND_DONE, &[("open", "Open"), ("folder", "Show in folder")]),
        kind(KIND_FAILED, &[("retry", "Try again")]),
        kind(KIND_COUNTDOWN, &[("stop", "Cancel")]),
    ];
    if let Err(e) = app.notification().register_action_types(kinds) {
        tracing::debug!(error = %e, "couldn't register notification buttons");
    }
    let handle = app.clone();
    let _ = app.notification().on_action(move |a| {
        let id = a.notification().and_then(|n| n.extra().get("id")).and_then(|v| v.as_str()).map(str::to_string);
        on_click(&handle, a.action_id(), id.as_deref());
    });
}

fn on_click(app: &AppHandle, action: &str, id: Option<&str>) {
    use crate::commands::downloads::{open, reveal};
    let result = match (action, id) {
        ("open", Some(id)) => open(app, id),
        ("folder", Some(id)) => reveal(app, id),
        ("retry", Some(id)) => app.state::<crate::state::AppState>().engine.resume(id),
        ("stop", _) => {
            crate::system::when_done::set(app, Default::default());
            Ok(())
        }
        ("tap", _) => {
            crate::show_main_window(app);
            if let Some(id) = id {
                let _ = app.emit("app://select", id);
            }
            Ok(())
        }
        _ => Ok(()),
    };
    if let Err(e) = result {
        notify(app, "That didn't work", &e.message);
    }
}

/// Aggregate progress of downloads with a known size into the taskbar button.
fn update_taskbar(app: &AppHandle, items: &[ProgressUpdate], last: &Mutex<Option<u64>>) {
    let Some(window) = app.get_webview_window("main") else { return };
    let (done, total) =
        items.iter().filter_map(|p| p.total_size.map(|t| (p.downloaded.min(t), t))).fold((0u64, 0u64), |(d, t), (pd, pt)| (d + pd, t + pt));
    let next = if items.is_empty() {
        None
    } else if total > 0 {
        Some(done * 100 / total)
    } else {
        Some(0)
    };
    let mut last = last.lock().unwrap();
    if *last == next {
        return;
    }
    *last = next;
    let state = match next {
        None => ProgressBarState { status: Some(ProgressBarStatus::None), progress: None },
        Some(_) if total == 0 => ProgressBarState { status: Some(ProgressBarStatus::Indeterminate), progress: None },
        Some(p) => ProgressBarState { status: Some(ProgressBarStatus::Normal), progress: Some(p) },
    };
    let _ = window.set_progress_bar(state);
}

fn update_tray_tooltip(app: &AppHandle, active: usize, speed: u64) {
    if let Some(tray) = app.tray_by_id(crate::system::tray::TRAY_ID) {
        let text = if active == 0 {
            "Velora".to_string()
        } else {
            format!("Velora — {active} active · {}/s", velora_engine::util::format_bytes(speed))
        };
        let _ = tray.set_tooltip(Some(text));
    }
}
