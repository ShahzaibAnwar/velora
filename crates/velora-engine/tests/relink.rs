//! Giving a partial download a new link.

mod common;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use common::*;
use velora_engine::{AddRequest, DownloadStatus, StartMode};

const LEN: usize = 6 * 1024 * 1024;

/// A download interrupted part-way whose link then expires.
async fn expired(server: &TestServer, h: &Harness) -> (String, u64) {
    let mut spec = file_spec(LEN);
    spec.chunk_delay = Some(Duration::from_millis(5));
    let url = server.add("old.bin", spec);
    let rec = h.engine.add(AddRequest { url, connections: Some(2), start: StartMode::Now, ..Default::default() }).unwrap();
    wait_progress(&h.engine, &rec.id, 2 * 1024 * 1024).await;
    h.engine.pause(&rec.id).unwrap();
    let paused = wait_status(&h.engine, &rec.id, DownloadStatus::Paused, Duration::from_secs(10)).await;
    server.update("old.bin", |s| (s.fail_first, s.fail_status) = (u32::MAX, 403));
    h.engine.resume(&rec.id).unwrap();
    wait_status(&h.engine, &rec.id, DownloadStatus::Failed, Duration::from_secs(10)).await;
    (rec.id, paused.downloaded)
}

#[tokio::test(flavor = "multi_thread")]
async fn continues_from_a_new_link() {
    let (server, h) = (TestServer::start().await, harness().await);
    let (id, had) = expired(&server, &h).await;
    // The same file elsewhere, with that server's own ETag.
    let mut spec = file_spec(LEN);
    spec.etag = Some("\"other-server\"".into());
    // At full speed, data in transit is thrown away when connections split the work, and gets counted.
    spec.chunk_delay = Some(Duration::from_millis(1));
    let new = server.add("mirror/new.bin", spec);
    let rec = h.engine.replace_link(&id, &new, false).await.unwrap();
    assert_eq!((rec.status, rec.url.as_str(), rec.file_name.as_str()), (DownloadStatus::Paused, new.as_str(), "old.bin"));
    assert!(rec.error.is_none());
    h.engine.resume(&id).unwrap();
    let done = wait_status(&h.engine, &id, DownloadStatus::Completed, Duration::from_secs(20)).await;
    assert_eq!(std::fs::read(done.target_path()).unwrap(), pattern(LEN, 0));
    let sent = server.counters("mirror/new.bin").bytes_sent.load(Ordering::SeqCst);
    assert!(sent < LEN as u64 - had / 2, "sent {sent} of {LEN}, {had} were already here");
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_a_different_file_but_can_start_over() {
    let (server, h) = (TestServer::start().await, harness().await);
    let (id, _) = expired(&server, &h).await;
    let mut same_size = file_spec(LEN);
    same_size.data = Arc::new(pattern(LEN, 9));
    let other = server.add("same-size.bin", same_size);
    let smaller = server.add("smaller.bin", file_spec(1000));
    for url in [&other, &smaller] {
        assert_eq!(h.engine.replace_link(&id, url, false).await.unwrap_err().code, "different_file");
    }
    let gone = format!("{}/nowhere.bin", server.base);
    assert_ne!(h.engine.replace_link(&id, &gone, false).await.unwrap_err().code, "different_file");
    let before = h.engine.get(&id).unwrap();
    assert!(before.url.ends_with("old.bin") && before.downloaded > 0, "a refused link changes nothing");

    h.engine.replace_link(&id, &other, true).await.unwrap();
    h.engine.resume(&id).unwrap();
    let done = wait_status(&h.engine, &id, DownloadStatus::Completed, Duration::from_secs(20)).await;
    assert_eq!(std::fs::read(done.target_path()).unwrap(), pattern(LEN, 9));
}
