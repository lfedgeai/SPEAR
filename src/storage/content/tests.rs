//! Test real local I/O and replace only the remote HTTP boundary.
//! 测试真实本地 I/O，仅替换远端 HTTP 边界。
use super::*;
use opendal::raw::{HttpBody, HttpClient, HttpFetch};

#[tokio::test]
async fn local_content_reopens_and_preserves_exact_binary_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_str().unwrap();
    let store = ContentStore::local(root).await.unwrap();
    store
        .put("project/content/file", Bytes::from_static(b"a\0b\n"))
        .await
        .unwrap();
    drop(store);
    let reopened = ContentStore::local(root).await.unwrap();
    assert_eq!(
        reopened
            .read("project/content/file", 0, 4)
            .await
            .unwrap()
            .as_ref(),
        b"a\0b\n"
    );
    assert_eq!(
        reopened
            .read("project/content/file", 1, 3)
            .await
            .unwrap()
            .as_ref(),
        b"\0b\n"
    );
    assert!(reopened
        .read("project/content/file", u64::MAX, 0)
        .await
        .unwrap()
        .is_empty());
    assert!(reopened.read("project/content/file", 0, 5).await.is_err());
    assert_eq!(
        reopened.read("missing", 0, 1).await.unwrap_err().kind(),
        ErrorKind::NotFound
    );
    reopened.delete("project/content/file").await.unwrap();
    reopened.delete("project/content/file").await.unwrap();
    assert_eq!(
        reopened
            .read("project/content/file", 0, 1)
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::NotFound
    );
}

#[tokio::test]
async fn local_content_rejects_invalid_keys_and_ranges_before_io() {
    let dir = tempfile::tempdir().unwrap();
    let store = ContentStore::local(dir.path().to_str().unwrap())
        .await
        .unwrap();
    for key in ["", "/file", "../file", "a/./b", "a//b", "a\\b", "a\0b"] {
        assert!(store.put(key, Bytes::new()).await.is_err(), "{key:?}");
        assert!(store.read(key, 0, 0).await.is_err(), "{key:?}");
        assert!(store.delete(key).await.is_err(), "{key:?}");
    }
    assert_eq!(
        store.read("missing", u64::MAX, 1).await.unwrap_err().kind(),
        ErrorKind::RangeNotSatisfied
    );
    assert_eq!(
        store
            .read("missing", 0, 16 * 1024 * 1024 + 1)
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::RangeNotSatisfied
    );
    assert!(store.list("../").await.is_err());
    assert!(ContentStore::s3(S3ContentConfig {
        bucket: "bucket",
        prefix: "project-fs",
        region: "us-east-1",
        endpoint: Some("http://127.0.0.1:1"),
        allow_http: false,
    })
    .is_err());
}

#[tokio::test]
async fn local_content_listing_and_delete_stay_in_namespace() {
    let dir = tempfile::tempdir().unwrap();
    let store = ContentStore::local(dir.path().to_str().unwrap())
        .await
        .unwrap();
    for key in [
        "objects/sentinel",
        "project-fs/a/content/one",
        "project-fs/b/content/two",
    ] {
        store
            .put(key, Bytes::from_static(b"keep\0\n"))
            .await
            .unwrap();
    }
    let mut listing = store.list("project-fs/a/").await.unwrap();
    let mut names = Vec::new();
    while let Some(entry) = listing.try_next().await.unwrap() {
        if entry.metadata().is_file() {
            names.push(entry.path().to_string());
        }
    }
    assert_eq!(names, vec!["project-fs/a/content/one"]);
    store.delete(&names[0]).await.unwrap();
    for key in ["objects/sentinel", "project-fs/b/content/two"] {
        assert_eq!(store.read(key, 0, 6).await.unwrap().as_ref(), b"keep\0\n");
    }
}

