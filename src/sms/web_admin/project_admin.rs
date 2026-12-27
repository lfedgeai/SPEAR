//! Thin Project HTTP adapters; SMS remains authoritative / Project HTTP 薄适配，SMS 保持权威

use crate::proto::sms::{
    CreateProjectRequest, DeleteProjectRequest, GetProjectRequest, ListProjectsRequest,
    ListProjectsResponse, Project, UpdateProjectRequest,
};
use crate::sms::gateway::GatewayState;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectWrite {
    name: String,
    #[serde(default)]
    description: String,
}

// Parent identity is accepted only at creation / 仅创建时接受父项目身份
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectCreate {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    parent_project_id: String,
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    limit: i32,
    #[serde(default)]
    offset: i32,
}

type ApiError = (StatusCode, Json<serde_json::Value>);

// Verify the actual HTTP adapter, not a duplicate mapping in test code.
// 验证真实 HTTP 适配器，不在测试中复制映射实现。
#[cfg(test)]
#[test]
fn storage_error_http_mapping_preserves_client_and_server_categories() {
    use crate::{sms::services::error::SmsError, storage::kv::KvError};
    for (error, code, grpc, message) in [
        (
            KvError::InvalidArgument("cursor".into()),
            StatusCode::BAD_REQUEST,
            tonic::Code::InvalidArgument,
            "Invalid request: cursor",
        ),
        (
            KvError::Configuration("backend".into()),
            StatusCode::BAD_REQUEST,
            tonic::Code::InvalidArgument,
            "Configuration error: backend",
        ),
        (
            KvError::Unsupported("sync"),
            StatusCode::INTERNAL_SERVER_ERROR,
            tonic::Code::Internal,
            "Unsupported storage operation: sync",
        ),
        (
            KvError::backend("read", std::io::Error::other("disk")),
            StatusCode::INTERNAL_SERVER_ERROR,
            tonic::Code::Internal,
            "Storage error: read: disk",
        ),
    ] {
        let (actual, Json(body)) = api_error(SmsError::from(error).into());
        assert_eq!(actual, code);
        assert_eq!(
            body,
            serde_json::json!({"error": grpc.to_string(), "message": message})
        );
    }
}

fn api_error(status: tonic::Status) -> ApiError {
    let code = match status.code() {
        tonic::Code::InvalidArgument => StatusCode::BAD_REQUEST,
        tonic::Code::NotFound => StatusCode::NOT_FOUND,
        tonic::Code::FailedPrecondition => StatusCode::CONFLICT,
        tonic::Code::AlreadyExists => StatusCode::CONFLICT,
        tonic::Code::ResourceExhausted => StatusCode::UNPROCESSABLE_ENTITY,
        tonic::Code::PermissionDenied => StatusCode::FORBIDDEN,
        tonic::Code::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (
        code,
        Json(serde_json::json!({"error": status.code().to_string(), "message": status.message()})),
    )
}

pub(super) fn routes() -> Router<GatewayState> {
    Router::new()
        .route("/admin/api/projects", get(list).post(create))
        .route(
            "/admin/api/projects/{project_id}",
            get(detail).put(update).delete(remove),
        )
        .route("/admin/api/projects/{project_id}/files", get(files))
        .route(
            "/admin/api/projects/{project_id}/files/{binding_id}",
            axum::routing::delete(remove_file),
        )
}

async fn files(
    State(state): State<GatewayState>,
    Path(project_id): Path<String>,
) -> Result<Json<crate::proto::sms::ProjectFiles>, ApiError> {
    state
        .project_client
        .clone()
        .list_project_files(GetProjectRequest { project_id })
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn remove_file(
    State(state): State<GatewayState>,
    Path((project_id, binding_id)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    state
        .project_client
        .clone()
        .remove_project_file(crate::proto::sms::RemoveProjectFileRequest {
            project_id,
            binding_id,
        })
        .await
        .map(|r| Json(serde_json::json!({"success": r.into_inner().success})))
        .map_err(api_error)
}

async fn list(
    State(state): State<GatewayState>,
    Query(page): Query<Page>,
) -> Result<Json<ListProjectsResponse>, ApiError> {
    state
        .project_client
        .clone()
        .list_projects(ListProjectsRequest {
            limit: page.limit,
            offset: page.offset,
        })
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn create(
    State(state): State<GatewayState>,
    Json(body): Json<ProjectCreate>,
) -> Result<(StatusCode, Json<Project>), ApiError> {
    state
        .project_client
        .clone()
        .create_project(CreateProjectRequest {
            name: body.name,
            description: body.description,
            parent_project_id: body.parent_project_id,
        })
        .await
        .map(|r| (StatusCode::CREATED, Json(r.into_inner())))
        .map_err(api_error)
}

async fn detail(
    State(state): State<GatewayState>,
    Path(project_id): Path<String>,
) -> Result<Json<Project>, ApiError> {
    state
        .project_client
        .clone()
        .get_project(GetProjectRequest { project_id })
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn update(
    State(state): State<GatewayState>,
    Path(project_id): Path<String>,
    Json(body): Json<ProjectWrite>,
) -> Result<Json<Project>, ApiError> {
    state
        .project_client
        .clone()
        .update_project(UpdateProjectRequest {
            project_id,
            name: body.name,
            description: body.description,
        })
        .await
        .map(|r| Json(r.into_inner()))
        .map_err(api_error)
}

async fn remove(
    State(state): State<GatewayState>,
    Path(project_id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    state
        .project_client
        .clone()
        .delete_project(DeleteProjectRequest { project_id })
        .await
        .map(|r| Json(serde_json::json!({"success": r.into_inner().success})))
        .map_err(api_error)
}
