//! Exercise real SDK/OpenDAL requests against a controlled HTTP boundary.
//! 在受控 HTTP 边界验证真实 SDK/OpenDAL 请求。
use super::*;
use axum::{http::StatusCode, routing::any, Router};
use std::sync::atomic::{AtomicUsize, Ordering};

async fn endpoint(
    exists: bool,
) -> (
    RustfsObjectStorageConfig,
    Arc<[AtomicUsize; 3]>,
    tokio::task::JoinHandle<()>,
) {
    let counts = Arc::new(std::array::from_fn(|_| AtomicUsize::new(0)));
    let observed = counts.clone();
    let app = Router::new().fallback(any(move |method: axum::http::Method| {
        let counts = observed.clone();
        async move {
            match method {
                axum::http::Method::HEAD => {
                    counts[0].fetch_add(1, Ordering::SeqCst);
                    (if exists { StatusCode::OK } else { StatusCode::NOT_FOUND }, "")
                }
                axum::http::Method::PUT => {
                    counts[1].fetch_add(1, Ordering::SeqCst);
                    (StatusCode::OK, "")
                }
                axum::http::Method::GET => {
                    counts[2].fetch_add(1, Ordering::SeqCst);
                    (StatusCode::OK, "<ListBucketResult><Name>objects-test</Name><IsTruncated>false</IsTruncated><KeyCount>0</KeyCount></ListBucketResult>")
                }
                _ => (StatusCode::METHOD_NOT_ALLOWED, ""),
            }
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = RustfsObjectStorageConfig::default();
    config.endpoint = format!("http://{}", listener.local_addr().unwrap());
    config.bucket = "objects-test".into();
    config.root = "tenant".into();
    config.access_key = "test-access".into();
    config.secret_key = "test-secret".into();
    config.path_style = true;
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (config, counts, server)
}

#[tokio::test]
async fn bucket_is_provisioned_once_before_shared_store_queries() {
    let (mut config, counts, server) = endpoint(false).await;
    config.create_bucket_if_missing = true;
    let consumers = Arc::new(ObjectConsumerRepository::new(Arc::new(
        crate::storage::MemoryKvStore::new(),
    )));
    let store = rustfs_blob_store(&config, consumers, 1024).await.unwrap();
    for _ in 0..2 {
        assert!(store.status().await.unwrap().healthy);
        assert_eq!(
            store
                .list_blobs(Default::default())
                .await
                .unwrap()
                .total_count,
            0
        );
    }
    assert_eq!(counts[0].load(Ordering::SeqCst), 1);
    assert_eq!(counts[1].load(Ordering::SeqCst), 1);
    assert_eq!(counts[2].load(Ordering::SeqCst), 3);
    server.abort();
}

#[tokio::test]
async fn missing_bucket_requires_explicit_creation_permission() {
    let (config, counts, server) = endpoint(false).await;
    let client = AwsRustfsObjectClient::from_config(&config).await.unwrap();
    assert!(matches!(
        client.ensure_bucket(false).await,
        Err(BlobStoreError::NotFound)
    ));
    assert_eq!(counts[0].load(Ordering::SeqCst), 1);
    assert_eq!(counts[1].load(Ordering::SeqCst), 0);
    server.abort();
}

#[tokio::test]
async fn existing_bucket_is_never_recreated() {
    let (config, counts, server) = endpoint(true).await;
    let client = AwsRustfsObjectClient::from_config(&config).await.unwrap();
    client.ensure_bucket(true).await.unwrap();
    assert_eq!(counts[0].load(Ordering::SeqCst), 1);
    assert_eq!(counts[1].load(Ordering::SeqCst), 0);
    server.abort();
}
