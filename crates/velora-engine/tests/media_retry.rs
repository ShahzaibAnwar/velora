//! Media downloads end to end against a stand-in yt-dlp, so no site is contacted.
//!
//! This test has its own `main`: it copies its executable to `<data>/tools/yt-dlp(.exe)`, and when it
//! finds itself running under that name it plays yt-dlp, following `mode.txt` next to it and noting
//! every call in `calls.txt`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use velora_engine::{AddRequest, DownloadRecord, DownloadStatus, Engine, EngineConfig, StartMode};

const BOT: &str = "ERROR: [youtube] abc: Sign in to confirm you\u{2019}re not a bot. This helps protect our community. Use --cookies-from-browser or --cookies for the authentication.";

fn main() {
    let exe = std::env::current_exe().unwrap();
    if exe.file_stem().is_some_and(|n| n == "yt-dlp") {
        std::process::exit(fake_ytdlp(exe.parent().unwrap()));
    }
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    rt.block_on(async {
        details_are_fetched_once().await;
        throttling_waits_and_recovers().await;
        queue_leaves_a_throttling_site_alone().await;
        private_videos_fail_at_once().await;
        progress_survives_a_restart().await;
        playlists_become_a_list().await;
        mp3_and_subtitles_reach_ytdlp().await;
    });
    println!("media_retry: 7 passed");
}

fn fake_ytdlp(dir: &Path) -> i32 {
    use std::io::Write;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("calls.txt")).unwrap();
    writeln!(log, "{}", args.join("\u{1f}")).unwrap();
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    match std::fs::read_to_string(dir.join("mode.txt")).unwrap().trim() {
        "bot" => {
            eprintln!("{BOT}");
            return 1;
        }
        "private" => {
            eprintln!("ERROR: [youtube] abc: Private video. Sign in if you've been granted access to this video");
            return 1;
        }
        "partial" => {
            println!("[velora-progress] 5000 10000 NA downloading");
            eprintln!("ERROR: [download] Got error: Read timed out.");
            return 1;
        }
        _ => {}
    }
    if args.iter().any(|a| a == "-J") && args.last().unwrap().contains("list=") {
        assert!(args.iter().any(|a| a == "--flat-playlist"), "a playlist must not be asked about video by video");
        println!(
            r#"{{"_type":"playlist","title":"Course","entries":[{{"_type":"url","url":"https://www.youtube.com/watch?v=p1","title":"First"}},{{"_type":"url","url":"https://www.youtube.com/watch?v=p2","title":"Second"}}]}}"#
        );
        return 0;
    }
    if args.iter().any(|a| a == "-J") {
        println!(
            r#"{{"title":"Clip","extractor_key":"Youtube","formats":[{{"vcodec":"avc1","acodec":"mp4a","height":360,"ext":"mp4"}}]}}"#
        );
        return 0;
    }
    let file = PathBuf::from(value("-P").unwrap())
        .join(value("-o").unwrap().replace("%(ext)s", if args.iter().any(|a| a == "-x") { "mp3" } else { "mp4" }));
    std::fs::write(&file, vec![7u8; 10_000]).unwrap();
    println!("[velora-progress] 10000 10000 NA finished");
    println!("[velora-file] {}", file.display());
    if std::fs::read_to_string(dir.join("mode.txt")).unwrap().trim() == "no-subtitles" {
        eprintln!("ERROR: Unable to download video subtitles for 'en': HTTP Error 429: Too Many Requests");
        return 1;
    }
    0
}

struct Setup {
    dir: tempfile::TempDir,
    engine: Engine,
}

