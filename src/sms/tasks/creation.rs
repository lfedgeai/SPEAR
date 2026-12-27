//! Creation input and defaults; no transport or storage dependencies.
//! 创建输入与默认值，不依赖协议传输或存储。

use std::collections::HashMap;

use crate::proto::sms::{Task, TaskExecutable, TaskSchedulingStrategy, TaskStatus};
use crate::sms::services::error::SmsResult;
use crate::sms::task_indexing::normalize_gateway_endpoint;

/// Only caller-controlled creation fields; IDs and lifecycle fields are server-owned.
/// 仅包含调用方可控的创建字段；ID 与生命周期字段由服务端生成。
#[derive(Debug, Default)]
pub(crate) struct NewTask {
    pub project_id: String,
    pub name: String,
    pub description: String,
    pub priority: i32,
    pub endpoint: String,
    pub version: String,
    pub capabilities: Vec<String>,
    pub metadata: HashMap<String, String>,
    pub config: HashMap<String, String>,
    pub executable: Option<TaskExecutable>,
    pub desired_replicas: u32,
    pub scheduling_strategy: i32,
}

impl NewTask {
    /// Persist defaults once; restored policy is never passed through creation.
    /// 默认值仅在创建时持久化，恢复出的策略不经过此入口。
    pub(super) fn into_task(mut self) -> SmsResult<Task> {
        let endpoint = normalize_gateway_endpoint(&self.endpoint)?;
        crate::mcp_catalog::apply_creation_defaults(&mut self.config);
        let now = chrono::Utc::now().timestamp();
        Ok(Task {
            task_id: uuid::Uuid::new_v4().to_string(),
            project_id: self.project_id,
            name: self.name,
            description: self.description,
            status: TaskStatus::Registered as i32,
            priority: self.priority,
            endpoint,
            version: self.version,
            capabilities: self.capabilities,
            registered_at: now,
            last_heartbeat: now,
            metadata: self.metadata,
            config: self.config,
            executable: self.executable,
            desired_replicas: self.desired_replicas.max(1),
            scheduling_strategy: if self.scheduling_strategy
                == TaskSchedulingStrategy::Unknown as i32
            {
                TaskSchedulingStrategy::Spread as i32
            } else {
                self.scheduling_strategy
            },
            ..Default::default()
        })
    }
}
