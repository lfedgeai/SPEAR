use crate::sms::blob_store::{
    BlobClassification, BlobExecutableType, BlobKind, BlobMetadata, BlobSource, BlobStoreError,
    BlobUsage, ListBlobsRequest, PutBlobRequest,
};
use crate::sms::gateway::GatewayState;
use crate::sms::object_consumers::{ObjectConsumerKind, ObjectConsumerRecord};
use axum::body::Body;
use axum::extract::Query;
use axum::http::header::CONTENT_TYPE;
use axum::http::HeaderName;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::{
    extract::{Path, State},
    Json,
};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

/// Object query parameters for the admin object catalog.
/// 管理台对象目录的查询参数。
#[derive(Deserialize)]
pub struct ListObjectsQuery {
    pub prefix: Option<String>,
    pub limit: Option<usize>,
    pub page_token: Option<String>,
    pub source: Option<BlobSource>,
    pub kind: Option<BlobKind>,
    pub usage: Option<BlobUsage>,
    pub executable_type: Option<BlobExecutableType>,
}

/// Upload an object through the admin object API.
/// 通过管理台对象接口上传对象。
pub async fn upload_object(
    State(state): State<GatewayState>,
    req: axum::http::Request<Body>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    upload_blob(state, req, "object").await
}

/// Shared upload path for object APIs.
/// 对象接口复用的上传路径。
async fn upload_blob(
    state: GatewayState,
    req: axum::http::Request<Body>,
    uri_scheme: &str,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let headers = file_headers_from_request(&req);
    let body = req.into_body();
    let bytes = axum::body::to_bytes(body, state.max_upload_bytes)
        .await
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let store = state.blob_store.clone();
    let classification = classify_uploaded_object(&headers.file_name, &headers.content_type);
    let created = store
        .put_blob(PutBlobRequest {
            name: Some(headers.file_name.clone()),
            content_type: Some(headers.content_type),
            bytes: bytes.to_vec(),
            classification,
        })
        .await
        .map_err(blob_store_error_to_status)?;
    Ok(Json(json!({
        "success": true,
        "id": created.key,
        "key": created.key,
        "name": headers.file_name,
        "uri": format!("{}://{}", uri_scheme, created.key),
    })))
}

/// Download object content through the object API.
/// 通过对象 API 下载对象内容。
pub async fn download_object(
    State(state): State<GatewayState>,
    Path(key): Path<String>,
) -> Result<impl IntoResponse, StatusCode> {
    let key = parse_blob_id(&key)?;
    let store = state.blob_store.clone();
    let content = store
        .get_blob(&key)
        .await
        .map_err(blob_store_error_to_status)?;
    let response = axum::response::Response::builder()
        .header(
            CONTENT_TYPE,
            content
                .content_type
                .as_deref()
                .unwrap_or("application/octet-stream"),
        )
        .body(Body::from(content.bytes))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(response)
}

/// Delete an object through the object API.
/// 通过对象 API 删除对象。
pub async fn delete_object(
    State(state): State<GatewayState>,
    Path(key): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let key = parse_blob_id(&key)?;
    // The store rechecks protection while holding the shared lifecycle lock.
    // 存储层持有共享生命周期锁时会再次校验引用保护。
    ensure_blob_exists(&state, &key).await?;
    let consumer_summary = load_object_consumer_summary(&state, &key).await?;
    if consumer_summary.blocking_delete {
        return Ok(Json(object_delete_conflict_response(
            &key,
            &consumer_summary,
        )));
    }
    let store = state.blob_store.clone();
    match store.delete_blob(&key).await {
        Ok(()) => Ok(Json(json!({ "success": true }))),
        Err(BlobStoreError::Conflict(message)) => {
            Ok(Json(json!({ "success": false, "message": message })))
        }
        Err(error) => Err(blob_store_error_to_status(error)),
    }
}

/// Return object metadata from the admin object API.
/// 通过管理台对象 API 返回对象元数据。
pub async fn get_object_meta(
    State(state): State<GatewayState>,
    Path(key): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let key = parse_blob_id(&key)?;
    let store = state.blob_store.clone();
    match store.get_blob_metadata(&key).await {
        Ok(meta) => Ok(Json(blob_metadata_response(meta))),
        Err(BlobStoreError::NotFound) => Ok(Json(json!({ "found": false, "key": key }))),
        Err(error) => Err(blob_store_error_to_status(error)),
    }
}

