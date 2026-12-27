use super::tests::test_store;
use crate::sms::blob_store::*;

// Reuse the adapter fixture while keeping range contracts separate.
// 复用适配器测试 fixture，同时独立组织范围读取契约。
#[tokio::test]
async fn rustfs_store_ranges_clamp_at_eof_without_offset_overflow() {
    let (store, _dir) = test_store().await;
    let created = store
        .put_blob(PutBlobRequest {
            name: Some("input.bin".to_string()),
            content_type: Some("application/octet-stream".to_string()),
            bytes: vec![1, 2, 3, 4],
            classification: crate::sms::blob_store::BlobClassification {
                source: BlobSource::UserUploaded,
                kind: BlobKind::GenericFile,
                task_executable_types: Vec::new(),
            },
        })
        .await
        .expect("put should succeed");

    assert_eq!(
        store.get_blob_range(&created.key, 1, 2).await.unwrap(),
        vec![2, 3]
    );
    assert_eq!(
        store.get_blob_range(&created.key, 3, 64).await.unwrap(),
        vec![4]
    );
    assert_eq!(
        store
            .get_blob_range(&created.key, u64::MAX, 1)
            .await
            .unwrap(),
        Vec::<u8>::new()
    );
    assert_eq!(
        store.get_blob_range(&created.key, 0, 0).await.unwrap(),
        Vec::<u8>::new()
    );
}

// A fixed range must not retain the unrelated full-object allocation.
// 固定范围读取不能保留与完整对象大小相关的额外分配。
#[tokio::test]
async fn rustfs_store_range_capacity_tracks_requested_bytes() {
    let (store, _dir) = test_store().await;
    for (variant, size) in [("control", 256), ("stress", 4096)] {
        let request = PutBlobRequest {
            name: None,
            content_type: None,
            bytes: vec![7; size],
            classification: BlobClassification {
                source: BlobSource::UserUploaded,
                kind: BlobKind::GenericFile,
                task_executable_types: Vec::new(),
            },
        };
        let sizing = request.bytes.len();
        let object = store.put_blob(request).await.unwrap();
        let demand = 16_u32;
        let bytes = store.get_blob_range(&object.key, 0, demand).await.unwrap();
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id": "allocation-429", "variant": variant,
                "test": "sms::blob_store_rustfs::range_tests::rustfs_store_range_capacity_tracks_requested_bytes",
                "demand": demand, "sizing": sizing, "metric": "capacity",
                "observed": bytes.capacity(), "status": "completed"
            })
        );
        assert_eq!(bytes, vec![7; demand as usize]);
        // Allow at most one allocator growth step above the requested range.
        // 最多允许相对请求范围增加一次分配器扩容步长。
        assert!(bytes.capacity() <= demand as usize * 2);
    }
}
