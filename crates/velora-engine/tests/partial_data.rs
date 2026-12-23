//! Clearing, cancelling and re-adding downloads must never delete another download's data, or finished
//! files.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use velora_engine::download::checkpoint::part_path;
use velora_engine::storage::Store;
use velora_engine::{AddRequest, ClearScope, DownloadKind, DownloadRecord, DownloadStatus, Engine, EngineConfig, StartMode};

/// Nothing listens here, so downloads fail at once instead of reaching a network.
const NOWHERE: &str = "http://127.0.0.1:9/file.zip";

fn record(dir: &Path, id: &str, status: DownloadStatus) -> DownloadRecord {
    let status = serde_json::to_value(status).unwrap();
    serde_json::from_value(serde_json::json!({
        "id": id, "url": NOWHERE, "fileName": "file.zip", "destDir": dir, "category": "archive",
        "status": status, "connections": 1, "createdAt": 1, "resumable": true, "downloaded": 5,
    }))
    .unwrap()
}

async fn open(dir: &Path, records: &[DownloadRecord]) -> Engine {
    let db = dir.join("velora.db");
    Store::open(&db).unwrap().upsert_many(records).unwrap();
    Engine::open(EngineConfig::new(Some(db), dir.to_path_buf(), Arc::new(|_| {})).with_data_dir(dir.join("data"))).await.unwrap()
}

async fn wait(engine: &Engine, id: &str, status: DownloadStatus) {
    for _ in 0..400 {
        if engine.get(id).unwrap().status == status {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("still {:?}", engine.get(id).unwrap().status);
}

#[tokio::test(flavor = "multi_thread")]
async fn adding_a_failed_link_again_gets_its_own_file() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open(dir.path(), &[record(dir.path(), "failed", DownloadStatus::Failed)]).await;
    let again = engine.add(AddRequest { url: NOWHERE.into(), start: StartMode::Paused, ..Default::default() }).unwrap();
    assert_eq!(again.file_name, "file (1).zip");
    let (old, new) = (part_path(&dir.path().join("file.zip")), part_path(&again.target_path()));
    std::fs::write(&old, b"old").unwrap();
    std::fs::write(&new, b"new").unwrap();
    engine.clear(ClearScope::Failed).unwrap();
    assert!(!old.exists() && new.exists());
}

/// Lists saved by earlier versions can hold two downloads for one path.
#[tokio::test(flavor = "multi_thread")]
async fn clearing_keeps_data_another_download_is_using() {
    let dir = tempfile::tempdir().unwrap();
    let records = [record(dir.path(), "failed", DownloadStatus::Failed), record(dir.path(), "paused", DownloadStatus::Paused)];
    let engine = open(dir.path(), &records).await;
    let part = part_path(&dir.path().join("file.zip"));
    std::fs::write(&part, b"data").unwrap();
    engine.clear(ClearScope::Failed).unwrap();
    assert!(part.exists(), "the paused download still needs it");
    engine.remove(&["paused".to_string()]).unwrap();
    assert!(!part.exists(), "nobody needs it any more");
}

#[tokio::test(flavor = "multi_thread")]
async fn starting_a_cancelled_download_again_avoids_a_name_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let records = [record(dir.path(), "cancelled", DownloadStatus::Cancelled), record(dir.path(), "paused", DownloadStatus::Paused)];
    let engine = open(dir.path(), &records).await;
    engine.resume("cancelled").unwrap();
    assert_eq!(engine.get("cancelled").unwrap().file_name, "file (1).zip");
    assert_eq!(engine.get("paused").unwrap().file_name, "file.zip");
    engine.shutdown().await;
}

/// "Download again" re-checks a finished torrent. Stopping that must leave the files alone, whether by
/// cancelling or by removing the entry; an unfinished torrent's data is still cleaned up.
#[tokio::test(flavor = "multi_thread")]
async fn cancelling_a_recheck_keeps_a_finished_torrent() {
    let dir = tempfile::tempdir().unwrap();
    let torrent = |id: &str, status| {
        let mut r = record(dir.path(), id, status);
        r.kind = DownloadKind::Torrent;
        r.url = "magnet:?xt=urn:btih:dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c".into();
        r.file_name = id.into();
        r.info_hash = Some("dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c".into());
        std::fs::create_dir_all(r.target_path()).unwrap();
        std::fs::write(r.target_path().join("movie.mkv"), b"finished").unwrap();
        r
    };
    let records = [
        torrent("cancel", DownloadStatus::Completed),
        torrent("remove", DownloadStatus::Completed),
        torrent("partial", DownloadStatus::Paused),
    ];
    let engine = open(dir.path(), &records).await;
    let file = |id: &str| dir.path().join(id).join("movie.mkv");

    engine.restart("cancel").unwrap();
    engine.cancel("cancel").unwrap();
    wait(&engine, "cancel", DownloadStatus::Cancelled).await;
    assert!(file("cancel").exists());
    engine.remove(&["cancel".to_string()]).unwrap();
    assert!(file("cancel").exists());

    engine.restart("remove").unwrap();
    engine.remove(&["remove".to_string()]).unwrap();
    engine.cancel("partial").unwrap();
    engine.shutdown().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(file("remove").exists());
    assert!(!file("partial").exists());
}
