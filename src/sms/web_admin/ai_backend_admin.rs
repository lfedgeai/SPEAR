//! HTTP adapters for AI backend control-plane RPCs. / AI backend 控制面 RPC 的 HTTP 适配器。
mod mapping;
mod preflight;
mod probe_node;
mod requests;
use crate::sms::ai_admin_api::{
    backend_assignment_to_response, backend_node_status_to_response, backend_placement_to_response,
    backend_record_to_response, AdminAiBackendAssignmentListResponse, AdminAiBackendDetailResponse,
    AdminAiBackendListResponse, AdminAiBackendMutationResponse,
    AdminAiBackendNodeStatusListResponse, AdminAiBackendPlacementListResponse,
    AdminAiBackendPlacementMutationResponse, AdminAiBackendPreflightResponse,
    AdminAiModelViewListResponse,
};
use crate::sms::gateway::GatewayState;
use axum::{
    extract::{Path, Query},
    Json,
};
use mapping::{
    ai_backend_placement_proto_from_body, ai_backend_proto_from_body,
    parse_ai_backend_desired_state,
};
pub(crate) use requests::{
    AiBackendPlacementWriteBody, AiBackendPlacementsQuery, AiBackendPreflightBody,
    AiBackendWriteBody, SetAiBackendDesiredStateBody,
};

use super::types::{AiBackendsQuery, AiModelViewsQuery};

pub(crate) async fn list_ai_backends_admin(
    state: GatewayState,
    Query(q): Query<AiBackendsQuery>,
) -> Json<AdminAiBackendListResponse> {
    let mut client = state.ai_backend_control_plane_client.clone();
    match client
        .list_ai_backends(crate::proto::sms::ListAiBackendsRequest {
            limit: q.limit.unwrap_or(0),
            offset: q.offset.unwrap_or(0),
            q: q.q.unwrap_or_default(),
            hosting: q.hosting.unwrap_or_default(),
            desired_state: q.desired_state.unwrap_or_default(),
            provider_name: q.provider_name.unwrap_or_default(),
            model: q.model.unwrap_or_default(),
        })
        .await
    {
        Ok(resp) => Json(resp.into_inner().into()),
        Err(e) => Json(AdminAiBackendListResponse {
            success: false,
            backends: Vec::new(),
            total_count: 0,
            message: Some(e.to_string()),
        }),
    }
}

pub(crate) async fn get_ai_backend_admin(
    state: GatewayState,
    p: Path<String>,
) -> Json<AdminAiBackendDetailResponse> {
    let backend_id = p.0;
    if backend_id.trim().is_empty() {
        return Json(AdminAiBackendDetailResponse {
            success: false,
            found: false,
            backend: None,
            message: Some("backend_id is required".to_string()),
        });
    }

    let mut client = state.ai_backend_control_plane_client.clone();
    match client
        .get_ai_backend(crate::proto::sms::GetAiBackendRequest { backend_id })
        .await
    {
        Ok(resp) => {
            let inner = resp.into_inner();
            Json(AdminAiBackendDetailResponse {
                success: true,
                found: inner.found,
                backend: inner.backend.map(backend_record_to_response),
                message: None,
            })
        }
        Err(e) => Json(AdminAiBackendDetailResponse {
            success: false,
            found: false,
            backend: None,
            message: Some(e.to_string()),
        }),
    }
}

pub(crate) async fn create_ai_backend_admin(
    state: GatewayState,
    body: Json<AiBackendWriteBody>,
) -> Json<AdminAiBackendMutationResponse> {
    let backend = match ai_backend_proto_from_body(body.0, String::new()) {
        Ok(value) => value,
        Err(message) => {
            return Json(AdminAiBackendMutationResponse {
                success: false,
                backend: None,
                deleted: None,
                message: Some(message),
            })
        }
    };

    let mut client = state.ai_backend_control_plane_client.clone();
    match client
        .create_ai_backend(crate::proto::sms::CreateAiBackendRequest {
            backend: Some(backend),
        })
        .await
    {
        Ok(resp) => {
            let inner = resp.into_inner();
            Json(AdminAiBackendMutationResponse {
                success: true,
                backend: inner.backend.map(backend_record_to_response),
                deleted: None,
                message: None,
            })
        }
        Err(e) => Json(AdminAiBackendMutationResponse {
            success: false,
            backend: None,
            deleted: None,
            message: Some(e.to_string()),
        }),
    }
}

