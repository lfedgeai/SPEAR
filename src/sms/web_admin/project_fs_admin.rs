//! Project filesystem HTTP metadata adapters / Project 文件系统 HTTP 元数据适配器。
use crate::{proto::sms::*, sms::gateway::GatewayState};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use std::time::Duration;

pub(super) type ApiError = (StatusCode, Json<serde_json::Value>);

pub(super) fn api_error(status: tonic::Status) -> ApiError {
    let code = match status.code() {
        tonic::Code::InvalidArgument | tonic::Code::OutOfRange => StatusCode::BAD_REQUEST,
        tonic::Code::NotFound => StatusCode::NOT_FOUND,
        tonic::Code::FailedPrecondition | tonic::Code::AlreadyExists | tonic::Code::Aborted => {
            StatusCode::CONFLICT
        }
        tonic::Code::ResourceExhausted => StatusCode::UNPROCESSABLE_ENTITY,
        tonic::Code::PermissionDenied => StatusCode::FORBIDDEN,
        tonic::Code::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        tonic::Code::DeadlineExceeded => StatusCode::GATEWAY_TIMEOUT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (
        code,
        Json(serde_json::json!({
            "error": status.code().to_string(), "message": status.message()
        })),
    )
}

/// Inherit the admin server's trust boundary; bodies cannot select an owner.
/// 沿用管理服务的信任边界，请求体不能选择句柄归属者。
pub(super) fn identity(project_id: String) -> Option<FsIdentity> {
    Some(FsIdentity {
        principal: Some(fs_identity::Principal::ProjectId(project_id)),
        owner: "web-admin".into(),
    })
}

pub(super) fn request<T>(body: T) -> tonic::Request<T> {
    let mut request = tonic::Request::new(body);
    request.set_timeout(Duration::from_secs(10));
    request
}

pub(super) fn routes() -> Router<GatewayState> {
    Router::new()
        .route(
            "/admin/api/projects/{project_id}/fs/settings",
            get(settings).put(update_settings),
        )
        .route("/admin/api/projects/{project_id}/fs/list", get(list))
        .route(
            "/admin/api/projects/{project_id}/fs/entry",
            get(stat).post(mkdir).delete(remove),
        )
        .route("/admin/api/projects/{project_id}/fs/move", post(move_entry))
        .merge(super::project_fs_handles::routes())
        .merge(super::project_fs_writes::routes())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsBody {
    agent_writable: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryPath {
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListQuery {
    path: String,
    #[serde(default)]
    after_name: String,
    #[serde(default)]
    limit: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveBody {
    path: String,
    destination: String,
}

async fn settings(
    State(state): State<GatewayState>,
    Path(project): Path<String>,
) -> Result<Json<FsSettings>, ApiError> {
    state
        .project_fs_client
        .clone()
        .settings(request(FsSettingsRequest {
            identity: identity(project),
            agent_writable: None,
        }))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn update_settings(
    State(state): State<GatewayState>,
    Path(project): Path<String>,
    Json(body): Json<SettingsBody>,
) -> Result<Json<FsSettings>, ApiError> {
    state
        .project_fs_client
        .clone()
        .settings(request(FsSettingsRequest {
            identity: identity(project),
            agent_writable: Some(body.agent_writable),
        }))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn list(
    State(state): State<GatewayState>,
    Path(project): Path<String>,
    Query(query): Query<ListQuery>,
) -> Result<Json<FsListResponse>, ApiError> {
    state
        .project_fs_client
        .clone()
        .list(request(FsListRequest {
            identity: identity(project),
            path: query.path,
            after_name: query.after_name,
            limit: query.limit,
        }))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn stat(
    State(state): State<GatewayState>,
    Path(project): Path<String>,
    Query(query): Query<EntryPath>,
) -> Result<Json<FsEntry>, ApiError> {
    state
        .project_fs_client
        .clone()
        .stat(request(FsPathRequest {
            identity: identity(project),
            path: query.path,
        }))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn mkdir(
    State(state): State<GatewayState>,
    Path(project): Path<String>,
    Json(body): Json<EntryPath>,
) -> Result<Json<FsEntry>, ApiError> {
    state
        .project_fs_client
        .clone()
        .mkdir(request(FsPathRequest {
            identity: identity(project),
            path: body.path,
        }))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn remove(
    State(state): State<GatewayState>,
    Path(project): Path<String>,
    Query(query): Query<EntryPath>,
) -> Result<Json<FsOperationResult>, ApiError> {
    state
        .project_fs_client
        .clone()
        .remove(request(FsPathRequest {
            identity: identity(project),
            path: query.path,
        }))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn move_entry(
    State(state): State<GatewayState>,
    Path(project): Path<String>,
    Json(body): Json<MoveBody>,
) -> Result<Json<FsEntry>, ApiError> {
    state
        .project_fs_client
        .clone()
        .r#move(request(FsMoveRequest {
            identity: identity(project),
            path: body.path,
            destination: body.destination,
        }))
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}
