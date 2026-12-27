//! HTTP routes for SPEAR Metadata Server
//! SPEAR元数据服务器的HTTP路由
//!
//! This module defines all HTTP routes and their mappings to handlers
//! 此模块定义所有HTTP路由及其到处理器的映射

use axum::{
    routing::{delete, get, post, put},
    Router,
};

use super::gateway::GatewayState;
use super::handlers::{
    console_index, console_static, delete_node, delete_object, delete_task, download_object,
    endpoint_ws_proxy, get_execution, get_instance, get_node, get_node_resource,
    get_node_with_resource, get_object_meta, get_task, get_task_gateway_session_detail,
    health_check, heartbeat, list_instance_executions, list_node_resources, list_nodes,
    list_objects, list_task_gateway_sessions, list_task_gateway_triggers, list_task_instances,
    list_tasks, openapi_spec, place_invocation, register_node, register_task,
    report_invocation_outcome, submit_task_schedule_trigger, submit_task_system_trigger,
    submit_task_webhook_trigger, swagger_ui, swagger_ui_assets, update_node, update_node_resource,
    upload_object,
};

/// Create HTTP routes / 创建HTTP路由
pub(crate) fn create_routes(state: GatewayState) -> Router {
    let mut r = Router::new();
    if state.config.enable_console {
        r = r
            // SPEAR Console (user-facing) / 用户前端
            .route("/console", get(console_index))
            .route("/console/", get(console_index))
            .route("/console/static/{*path}", get(console_static));
    }
    r
        // Node management endpoints / 节点管理端点
        .route("/api/v1/nodes", post(register_node))
        .route("/api/v1/nodes", get(list_nodes))
        .route("/api/v1/nodes/{uuid}", get(get_node))
        .route("/api/v1/nodes/{uuid}", put(update_node))
        .route("/api/v1/nodes/{uuid}", delete(delete_node))
        .route("/api/v1/nodes/{uuid}/heartbeat", post(heartbeat))
        // Node resource management endpoints / 节点资源管理端点
        .route("/api/v1/nodes/{uuid}/resource", put(update_node_resource))
        .route("/api/v1/nodes/{uuid}/resource", get(get_node_resource))
        .route("/api/v1/resources", get(list_node_resources))
        .route(
            "/api/v1/nodes/{uuid}/with-resource",
            get(get_node_with_resource),
        )
        // Task management endpoints / 任务管理端点
        .route("/api/v1/tasks", post(register_task))
        .route("/api/v1/tasks", get(list_tasks))
        .route("/api/v1/tasks/{task_id}", get(get_task))
        .route("/api/v1/tasks/{task_id}", delete(delete_task))
        .route(
            "/api/v1/tasks/{task_id}/instances",
            get(list_task_instances),
        )
        .route(
            "/api/v1/tasks/{task_id}/gateway-sessions",
            get(list_task_gateway_sessions),
        )
        .route(
            "/api/v1/tasks/{task_id}/gateway-sessions/{session_id}",
            get(get_task_gateway_session_detail),
        )
        .route(
            "/api/v1/tasks/{task_id}/gateway-triggers",
            get(list_task_gateway_triggers),
        )
        .route(
            "/api/v1/tasks/{task_id}/gateway-triggers/system",
            post(submit_task_system_trigger),
        )
        .route(
            "/api/v1/tasks/{task_id}/gateway-triggers/schedule",
            post(submit_task_schedule_trigger),
        )
        .route(
            "/api/v1/tasks/{task_id}/gateway-triggers/webhook",
            post(submit_task_webhook_trigger),
        )
        .route("/api/v1/instances/{instance_id}", get(get_instance))
        .route(
            "/api/v1/instances/{instance_id}/executions",
            get(list_instance_executions),
        )
        .route("/api/v1/executions/{execution_id}", get(get_execution))
        // Endpoint gateway / Endpoint 网关
        .route("/e/{endpoint}/ws", get(endpoint_ws_proxy))
        .route(
            "/api/v1/placement/invocations/place",
            post(place_invocation),
        )
        .route(
            "/api/v1/placement/invocations/report-outcome",
            post(report_invocation_outcome),
        )
        // API documentation endpoints / API文档端点
        .route("/api/openapi.json", get(openapi_spec))
        .route("/swagger-ui/", get(swagger_ui))
        .route("/swagger-ui/{*file}", get(swagger_ui_assets))
        // Health check endpoint / 健康检查端点
        .route("/health", get(health_check))
        .route("/api/v1/objects", get(list_objects))
        .route("/api/v1/objects", post(upload_object))
        .route("/api/v1/objects/{key}", get(get_object_meta))
        .route("/api/v1/objects/{key}", delete(delete_object))
        .route("/api/v1/objects/{key}/content", get(download_object))
        .with_state(state)
}
