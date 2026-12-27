//! Durable task operational-state repository and dependency validation helpers.
//! 持久化 task 运行态仓储与依赖校验辅助模块。

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use prost::Message;
use tokio::fs;
use tracing::warn;
use url::Url;

use crate::proto::sms::{
    task_executable_reference, Task, TaskDependencyFailureClass, TaskOperationalState,
    TaskReadiness,
};
use crate::sms::admin_credentials::AdminCredentialsState;
use crate::sms::blob_store::{BlobStoreError, SharedBlobStore};
use crate::sms::services::error::SmsError;
use crate::storage::kv::KvStore;

/// Task operational-state repository key helpers / task 运行态仓储键辅助
mod keys {
    /// Prefix for persisted operational states / 持久化运行态前缀
    pub const OPERATIONAL_STATE_PREFIX: &str = "task:operational_state:";

    /// Build one task operational-state key / 构建单条 task 运行态键
    pub fn operational_state(task_id: &str) -> String {
        format!("{OPERATIONAL_STATE_PREFIX}{task_id}")
    }
}

/// Durable task operational-state repository backed by a KV store.
/// 基于 KV 存储的持久化 task 运行态仓储。
#[derive(Debug, Clone)]
pub struct KvTaskOperationalStateRepository {
    kv: Arc<dyn KvStore>,
}

impl KvTaskOperationalStateRepository {
    /// Create a repository from a KV store / 基于 KV 存储创建仓储
    pub fn new(kv: Arc<dyn KvStore>) -> Self {
        Self { kv }
    }

    /// Persist one task operational state / 持久化一条 task 运行态
    pub async fn upsert_state(&self, state: &TaskOperationalState) -> Result<(), SmsError> {
        let bytes = state.encode_to_vec();
        self.kv
            .put(&keys::operational_state(&state.task_id), &bytes)
            .await?;
        Ok(())
    }

    /// Delete one task operational state / 删除一条 task 运行态
    pub async fn delete_state(&self, task_id: &str) -> Result<bool, SmsError> {
        self.kv
            .delete(&keys::operational_state(task_id))
            .await
            .map_err(SmsError::from)
    }

    /// Load one persisted task operational state / 载入单条已持久化的 task 运行态
    pub async fn get_state(&self, task_id: &str) -> Result<Option<TaskOperationalState>, SmsError> {
        let Some(bytes) = self.kv.get(&keys::operational_state(task_id)).await? else {
            return Ok(None);
        };
        Ok(Some(decode_task_operational_state(
            &keys::operational_state(task_id),
            &bytes,
        )?))
    }

    /// Load all persisted task operational states for repository tests.
    /// 为仓储测试载入所有已持久化的 task 运行态。
    #[cfg(test)]
    pub async fn list_states(&self) -> Result<Vec<TaskOperationalState>, SmsError> {
        let mut states = Vec::new();
        for pair in self.kv.scan_prefix(keys::OPERATIONAL_STATE_PREFIX).await? {
            states.push(decode_task_operational_state(&pair.key, &pair.value)?);
        }
        states.sort_by(|lhs, rhs| lhs.task_id.cmp(&rhs.task_id));
        Ok(states)
    }
}

/// Shared best-effort refresh for registration, routing, and periodic placement.
/// 注册、路由和周期分配共享的尽力刷新入口。
#[derive(Clone)]
pub(crate) struct TaskOperationalStateService {
    validator: TaskOperationalStateValidator,
    repository: Arc<KvTaskOperationalStateRepository>,
}

impl TaskOperationalStateService {
    pub(crate) fn new(
        validator: TaskOperationalStateValidator,
        repository: Arc<KvTaskOperationalStateRepository>,
    ) -> Self {
        Self {
            validator,
            repository,
        }
    }

    pub(crate) async fn refresh(&self, task: &Task) -> TaskOperationalState {
        let state = self.validator.validate(task).await;
        if let Err(error) = self.repository.upsert_state(&state).await {
            warn!(error = %error, task_id = %task.task_id,
                "failed to persist task operational state");
        }
        state
    }
}

