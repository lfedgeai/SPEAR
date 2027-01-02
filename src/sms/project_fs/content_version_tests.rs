//! Content conflicts are independent of namespace revisions.
//! 内容冲突独立于命名空间版本。
//! All cases publish through direct uploads / 所有用例均通过直传发布。
#![cfg(feature = "sms-rustfs")]
use super::test_support::Fixture;
use tonic::Code;

#[tokio::test]
async fn replacement_and_append_survive_file_and_ancestor_moves() {
    for mode in ["replace", "append"] {
        let f = Fixture::new().await;
        f.fs.mkdir(&f.admin, "/dir").await.unwrap();
        let original = f.create("/dir/file", b"base\n").await;
        let writer = f.fs.open(&f.admin, "/dir/file", mode, None).await.unwrap();
        f.fs.write(&f.admin, &writer.handle_id, writer.offset, b"next\0\n")
            .await
            .unwrap();
        f.fs.move_entry(&f.admin, "/dir/file", "/dir/renamed")
            .await
            .unwrap();
        f.fs.move_entry(&f.admin, "/dir", "/moved").await.unwrap();
        let before = f.fs.stat(&f.admin, "/moved/renamed").await.unwrap();
        assert_eq!(before.content_revision, 1);
        let committed = f.fs.close(&f.admin, &writer.handle_id).await.unwrap();
        assert_eq!(committed.id, original.id);
        assert_eq!(committed.path, "/moved/renamed");
        assert_eq!(committed.revision, 3);
        assert_eq!(committed.content_revision, 2);
        let expected = if mode == "append" {
            b"base\nnext\0\n".as_slice()
        } else {
            b"next\0\n".as_slice()
        };
        assert_eq!(f.bytes("/moved/renamed").await, expected);
        assert_eq!(
            f.fs.close(&f.admin, &writer.handle_id).await.unwrap(),
            committed
        );
        assert_eq!(
            f.fs.stat(&f.admin, "/dir/file").await.unwrap_err().code(),
            Code::NotFound
        );
        f.fs.repo.initialize().await.unwrap();
    }
}

#[tokio::test]
async fn competing_writers_have_one_winner_after_rename() {
    for mode in ["replace", "append"] {
        let f = Fixture::new().await;
        f.create("/file", b"base\n").await;
        let first = f.fs.open(&f.admin, "/file", mode, None).await.unwrap();
        let second = f.fs.open(&f.admin, "/file", mode, None).await.unwrap();
        f.fs.write(&f.admin, &first.handle_id, first.offset, b"A\n")
            .await
            .unwrap();
        f.fs.write(&f.admin, &second.handle_id, second.offset, b"B\n")
            .await
            .unwrap();
        f.fs.move_entry(&f.admin, "/file", "/renamed")
            .await
            .unwrap();
        let (a, b) = tokio::join!(
            f.fs.close(&f.admin, &first.handle_id),
            f.fs.close(&f.admin, &second.handle_id)
        );
        let (winner, loser, suffix) = match (a, b) {
            (Ok(winner), Err(error)) => {
                assert_eq!(error.code(), Code::Aborted);
                (winner, second.handle_id, b"A\n".as_slice())
            }
            (Err(error), Ok(winner)) => {
                assert_eq!(error.code(), Code::Aborted);
                (winner, first.handle_id, b"B\n".as_slice())
            }
            result => panic!("Expected one committed version, got {result:?}"),
        };
        assert_eq!(winner.path, "/renamed");
        assert_eq!(winner.content_revision, 2);
        assert_eq!(winner.revision, 3);
        let mut expected = if mode == "append" {
            b"base\n".to_vec()
        } else {
            Vec::new()
        };
        expected.extend_from_slice(suffix);
        assert_eq!(f.bytes("/renamed").await, expected);
        // A failed close is not permission to reopen and replay an append.
        // close 失败不意味着可以重新打开并重放 append。
        assert_eq!(
            f.fs.close(&f.admin, &loser).await.unwrap_err().code(),
            Code::Aborted
        );
        assert_eq!(f.bytes("/renamed").await, expected);
    }
}

#[tokio::test]
async fn deleted_writer_cannot_publish_into_recreated_path() {
    for mode in ["replace", "append"] {
        let f = Fixture::new().await;
        let original = f.create("/file", b"old").await;
        let writer = f.fs.open(&f.admin, "/file", mode, None).await.unwrap();
        f.fs.write(&f.admin, &writer.handle_id, writer.offset, b"tail")
            .await
            .unwrap();
        f.fs.remove_entry(&f.admin, "/file").await.unwrap();
        let replacement = f.create("/file", b"new").await;
        assert_ne!(original.id, replacement.id);
        assert_eq!(
            f.fs.close(&f.admin, &writer.handle_id)
                .await
                .unwrap_err()
                .code(),
            Code::Aborted
        );
        assert_eq!(f.bytes("/file").await, b"new");
        assert_eq!(f.fs.stat(&f.admin, "/file").await.unwrap(), replacement);
    }
}

#[tokio::test]
async fn rename_after_publication_preserves_content_revision() {
    let f = Fixture::new().await;
    f.create("/file", b"old").await;
    let writer = f.fs.open(&f.admin, "/file", "replace", None).await.unwrap();
    f.fs.write(&f.admin, &writer.handle_id, 0, b"new\n")
        .await
        .unwrap();
    let committed = f.fs.close(&f.admin, &writer.handle_id).await.unwrap();
    let renamed =
        f.fs.move_entry(&f.admin, "/file", "/renamed")
            .await
            .unwrap();
    assert_eq!(renamed.content_revision, committed.content_revision);
    assert_eq!(renamed.revision, committed.revision + 1);
    assert_eq!(f.bytes("/renamed").await, b"new\n");
}