/// Return admin object metadata with delete-impact summary.
/// 返回带删除影响摘要的管理台对象元数据。
pub async fn get_object_admin_meta(
    State(state): State<GatewayState>,
    Path(key): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let key = parse_blob_id(&key)?;
    let store = state.blob_store.clone();
    match store.get_blob_metadata(&key).await {
        Ok(meta) => {
            let consumer_summary = load_object_consumer_summary(&state, &key).await?;
            Ok(Json(blob_admin_metadata_response(meta, &consumer_summary)))
        }
        Err(BlobStoreError::NotFound) => Ok(Json(json!({ "found": false, "key": key }))),
        Err(error) => Err(blob_store_error_to_status(error)),
    }
}

/// List the task consumers currently referencing one object.
/// 列出当前引用某个对象的 task 使用者。
pub async fn get_object_consumers(
    State(state): State<GatewayState>,
    Path(key): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let key = parse_blob_id(&key)?;
    ensure_blob_exists(&state, &key).await?;
    let consumer_summary = load_object_consumer_summary(&state, &key).await?;
    Ok(Json(json!({
        "key": key,
        "active_consumer_count": consumer_summary.active_consumer_count,
        "blocking_delete": consumer_summary.blocking_delete,
        "consumers": consumer_summary.consumers,
    })))
}

/// Increase an object's reference count.
/// 增加对象的引用计数。
pub async fn retain_object(
    State(state): State<GatewayState>,
    Path(key): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let key = parse_blob_id(&key)?;
    let store = state.blob_store.clone();
    match store.retain_blob(&key).await {
        Ok(updated) => Ok(Json(lifecycle_response(updated))),
        Err(BlobStoreError::Conflict(message)) => {
            Ok(Json(json!({ "success": false, "message": message })))
        }
        Err(error) => Err(blob_store_error_to_status(error)),
    }
}

/// Decrease an object's reference count.
/// 减少对象的引用计数。
pub async fn release_object(
    State(state): State<GatewayState>,
    Path(key): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let key = parse_blob_id(&key)?;
    let store = state.blob_store.clone();
    match store.release_blob(&key).await {
        Ok(updated) => Ok(Json(lifecycle_response(updated))),
        Err(BlobStoreError::Conflict(message)) => {
            Ok(Json(json!({ "success": false, "message": message })))
        }
        Err(error) => Err(blob_store_error_to_status(error)),
    }
}

/// Pin an object to prevent deletion.
/// 固定对象以防止删除。
pub async fn pin_object(
    State(state): State<GatewayState>,
    Path(key): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let key = parse_blob_id(&key)?;
    let store = state.blob_store.clone();
    match store.pin_blob(&key).await {
        Ok(updated) => Ok(Json(lifecycle_response(updated))),
        Err(BlobStoreError::Conflict(message)) => {
            Ok(Json(json!({ "success": false, "message": message })))
        }
        Err(error) => Err(blob_store_error_to_status(error)),
    }
}

/// Unpin an object so it may be deleted when no longer referenced.
/// 取消固定对象，使其在无引用时可被删除。
pub async fn unpin_object(
    State(state): State<GatewayState>,
    Path(key): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let key = parse_blob_id(&key)?;
    let store = state.blob_store.clone();
    match store.unpin_blob(&key).await {
        Ok(updated) => Ok(Json(lifecycle_response(updated))),
        Err(BlobStoreError::Conflict(message)) => {
            Ok(Json(json!({ "success": false, "message": message })))
        }
        Err(error) => Err(blob_store_error_to_status(error)),
    }
}