/// Lightweight validator used by restore sweeps, routing, and placement.
/// restore 扫描、路由与调度复用的轻量依赖校验器。
#[derive(Clone)]
pub(crate) struct TaskOperationalStateValidator {
    blob_store: SharedBlobStore,
    admin_credentials: Arc<AdminCredentialsState>,
}

impl std::fmt::Debug for TaskOperationalStateValidator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskOperationalStateValidator")
            .finish_non_exhaustive()
    }
}

impl TaskOperationalStateValidator {
    /// Create a validator from shared SMS runtime dependencies.
    /// 基于共享 SMS 运行时依赖创建校验器。
    pub(crate) fn new(
        blob_store: SharedBlobStore,
        admin_credentials: Arc<AdminCredentialsState>,
    ) -> Self {
        Self {
            blob_store,
            admin_credentials,
        }
    }

    /// Validate one task and derive its operational state.
    /// 校验单个 task 并推导其运行态。
    pub(crate) async fn validate(&self, task: &Task) -> TaskOperationalState {
        if let Some(state) = self.validate_executable_dependency(task).await {
            return state;
        }
        if let Some(state) = self.validate_credential_dependencies(task).await {
            return state;
        }
        ready_task_operational_state(&task.task_id)
    }

    /// Validate executable references only when the task explicitly provides one.
    /// 仅当 task 显式提供可执行引用时校验可执行依赖。
    async fn validate_executable_dependency(&self, task: &Task) -> Option<TaskOperationalState> {
        let executable = task.executable.as_ref()?;
        let reference = executable.reference.as_ref()?;
        match reference.target.as_ref() {
            Some(task_executable_reference::Target::Object(object)) => {
                let object_key = object.key.trim();
                if object_key.is_empty() {
                    return Some(blocked_task_operational_state(
                        &task.task_id,
                        TaskDependencyFailureClass::TaskDependencyFailureConfigInvalid,
                        "task executable object reference is empty",
                        HashMap::from([("reference_kind".to_string(), "object".to_string())]),
                    ));
                }
                self.validate_object_key(&task.task_id, object_key).await
            }
            Some(task_executable_reference::Target::Uri(uri)) => {
                self.validate_uri_reference(&task.task_id, uri.uri.trim())
                    .await
            }
            None => Some(blocked_task_operational_state(
                &task.task_id,
                TaskDependencyFailureClass::TaskDependencyFailureConfigInvalid,
                "task executable reference is missing",
                HashMap::from([("reference_kind".to_string(), "missing".to_string())]),
            )),
        }
    }

    /// Validate explicit credential references carried by task config or metadata.
    /// 校验 task config 或 metadata 中携带的显式 credential 引用。
    async fn validate_credential_dependencies(&self, task: &Task) -> Option<TaskOperationalState> {
        let credential_names = referenced_credential_names(task);
        if credential_names.is_empty() {
            return None;
        }

        let (_, infos) = match self.admin_credentials.list_infos().await {
            Ok(result) => result,
            Err(error) => {
                warn!(
                    error = %error,
                    task_id = %task.task_id,
                    "task credential validation fallback to unknown readiness"
                );
                return Some(unknown_task_operational_state_with_message(
                    &task.task_id,
                    "credential validation is temporarily unavailable",
                    HashMap::from([(
                        "credential_refs".to_string(),
                        credential_names.into_iter().collect::<Vec<_>>().join(","),
                    )]),
                ));
            }
        };

        for credential_name in credential_names {
            match infos.iter().find(|info| info.name == credential_name) {
                Some(info) if info.disabled => {
                    return Some(blocked_task_operational_state(
                        &task.task_id,
                        TaskDependencyFailureClass::TaskDependencyFailureCredentialDisabled,
                        &format!("credential '{}' is disabled", credential_name),
                        HashMap::from([("credential_ref".to_string(), credential_name)]),
                    ));
                }
                Some(_) => {}
                None => {
                    return Some(blocked_task_operational_state(
                        &task.task_id,
                        TaskDependencyFailureClass::TaskDependencyFailureCredentialMissing,
                        &format!("credential '{}' does not exist", credential_name),
                        HashMap::from([("credential_ref".to_string(), credential_name)]),
                    ));
                }
            }
        }

        None
    }