pub(crate) async fn preflight_ai_backend_admin(
    state: GatewayState,
    body: Json<AiBackendPreflightBody>,
) -> Json<AdminAiBackendPreflightResponse> {
    Json(preflight::execute(state.node_client, body.0).await)
}
pub(crate) async fn update_ai_backend_admin(
    state: GatewayState,
    p: Path<String>,
    body: Json<AiBackendWriteBody>,
) -> Json<AdminAiBackendMutationResponse> {
    let backend_id = p.0;
    if backend_id.trim().is_empty() {
        return Json(AdminAiBackendMutationResponse {
            success: false,
            backend: None,
            deleted: None,
            message: Some("backend_id is required".to_string()),
        });
    }

    let backend = match ai_backend_proto_from_body(body.0, backend_id) {
        Ok(value) => value,
        Err(message) => {
            return Json(AdminAiBackendMutationResponse {
                success: false,
                backend: None,
                deleted: None,
                message: Some(message),
            })
        }
    };

    let mut client = state.ai_backend_control_plane_client.clone();
    match client
        .update_ai_backend(crate::proto::sms::UpdateAiBackendRequest {
            backend: Some(backend),
        })
        .await
    {
        Ok(resp) => {
            let inner = resp.into_inner();
            Json(AdminAiBackendMutationResponse {
                success: true,
                backend: inner.backend.map(backend_record_to_response),
                deleted: None,
                message: None,
            })
        }
        Err(e) => Json(AdminAiBackendMutationResponse {
            success: false,
            backend: None,
            deleted: None,
            message: Some(e.to_string()),
        }),
    }
}

pub(crate) async fn delete_ai_backend_admin(
    state: GatewayState,
    p: Path<String>,
) -> Json<AdminAiBackendMutationResponse> {
    let backend_id = p.0;
    if backend_id.trim().is_empty() {
        return Json(AdminAiBackendMutationResponse {
            success: false,
            backend: None,
            deleted: None,
            message: Some("backend_id is required".to_string()),
        });
    }

    let mut client = state.ai_backend_control_plane_client.clone();
    match client
        .delete_ai_backend(crate::proto::sms::DeleteAiBackendRequest { backend_id })
        .await
    {
        Ok(resp) => Json(AdminAiBackendMutationResponse {
            success: true,
            backend: None,
            deleted: Some(resp.into_inner().deleted),
            message: None,
        }),
        Err(e) => Json(AdminAiBackendMutationResponse {
            success: false,
            backend: None,
            deleted: None,
            message: Some(e.to_string()),
        }),
    }
}

pub(crate) async fn set_ai_backend_desired_state_admin(
    state: GatewayState,
    p: Path<String>,
    body: Json<SetAiBackendDesiredStateBody>,
) -> Json<AdminAiBackendMutationResponse> {
    let backend_id = p.0;
    if backend_id.trim().is_empty() {
        return Json(AdminAiBackendMutationResponse {
            success: false,
            backend: None,
            deleted: None,
            message: Some("backend_id is required".to_string()),
        });
    }

    let desired_state = match parse_ai_backend_desired_state(&body.0.desired_state) {
        Ok(value) => value,
        Err(message) => {
            return Json(AdminAiBackendMutationResponse {
                success: false,
                backend: None,
                deleted: None,
                message: Some(message),
            })
        }
    };

    let mut client = state.ai_backend_control_plane_client.clone();
    match client
        .set_ai_backend_desired_state(crate::proto::sms::SetAiBackendDesiredStateRequest {
            backend_id,
            desired_state: desired_state as i32,
        })
        .await
    {
        Ok(resp) => {
            let inner = resp.into_inner();
            Json(AdminAiBackendMutationResponse {
                success: true,
                backend: inner.backend.map(backend_record_to_response),
                deleted: None,
                message: None,
            })
        }
        Err(e) => Json(AdminAiBackendMutationResponse {
            success: false,
            backend: None,
            deleted: None,
            message: Some(e.to_string()),
        }),
    }
}

pub(crate) async fn list_ai_backend_placements_admin(
    state: GatewayState,
    Query(q): Query<AiBackendPlacementsQuery>,
) -> Json<AdminAiBackendPlacementListResponse> {
    let mut client = state.ai_backend_control_plane_client.clone();
    match client
        .list_ai_backend_placements(crate::proto::sms::ListAiBackendPlacementsRequest {
            backend_id: q.backend_id.unwrap_or_default(),
            node_uuid: q.node_uuid.unwrap_or_default(),
        })
        .await
    {
        Ok(resp) => {
            let inner = resp.into_inner();
            let placements = inner
                .placements
                .into_iter()
                .map(backend_placement_to_response)
                .collect::<Vec<_>>();
            Json(AdminAiBackendPlacementListResponse {
                success: true,
                placements,
                total_count: inner.total_count,
                message: None,
            })
        }
        Err(e) => Json(AdminAiBackendPlacementListResponse {
            success: false,
            placements: Vec::new(),
            total_count: 0,
            message: Some(e.to_string()),
        }),
    }
}

pub(crate) async fn upsert_ai_backend_placement_admin(
    state: GatewayState,
    body: Json<AiBackendPlacementWriteBody>,
) -> Json<AdminAiBackendPlacementMutationResponse> {
    let placement = match ai_backend_placement_proto_from_body(body.0) {
        Ok(value) => value,
        Err(message) => {
            return Json(AdminAiBackendPlacementMutationResponse {
                success: false,
                placement: None,
                deleted: None,
                message: Some(message),
            })
        }
    };

    let mut client = state.ai_backend_control_plane_client.clone();
    match client
        .upsert_ai_backend_placement(crate::proto::sms::UpsertAiBackendPlacementRequest {
            placement: Some(placement),
        })
        .await
    {
        Ok(resp) => {
            let inner = resp.into_inner();
            Json(AdminAiBackendPlacementMutationResponse {
                success: true,
                placement: inner.placement.map(backend_placement_to_response),
                deleted: None,
                message: None,
            })
        }
        Err(e) => Json(AdminAiBackendPlacementMutationResponse {
            success: false,
            placement: None,
            deleted: None,
            message: Some(e.to_string()),
        }),
    }
}

