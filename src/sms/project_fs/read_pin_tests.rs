//! Read ownership is bounded and releases on return or cancellation.
//! 读取所有权有界，并在返回或取消时释放。
use super::*;

#[test]
fn read_pin_capacity_depends_on_live_reads_not_the_limit() {
    let mut capacities = Vec::new();
    for (variant, limit) in [("control", 4), ("stress", 4096)] {
        let pins = ReadPins::new(limit);
        let reads = [("project", "content")];
        let pin = pins.acquire(reads[0].0, reads[0].1).unwrap();
        let capacity = pins.entries.lock().unwrap().capacity();
        println!(
            "UT_ALLOCATION {}",
            serde_json::json!({
                "id":"append-read-capacity", "variant":variant,
                "test":"read_pin_capacity_depends_on_live_reads_not_the_limit",
                "demand":reads.len(), "sizing":limit, "metric":"capacity",
                "observed":capacity, "status":"completed"
            })
        );
        capacities.push(capacity);
        assert!(pins.protects("project", "content"));
        drop(pin);
        assert!(!pins.protects("project", "content"));
    }
    assert_eq!(capacities[0], capacities[1]);
}

#[test]
fn read_pins_isolate_content_and_reuse_released_admission() {
    let pins = ReadPins::new(2);
    let first = pins.acquire("a", "file").unwrap();
    let second = pins.acquire("a", "file").unwrap();
    assert!(!pins.protects("b", "file"));
    assert!(!pins.protects("a", "other"));
    assert_eq!(
        pins.acquire("b", "file").err().unwrap().code(),
        tonic::Code::ResourceExhausted
    );
    drop(first);
    let other = pins.acquire("b", "file").unwrap();
    drop(second);
    assert!(!pins.protects("a", "file"));
    assert!(pins.protects("b", "file"));
    drop(other);
    assert!(!pins.protects("b", "file"));
    assert_eq!(
        ReadPins::new(0).acquire("a", "file").err().unwrap().code(),
        tonic::Code::ResourceExhausted
    );
}

#[cfg(feature = "sms-rustfs")]
mod io {
    use super::*;
    use crate::sms::project_fs::{
        content::ReadPause,
        model::Entry,
        test_support::Fixture,
        write_session::{WriteMode, WriteState},
        writes::WriteChange,
    };
    use std::{sync::atomic::Ordering, time::Duration};

    async fn staged() -> (Fixture, Arc<ReadPause>, String, String) {
        let mut f = Fixture::new().await;
        let pause = Arc::new(ReadPause::default());
        Arc::get_mut(&mut Arc::get_mut(&mut f.fs).unwrap().sms)
            .unwrap()
            .content
            .read_pause = Some(pause.clone());
        f.create("/file", b"\0\xff\r\n").await;
        let id = uuid::Uuid::new_v4().to_string();
        let session =
            f.fs.begin_write(&f.admin, &id, "/file", WriteMode::Append, Some(1))
                .await
                .unwrap();
        let Entry::File { content_key, .. } = session.node.entry else {
            panic!("Expected file");
        };
        let replacement =
            f.fs.open(&f.admin, "/file", "replace", Some(1))
                .await
                .unwrap();
        f.fs.write(&f.admin, &replacement.handle_id, 0, b"new")
            .await
            .unwrap();
        f.fs.close(&f.admin, &replacement.handle_id).await.unwrap();
        pause.enabled.store(true, Ordering::Release);
        (f, pause, id, content_key)
    }

    fn start_read(f: &Fixture, id: &str) -> tokio::task::JoinHandle<Result<bytes::Bytes, Status>> {
        let fs = f.fs.sms.clone();
        let access = f.admin.clone();
        let id = id.to_owned();
        tokio::spawn(async move { fs.read_write_base(&access, &id, 0, 65536).await })
    }

    #[tokio::test]
    async fn append_read_survives_abort_and_expiry_until_io_finishes() {
        for expire in [false, true] {
            let (f, pause, id, key) = staged().await;
            let read = start_read(&f, &id);
            tokio::time::timeout(Duration::from_secs(2), pause.entered.notified())
                .await
                .unwrap();
            // Both terminal operations must finish while storage IO is still blocked.
            // 存储 IO 仍阻塞时，两种终态操作都必须能够完成。
            tokio::time::timeout(Duration::from_secs(2), async {
                if expire {
                    let session = f.fs.write_status(&f.admin, &id).await.unwrap();
                    f.fs.expire_writes(session.expires_at_ms).await.unwrap();
                } else {
                    f.fs.change_write(&f.admin, &id, WriteChange::Abort)
                        .await
                        .unwrap();
                }
            })
            .await
            .unwrap();
            assert!(!f.fs.repo.has_pins(&f.admin.project, &key).await.unwrap());
            assert!(f.fs.read_pins.protects(&f.admin.project, &key));
            assert_eq!(f.fs.collect_garbage().await.unwrap(), 0);
            pause.resume.notify_one();
            assert_eq!(read.await.unwrap().unwrap(), &b"\0\xff\r\n"[..]);
            assert!(!f.fs.read_pins.protects(&f.admin.project, &key));
            assert_eq!(f.fs.collect_garbage().await.unwrap(), 1);
            assert_eq!(f.bytes("/file").await, b"new");
            assert_eq!(
                f.fs.write_status(&f.admin, &id).await.unwrap().state,
                if expire {
                    WriteState::Expired
                } else {
                    WriteState::Aborted
                }
            );
            assert_eq!(
                f.fs.read_write_base(&f.admin, &id, 0, 4)
                    .await
                    .unwrap_err()
                    .code(),
                tonic::Code::FailedPrecondition
            );
        }
    }

    #[tokio::test]
    async fn cancelling_append_read_releases_protection_without_publication() {
        let (f, pause, id, key) = staged().await;
        let read = start_read(&f, &id);
        tokio::time::timeout(Duration::from_secs(2), pause.entered.notified())
            .await
            .unwrap();
        f.fs.change_write(&f.admin, &id, WriteChange::Abort)
            .await
            .unwrap();
        assert_eq!(f.fs.collect_garbage().await.unwrap(), 0);
        read.abort();
        assert!(read.await.unwrap_err().is_cancelled());
        assert!(!f.fs.read_pins.protects(&f.admin.project, &key));
        assert_eq!(f.fs.collect_garbage().await.unwrap(), 1);
        assert_eq!(f.bytes("/file").await, b"new");
    }
}
