use anyhow::Context;
use std::path::PathBuf;
use std::sync::Arc;

use crate::sms::admin_credentials::AdminCredentialsState;
use crate::sms::ai_backends::KvAiBackendRepository;
use crate::sms::config::SmsConfig;
use crate::sms::execution_artifacts::ExecutionArtifactIndex;
use crate::sms::global_settings::GlobalSettingsState;
use crate::sms::instance_execution_index::InstanceExecutionIndex;
use crate::sms::mailbox::repository_kv::KvMailboxRepository;
use crate::sms::object_consumers::ObjectConsumerRepository;
use crate::sms::registry::repository_kv::KvMcpRegistryRepository;
use crate::sms::task_operational_state::KvTaskOperationalStateRepository;
use crate::sms::task_repository::TaskRepository;
use crate::storage::kv::{
    create_kv_store_from_config, DefaultKvStoreFactory, KvStore, KvStoreConfig,
};

mod cache_budget;

pub(crate) struct SmsRuntimeStores {
    pub(crate) instance_execution_index: Arc<InstanceExecutionIndex>,
    pub(crate) execution_artifact_index: Arc<ExecutionArtifactIndex>,
    pub(crate) admin_credentials: Arc<AdminCredentialsState>,
    pub(crate) ai_backend_repository: Arc<KvAiBackendRepository>,
    pub(crate) mcp_registry_repository: Arc<KvMcpRegistryRepository>,
    pub(crate) mailbox_repository: Arc<KvMailboxRepository>,
    pub(crate) task_repository: Arc<TaskRepository>,
    pub(crate) task_operational_state_repository: Arc<KvTaskOperationalStateRepository>,
    pub(crate) object_consumer_repository: Arc<ObjectConsumerRepository>,
    pub(crate) projects: Arc<crate::sms::projects::ProjectRepository>,
    pub(crate) project_fs: Arc<crate::sms::project_fs::ProjectFileSystem>,
    pub(crate) global_settings: Arc<GlobalSettingsState>,
}

/// Select the authoritative index KV config without silently degrading unsupported
/// backends into process memory.
/// 选择权威索引 KV 配置时，不允许把不受支持的 backend 静默降级成进程内存。
fn select_index_kv_config(config: &SmsConfig) -> Result<KvStoreConfig, String> {
    let supported = DefaultKvStoreFactory::new().supported_backends();
    if let Some(index) = &config.index_kv {
        if supported.contains(&index.backend) {
            return Ok(KvStoreConfig {
                backend: index.backend.clone(),
                params: index.params.clone(),
            });
        }
        Err(format!(
            "unsupported index_kv backend '{}' ; supported backends: {:?}",
            index.backend, supported
        ))
    } else {
        default_index_kv_config(config, &supported)
    }
}

/// Derive the default index KV config from the main database config.
/// 从主数据库配置推导默认的索引 KV 配置。
fn default_index_kv_config(
    config: &SmsConfig,
    supported_backends: &[String],
) -> Result<KvStoreConfig, String> {
    if supported_backends.contains(&config.database.db_type) && config.database.db_type != "memory"
    {
        let mut params = std::collections::HashMap::new();
        params.insert(
            "path".to_string(),
            derive_index_kv_path(&config.database.path),
        );
        return Ok(KvStoreConfig {
            backend: config.database.db_type.clone(),
            params,
        });
    }

    if config.database.db_type == "memory" {
        return Ok(KvStoreConfig {
            backend: "memory".to_string(),
            params: std::collections::HashMap::new(),
        });
    }

    Err(format!(
        "unsupported database backend '{}' for default index_kv selection; supported backends: {:?}",
        config.database.db_type, supported_backends
    ))
}

fn derive_index_kv_path(database_path: &str) -> String {
    let trimmed = database_path.trim();
    if trimmed.is_empty() {
        return "./data/sms-events".to_string();
    }

    let mut out = PathBuf::from(trimmed);
    out.push("events_kv");
    out.to_string_lossy().into_owned()
}

/// Select the authoritative metadata KV config without silently degrading failures into memory.
/// 选择权威 metadata KV 配置时，不允许把失败路径静默降级成内存。
fn select_metadata_kv_config(config: &SmsConfig) -> Result<KvStoreConfig, String> {
    let supported = DefaultKvStoreFactory::new().supported_backends();
    if !supported.contains(&config.database.db_type) {
        return Err(format!(
            "unsupported database backend '{}' for metadata_kv selection; supported backends: {:?}",
            config.database.db_type, supported
        ));
    }

    let backend = config.database.db_type.clone();
    let mut params = std::collections::HashMap::new();
    if backend != "memory" {
        params.insert("path".to_string(), config.database.path.clone());
    }
    Ok(KvStoreConfig { backend, params })
}