impl Setup {
    async fn new(mode: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let tools = dir.path().join("data/tools");
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::copy(std::env::current_exe().unwrap(), tools.join(if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" })).unwrap();
        std::fs::write(tools.join("mode.txt"), mode).unwrap();
        let engine = Self::open(dir.path()).await;
        Self { dir, engine }
    }

    async fn open(dir: &Path) -> Engine {
        let mut config = EngineConfig::new(Some(dir.join("velora.db")), dir.join("dl"), Arc::new(|_| {})).with_data_dir(dir.join("data"));
        config.tick = Duration::from_millis(50);
        Engine::open(config).await.unwrap()
    }

    fn mode(&self, mode: &str) {
        std::fs::write(self.dir.path().join("data/tools/mode.txt"), mode).unwrap();
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join("data/tools/calls.txt")).unwrap_or_default().lines().map(str::to_string).collect()
    }

    fn add(&self, id: &str, start: StartMode) -> DownloadRecord {
        let url = format!("https://www.youtube.com/watch?v={id}");
        let req = AddRequest {
            url,
            file_name: Some(format!("{id}.mp4")),
            media_format: Some("b[height=360]".into()),
            start,
            ..Default::default()
        };
        self.engine.add(req).unwrap()
    }

    async fn wait(&self, id: &str, status: DownloadStatus) -> DownloadRecord {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let r = self.engine.get(id).unwrap();
            if r.status == status {
                return r;
            }
            assert!(Instant::now() < deadline, "waiting for {status:?}, still {:?} {:?}", r.status, r.error);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

fn code(r: &DownloadRecord) -> &str {
    r.error.as_ref().map_or("", |e| e.code.as_str())
}

/// The Add dialog asks the site; the download uses what it got back, even if the site has started
/// refusing requests, and asking about the same link again doesn't reach the site either.
async fn details_are_fetched_once() {
    let s = Setup::new("ok").await;
    let url = "https://www.youtube.com/watch?v=one";
    let media = s.engine.resolve_media(url).await.unwrap().unwrap();
    assert_eq!(media.title, "Clip");
    s.engine.resolve_media(url).await.unwrap().unwrap();
    assert_eq!(s.calls().len(), 1, "the second look came from the saved details");
    let rec = s.add("one", StartMode::Now);
    let done = s.wait(&rec.id, DownloadStatus::Completed).await;
    assert!(done.target_path().is_file());
    let calls = s.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].contains("--load-info-json") && !calls[1].contains(url), "{}", calls[1]);
}

/// Throttling isn't a failure: the download waits, and an impatient user can still try right away.
async fn throttling_waits_and_recovers() {
    let s = Setup::new("bot").await;
    let rec = s.add("two", StartMode::Now);
    let waiting = s.wait(&rec.id, DownloadStatus::Scheduled).await;
    assert_eq!((code(&waiting), waiting.auto_retries), ("rate_limited", 1));
    let wait_secs = (waiting.scheduled_at.unwrap() - chrono::Utc::now().timestamp_millis()) / 1000;
    assert!((590..=665).contains(&wait_secs), "retries in about ten minutes, not {wait_secs}s");
    s.mode("ok");
    s.engine.resume(&rec.id).unwrap();
    let done = s.wait(&rec.id, DownloadStatus::Completed).await;
    assert_eq!((done.auto_retries, done.error.is_none()), (0, true));
}

/// After one refusal, queued downloads from the same service wait without asking it.
async fn queue_leaves_a_throttling_site_alone() {
    let s = Setup::new("bot").await;
    let first = s.add("three", StartMode::Now);
    s.wait(&first.id, DownloadStatus::Scheduled).await;
    let before = s.calls().len();
    let queued = s.add("four", StartMode::Queue);
    let waiting = s.wait(&queued.id, DownloadStatus::Scheduled).await;
    assert_eq!((code(&waiting), waiting.auto_retries), ("rate_limited", 0));
    assert_eq!(s.calls().len(), before, "the site was not asked");
}

async fn private_videos_fail_at_once() {
    let s = Setup::new("private").await;
    let rec = s.add("five", StartMode::Now);
    assert_eq!(code(&s.wait(&rec.id, DownloadStatus::Failed).await), "private");
}

/// A media download interrupted by the network keeps its progress across an app restart.
async fn progress_survives_a_restart() {
    let s = Setup::new("partial").await;
    let rec = s.add("six", StartMode::Now);
    let waiting = s.wait(&rec.id, DownloadStatus::Scheduled).await;
    assert_eq!((code(&waiting), waiting.downloaded), ("network", 5000));
    s.engine.shutdown().await;
    let again = Setup::open(s.dir.path()).await;
    assert_eq!(again.get(&rec.id).unwrap().downloaded, 5000);
}

async fn playlists_become_a_list() {
    let s = Setup::new("ok").await;
    let media = s.engine.resolve_media("https://www.youtube.com/playlist?list=PL1").await.unwrap().unwrap();
    let titles: Vec<_> = media.playlist.unwrap().entries.into_iter().map(|e| e.title).collect();
    assert_eq!((media.title.as_str(), titles), ("Course", vec!["First".to_string(), "Second".to_string()]));
    assert_eq!(s.calls().len(), 1);
}

async fn mp3_and_subtitles_reach_ytdlp() {
    let s = Setup::new("no-subtitles").await;
    std::fs::create_dir_all(s.dir.path().join("data/tools/ffmpeg")).unwrap();
    std::fs::write(s.dir.path().join("data/tools/ffmpeg/ffmpeg.exe"), b"").unwrap();
    std::fs::write(s.dir.path().join("data/tools/ffmpeg/ffmpeg"), b"").unwrap();
    let add = |name: &str, audio: Option<&str>, subs: Option<&str>| {
        let req = AddRequest {
            url: format!("https://www.youtube.com/watch?v={name}"),
            file_name: Some(format!("{name}.mp4")),
            media_format: Some("ba/b".into()),
            media_audio: audio.map(Into::into),
            media_subtitles: subs.map(Into::into),
            start: StartMode::Now,
            ..Default::default()
        };
        s.engine.add(req).unwrap()
    };
    // The site refusing the subtitles doesn't cost the user the video.
    let video = add("subbed", None, Some("auto:en"));
    s.wait(&video.id, DownloadStatus::Completed).await;
    s.mode("ok");
    let song = add("song", Some("mp3"), Some("en"));
    let song = s.wait(&song.id, DownloadStatus::Completed).await;
    assert_eq!(song.file_name, "song.mp3");
    let odd = add("odd", Some("exe; rm"), Some("--exec"));
    assert_eq!((odd.media_audio, odd.media_subtitles), (None, None));
    let calls = s.calls();
    assert!(calls[0].contains("--embed-subs\u{1f}--sub-langs\u{1f}en\u{1f}--write-auto-subs"), "{}", calls[0]);
    assert!(calls[1].contains("-x\u{1f}--audio-format\u{1f}mp3") && !calls[1].contains("--embed-subs"), "{}", calls[1]);
}
