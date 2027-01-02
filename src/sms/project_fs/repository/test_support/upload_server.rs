//! Exercise the real SDK over HTTP with controlled HEAD metadata and conditional PUT storage.
//! 通过 HTTP 执行真实 SDK，使用受控 HEAD 元数据和条件 PUT 存储。
//! Test-only HTTP backend; requires test and sms-rustfs.
//! 仅供测试的 HTTP 后端；要求 test 和 sms-rustfs。
use crate::{
    sms::project_fs::{
        test_support::Fixture,
        write_session::{FrozenUpload, WriteMode},
    },
    storage::content::upload::S3UploadStore,
};
use axum::{
    extract::{Request, State},
    http::StatusCode,
    response::IntoResponse,
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
};
use tokio::sync::Notify;

#[derive(Default)]
pub(crate) struct Heads {
    pub(in crate::sms::project_fs) objects: Mutex<HashMap<String, FrozenUpload>>,
    pub pause: AtomicBool,
    pub entered: Notify,
    pub resume: Notify,
    pub calls: AtomicUsize,
    content: Option<crate::sms::project_fs::content::ContentStore>,
    put: tokio::sync::Mutex<()>,
}

#[derive(Clone)]
pub(crate) struct TestUploadServer {
    pub heads: Arc<Heads>,
    _server: Arc<ServerTask>,
}

struct ServerTask(tokio::task::JoinHandle<()>);

impl Drop for ServerTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl TestUploadServer {
    pub async fn install(f: &mut Fixture) -> Self {
        if let Some(server) = &f.upload_server {
            return server.clone();
        }
        Self::install_on(&mut Arc::get_mut(&mut f.fs).unwrap().sms).await
    }

    pub async fn install_on(fs: &mut Arc<crate::sms::project_fs::ProjectFileSystem>) -> Self {
        let heads = Arc::new(Heads {
            content: Some(
                crate::sms::project_fs::content::ContentStore::new(&fs.config.storage)
                    .await
                    .unwrap(),
            ),
            ..Default::default()
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().fallback(head).with_state(heads.clone());
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        let client = aws_sdk_s3::Client::from_conf(
            aws_sdk_s3::config::Builder::new()
                .behavior_version_latest()
                .region(aws_sdk_s3::config::Region::new("us-east-1"))
                .credentials_provider(aws_sdk_s3::config::Credentials::new(
                    "test", "secret", None, None, "unit",
                ))
                .endpoint_url(endpoint)
                .force_path_style(true)
                .build(),
        );
        let limit = fs.config.max_write_buffer_bytes;
        Arc::get_mut(fs).unwrap().uploads = Some(Arc::new(
            S3UploadStore::new(client, "bucket", "project-fs", limit as u64).unwrap(),
        ));
        Self {
            heads,
            _server: Arc::new(ServerTask(server)),
        }
    }

    pub(in crate::sms::project_fs) async fn prepare(
        &self,
        f: &Fixture,
        path: &str,
        mode: WriteMode,
        data: &[u8],
    ) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        f.fs.begin_write(&f.admin, &id, path, mode, None)
            .await
            .unwrap();
        let upload = FrozenUpload {
            size: data.len() as u64,
            sha256: Sha256::digest(data).into(),
            content_type: "application/octet-stream".into(),
        };
        let (session, ticket) =
            f.fs.prepare_upload(&f.admin, &id, upload.clone())
                .await
                .unwrap();
        assert!(ticket.expires_in_secs > 0 && ticket.expires_in_secs <= 120);
        assert!(
            ticket.expires_in_secs * 1000
                <= (session.expires_at_ms - chrono::Utc::now().timestamp_millis()) as u64
        );
        assert_eq!(
            ticket.headers.get("if-none-match").map(String::as_str),
            Some("*")
        );
        f.fs.content
            .put(&f.admin.project, &id, data.to_vec().into())
            .await
            .unwrap();
        self.heads
            .objects
            .lock()
            .unwrap()
            .insert(id.clone(), upload);
        id
    }
}

async fn head(State(heads): State<Arc<Heads>>, request: Request) -> axum::response::Response {
    if request.method() == axum::http::Method::PUT {
        return put(&heads, request).await;
    }
    assert_eq!(request.method(), axum::http::Method::HEAD);
    heads.calls.fetch_add(1, Ordering::AcqRel);
    if heads.pause.swap(false, Ordering::AcqRel) {
        heads.entered.notify_one();
        heads.resume.notified().await;
    }
    let id = request.uri().path().rsplit('/').next().unwrap();
    let Some(upload) = heads.objects.lock().unwrap().get(id).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    axum::http::Response::builder()
        .header("content-length", upload.size.to_string())
        .header("content-type", upload.content_type)
        .header("x-amz-checksum-sha256", STANDARD.encode(upload.sha256))
        .body(axum::body::Body::empty())
        .unwrap()
}

/// Exercise actual HTTP bytes without claiming S3 signature or RustFS compatibility.
/// 验证真实 HTTP 字节传输，但不宣称验证了 S3 签名或 RustFS 兼容性。
async fn put(heads: &Heads, request: Request) -> axum::response::Response {
    let _put = heads.put.lock().await;
    let id = request.uri().path().rsplit('/').next().unwrap().to_owned();
    let segments: Vec<_> = request.uri().path().split('/').collect();
    let project = segments[segments.len() - 3].to_owned();
    if request
        .headers()
        .get("if-none-match")
        .and_then(|v| v.to_str().ok())
        != Some("*")
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if heads.objects.lock().unwrap().contains_key(&id) {
        return StatusCode::PRECONDITION_FAILED.into_response();
    }
    let checksum = request
        .headers()
        .get("x-amz-checksum-sha256")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let content_type = request
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let bytes = axum::body::to_bytes(request.into_body(), 16 * 1024 * 1024)
        .await
        .unwrap();
    let sha256: [u8; 32] = Sha256::digest(&bytes).into();
    if checksum != STANDARD.encode(sha256) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if heads
        .content
        .as_ref()
        .unwrap()
        .put(&project, &id, bytes.clone())
        .await
        .is_err()
    {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    heads.objects.lock().unwrap().insert(
        id,
        FrozenUpload {
            size: bytes.len() as u64,
            sha256,
            content_type,
        },
    );
    StatusCode::OK.into_response()
}
