//! Independent filesystem limits and storage configuration / 独立文件系统限额与存储配置。
use serde::{Deserialize, Serialize};
use tonic::Status;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectFsConfig {
    pub storage: ContentStorage,
    /// Maximum uploaded file size; aggregate buffers belong to Spearlet.
    /// 上传文件大小上限；总缓冲预算由 Spearlet 管理。
    pub max_write_buffer_bytes: usize,
    pub max_handles: usize,
    pub max_nodes: usize,
    pub max_depth: usize,
    pub handle_idle_secs: u64,
    pub close_timeout_secs: u64,
    pub result_retention_secs: u64,
    pub max_write_sessions: usize,
    pub write_session_idle_secs: u64,
    pub write_session_max_secs: u64,
}

/// Credentials use the backend's environment provider, never metadata / 凭证来自后端环境 provider，不写入元数据。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "backend", rename_all = "snake_case", deny_unknown_fields)]
pub enum ContentStorage {
    Local {
        root: String,
    },
    S3 {
        bucket: String,
        prefix: String,
        region: String,
        endpoint: Option<String>,
        #[serde(default)]
        allow_http: bool,
    },
}

impl Default for ProjectFsConfig {
    fn default() -> Self {
        Self {
            storage: ContentStorage::Local {
                root: "./data/sms/project-fs".into(),
            },
            max_write_buffer_bytes: 16 * 1024 * 1024,
            max_handles: 256,
            max_nodes: 4096,
            max_depth: 16,
            handle_idle_secs: 300,
            close_timeout_secs: 120,
            result_retention_secs: 300,
            max_write_sessions: 256,
            write_session_idle_secs: 300,
            write_session_max_secs: 3600,
        }
    }
}

impl ProjectFsConfig {
    pub(crate) fn validate(&self) -> Result<(), Status> {
        if self.max_write_buffer_bytes == 0
            || self.max_write_buffer_bytes > isize::MAX as usize
            || self.max_handles == 0
            || self.max_nodes == 0
            || !(1..=32).contains(&self.max_depth)
            || self.handle_idle_secs == 0
            || self.close_timeout_secs == 0
            || self.result_retention_secs == 0
            || self.max_write_sessions == 0
            || self.write_session_idle_secs == 0
            || self.write_session_idle_secs > self.write_session_max_secs
            || self.write_session_max_secs > (i64::MAX as u64 / 1000)
        {
            return Err(Status::invalid_argument("Invalid project_fs limits"));
        }
        match &self.storage {
            ContentStorage::Local { root } if root.trim().is_empty() => {
                Err(Status::invalid_argument("Project filesystem root is empty"))
            }
            ContentStorage::S3 {
                bucket,
                prefix,
                region,
                ..
            } if bucket.is_empty()
                || prefix.is_empty()
                || region.is_empty()
                || prefix
                    .split('/')
                    .any(|p| p.is_empty() || p == "." || p == "..") =>
            {
                Err(Status::invalid_argument(
                    "Invalid Project filesystem S3 namespace",
                ))
            }
            _ => Ok(()),
        }
    }
}