/// List objects through the admin object API.
/// 通过管理台对象 API 列出对象。
pub async fn list_objects(
    State(state): State<GatewayState>,
    Query(params): Query<ListObjectsQuery>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let offset = params
        .page_token
        .as_deref()
        .and_then(|value| value.parse::<usize>().ok());
    let store = state.blob_store.clone();
    let page = store
        .list_blobs(ListBlobsRequest {
            query: params.prefix.clone(),
            source: params.source,
            kind: params.kind,
            usage: params.usage,
            executable_type: params.executable_type,
            limit: params.limit,
            offset,
        })
        .await
        .map_err(blob_store_error_to_status)?;
    let consumed = page.items.len();
    let offset = offset.unwrap_or(0);
    let items = page
        .items
        .into_iter()
        .map(|item| {
            json!({
                "key": item.key,
                "name": item.name,
                "size": item.size,
                "updated_at": item.updated_at,
                "state": "ready",
                "ref_count": item.ref_count,
                "pinned": item.pinned,
                "classification": blob_classification_response(&item.classification),
            })
        })
        .collect::<Vec<_>>();
    let next_page_token = if offset + consumed < page.total_count {
        Some((offset + consumed).to_string())
    } else {
        None
    };
    Ok(Json(json!({
        "items": items,
        "total_count": page.total_count,
        "next_page_token": next_page_token,
    })))
}

/// Return object storage status for the admin UI.
/// 为管理台返回对象存储状态。
pub async fn get_object_storage_status(
    State(state): State<GatewayState>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let store = state.blob_store.clone();
    let status = store.status().await.map_err(blob_store_error_to_status)?;
    Ok(Json(json!({
        "backend": status.backend,
        "healthy": status.healthy,
        "message": status.message,
    })))
}

/// Convert canonical blob metadata into the public object detail payload.
/// 将标准 Blob 元数据转换为公开对象详情载荷。
fn blob_metadata_response(meta: BlobMetadata) -> serde_json::Value {
    json!({
        "found": true,
        "key": meta.key,
        "name": meta.name,
        "content_type": meta.content_type,
        "size": meta.size,
        "state": "ready",
        "created_at": meta.created_at,
        "updated_at": meta.updated_at.or(meta.created_at),
        "ref_count": meta.ref_count,
        "pinned": meta.pinned,
        "classification": blob_classification_response(&meta.classification),
    })
}

/// Convert canonical blob metadata plus admin-only usage summary into detail payload.
/// 将标准 Blob 元数据与仅管理端可见的使用摘要合并为详情载荷。
fn blob_admin_metadata_response(
    meta: BlobMetadata,
    consumer_summary: &ObjectConsumerSummary,
) -> serde_json::Value {
    let mut value = blob_metadata_response(meta);
    let Some(map) = value.as_object_mut() else {
        return value;
    };
    map.insert(
        "active_consumer_count".into(),
        serde_json::Value::from(consumer_summary.active_consumer_count),
    );
    map.insert(
        "blocking_delete".into(),
        serde_json::Value::from(consumer_summary.blocking_delete),
    );
    map.insert(
        "consumer_kinds".into(),
        serde_json::Value::Array(
            consumer_summary
                .consumer_kinds()
                .into_iter()
                .map(serde_json::Value::String)
                .collect(),
        ),
    );
    value
}

/// Convert lifecycle updates into the shared object action payload.
/// 将生命周期更新转换为统一的对象操作响应。
fn lifecycle_response(meta: BlobMetadata) -> serde_json::Value {
    json!({
        "success": true,
        "key": meta.key,
        "ref_count": meta.ref_count,
        "pinned": meta.pinned,
        "state": "ready",
        "classification": blob_classification_response(&meta.classification),
    })
}

/// Return the classification payload shared by list/detail/lifecycle responses.
/// 返回列表、详情与生命周期响应共享的分类载荷。
fn blob_classification_response(classification: &BlobClassification) -> serde_json::Value {
    json!({
        "source": classification.source,
        "kind": classification.kind,
        "task_executable_types": classification.task_executable_types,
    })
}

/// Classify one uploaded object so user assets and system artifacts stop sharing one product bucket.
/// 对上传对象做分类，避免用户资产与系统产物继续共享同一产品语义桶。
fn classify_uploaded_object(file_name: &str, content_type: &str) -> BlobClassification {
    let is_wasm = content_type.eq_ignore_ascii_case("application/wasm")
        || file_name.to_ascii_lowercase().ends_with(".wasm");
    let task_executable_types = if is_wasm {
        vec![BlobExecutableType::Wasm]
    } else {
        vec![
            BlobExecutableType::Binary,
            BlobExecutableType::Script,
            BlobExecutableType::Container,
            BlobExecutableType::Process,
        ]
    };
    BlobClassification {
        source: BlobSource::UserUploaded,
        kind: if is_wasm {
            BlobKind::ExecutableWasm
        } else {
            BlobKind::GenericFile
        },
        task_executable_types,
    }
}