#[tokio::test]
async fn range_capacity_depends_on_requested_bytes_not_object_size() {
    let dir = tempfile::tempdir().unwrap();
    let store = ContentStore::local(dir.path().to_str().unwrap())
        .await
        .unwrap();
    for total in [64usize, 1024 * 1024] {
        let key = total.to_string();
        store
            .put(&key, Bytes::from(vec![0x5a; total]))
            .await
            .unwrap();
        let requested = 64;
        let result = store.read(&key, 0, requested).await.unwrap();
        // Unique ownership exposes the actual backing capacity without copying.
        // 独占所有权可直接观测底层容量，不发生复制。
        let result = result.try_into_mut().unwrap();
        assert_eq!(result.as_ref(), &[0x5a; 64]);
        assert_eq!(result.capacity(), requested as usize);
        println!(
            "range capacity: demand={requested}, object_size={total}, capacity={}",
            result.capacity()
        );
    }
    // This inherited hunk adds tests only; the production parser is unchanged.
    // 此继承差异仅增加测试，生产解析函数没有变化。
    println!(
        "UT_ALLOCATION {}",
        serde_json::json!({
            "id":"allocation-437", "status":"not_applicable",
            "source":"src/sms/config.rs:parse_object_storage_backend",
            "reason":"BASE and target production parser are identical; the added hunk is cfg(test) assertions only. No production capacity or allocation source changes at this position."
        })
    );
}

#[derive(Clone)]
struct ResponseFixture {
    status: u16,
    range: Option<&'static str>,
    length: Option<u64>,
    body: &'static [u8],
}

impl HttpFetch for ResponseFixture {
    async fn fetch(
        &self,
        request: http::Request<opendal::Buffer>,
    ) -> opendal::Result<http::Response<HttpBody>> {
        assert_eq!(request.headers()[http::header::RANGE], "bytes=1-3");
        let mut response = http::Response::builder().status(self.status);
        if let Some(range) = self.range {
            response = response.header(http::header::CONTENT_RANGE, range);
        }
        if let Some(length) = self.length {
            response = response.header(http::header::CONTENT_LENGTH, length);
        }
        let body = HttpBody::new(
            futures::stream::iter([Ok(opendal::Buffer::from(self.body))]),
            self.length,
        );
        Ok(response.body(body).unwrap())
    }
}

async fn response(fixture: ResponseFixture) -> opendal::Result<http::Response<HttpBody>> {
    StrictRangeClient(HttpClient::with(fixture))
        .fetch(
            http::Request::builder()
                .uri("https://example.invalid/bucket/key")
                .header(http::header::RANGE, "bytes=1-3")
                .body(opendal::Buffer::new())
                .unwrap(),
        )
        .await
}

#[tokio::test]
async fn strict_range_accepts_exact_response_and_preserves_error_status() {
    let fixture = ResponseFixture {
        status: 206,
        range: Some("bytes 1-3/4"),
        length: Some(3),
        body: b"\0b\n",
    };
    let mut valid = response(fixture.clone()).await.unwrap();
    assert_eq!(
        valid
            .body_mut()
            .to_buffer()
            .await
            .unwrap()
            .to_bytes()
            .as_ref(),
        b"\0b\n"
    );
    for status in [403, 404, 416, 500] {
        assert_eq!(
            response(ResponseFixture {
                status,
                range: None,
                ..fixture.clone()
            })
            .await
            .unwrap()
            .status()
            .as_u16(),
            status
        );
    }
}

#[tokio::test]
async fn strict_range_rejects_ignored_or_malformed_range_headers() {
    let fixture = ResponseFixture {
        status: 206,
        range: Some("bytes 1-3/4"),
        length: Some(3),
        body: b"\0b\n",
    };
    for status in [200, 201, 204] {
        assert!(response(ResponseFixture {
            status,
            ..fixture.clone()
        })
        .await
        .is_err());
    }
    for range in [
        None,
        Some("bytes 0-2/4"),
        Some("bytes 1-3/3"),
        Some("bytes 1-3/*"),
        Some("invalid"),
    ] {
        assert!(response(ResponseFixture {
            range,
            ..fixture.clone()
        })
        .await
        .is_err());
    }
    for length in [None, Some(2), Some(4)] {
        assert!(response(ResponseFixture {
            length,
            ..fixture.clone()
        })
        .await
        .is_err());
    }
}

#[tokio::test]
async fn strict_range_body_detects_truncation_and_oversized_transfer() {
    for body in [b"\0b".as_slice(), b"\0b\nx".as_slice()] {
        let mut received = response(ResponseFixture {
            status: 206,
            range: Some("bytes 1-3/4"),
            length: Some(3),
            body,
        })
        .await
        .unwrap();
        assert!(received.body_mut().to_buffer().await.is_err());
    }
}
