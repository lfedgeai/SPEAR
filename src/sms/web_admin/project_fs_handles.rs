//! Bounded binary transfers and explicit close / 有界二进制传输与显式 close。
use super::project_fs_admin::{api_error, identity, request, ApiError};
use crate::{proto::sms::*, sms::gateway::GatewayState};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::header,
    routing::{delete, get, post},
    Json, Router,
};
use serde::Deserialize;
use std::time::Duration;

pub(super) fn routes() -> Router<GatewayState> {
    Router::new()
        .route("/admin/api/projects/{project_id}/fs/handles", post(open))
        .route(
            "/admin/api/projects/{project_id}/fs/handles/{handle_id}",
            delete(abort),
        )
        .route(
            "/admin/api/projects/{project_id}/fs/handles/{handle_id}/data",
            get(read).put(write),
        )
        .route(
            "/admin/api/projects/{project_id}/fs/handles/{handle_id}/close",
            post(close),
        )
        .layer(DefaultBodyLimit::max(65536))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum OpenMode {
    Read,
    Create,
    Replace,
    Append,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenBody {
    path: String,
    mode: OpenMode,
    expected_revision: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadQuery {
    offset: u64,
    length: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteQuery {
    offset: u64,
}

fn handle(project: String, handle_id: String) -> FsHandleRequest {
    FsHandleRequest {
        identity: identity(project),
        handle_id,
    }
}

async fn open(
    State(state): State<GatewayState>,
    Path(project): Path<String>,
    Json(body): Json<OpenBody>,
) -> Result<Json<FsOpenResponse>, ApiError> {
    let mode = match body.mode {
        OpenMode::Read => FsOpenMode::Read,
        OpenMode::Create => FsOpenMode::Create,
        OpenMode::Replace => FsOpenMode::Replace,
        OpenMode::Append => FsOpenMode::Append,
    };
    state
        .project_fs_client
        .clone()
        .open(request(FsOpenRequest {
            identity: identity(project),
            path: body.path,
            mode: mode as i32,
            expected_revision: body.expected_revision,
        }))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn read(
    State(state): State<GatewayState>,
    Path((project, id)): Path<(String, String)>,
    Query(query): Query<ReadQuery>,
) -> Result<([(header::HeaderName, &'static str); 2], Vec<u8>), ApiError> {
    let data = state
        .project_fs_client
        .clone()
        .read(request(FsReadRequest {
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
            (header::CONTENT_TYPE, "application/octet-stream"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        data,
    ))
}

async fn write(
    State(state): State<GatewayState>,
    Path((project, id)): Path<(String, String)>,
    Query(query): Query<WriteQuery>,
    data: Bytes,
) -> Result<Json<FsWriteResponse>, ApiError> {
    state
        .project_fs_client
        .clone()
        .write(request(FsWriteRequest {
            handle: Some(handle(project, id)),
            offset: query.offset,
            data: data.to_vec(),
        }))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn close(
    State(state): State<GatewayState>,
    Path((project, id)): Path<(String, String)>,
) -> Result<Json<FsEntry>, ApiError> {
    // Uploads have a separate deadline; timeout is an unknown result, not an abort.
    // 上传使用独立截止时间；超时表示结果未知，不代表取消。
    let mut req = tonic::Request::new(handle(project, id));
    req.set_timeout(Duration::from_secs(
        state
            .config
            .project_fs
            .close_timeout_secs
            .saturating_add(10),
    ));
    state
        .project_fs_client
        .clone()
        .close(req)
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn abort(
    State(state): State<GatewayState>,
    Path((project, id)): Path<(String, String)>,
) -> Result<Json<FsOperationResult>, ApiError> {
    state
        .project_fs_client
        .clone()
        .abort(request(handle(project, id)))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}
