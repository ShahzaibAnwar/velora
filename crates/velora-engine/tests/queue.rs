//! Queue order by priority, and putting many downloads into the queue at once.

use std::sync::Arc;

use velora_engine::{AddRequest, DownloadStatus, Engine, EngineConfig, Priority, StartMode};

async fn engine(dir: &std::path::Path) -> Engine {
    let engine = Engine::open(EngineConfig::new(None, dir.to_path_buf(), Arc::new(|_| {}))).await.unwrap();
    engine.pause_all();
    engine
}

fn add(engine: &Engine, name: &str, priority: Priority, start: StartMode) -> String {
    let req = AddRequest { url: format!("http://127.0.0.1:9/{name}"), priority, start, ..Default::default() };
    engine.add(req).unwrap().id
}

fn order(engine: &Engine) -> Vec<String> {
    let mut v: Vec<_> = engine.list().into_iter().filter(|r| r.status == DownloadStatus::Queued).collect();
    v.sort_by_key(|r| (r.queue_pos, r.created_at));
    v.into_iter().map(|r| r.file_name).collect()
}

#[tokio::test]
async fn low_priority_waits_behind_later_arrivals() {
    let dir = tempfile::tempdir().unwrap();
    let e = engine(dir.path()).await;
    use Priority::*;
    for (name, p) in [("n1", Normal), ("low1", Low), ("n2", Normal), ("low2", Low), ("high", High), ("n3", Normal)] {
        add(&e, name, p, StartMode::Queue);
    }
    assert_eq!(order(&e), ["high", "n1", "n2", "n3", "low1", "low2"]);
    // An order the user set by hand stays: only downloads at the very end make room.
    let ids: Vec<String> =
        ["low1", "high", "n1", "n2", "n3", "low2"].iter().map(|n| e.list().into_iter().find(|r| r.file_name == *n).unwrap().id).collect();
    e.reorder(&ids).unwrap();
    add(&e, "n4", Normal, StartMode::Queue);
    assert_eq!(order(&e), ["low1", "high", "n1", "n2", "n3", "n4", "low2"]);
}

#[tokio::test]
async fn only_low_priority_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let e = engine(dir.path()).await;
    add(&e, "low", Priority::Low, StartMode::Queue);
    add(&e, "normal", Priority::Normal, StartMode::Queue);
    assert_eq!(order(&e), ["normal", "low"]);
}

#[tokio::test]
async fn enqueue_starts_many_through_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let e = engine(dir.path()).await;
    let ids: Vec<String> = (0..5).map(|i| add(&e, &format!("f{i}"), Priority::Normal, StartMode::Paused)).collect();
    e.cancel(&ids[4]).unwrap();
    let mut all = ids.clone();
    all.push("missing".into());
    assert_eq!(e.enqueue(&all), 5);
    assert_eq!(e.enqueue(&all), 0, "already queued");
    assert_eq!(order(&e), ["f0", "f1", "f2", "f3", "f4"]);
}

#[tokio::test]
async fn verify_refuses_other_hashes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("done.bin");
    std::fs::write(&file, b"abc").unwrap();
    let e = engine(dir.path()).await;
    let json = serde_json::json!({ "format": "velora-downloads", "version": 1, "items": [{
        "url": "http://e.com/done.bin", "fileName": "done.bin", "destDir": dir.path(), "category": "other",
        "status": "completed", "totalSize": 3, "createdAt": 1, "completedAt": 1, "checksum": null }]});
    e.import_json(&json.to_string()).unwrap();
    let id = e.list()[0].id.clone();
    let err = e.verify_checksum(&id, Some("900150983cd24fb0d6963f7d28e17f72".into())).await.unwrap_err();
    assert_eq!(err.code, "invalid_checksum");
    assert!(e.get(&id).unwrap().checksum.is_none(), "an MD5 isn't recorded as a mismatch");
    e.verify_checksum(&id, Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into())).await.unwrap();
}

/// What "shut down when finished" waits for.
#[tokio::test]
async fn busy_means_something_will_still_run() {
    let dir = tempfile::tempdir().unwrap();
    let e = engine(dir.path()).await;
    assert!(!e.busy());
    add(&e, "later", Priority::Normal, StartMode::Schedule(i64::MAX / 2));
    add(&e, "paused", Priority::Normal, StartMode::Paused);
    assert!(!e.busy(), "a start next week or a paused download is nothing to wait for");
    let queued = add(&e, "queued", Priority::Normal, StartMode::Queue);
    assert!(!e.busy(), "the queue is paused");
    // Nothing answers on this port, so it retries for a while before failing.
    e.resume(&queued).unwrap();
    assert!(e.busy());
}
