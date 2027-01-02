//! Durable Project identities and membership coordination / 持久化 Project 身份与归属协调

use std::sync::Arc;

use prost::Message;
use tokio::sync::{OwnedRwLockWriteGuard, RwLock};
use tonic::Status;
use uuid::Uuid;

use crate::proto::sms::{Project, ProjectFiles};
use crate::sms::services::error::SmsError;
use crate::storage::kv::{AtomicWriteError, KvMutation, KvStore};

const PREFIX: &str = "project:record:";
/// Root is level 1; keep hierarchy policy authoritative in SMS.
/// 根项目为第 1 层；层级策略由 SMS 统一控制。
pub(crate) const MAX_PROJECT_DEPTH: u32 = 3;

/// One runtime-owned store; the lock coordinates registration with deletion.
/// runtime 持有的唯一仓储；锁协调 task/子项目创建与 project 删除。
#[derive(Debug)]
pub(crate) struct ProjectRepository {
    kv: Arc<dyn KvStore>,
    pub(crate) membership: Arc<RwLock<()>>,
}

impl ProjectRepository {
    /// Legacy records gate migration; the consumer index only protects Objects.
    /// 旧记录用于迁移保护，consumer 索引仅保护 Objects。
    pub(crate) async fn files(&self, project_id: &str) -> Result<ProjectFiles, Status> {
        self.get(project_id).await?;
        match self
            .kv
            .get(&format!("project:files:{project_id}"))
            .await
            .map_err(crate::sms::services::error::SmsError::from)
            .map_err(Status::from)?
        {
            Some(bytes) => ProjectFiles::decode(bytes.as_slice())
                .map_err(|_| Status::internal("Invalid persisted project files")),
            None => Ok(ProjectFiles::default()),
        }
    }

    /// Caller holds membership and object lifecycle locks / 调用方持有归属与对象生命周期锁
    pub(crate) async fn save_files(
        &self,
        project_id: &str,
        files: &ProjectFiles,
    ) -> Result<(), Status> {
        self.kv
            .put(
                &format!("project:files:{project_id}"),
                &files.encode_to_vec(),
            )
            .await
            .map_err(crate::sms::services::error::SmsError::from)
            .map_err(Status::from)?;
        // Durable revocation must precede releasing Object deletion protection.
        // 撤权必须持久化后才能释放 Object 删除保护。
        self.kv
            .sync()
            .await
            .map_err(crate::sms::services::error::SmsError::from)
            .map_err(Status::from)
    }

    pub(crate) fn new(kv: Arc<dyn KvStore>) -> Self {
        Self {
            kv,
            membership: Arc::new(RwLock::new(())),
        }
    }

    /// Domain lookup also serves transport-independent Task registration.
    /// 领域查询同时服务于不依赖传输层的 Task 注册。
    pub(crate) async fn get(&self, project_id: &str) -> Result<Project, SmsError> {
        validate_id(project_id)?;
        let bytes = self
            .kv
            .get(&format!("{PREFIX}{project_id}"))
            .await?
            .ok_or_else(|| SmsError::NotFound("Project not found".into()))?;
        Project::decode(bytes.as_slice())
            .map_err(|_| SmsError::Serialization("Invalid persisted project".into()))
    }

    pub(crate) async fn list(&self) -> Result<Vec<Project>, Status> {
        let mut projects = Vec::new();
        for pair in self
            .kv
            .scan_prefix(PREFIX)
            .await
            .map_err(crate::sms::services::error::SmsError::from)
            .map_err(Status::from)?
        {
            projects.push(
                Project::decode(pair.value.as_slice())
                    .map_err(|_| Status::internal("Invalid persisted project"))?,
            );
        }
        projects.sort_by(|a, b| a.project_id.cmp(&b.project_id));
        Ok(projects)
    }

