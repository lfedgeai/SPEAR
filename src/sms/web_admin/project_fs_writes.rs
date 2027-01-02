//! Administrator write controls never receive upload bytes or caller-selected owners.
//! 管理端写控制不接收上传字节，也不接受调用方指定 owner。
use super::project_fs_admin::{api_error, identity, request, ApiError};
use crate::{proto::sms::*, sms::gateway::GatewayState};
use axum::{
    extract::{DefaultBodyLimit, Path, Query, State},
    http::header,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;

pub(super) fn routes() -> Router<GatewayState> {
    Router::new()
        .route("/admin/api/projects/{project}/fs/writes", post(begin))
        .route(
            "/admin/api/projects/{project}/fs/writes/{id}",
            get(status).delete(abort),
        )
        .route(
            "/admin/api/projects/{project}/fs/writes/{id}/prepare",
            post(prepare),
        )
        .route(
            "/admin/api/projects/{project}/fs/writes/{id}/renew",
            post(renew),
        )
        .route(
            "/admin/api/projects/{project}/fs/writes/{id}/commit",
            post(commit),
        )
        .route(
            "/admin/api/projects/{project}/fs/writes/{id}/base",
            get(read_base),
        )
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Create,
    Replace,
    Append,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BeginBody {
    write_id: String,
    path: String,
    mode: Mode,
    expected_content_revision: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrepareBody {
    size: u64,
    sha256: Vec<u8>,
    content_type: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadQuery {
    offset: u64,
    length: u32,
}

fn handle(project: String, id: String) -> FsWriteHandle {
    FsWriteHandle {
        identity: identity(project.clone()),
        project_id: project,
        write_id: id,
    }
}

async fn begin(
    State(state): State<GatewayState>,
    Path(project): Path<String>,
    Json(body): Json<BeginBody>,
) -> Result<Json<FsWriteSession>, ApiError> {
    state
        .project_fs_client
        .clone()
        .begin_write(request(FsBeginWriteRequest {
            identity: identity(project),
            write_id: body.write_id,
            path: body.path,
            mode: match body.mode {
                Mode::Create => FsOpenMode::Create,
                Mode::Replace => FsOpenMode::Replace,
                Mode::Append => FsOpenMode::Append,
            } as i32,
            expected_content_revision: body.expected_content_revision,
        }))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn prepare(
    State(state): State<GatewayState>,
    Path((project, id)): Path<(String, String)>,
    Json(body): Json<PrepareBody>,
) -> Result<
    (
        [(header::HeaderName, &'static str); 1],
        Json<FsPrepareUploadResponse>,
    ),
    ApiError,
> {
    let response = state
        .project_fs_client
        .clone()
        .prepare_upload(request(FsPrepareUploadRequest {
            handle: Some(handle(project, id)),
            size: body.size,
            sha256: body.sha256,
            content_type: body.content_type,
        }))
        .await
        .map_err(api_error)?
        .into_inner();
    // Capabilities must not enter browser/proxy caches.
    // 上传能力不能进入浏览器或代理缓存。
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(response)))
}

async fn status(
    State(state): State<GatewayState>,
    Path((project, id)): Path<(String, String)>,
) -> Result<Json<FsWriteSession>, ApiError> {
    state
        .project_fs_client
        .clone()
        .get_write_status(request(handle(project, id)))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn renew(
    State(state): State<GatewayState>,
    Path((project, id)): Path<(String, String)>,
) -> Result<Json<FsWriteSession>, ApiError> {
    state
        .project_fs_client
        .clone()
        .renew_write(request(handle(project, id)))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn abort(
    State(state): State<GatewayState>,
    Path((project, id)): Path<(String, String)>,
) -> Result<Json<FsWriteSession>, ApiError> {
    state
        .project_fs_client
        .clone()
        .abort_write(request(handle(project, id)))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn commit(
    State(state): State<GatewayState>,
    Path((project, id)): Path<(String, String)>,
) -> Result<Json<FsEntry>, ApiError> {
    let mut req = request(handle(project, id));
    req.set_timeout(std::time::Duration::from_secs(
        state
            .config
            .project_fs
            .close_timeout_secs
            .saturating_add(10),
    ));
    state
        .project_fs_client
        .clone()
        .commit_write(req)
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn read_base(
    State(state): State<GatewayState>,
    Path((project, id)): Path<(String, String)>,
    Query(query): Query<ReadQuery>,
) -> Result<([(header::HeaderName, &'static str); 2], Vec<u8>), ApiError> {
    let bytes = state
        .project_fs_client
        .clone()
        .read_write_base(request(FsReadWriteBaseRequest {
            handle: Some(handle(project, id)),
            offset: query.offset,
            length: query.length,
        }))
        .await
        .map_err(api_error)?
        .into_inner()
        .data;
    Ok((
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_TYPE, "application/octet-stream"),
        ],
        bytes,
    ))
}