    /// Validate one object-backed executable reference / 校验一个 object 引用的可执行依赖
    async fn validate_object_key(
        &self,
        task_id: &str,
        object_key: &str,
    ) -> Option<TaskOperationalState> {
        match self.blob_store.get_blob_metadata(object_key).await {
            Ok(_) => None,
            Err(BlobStoreError::NotFound) => Some(blocked_task_operational_state(
                task_id,
                TaskDependencyFailureClass::TaskDependencyFailureArtifactMissing,
                &format!("task executable object '{}' does not exist", object_key),
                HashMap::from([("object_key".to_string(), object_key.to_string())]),
            )),
            Err(error) => Some(blocked_task_operational_state(
                task_id,
                TaskDependencyFailureClass::TaskDependencyFailureArtifactUnfetchable,
                &format!(
                    "task executable object '{}' could not be inspected: {}",
                    object_key, error
                ),
                HashMap::from([("object_key".to_string(), object_key.to_string())]),
            )),
        }
    }

    /// Validate one URI-backed executable reference / 校验一个 URI 引用的可执行依赖
    async fn validate_uri_reference(
        &self,
        task_id: &str,
        uri: &str,
    ) -> Option<TaskOperationalState> {
        if uri.is_empty() {
            return Some(blocked_task_operational_state(
                task_id,
                TaskDependencyFailureClass::TaskDependencyFailureConfigInvalid,
                "task executable URI is empty",
                HashMap::from([("reference_kind".to_string(), "uri".to_string())]),
            ));
        }

        if let Some(object_key) = parse_object_key_from_uri(uri) {
            return self.validate_object_key(task_id, &object_key).await;
        }

        let parsed = match Url::parse(uri) {
            Ok(url) => url,
            Err(error) => {
                return Some(blocked_task_operational_state(
                    task_id,
                    TaskDependencyFailureClass::TaskDependencyFailureConfigInvalid,
                    &format!("task executable URI is invalid: {}", error),
                    HashMap::from([("uri".to_string(), uri.to_string())]),
                ));
            }
        };

        match parsed.scheme() {
            "file" => {
                let path = match parsed.to_file_path() {
                    Ok(path) => path,
                    Err(_) => {
                        return Some(blocked_task_operational_state(
                            task_id,
                            TaskDependencyFailureClass::TaskDependencyFailureConfigInvalid,
                            "task executable file URI cannot be converted to a local path",
                            HashMap::from([("uri".to_string(), uri.to_string())]),
                        ));
                    }
                };
                match fs::metadata(&path).await {
                    Ok(metadata) if metadata.is_file() => None,
                    Ok(_) => Some(blocked_task_operational_state(
                        task_id,
                        TaskDependencyFailureClass::TaskDependencyFailureExecutableMissing,
                        &format!(
                            "task executable path '{}' exists but is not a file",
                            path.display()
                        ),
                        HashMap::from([("local_path".to_string(), path.display().to_string())]),
                    )),
                    Err(error) => Some(blocked_task_operational_state(
                        task_id,
                        TaskDependencyFailureClass::TaskDependencyFailureExecutableMissing,
                        &format!(
                            "task executable path '{}' is missing or unreadable: {}",
                            path.display(),
                            error
                        ),
                        HashMap::from([("local_path".to_string(), path.display().to_string())]),
                    )),
                }
            }
            "http" | "https" => None,
            scheme => Some(blocked_task_operational_state(
                task_id,
                TaskDependencyFailureClass::TaskDependencyFailureRuntimeUnsupported,
                &format!("task executable URI scheme '{}' is not supported", scheme),
                HashMap::from([("uri".to_string(), uri.to_string())]),
            )),
        }
    }
}