    pub(crate) async fn create(
        &self,
        name: &str,
        description: &str,
        parent_project_id: &str,
    ) -> Result<Project, Status> {
        validate_metadata(name, description)?;
        // Parent links never change; serialize existence checks with deletion.
        // 父引用不可变；与删除串行化存在性检查。
        let _guard = self.membership.write().await;
        let mut ancestor = parent_project_id.to_string();
        let mut depth = 1;
        while !ancestor.is_empty() {
            if depth >= MAX_PROJECT_DEPTH {
                return Err(Status::failed_precondition(
                    "Project nesting exceeds the maximum depth of 3",
                ));
            }
            ancestor = self.get(&ancestor).await?.parent_project_id;
            depth += 1;
        }
        let now = chrono::Utc::now().timestamp_millis();
        let project = Project {
            project_id: Uuid::new_v4().to_string(),
            name: name.trim().to_string(),
            description: description.to_string(),
            created_at_ms: now,
            updated_at_ms: now,
            parent_project_id: parent_project_id.to_string(),
        };
        self.save(&project).await?;
        Ok(project)
    }

    pub(crate) async fn update(
        &self,
        project_id: &str,
        name: &str,
        description: &str,
    ) -> Result<Project, Status> {
        validate_metadata(name, description)?;
        // Serialize metadata updates with deletion; never resurrect a deleted record.
        // 与删除串行化元数据更新，避免重建已删除记录。
        let _guard = self.membership.write().await;
        let mut project = self.get(project_id).await?;
        project.name = name.trim().to_string();
        project.description = description.to_string();
        project.updated_at_ms = chrono::Utc::now()
            .timestamp_millis()
            .max(project.updated_at_ms);
        self.save(&project).await?;
        Ok(project)
    }

    /// Caller verifies dependencies; the guard survives cancelled native writes.
    /// 调用方检查依赖；原生写入期间取消请求不会释放归属守卫。
    pub(crate) async fn delete_unreferenced(
        &self,
        project_id: &str,
        membership: OwnedRwLockWriteGuard<()>,
    ) -> Result<(), Status> {
        self.get(project_id).await?;
        if !self.files(project_id).await?.files.is_empty() {
            return Err(Status::failed_precondition(
                "Project still contains file access grants",
            ));
        }
        // Retained outcomes and content tombstones keep their independent GC lifecycle.
        // 保留的会话结果与内容 tombstone 继续使用独立 GC 生命周期。
        let mutations = [
            KvMutation::Delete(format!("project:files:{project_id}")),
            KvMutation::Delete(format!("project:fs:write:{project_id}")),
            KvMutation::Delete(format!("project:fs:write_epoch:{project_id}")),
            KvMutation::Delete(format!("{PREFIX}{project_id}")),
        ];
        let kv = self.kv.clone();
        tokio::spawn(async move {
            let _membership = membership;
            match kv.apply_atomic(&mutations).await {
                Ok(()) => Ok(()),
                Err(AtomicWriteError::Rejected(error)) => Err(Status::failed_precondition(error)),
                Err(AtomicWriteError::Unknown(error)) => Err(Status::unavailable(error)),
            }
        })
        .await
        .map_err(|_| Status::unavailable("Project deletion task failed"))?
    }

    async fn save(&self, project: &Project) -> Result<(), Status> {
        self.kv
            .put(
                &format!("{PREFIX}{}", project.project_id),
                &project.encode_to_vec(),
            )
            .await
            .map_err(crate::sms::services::error::SmsError::from)
            .map_err(Status::from)
    }
}

/// Use one canonical key representation; reject ambiguous IDs / 统一键表示，拒绝歧义 ID
fn validate_id(id: &str) -> Result<(), SmsError> {
    if Uuid::parse_str(id)
        .map(|id_value| id_value.to_string() == id)
        .unwrap_or(false)
    {
        Ok(())
    } else {
        Err(SmsError::InvalidRequest(
            "project_id must be a canonical UUID".into(),
        ))
    }
}

fn validate_metadata(name: &str, description: &str) -> Result<(), Status> {
    if name.trim().is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err(Status::invalid_argument(
            "Project name must be 1-128 bytes without control characters",
        ));
    }
    if description.len() > 4096 {
        return Err(Status::invalid_argument(
            "Project description exceeds 4096 bytes",
        ));
    }
    Ok(())
}