async fn open_kv(config: &KvStoreConfig) -> anyhow::Result<Arc<dyn KvStore>> {
    Ok(Arc::from(create_kv_store_from_config(config).await?))
}

/// Validate both configurations before opening a database / 打开数据库前验证两份配置。
fn select_kv_configs(config: &SmsConfig) -> Result<(KvStoreConfig, KvStoreConfig), String> {
    let mut metadata = select_metadata_kv_config(config)?;
    let mut index = select_index_kv_config(config)?;
    cache_budget::allocate(config.database.max_cache_size_mb, &mut metadata, &mut index)?;
    for selected in [&metadata, &index] {
        DefaultKvStoreFactory
            .validate_config(selected)
            .map_err(|error| error.to_string())?;
    }
    Ok((metadata, index))
}

/// Return startup failures to the process; never substitute an empty database.
/// 启动失败交给进程处理，不能用空数据库替代。
pub(crate) async fn build_runtime_stores(
    config: Arc<SmsConfig>,
) -> anyhow::Result<SmsRuntimeStores> {
    let (metadata_kv_cfg, index_kv_cfg) = select_kv_configs(&config)
        .map_err(anyhow::Error::msg)
        .context("select SMS KV configurations")?;
    // The existing directory holds authoritative indexes, not only retired events.
    // 现有目录包含权威索引，而非只有退役事件，保留其路径。
    let metadata_kv = open_kv(&metadata_kv_cfg)
        .await
        .context("open SMS metadata KV")?;
    let index_kv = open_kv(&index_kv_cfg).await.context("open SMS index KV")?;
    // Refuse old instance formats without touching execution history in this same store.
    // 拒绝旧实例格式，不修改同库执行历史。
    for prefix in ["instance:", "instance_tombstone:"] {
        let range = crate::storage::kv::RangeOptions::new()
            .start_key(prefix.to_string())
            .end_key(format!("{prefix}\u{10ffff}"))
            .limit(1);
        anyhow::ensure!(index_kv.range(&range).await?.is_empty(), "legacy instance records require offline conversion; preserve execution history and user volumes");
    }
    let stale_after_ms = (config.heartbeat_timeout as i64).saturating_mul(2_000);
    let instance_execution_index =
        Arc::new(InstanceExecutionIndex::new(index_kv, 1000, stale_after_ms));

    let admin_credentials = Arc::new(
        AdminCredentialsState::new(metadata_kv.clone())
            .await
            .context("restore admin credentials")?,
    );
    let execution_artifact_index = Arc::new(ExecutionArtifactIndex::new(metadata_kv.clone()));
    let ai_backend_repository = Arc::new(KvAiBackendRepository::new(metadata_kv.clone()));
    let mcp_registry_repository = Arc::new(KvMcpRegistryRepository::new(metadata_kv.clone()));
    let mailbox_repository = Arc::new(KvMailboxRepository::new(metadata_kv.clone()));
    let task_repository = Arc::new(TaskRepository::new(metadata_kv.clone()));
    let task_operational_state_repository =
        Arc::new(KvTaskOperationalStateRepository::new(metadata_kv.clone()));
    let object_consumer_repository = Arc::new(ObjectConsumerRepository::new(metadata_kv.clone()));
    let projects = Arc::new(crate::sms::projects::ProjectRepository::new(
        metadata_kv.clone(),
    ));
    // One filesystem coordinates every transport and runtime adapter / 单一文件系统协调全部传输和运行时适配器。
    let project_fs = crate::sms::project_fs::ProjectFileSystem::new(
        config.project_fs.clone(),
        metadata_kv.clone(),
        projects.clone(),
        task_repository.clone(),
    )
    .await
    .context("initialize Project filesystem")?;
    let global_settings = Arc::new(GlobalSettingsState::new(metadata_kv));

    Ok(SmsRuntimeStores {
        instance_execution_index,
        execution_artifact_index,
        admin_credentials,
        ai_backend_repository,
        mcp_registry_repository,
        mailbox_repository,
        task_repository,
        task_operational_state_repository,
        object_consumer_repository,
        projects,
        project_fs,
        global_settings,
    })
}

#[cfg(test)]
mod tests;
