//! "When downloads finish: sleep, shut down or quit". Applies once, and always counts down first.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;

pub const EVENT: &str = "app://when-done";
const COUNTDOWN: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    #[default]
    Nothing,
    Quit,
    Sleep,
    ShutDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WhenDone {
    pub action: Action,
    /// Set while counting down.
    pub seconds_left: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    None,
    Started,
    Counting,
    Stopped,
    Run(Action),
}

#[derive(Default)]
struct Machine {
    action: Action,
    /// Something finished since this was switched on. Without it, choosing "Shut down" with an empty
    /// list, or pausing everything, would end in a shutdown nobody asked for.
    finished: bool,
    idle_ticks: u32,
    deadline: Option<Instant>,
}

impl Machine {
    /// Called about once a second.
    fn tick(&mut self, busy: bool, now: Instant) -> Step {
        if self.action == Action::Nothing {
            return Step::None;
        }
        if busy || !self.finished {
            self.idle_ticks = 0;
            return if self.deadline.take().is_some() { Step::Stopped } else { Step::None };
        }
        match self.deadline {
            None => {
                // The next queued download needs a moment to start after one ends.
                self.idle_ticks += 1;
                if self.idle_ticks < 3 {
                    return Step::None;
                }
                self.deadline = Some(now + COUNTDOWN);
                Step::Started
            }
            Some(at) if now >= at => {
                let action = self.action;
                *self = Self::default();
                Step::Run(action)
            }
            Some(_) => Step::Counting,
        }
    }

    fn view(&self, now: Instant) -> WhenDone {
        WhenDone { action: self.action, seconds_left: self.deadline.map(|d| d.saturating_duration_since(now).as_secs_f64().ceil() as u64) }
    }
}

static MACHINE: Mutex<Machine> = Mutex::new(Machine { action: Action::Nothing, finished: false, idle_ticks: 0, deadline: None });

pub fn get() -> WhenDone {
    MACHINE.lock().unwrap().view(Instant::now())
}

/// Choose what happens; `Nothing` also stops a countdown.
pub fn set(app: &AppHandle, action: Action) -> WhenDone {
    {
        let mut m = MACHINE.lock().unwrap();
        *m = Machine { action, ..Default::default() };
    }
    let view = get();
    let _ = app.emit(EVENT, view);
    view
}

/// A download completed or failed.
pub fn finished() {
    MACHINE.lock().unwrap().finished = true;
}

/// The user paused a download, so they are not done.
pub fn paused() {
    MACHINE.lock().unwrap().finished = false;
}

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tick.tick().await;
            if get().action == Action::Nothing {
                continue;
            }
            let busy = app.state::<AppState>().engine.busy();
            let step = MACHINE.lock().unwrap().tick(busy, Instant::now());
            if step == Step::None {
                continue;
            }
            let _ = app.emit(EVENT, get());
            match step {
                Step::Started => {
                    crate::show_main_window(&app);
                    let what = match get().action {
                        Action::ShutDown => "Shutting down in 1 minute",
                        Action::Sleep => "Going to sleep in 1 minute",
                        _ => "Velora quits in 1 minute",
                    };
                    crate::events::notify_with(&app, what, "Your downloads are finished.", crate::events::KIND_COUNTDOWN, None);
                }
                Step::Run(action) => run(&app, action).await,
                _ => {}
            }
        }
    });
}

async fn run(app: &AppHandle, action: Action) {
    tracing::info!(?action, "downloads finished");
    match action {
        Action::Nothing => {}
        Action::Quit => crate::request_quit(app),
        Action::Sleep => {
            let ok = tauri::async_runtime::spawn_blocking(sleep).await.unwrap_or(false);
            if !ok {
                crate::events::notify(app, "Couldn't put the PC to sleep", "Windows refused the request.");
            }
        }
        Action::ShutDown => {
            // Save progress first. Without /f, programs with unsaved work can still stop the shutdown.
            crate::quit_after(app, || {
                if let Err(e) = shut_down() {
                    tracing::error!(error = %e, "couldn't shut down the PC");
                }
            });
        }
    }
}

#[cfg(windows)]
fn sleep() -> bool {
    use windows_sys::Win32::System::Power::SetSuspendState;
    // SAFETY: plain Win32 call without pointers. Returns after the PC wakes up again.
    unsafe { SetSuspendState(0, 0, 0) != 0 }
}

#[cfg(windows)]
fn shut_down() -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let exe = std::path::Path::new(&system).join(r"System32\shutdown.exe");
    std::process::Command::new(exe).args(["/s", "/t", "0"]).creation_flags(CREATE_NO_WINDOW).spawn().map(|_| ())
}

#[cfg(not(windows))]
fn sleep() -> bool {
    false
}

#[cfg(not(windows))]
fn shut_down() -> std::io::Result<()> {
    Err(std::io::Error::other("only available on Windows"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn armed() -> Machine {
        Machine { action: Action::ShutDown, ..Default::default() }
    }

    fn ticks(m: &mut Machine, n: u32, now: Instant) -> Step {
        (0..n).map(|_| m.tick(false, now)).last().unwrap()
    }

    #[test]
    fn runs_once_after_the_countdown() {
        let now = Instant::now();
        let mut m = armed();
        assert_eq!(m.tick(true, now), Step::None);
        m.finished = true;
        assert_eq!(ticks(&mut m, 3, now), Step::Started);
        assert_eq!(m.view(now).seconds_left, Some(60));
        assert_eq!(m.tick(false, now + Duration::from_secs(59)), Step::Counting);
        assert_eq!(m.tick(false, now + Duration::from_secs(60)), Step::Run(Action::ShutDown));
        m.finished = true;
        assert_eq!(ticks(&mut m, 100, now + Duration::from_secs(200)), Step::None, "it applies once");
    }

    #[test]
    fn never_without_a_finished_download() {
        let mut m = armed();
        assert_eq!(ticks(&mut m, 100, Instant::now()), Step::None);
    }

    #[test]
    fn new_work_or_a_pause_stops_the_countdown() {
        let now = Instant::now();
        let mut m = armed();
        m.finished = true;
        ticks(&mut m, 3, now);
        assert_eq!(m.tick(true, now), Step::Stopped);
        assert_eq!(m.view(now), WhenDone { action: Action::ShutDown, seconds_left: None }, "still switched on");
        assert_eq!(ticks(&mut m, 3, now), Step::Started, "and starts again once that is done");
        m.finished = false;
        assert_eq!(m.tick(false, now + Duration::from_secs(90)), Step::Stopped);
    }
}
