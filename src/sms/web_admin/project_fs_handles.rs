//! Read-only snapshot HTTP transport / 只读快照 HTTP 传输。
use super::project_fs_admin::{api_error, identity, request, ApiError};
use crate::{proto::sms::*, sms::gateway::GatewayState};
use axum::{
    extract::{DefaultBodyLimit, Path, Query, State},
    http::header,
    routing::{delete, get, post},
    Json, Router,
};
use serde::Deserialize;

pub(super) fn routes() -> Router<GatewayState> {
    Router::new()
        .route("/admin/api/projects/{project_id}/fs/handles", post(open))
        .route(
            "/admin/api/projects/{project_id}/fs/handles/{handle_id}",
            delete(abort),
        )
        .route(
            "/admin/api/projects/{project_id}/fs/handles/{handle_id}/data",
            get(read),
        )
        .layer(DefaultBodyLimit::max(65536))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum OpenMode {
    Read,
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