/// Return whether one task operational state blocks routing/bootstrap.
/// 返回某个 task 运行态是否应阻止路由或启动。
pub(crate) fn is_task_bootstrap_blocked(state: &TaskOperationalState) -> bool {
    state.bootstrap_blocked || state.readiness == TaskReadiness::Blocked as i32
}

/// Build the default unknown state used before validation has completed.
/// 构建校验完成前使用的默认 unknown 运行态。
pub(crate) fn unknown_task_operational_state(task_id: &str) -> TaskOperationalState {
    TaskOperationalState {
        task_id: task_id.to_string(),
        readiness: TaskReadiness::Unknown as i32,
        failure_class: TaskDependencyFailureClass::TaskDependencyFailureNone as i32,
        message: "task operational state has not been validated yet".to_string(),
        checked_at_ms: chrono::Utc::now().timestamp_millis(),
        bootstrap_blocked: false,
        details: HashMap::new(),
    }
}

/// Build an unknown state with extra diagnostic context.
/// 构建带额外诊断上下文的 unknown 运行态。
pub(crate) fn unknown_task_operational_state_with_message(
    task_id: &str,
    message: &str,
    details: HashMap<String, String>,
) -> TaskOperationalState {
    let mut state = unknown_task_operational_state(task_id);
    state.message = message.to_string();
    state.details = details;
    state
}

/// Build the ready state used when explicit dependencies are satisfied.
/// 构建显式依赖满足时使用的 ready 运行态。
pub(crate) fn ready_task_operational_state(task_id: &str) -> TaskOperationalState {
    TaskOperationalState {
        task_id: task_id.to_string(),
        readiness: TaskReadiness::Ready as i32,
        failure_class: TaskDependencyFailureClass::TaskDependencyFailureNone as i32,
        message: "task dependencies satisfy the runtime path".to_string(),
        checked_at_ms: chrono::Utc::now().timestamp_millis(),
        bootstrap_blocked: false,
        details: HashMap::new(),
    }
}

/// Build a blocked state for one task dependency failure.
/// 为单个 task 依赖失败构建 blocked 运行态。
pub(crate) fn blocked_task_operational_state(
    task_id: &str,
    failure_class: TaskDependencyFailureClass,
    message: &str,
    details: HashMap<String, String>,
) -> TaskOperationalState {
    TaskOperationalState {
        task_id: task_id.to_string(),
        readiness: TaskReadiness::Blocked as i32,
        failure_class: failure_class as i32,
        message: message.to_string(),
        checked_at_ms: chrono::Utc::now().timestamp_millis(),
        bootstrap_blocked: true,
        details,
    }
}

fn decode_task_operational_state(
    key: &str,
    bytes: &[u8],
) -> Result<TaskOperationalState, SmsError> {
    TaskOperationalState::decode(bytes).map_err(|error| {
        SmsError::Serialization(format!(
            "failed to decode persisted task operational state '{}': {}",
            key, error
        ))
    })
}

fn parse_object_key_from_uri(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("object://")?;
    let (_, key_part) = match rest.find('/') {
        Some(pos) => (Some(rest[..pos].to_string()), rest[pos + 1..].to_string()),
        None => (None, rest.to_string()),
    };
    let key = key_part.trim_start_matches('/').trim();
    (!key.is_empty()).then(|| key.to_string())
}

fn referenced_credential_names(task: &Task) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    collect_credential_names_from_map(&task.config, &mut names);
    collect_credential_names_from_map(&task.metadata, &mut names);
    names
}

fn collect_credential_names_from_map(
    values: &HashMap<String, String>,
    names: &mut BTreeSet<String>,
) {
    for (key, value) in values {
        if !is_credential_reference_key(key) {
            continue;
        }
        for raw in value.split([',', ';']) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                names.insert(trimmed.to_string());
            }
        }
    }
}

