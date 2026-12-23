//! Real BitTorrent transfers inside this computer: a seeder, a one-line tracker and Velora.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use librqbit::spawn_utils::BlockingSpawner;
use librqbit::{create_torrent, AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerOptions, Session, SessionOptions};
use velora_engine::{AddRequest, DownloadRecord, DownloadStatus, Engine, EngineConfig, StartMode};

fn bytes(len: usize, seed: u32) -> Vec<u8> {
    (0..len as u32).map(|i| (i.wrapping_mul(2654435761).wrapping_add(seed) >> 11) as u8).collect()
}

/// Seed `content` and return the path of its .torrent file. The session must stay alive.
async fn seed(dir: &Path, content: &Path) -> (Arc<Session>, std::path::PathBuf) {
    let listen = ListenerOptions { listen_addr: "127.0.0.1:0".parse().unwrap(), ipv4_only: true, ..Default::default() };
    let opts =
        SessionOptions { dht: None, listen: Some(listen), ipv4_only: true, disable_local_service_discovery: true, ..Default::default() };
    let session = Session::new_with_opts(dir.join("seed"), opts).await.unwrap();
    let port = session.listen_addr().unwrap().port();

    let app = axum::Router::new().route(
        "/announce",
        axum::routing::get(move || async move {
            let mut body = b"d8:intervali60e5:peers6:\x7f\x00\x00\x01".to_vec();
            body.extend(port.to_be_bytes());
            body.push(b'e');
            body
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let tracker: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let opts =
        CreateTorrentOptions { trackers: vec![format!("http://{tracker}/announce")], piece_length: Some(64 * 1024), ..Default::default() };
    let torrent = create_torrent(content, opts, &BlockingSpawner::new(1)).await.unwrap().as_bytes().unwrap();
    let file = dir.join("content.torrent");
    std::fs::write(&file, &torrent).unwrap();
    let add = AddTorrentOptions { output_folder: Some(content.to_string_lossy().into_owned()), overwrite: true, ..Default::default() };
    let handle = session.add_torrent(AddTorrent::from_bytes(torrent), Some(add)).await.unwrap().into_handle().unwrap();
    handle.wait_until_completed().await.unwrap();
    (session, file)
}

async fn velora(dir: &Path) -> Engine {
    let config = EngineConfig::new(None, dir.join("downloads"), Arc::new(|_| {})).with_data_dir(dir.join("data"));
    Engine::open(config).await.unwrap()
}

async fn finished(engine: &Engine, id: &str) -> DownloadRecord {
    let start = Instant::now();
    loop {
        let r = engine.get(id).unwrap();
        if r.status == DownloadStatus::Completed {
            return r;
        }
        assert!(
            start.elapsed() < Duration::from_secs(40) && r.status != DownloadStatus::Failed,
            "{:?} {:?} {}",
            r.status,
            r.error,
            r.downloaded
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_only_the_chosen_files() {
    let dir = tempfile::tempdir().unwrap();
    let content = dir.path().join("Series");
    std::fs::create_dir_all(&content).unwrap();
    for (name, len, seed) in [("e1.mkv", 900_000, 1), ("e2.mkv", 900_000, 2), ("e3.mkv", 900_000, 3)] {
        std::fs::write(content.join(name), bytes(len, seed)).unwrap();
    }
    let (_seeder, torrent) = seed(dir.path(), &content).await;
    let engine = velora(dir.path()).await;
    let link = engine.import_torrent(&torrent).unwrap();
    let info = engine.probe(&link, None).await.unwrap();
    let second = info.files.iter().position(|f| f.path == "e2.mkv").unwrap();
    let rec = engine.add(AddRequest { url: link, torrent_files: Some(vec![second]), start: StartMode::Now, ..Default::default() }).unwrap();
    let done = finished(&engine, &rec.id).await;
    assert_eq!((done.total_size, done.downloaded), (Some(900_000), 900_000));
    assert_eq!(std::fs::read(done.target_path().join("e2.mkv")).unwrap(), bytes(900_000, 2));
    // Pieces at the edges belong to both neighbours, so a sliver of them may exist, but not the files.
    let others = ["e1.mkv", "e3.mkv"].map(|n| std::fs::read(done.target_path().join(n)).unwrap_or_default());
    assert!(others[0] != bytes(900_000, 1) && others[1] != bytes(900_000, 3));
}

#[tokio::test(flavor = "multi_thread")]
async fn follows_the_global_speed_limit() {
    let dir = tempfile::tempdir().unwrap();
    let content = dir.path().join("Pack");
    std::fs::create_dir_all(&content).unwrap();
    std::fs::write(content.join("data.bin"), bytes(3_000_000, 5)).unwrap();
    let (_seeder, torrent) = seed(dir.path(), &content).await;
    let engine = velora(dir.path()).await;
    let mut settings = engine.settings();
    settings.global_speed_limit = 500_000;
    engine.update_settings(settings.clone()).unwrap();
    let link = engine.import_torrent(&torrent).unwrap();
    let rec = engine.add(AddRequest { url: link, start: StartMode::Now, ..Default::default() }).unwrap();
    while engine.get(&rec.id).unwrap().downloaded == 0 {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (start, from) = (Instant::now(), engine.get(&rec.id).unwrap().downloaded);
    tokio::time::sleep(Duration::from_secs(3)).await;
    let now = engine.get(&rec.id).unwrap();
    assert_ne!(now.status, DownloadStatus::Completed, "3 MB can't be done yet at 500 KB/s");
    let rate = (now.downloaded - from) as f64 / start.elapsed().as_secs_f64();
    assert!((100_000.0..800_000.0).contains(&rate), "limited to 500 KB/s but ran at {rate:.0} B/s");
    // Lifting the limit applies to the download that is already running.
    settings.global_speed_limit = 0;
    engine.update_settings(settings).unwrap();
    let lifted = Instant::now();
    finished(&engine, &rec.id).await;
    println!("limited to {rate:.0} B/s; the rest took {:.1}s", lifted.elapsed().as_secs_f64());
}