/// Translate storage errors into HTTP status codes.
/// 将存储错误翻译为 HTTP 状态码。
fn blob_store_error_to_status(error: BlobStoreError) -> StatusCode {
    match error {
        BlobStoreError::NotFound => StatusCode::NOT_FOUND,
        BlobStoreError::Conflict(_) => StatusCode::CONFLICT,
        BlobStoreError::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

struct UploadHeaders {
    file_name: String,
    content_type: String,
}

fn file_headers_from_request(req: &axum::http::Request<Body>) -> UploadHeaders {
    let headers = req.headers();
    let file_name = headers
        .get(HeaderName::from_static("x-file-name"))
        .and_then(|value| value.to_str().ok())
        .unwrap_or("blob")
        .to_string();
    let content_type = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();
    UploadHeaders {
        file_name,
        content_type,
    }
}

/// Parse the compatibility blob identifier from a file id or object key.
/// 从文件 ID 或对象 key 中解析兼容层的 blob 标识。
fn parse_blob_id(id_or_key: &str) -> Result<String, StatusCode> {
    let id = std::path::Path::new(id_or_key)
        .file_name()
        .and_then(|segment| segment.to_str())
        .ok_or(StatusCode::NOT_FOUND)?;
    Uuid::parse_str(id)
        .map(|uuid| uuid.to_string())
        .map_err(|_| StatusCode::NOT_FOUND)
}

/// Delete-impact summary derived from current task snapshots.
/// 从权威对象消费者仓储推导出的删除影响摘要。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ObjectConsumerSummary {
    consumers: Vec<ObjectConsumerRecord>,
    active_consumer_count: usize,
    blocking_delete: bool,
}

impl ObjectConsumerSummary {
    /// Return the unique consumer kinds represented in this summary.
    /// 返回当前摘要中的去重 consumer kind 列表。
    fn consumer_kinds(&self) -> Vec<String> {
        let mut kinds = Vec::new();
        for consumer in &self.consumers {
            let kind = match consumer.kind {
                ObjectConsumerKind::TaskExecutable => "task_executable".to_string(),
                ObjectConsumerKind::ProjectFile => "project_file".to_string(),
            };
            if !kinds.iter().any(|existing| existing == &kind) {
                kinds.push(kind);
            }
        }
        kinds
    }
}

/// Load one object usage summary from the authoritative object-consumer repository.
/// 从权威对象消费者仓储加载对象使用摘要。
async fn load_object_consumer_summary(
    state: &GatewayState,
    object_key: &str,
) -> Result<ObjectConsumerSummary, StatusCode> {
    let consumers = state
        .object_consumer_repository
        .list_active_consumers(object_key)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(ObjectConsumerSummary {
        active_consumer_count: consumers.len(),
        blocking_delete: !consumers.is_empty(),
        consumers,
    })
}

/// Ensure the target blob exists before admin-only impact inspection proceeds.
/// 在执行仅管理端可见的影响检查前，先确认目标 blob 存在。
async fn ensure_blob_exists(state: &GatewayState, key: &str) -> Result<(), StatusCode> {
    state
        .blob_store
        .get_blob_metadata(key)
        .await
        .map(|_| ())
        .map_err(blob_store_error_to_status)
}

/// Build the structured conflict response returned when one object is still in use.
/// 构造对象仍被使用时返回的结构化冲突响应。
fn object_delete_conflict_response(
    key: &str,
    consumer_summary: &ObjectConsumerSummary,
) -> serde_json::Value {
    json!({
        "success": false,
        "error": "OBJECT_IN_USE",
        "key": key,
        "message": "Object is still referenced by active task consumers",
        "active_consumer_count": consumer_summary.active_consumer_count,
        "consumers": consumer_summary.consumers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sms::object_consumers::{ObjectConsumerRecord, ObjectConsumerStatus};

    #[test]
    fn parse_blob_id_accepts_canonical_uuid_keys() {
        let key = Uuid::new_v4().to_string();
        assert_eq!(parse_blob_id(&key).unwrap(), key);
    }

    #[test]
    fn parse_blob_id_rejects_invalid_keys() {
        assert_eq!(parse_blob_id("not-a-uuid"), Err(StatusCode::NOT_FOUND));
    }

    #[test]
    fn classify_uploaded_object_marks_wasm_as_task_executable() {
        let wasm = classify_uploaded_object("demo.wasm", "application/wasm");
        let text = classify_uploaded_object("notes.txt", "text/plain");

        assert_eq!(wasm.source, BlobSource::UserUploaded);
        assert_eq!(wasm.kind, BlobKind::ExecutableWasm);
        assert_eq!(wasm.task_executable_types, vec![BlobExecutableType::Wasm]);

        assert_eq!(text.kind, BlobKind::GenericFile);
        assert_eq!(
            text.task_executable_types,
            vec![
                BlobExecutableType::Binary,
                BlobExecutableType::Script,
                BlobExecutableType::Container,
                BlobExecutableType::Process,
            ]
        );
    }

    #[test]
    fn consumer_summary_reports_consumer_kinds_and_blocking_flag() {
        let summary = ObjectConsumerSummary {
            consumers: vec![
                ObjectConsumerRecord {
                    object_key: Uuid::new_v4().to_string(),
                    kind: ObjectConsumerKind::TaskExecutable,
                    consumer_id: "task-1".to_string(),
                    consumer_display_name: "demo-task".to_string(),
                    consumer_status: ObjectConsumerStatus::Active,
                    task_id: Some("task-1".to_string()),
                    task_name: Some("demo-task".to_string()),
                    task_status: Some("active".to_string()),
                    endpoint: Some("demo-endpoint".to_string()),
                    execution_id: None,
                    project_id: None,
                    created_at_ms: 1,
                    updated_at_ms: 1,
                },
                ObjectConsumerRecord {
                    object_key: Uuid::new_v4().to_string(),
                    kind: ObjectConsumerKind::TaskExecutable,
                    consumer_id: "task-2".to_string(),
                    consumer_display_name: "demo-task-2".to_string(),
                    consumer_status: ObjectConsumerStatus::Active,
                    task_id: Some("task-2".to_string()),
                    task_name: Some("demo-task-2".to_string()),
                    task_status: Some("active".to_string()),
                    endpoint: Some("demo-endpoint".to_string()),
                    execution_id: None,
                    project_id: None,
                    created_at_ms: 1,
                    updated_at_ms: 1,
                },
            ],
            active_consumer_count: 2,
            blocking_delete: true,
        };

        assert!(summary.blocking_delete);
        assert_eq!(summary.active_consumer_count, 2);
        assert_eq!(
            summary.consumer_kinds(),
            vec!["task_executable".to_string()]
        );
    }

    #[test]
    fn object_delete_conflict_response_embeds_consumer_records() {
        let key = Uuid::new_v4().to_string();
        let summary = ObjectConsumerSummary {
            consumers: vec![ObjectConsumerRecord {
                object_key: key.clone(),
                kind: ObjectConsumerKind::TaskExecutable,
                consumer_id: "task-1".to_string(),
                consumer_display_name: "demo-task".to_string(),
                consumer_status: ObjectConsumerStatus::Active,
                task_id: Some("task-1".to_string()),
                task_name: Some("demo-task".to_string()),
                task_status: Some("active".to_string()),
                endpoint: Some("demo-endpoint".to_string()),
                execution_id: None,
                project_id: None,
                created_at_ms: 1,
                updated_at_ms: 1,
            }],
            active_consumer_count: 1,
            blocking_delete: true,
        };

        let value = object_delete_conflict_response(&key, &summary);
        assert_eq!(value["error"].as_str(), Some("OBJECT_IN_USE"));
        assert_eq!(value["active_consumer_count"].as_u64(), Some(1));
        assert_eq!(
            value["consumers"][0]["consumer_id"].as_str(),
            Some("task-1")
        );
    }
}