fn is_credential_reference_key(key: &str) -> bool {
    let normalized = key.trim().to_ascii_lowercase();
    normalized == "credential_ref"
        || normalized == "credential_refs"
        || normalized == "credential"
        || normalized.ends_with(".credential_ref")
        || normalized.ends_with(".credential_refs")
        || normalized.ends_with(".credential")
        || normalized.ends_with("_credential_ref")
        || normalized.ends_with("_credential_refs")
        || normalized.ends_with("_credential")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::sms::{
        task_executable_reference, ExecutableType, TaskExecutable, TaskExecutableReference,
        TaskObjectReference, TaskPriority, TaskSchedulingStrategy, TaskStatus, TaskUriReference,
    };
    use crate::sms::blob_store::{BlobClassification, BlobKind, BlobSource, PutBlobRequest};
    use crate::storage::MemoryKvStore;
    use tempfile::tempdir;

    fn sample_task(task_id: &str) -> Task {
        Task {
            project_id: "00000000-0000-4000-8000-000000000001".to_string(),
            task_id: task_id.to_string(),
            name: format!("task-{task_id}"),
            description: "demo".to_string(),
            status: TaskStatus::Active as i32,
            priority: TaskPriority::Normal as i32,
            endpoint: format!("endpoint-{task_id}"),
            version: "v1".to_string(),
            capabilities: vec!["echo".to_string()],
            registered_at: 1,
            last_heartbeat: 1,
            metadata: HashMap::new(),
            config: HashMap::new(),
            executable: None,
            result_uris: Vec::new(),
            last_result_uri: String::new(),
            last_result_status: String::new(),
            last_completed_at: 0,
            last_result_metadata: HashMap::new(),
            deletion_requested_at: 0,
            deletion_reason: String::new(),
            desired_replicas: 1,
            scheduling_strategy: TaskSchedulingStrategy::Spread as i32,
        }
    }

    async fn build_validator(root_dir: &str) -> TaskOperationalStateValidator {
        let kv: Arc<dyn KvStore> = Arc::new(MemoryKvStore::new());
        TaskOperationalStateValidator::new(
            crate::sms::blob_store::local_fs_blob_store(
                root_dir,
                std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
                    std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
                )),
            )
            .await
            .expect("initialize test Objects store"),
            Arc::new(
                AdminCredentialsState::new(kv)
                    .await
                    .expect("create admin credentials state"),
            ),
        )
    }

    #[tokio::test]
    async fn operational_state_repository_round_trips_snapshots() {
        let repo = KvTaskOperationalStateRepository::new(Arc::new(MemoryKvStore::new()));
        let state = blocked_task_operational_state(
            "task-1",
            TaskDependencyFailureClass::TaskDependencyFailureArtifactMissing,
            "missing object",
            HashMap::from([("object_key".to_string(), "artifact-a".to_string())]),
        );

        repo.upsert_state(&state).await.expect("upsert state");

        assert_eq!(
            repo.get_state("task-1").await.expect("get state"),
            Some(state.clone())
        );
        assert_eq!(repo.list_states().await.expect("list states"), vec![state]);
    }

    #[tokio::test]
    async fn validator_blocks_missing_object_reference() {
        let temp_dir = tempdir().expect("temp dir");
        let validator = build_validator(temp_dir.path().to_string_lossy().as_ref()).await;
        let mut task = sample_task("task-1");
        task.executable = Some(TaskExecutable {
            r#type: ExecutableType::Wasm as i32,
            reference: Some(TaskExecutableReference {
                target: Some(task_executable_reference::Target::Object(
                    TaskObjectReference {
                        key: "missing-artifact".to_string(),
                    },
                )),
            }),
            name: "demo.wasm".to_string(),
            checksum_sha256: String::new(),
            args: Vec::new(),
            env: HashMap::new(),
        });

        let state = validator.validate(&task).await;

        assert_eq!(state.readiness, TaskReadiness::Blocked as i32);
        assert_eq!(
            state.failure_class,
            TaskDependencyFailureClass::TaskDependencyFailureArtifactMissing as i32
        );
        assert!(state.bootstrap_blocked);
    }

    #[tokio::test]
    async fn validator_accepts_existing_object_reference() {
        let temp_dir = tempdir().expect("temp dir");
        let blob_store = crate::sms::blob_store::local_fs_blob_store(
            temp_dir.path().to_string_lossy().as_ref(),
            std::sync::Arc::new(crate::sms::object_consumers::ObjectConsumerRepository::new(
                std::sync::Arc::new(crate::storage::MemoryKvStore::new()),
            )),
        )
        .await
        .expect("initialize test Objects store");
        let kv: Arc<dyn KvStore> = Arc::new(MemoryKvStore::new());
        let validator = TaskOperationalStateValidator::new(
            blob_store.clone(),
            Arc::new(
                AdminCredentialsState::new(kv)
                    .await
                    .expect("credentials state"),
            ),
        );
        let uploaded = blob_store
            .put_blob(PutBlobRequest {
                name: Some("demo.wasm".to_string()),
                content_type: Some("application/wasm".to_string()),
                bytes: vec![0, 97, 115, 109],
                classification: BlobClassification {
                    source: BlobSource::UserUploaded,
                    kind: BlobKind::ExecutableWasm,
                    task_executable_types: vec![],
                },
            })
            .await
            .expect("put blob");

        let mut task = sample_task("task-1");
        task.executable = Some(TaskExecutable {
            r#type: ExecutableType::Wasm as i32,
            reference: Some(TaskExecutableReference {
                target: Some(task_executable_reference::Target::Object(
                    TaskObjectReference { key: uploaded.key },
                )),
            }),
            name: "demo.wasm".to_string(),
            checksum_sha256: String::new(),
            args: Vec::new(),
            env: HashMap::new(),
        });

        let state = validator.validate(&task).await;

        assert_eq!(state.readiness, TaskReadiness::Ready as i32);
        assert_eq!(
            state.failure_class,
            TaskDependencyFailureClass::TaskDependencyFailureNone as i32
        );
        assert!(!state.bootstrap_blocked);
    }

    #[tokio::test]
    async fn validator_blocks_missing_credential_reference() {
        let temp_dir = tempdir().expect("temp dir");
        let validator = build_validator(temp_dir.path().to_string_lossy().as_ref()).await;
        let mut task = sample_task("task-1");
        task.config.insert(
            "credential_ref".to_string(),
            "missing-credential".to_string(),
        );

        let state = validator.validate(&task).await;

        assert_eq!(state.readiness, TaskReadiness::Blocked as i32);
        assert_eq!(
            state.failure_class,
            TaskDependencyFailureClass::TaskDependencyFailureCredentialMissing as i32
        );
        assert_eq!(
            state.details.get("credential_ref").map(String::as_str),
            Some("missing-credential")
        );
    }

    #[tokio::test]
    async fn validator_accepts_existing_file_uri() {
        let temp_dir = tempdir().expect("temp dir");
        let validator = build_validator(temp_dir.path().to_string_lossy().as_ref()).await;
        let binary = temp_dir.path().join("tool.bin");
        std::fs::write(&binary, b"echo").expect("write binary");
        let file_uri = Url::from_file_path(&binary).expect("file uri").to_string();
        let mut task = sample_task("task-1");
        task.executable = Some(TaskExecutable {
            r#type: ExecutableType::Process as i32,
            reference: Some(TaskExecutableReference {
                target: Some(task_executable_reference::Target::Uri(TaskUriReference {
                    uri: file_uri,
                })),
            }),
            name: "tool.bin".to_string(),
            checksum_sha256: String::new(),
            args: Vec::new(),
            env: HashMap::new(),
        });

        let state = validator.validate(&task).await;

        assert_eq!(state.readiness, TaskReadiness::Ready as i32);
        assert_eq!(
            state.failure_class,
            TaskDependencyFailureClass::TaskDependencyFailureNone as i32
        );
    }
}