pub(crate) async fn delete_ai_backend_placement_admin(
    state: GatewayState,
    p: Path<String>,
) -> Json<AdminAiBackendPlacementMutationResponse> {
    let placement_id = p.0;
    if placement_id.trim().is_empty() {
        return Json(AdminAiBackendPlacementMutationResponse {
            success: false,
            placement: None,
            deleted: None,
            message: Some("placement_id is required".to_string()),
        });
    }

    let mut client = state.ai_backend_control_plane_client.clone();
    match client
        .delete_ai_backend_placement(crate::proto::sms::DeleteAiBackendPlacementRequest {
            placement_id,
        })
        .await
    {
        Ok(resp) => Json(AdminAiBackendPlacementMutationResponse {
            success: true,
            placement: None,
            deleted: Some(resp.into_inner().deleted),
            message: None,
        }),
        Err(e) => Json(AdminAiBackendPlacementMutationResponse {
            success: false,
            placement: None,
            deleted: None,
            message: Some(e.to_string()),
        }),
    }
}

pub(crate) async fn list_ai_backend_assignments_admin(
    state: GatewayState,
    p: Path<String>,
) -> Json<AdminAiBackendAssignmentListResponse> {
    let node_uuid = p.0;
    if node_uuid.trim().is_empty() {
        return Json(AdminAiBackendAssignmentListResponse {
            success: false,
            assignments: Vec::new(),
            total_count: 0,
            message: Some("node_uuid is required".to_string()),
        });
    }

    let mut client = state.ai_backend_control_plane_client.clone();
    match client
        .list_ai_backend_assignments(crate::proto::sms::ListAiBackendAssignmentsRequest {
            node_uuid,
        })
        .await
    {
        Ok(resp) => {
            let inner = resp.into_inner();
            let assignments = inner
                .assignments
                .into_iter()
                .map(backend_assignment_to_response)
                .collect::<Vec<_>>();
            Json(AdminAiBackendAssignmentListResponse {
                success: true,
                assignments,
                total_count: inner.total_count,
                message: None,
            })
        }
        Err(e) => Json(AdminAiBackendAssignmentListResponse {
            success: false,
            assignments: Vec::new(),
            total_count: 0,
            message: Some(e.to_string()),
        }),
    }
}

pub(crate) async fn list_ai_backend_node_statuses_admin(
    state: GatewayState,
    p: Path<String>,
) -> Json<AdminAiBackendNodeStatusListResponse> {
    let backend_id = p.0;
    if backend_id.trim().is_empty() {
        return Json(AdminAiBackendNodeStatusListResponse {
            success: false,
            statuses: Vec::new(),
            total_count: 0,
            message: Some("backend_id is required".to_string()),
        });
    }

    let mut client = state.ai_backend_control_plane_client.clone();
    match client
        .list_ai_backend_node_statuses(crate::proto::sms::ListAiBackendNodeStatusesRequest {
            backend_id,
        })
        .await
    {
        Ok(resp) => {
            let inner = resp.into_inner();
            let statuses = inner
                .statuses
                .into_iter()
                .map(backend_node_status_to_response)
                .collect::<Vec<_>>();
            Json(AdminAiBackendNodeStatusListResponse {
                success: true,
                statuses,
                total_count: inner.total_count,
                message: None,
            })
        }
        Err(e) => Json(AdminAiBackendNodeStatusListResponse {
            success: false,
            statuses: Vec::new(),
            total_count: 0,
            message: Some(e.to_string()),
        }),
    }
}

pub(crate) async fn list_ai_model_views_admin(
    state: GatewayState,
    Query(q): Query<AiModelViewsQuery>,
) -> Json<AdminAiModelViewListResponse> {
    let mut client = state.ai_backend_control_plane_client.clone();
    match client
        .list_ai_model_views(crate::proto::sms::ListAiModelViewsRequest {
            limit: q.limit.unwrap_or(0),
            offset: q.offset.unwrap_or(0),
            q: q.q.unwrap_or_default(),
            hosting: q.hosting.unwrap_or_default(),
            status: q.status.unwrap_or_default(),
            provider_name: q.provider_name.unwrap_or_default(),
            model: q.model.unwrap_or_default(),
        })
        .await
    {
        Ok(resp) => Json(resp.into_inner().into()),
        Err(e) => Json(AdminAiModelViewListResponse {
            success: false,
            views: Vec::new(),
            total_count: 0,
            message: Some(e.to_string()),
        }),
    }
}
