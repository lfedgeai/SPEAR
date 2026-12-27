//! Task Execution Manager
//! 任务执行管理器
//!
//! This module provides the central task execution management system that coordinates
//! artifacts, tasks, instances, and runtime execution.
//! 该模块提供中央任务执行管理系统，协调 artifact、任务、实例和运行时执行。

use super::runtime::RuntimeType;
use super::{
    archive::{ArchiveLogLine, ExecutionArchiveWriter},
    artifact::{Artifact, ArtifactId},
    execution_finalize::{
        build_completion_log_line, enrich_final_metadata, stringify_runtime_metadata,
        FinalExecutionState,
    },
    execution_status::ExecutionPublicStatus,
    instance::{HealthStatus, InstanceId, InstanceStatus, TaskInstance},
    runtime::{
        ExecutionCompletionEvent, ExecutionContext, ExecutionStatus as RuntimeExecutionStatus,
        InstanceLifecycleEvent, InstanceLifecycleState, RuntimeManager,
    },
    scheduler::{InstanceScheduler, SchedulingPolicy},
    sms_reporter::{SmsExecutionArchiveWriter, SmsReporter},
    sms_status_adapter::{
        local_instance_status_to_sms, local_task_status_to_sms, observed_instance_status_to_sms,
        runtime_execution_status_to_sms,
    },
    task::{Task, TaskId},
    task_materializer::{
        fetch_sms_task, materialize_local_artifact_from_sms_task,
        materialize_local_task_from_sms_task, materialize_sms_task,
    },
    task_runtime_cleanup::finalize_local_task_removal,
    ExecutionError, ExecutionResult, DEFAULT_ENTRY_FUNCTION_NAME,
};
use crate::spearlet::sms_connector::sms_channel_lazy;
use dashmap::DashMap;
mod completion;
mod dispatch;
mod instance_controller;
mod instance_start;
mod invocation;
mod maintenance;
mod observations;
mod outcome;
mod replicas;
mod runtime_events;
mod workers;
use super::instance::StopCause;
pub use invocation::Invocation;
pub use workers::ExecutionWorkers;
mod state;
use completion::PendingCompletions;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use state::ExecutionState;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::{mpsc, Mutex, Semaphore};
use tokio::time::timeout;
use tonic::transport::Channel;
use tracing::{debug, info, warn};

#[derive(Debug)]
struct InflightAsyncExecution {
    // Held through async finalization / 异步执行收尾前一直持有许可。
    _permit: tokio::sync::OwnedSemaphorePermit,
    invocation_id: String,
    task_id: String,
    function_name: String,
    instance: Arc<TaskInstance>,
    started_at_ms: i64,
    log_next_seq: u64,
    runtime_log_cursor: u64,
}

/// Task execution manager configuration / 任务执行管理器配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskExecutionManagerConfig {
    /// Maximum concurrent executions / 最大并发执行数
    pub max_concurrent_executions: usize,
    /// Maximum artifacts / 最大 artifact 数
    pub max_artifacts: usize,
    /// Maximum tasks per artifact / 每个 artifact 的最大任务数
    pub max_tasks_per_artifact: usize,
    /// Maximum instances per task / 每个任务的最大实例数
    pub max_instances_per_task: usize,
    /// Instance creation timeout / 实例创建超时
    pub instance_creation_timeout_ms: u64,
    /// Health check interval / 健康检查间隔
    pub health_check_interval_ms: u64,
    /// Metrics collection interval / 指标收集间隔
    pub metrics_collection_interval_ms: u64,
    /// Instance heartbeat interval to SMS / Instance 心跳上报间隔（给 SMS 刷新 last_seen）
    pub instance_heartbeat_interval_ms: u64,
    /// Cleanup interval / 清理间隔
    pub cleanup_interval_ms: u64,
    /// Artifact idle timeout / Artifact 空闲超时
    pub artifact_idle_timeout_ms: u64,
    /// Task idle timeout / 任务空闲超时
    pub task_idle_timeout_ms: u64,
    /// Instance idle timeout / 实例空闲超时
    pub instance_idle_timeout_ms: u64,
}

impl Default for TaskExecutionManagerConfig {
    fn default() -> Self {
        Self {
            max_concurrent_executions: 1000,
            max_artifacts: 100,
            max_tasks_per_artifact: 10,
            max_instances_per_task: 50,
            instance_creation_timeout_ms: 30000,
            health_check_interval_ms: 10000,
            metrics_collection_interval_ms: 5000,
            instance_heartbeat_interval_ms: 30000,
            cleanup_interval_ms: 60000,
            artifact_idle_timeout_ms: 300000, // 5 minutes
            task_idle_timeout_ms: 180000,     // 3 minutes
            instance_idle_timeout_ms: 120000, // 2 minutes
        }
    }
}

/// Execution statistics / 执行统计
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionStatistics {
    /// Total executions / 总执行次数
    pub total_executions: u64,
    /// Successful executions / 成功执行次数
    pub successful_executions: u64,
    /// Failed executions / 失败执行次数
    pub failed_executions: u64,
    /// Average execution time / 平均执行时间
    pub average_execution_time_ms: f64,
    /// Total execution time / 总执行时间
    pub total_execution_time_ms: u64,
    /// Active artifacts / 活跃 artifact 数
    pub active_artifacts: u64,
    /// Active tasks / 活跃任务数
    pub active_tasks: u64,
    /// Active instances / 活跃实例数
    pub active_instances: u64,
    /// Queue size, derived from executions still in public pending state.
    /// 队列大小，来源于仍处于 public pending 状态的执行数量。
    pub queue_size: u64,
    /// Running executions / 正在运行的执行数量
    pub running_executions: u64,
    /// Pending executions, currently the same count as queue_size but exposed as a domain metric.
    /// 等待执行数量；当前与 queue_size 数值相同，但作为领域语义指标对外暴露。
    pub pending_executions: u64,
    /// Completed executions / 已完成的执行数量
    pub completed_executions: u64,
    /// Success rate percentage / 成功率百分比
    pub success_rate_percent: f64,
}

impl Default for ExecutionStatistics {
    fn default() -> Self {
        Self {
            total_executions: 0,
            successful_executions: 0,
            failed_executions: 0,
            average_execution_time_ms: 0.0,
            total_execution_time_ms: 0,
            active_artifacts: 0,
            active_tasks: 0,
            active_instances: 0,
            queue_size: 0,
            running_executions: 0,
            pending_executions: 0,
            completed_executions: 0,
            success_rate_percent: 0.0,
        }
    }
}

/// Task execution manager / 任务执行管理器
#[derive(Clone)]
pub struct TaskExecutionManager {
    /// Configuration / 配置
    config: TaskExecutionManagerConfig,
    /// Spearlet application configuration / SPEARlet应用配置
    spearlet_config: Arc<crate::spearlet::config::SpearletConfig>,
    /// Runtime manager / 运行时管理器
    runtime_manager: Arc<RuntimeManager>,
    /// Instance scheduler / 实例调度器
    scheduler: Arc<InstanceScheduler>,
    /// Artifacts storage / Artifact 存储
    artifacts: Arc<DashMap<ArtifactId, Arc<Artifact>>>,
    /// Tasks storage / 任务存储
    tasks: Arc<DashMap<TaskId, Arc<Task>>>,
    /// Instances storage / 实例存储
    instances: Arc<DashMap<InstanceId, Arc<TaskInstance>>>,
    /// Task-scoped replica targets and mutation locks. / Task 级副本目标与变更锁。
    replicas: Arc<replicas::ReplicaController>,
    /// Serialize snapshot fetch/application across polling and immediate reconciliation.
    /// 串行化轮询与即时对账的快照拉取和应用，避免旧响应覆盖新状态。
    assignment_sync_lock: Arc<Mutex<()>>,
    /// Local execution records and membership / 本地执行记录与成员关系。
    executions: Arc<ExecutionState>,
    /// Execution semaphore / 执行信号量
    execution_semaphore: Arc<Semaphore>,
    /// Statistics / 统计信息
    statistics: Arc<RwLock<ExecutionStatistics>>,
    /// Direct admission handle / 直接调用准入句柄
    invocation: Invocation,
    completion_sender: mpsc::UnboundedSender<ExecutionCompletionEvent>,
    pending_completions: Arc<PendingCompletions>,
    sms_channel: Option<Channel>,
    sms_reporter: SmsReporter,
    /// Execution archive writer / execution archive 写入器
    archive_writer: Arc<dyn ExecutionArchiveWriter>,
    /// Claimed exactly once at process startup / 进程启动时只允许领取一次。
    worker_inputs: Arc<parking_lot::Mutex<Option<workers::WorkerInputs>>>,
}

impl TaskExecutionManager {
    /// Borrow the admission handle; clones share the same queue and ID sequence.
    /// 借用准入句柄；克隆共享队列与 ID 序列。
    pub fn invocation(&self) -> &Invocation {
        &self.invocation
    }

    fn apply_execution_termination_request(
        &self,
        execution_id: &str,
        reason: Option<String>,
    ) -> ExecutionResult<()> {
        self.executions
            .cancel(execution_id, reason.as_deref())
            .map(|_| ())
    }

    fn report_instance_lifecycle_state_to_sms(&self, instance: &TaskInstance) {
        self.sms_reporter.report_instance(
            instance.task_id().to_string(),
            instance.id().to_string(),
            instance.current_execution_id().unwrap_or_default(),
            chrono::Utc::now().timestamp_millis(),
            local_instance_status_to_sms(&instance.status()) as i32,
            instance.is_bootstrapped(),
        );
    }

    /// Create a new task execution manager / 创建新的任务执行管理器
    pub async fn new(
        config: TaskExecutionManagerConfig,
        mut runtime_manager: Arc<RuntimeManager>,
        spearlet_config: Arc<crate::spearlet::config::SpearletConfig>,
        sms_channel: Option<Channel>,
    ) -> ExecutionResult<Arc<Self>> {
        let scheduler = Arc::new(InstanceScheduler::new(SchedulingPolicy::RoundRobin));
        let execution_semaphore = Arc::new(Semaphore::new(config.max_concurrent_executions));

        let (completion_sender, completion_receiver) = mpsc::unbounded_channel();
        let executions = Arc::new(ExecutionState::default());
        let invocation = Invocation::new(executions.clone(), completion_sender.clone());
        let (instance_lifecycle_sender, instance_lifecycle_receiver) = mpsc::unbounded_channel();

        Arc::get_mut(&mut runtime_manager)
            .ok_or_else(|| ExecutionError::InvalidConfiguration {
                message: "runtime manager must not be shared before TaskExecutionManager::new"
                    .to_string(),
            })?
            .bind_instance_lifecycle_sender(instance_lifecycle_sender);

        let sms_channel = if let Some(ch) = sms_channel {
            Some(ch)
        } else if spearlet_config.sms_grpc_addr.trim().is_empty() {
            None
        } else {
            Some(
                sms_channel_lazy(&spearlet_config).map_err(|e| ExecutionError::RuntimeError {
                    message: e.to_string(),
                })?,
            )
        };
        let archive_writer: Arc<dyn ExecutionArchiveWriter> = Arc::new(
            SmsExecutionArchiveWriter::new(spearlet_config.clone(), sms_channel.clone()),
        );
        Arc::get_mut(&mut runtime_manager)
            .ok_or_else(|| ExecutionError::InvalidConfiguration {
                message: "runtime manager must not be shared before TaskExecutionManager::new"
                    .to_string(),
            })?
            .bind_archive_writer(archive_writer.clone());

        let manager = Arc::new(Self {
            config,
            sms_reporter: SmsReporter::new(spearlet_config.clone(), sms_channel.clone()),
            archive_writer,
            spearlet_config,
            runtime_manager,
            scheduler,
            artifacts: Arc::new(DashMap::new()),
            tasks: Arc::new(DashMap::new()),
            instances: Arc::new(DashMap::new()),
            replicas: Arc::default(),
            assignment_sync_lock: Arc::new(Mutex::new(())),
            executions,
            execution_semaphore,
            statistics: Arc::new(RwLock::new(ExecutionStatistics::default())),
            invocation,
            completion_sender,
            pending_completions: Arc::default(),
            sms_channel,
            worker_inputs: Arc::new(parking_lot::Mutex::new(Some(workers::WorkerInputs {
                completions: completion_receiver,
                lifecycle: instance_lifecycle_receiver,
            }))),
        });

        Ok(manager)
    }

    pub fn list_runtime_types(&self) -> Vec<RuntimeType> {
        self.runtime_manager.list_runtime_types()
    }

    /// Get instance by ID / 根据 ID 获取实例
    pub fn get_instance(&self, instance_id: &InstanceId) -> Option<Arc<TaskInstance>> {
        self.instances.get(instance_id).map(|entry| entry.clone())
    }

    /// List all artifacts / 列出所有 artifact
    pub fn list_artifacts(&self) -> Vec<Arc<Artifact>> {
        self.artifacts.iter().map(|entry| entry.clone()).collect()
    }

    /// List all tasks / 列出所有任务
    pub fn list_tasks(&self) -> Vec<Arc<Task>> {
        self.tasks.iter().map(|entry| entry.clone()).collect()
    }

    /// List all instances / 列出所有实例
    pub fn list_instances(&self) -> Vec<Arc<TaskInstance>> {
        self.instances.iter().map(|entry| entry.clone()).collect()
    }

    pub async fn reconcile_assignments_from_sms(
        &self,
        task_id_filter: Option<&str>,
    ) -> ExecutionResult<()> {
        let _guard = self.assignment_sync_lock.lock().await;
        let channel = self
            .sms_channel
            .clone()
            .ok_or_else(|| ExecutionError::RuntimeError {
                message: "sms_grpc_addr is empty".to_string(),
            })?;
        let node_uuid = self.spearlet_config.compute_node_uuid();
        let mut client =
            crate::proto::sms::task_placement_assignment_service_client::TaskPlacementAssignmentServiceClient::new(
                channel,
            );
        // Bound only the read: failures never become empty snapshots or cancel partial application.
        // 仅限制读取时间：失败不视为空快照，也不中断已开始的状态应用。
        let response = timeout(
            Duration::from_secs(10),
            client.list_node_task_assignments(crate::proto::sms::ListNodeTaskAssignmentsRequest {
                node_uuid: node_uuid.clone(),
            }),
        )
        .await
        .map_err(|_| ExecutionError::RuntimeError {
            message: "list_node_task_assignments timed out".to_string(),
        })?
        .map_err(|error| ExecutionError::RuntimeError {
            message: format!("list_node_task_assignments failed: {}", error),
        })?
        .into_inner();
        let mut desired_by_task = std::collections::HashMap::new();
        for assignment in response.assignments {
            if assignment.node_uuid != node_uuid
                || assignment.task_id.trim().is_empty()
                || desired_by_task
                    .insert(assignment.task_id, assignment.desired_instances)
                    .is_some()
            {
                return Err(ExecutionError::InvalidRequest {
                    message: "invalid node task assignment snapshot".to_string(),
                });
            }
        }

        if let Some(task_id) = task_id_filter {
            let desired = desired_by_task.get(task_id).copied().unwrap_or(0);
            self.reconcile_task_replica_assignment(task_id, desired)
                .await
        } else {
            self.reconcile_node_task_assignments(&desired_by_task).await
        }
    }

    /// Get execution statistics / 获取执行统计信息
    pub fn get_statistics(&self) -> ExecutionStatistics {
        let mut stats = self.statistics.read().clone();
        stats.active_artifacts = self.artifacts.len() as u64;
        stats.active_tasks = self.tasks.len() as u64;
        stats.active_instances = self.instances.len() as u64;

        let (queued_pending, running) = self.executions.counts();
        // Keep both counters in sync while they intentionally represent the same current state
        // through different external naming conventions.
        // 当前这两个指标有意保持一致，只是对外分别承载 queue 与 pending 两种命名语义。
        stats.queue_size = queued_pending;
        stats.pending_executions = queued_pending;
        stats.running_executions = running;
        stats
    }

    /// Get execution status by execution ID / 根据执行ID获取执行状态
    pub fn get_execution_status(&self, execution_id: &str) -> Option<super::ExecutionResponse> {
        self.executions.get(execution_id)
    }

    pub async fn request_execution_termination(
        &self,
        execution_id: &str,
        reason: Option<String>,
    ) -> ExecutionResult<()> {
        self.apply_execution_termination_request(execution_id, reason)
    }

    /// Cancel active executions and stop their instance. / 取消活跃执行并停止实例。
    pub async fn drain_and_destroy_instance(
        &self,
        instance_id: &str,
        reason: Option<String>,
    ) -> ExecutionResult<()> {
        let instance = self
            .instances
            .get(instance_id)
            .map(|e| e.value().clone())
            .ok_or_else(|| ExecutionError::InstanceNotFound {
                id: instance_id.to_string(),
            })?;

        self.retire_instance(&instance, StopCause::Destroy(reason))
            .await
    }

    /// Delete a task runtime and acknowledge SMS when cleanup finishes / 删除任务运行态并在清理完成后向 SMS 确认
    pub async fn delete_task_runtime(
        &self,
        task_id: &str,
        reason: Option<String>,
    ) -> ExecutionResult<()> {
        // Share the replica lock so cleanup cannot race an in-flight scale-up.
        // 与副本调整共享锁，避免清理和进行中的扩容交错。
        let _guard = self.replicas.lock(task_id).await;
        if let Some(task) = self.get_task_by_id(task_id) {
            task.mark_stopping();
            let instance_ids: Vec<String> = task
                .instances
                .iter()
                .map(|entry| entry.key().clone())
                .collect();
            for instance_id in instance_ids {
                match self
                    .drain_and_destroy_instance(&instance_id, reason.clone())
                    .await
                {
                    Ok(_) => {}
                    Err(ExecutionError::InstanceNotFound { .. }) => {}
                    Err(e) => return Err(e),
                }
            }
            finalize_local_task_removal(
                task_id,
                &self.tasks,
                &self.artifacts,
                self.instances.len(),
                &self.statistics,
            )
            .await;
        }
        self.replicas.forget(task_id);

        self.sms_reporter
            .acknowledge_task_deletion(task_id.to_string());
        Ok(())
    }

    pub fn list_executions(
        &self,
        task_id: Option<&str>,
        invocation_id: Option<&str>,
        limit: usize,
    ) -> Vec<super::ExecutionResponse> {
        self.list_executions_page(task_id, invocation_id, limit, 0)
            .0
    }

    /// List one execution page together with the total matching row count.
    /// 返回一页执行记录，并携带匹配记录的总数。
    pub fn list_executions_page(
        &self,
        task_id: Option<&str>,
        invocation_id: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> (Vec<super::ExecutionResponse>, usize) {
        self.executions.page(task_id, invocation_id, limit, offset)
    }

    pub fn get_artifact_by_id(&self, artifact_id: &str) -> Option<Arc<Artifact>> {
        self.artifacts.get(artifact_id).map(|a| a.clone())
    }

    pub fn create_artifact_with_id(
        &self,
        artifact_id: String,
        spec: super::artifact::ArtifactSpec,
    ) -> ExecutionResult<Arc<Artifact>> {
        if self.artifacts.len() >= self.config.max_artifacts {
            return Err(ExecutionError::ResourceExhausted {
                message: format!(
                    "Maximum artifacts limit reached: {}",
                    self.config.max_artifacts
                ),
            });
        }
        let artifact = Arc::new(Artifact::new_with_id(artifact_id.clone(), spec));
        self.artifacts.insert(artifact_id.clone(), artifact.clone());
        {
            let mut stats = self.statistics.write();
            stats.active_artifacts = self.artifacts.len() as u64;
        }
        Ok(artifact)
    }

    pub fn ensure_artifact_with_id(
        &self,
        artifact_id: String,
        spec: super::artifact::ArtifactSpec,
    ) -> ExecutionResult<Arc<Artifact>> {
        if let Some(existing) = self.get_artifact_by_id(&artifact_id) {
            return Ok(existing);
        }
        self.create_artifact_with_id(artifact_id, spec)
    }

    /// Task helpers / 任务相关辅助方法
    pub fn get_task_by_id(&self, task_id: &str) -> Option<Arc<Task>> {
        self.tasks.get(task_id).map(|t| t.clone())
    }

    /// Compatibility getter retained for external tests and callers.
    /// 为外部测试和调用方保留的兼容查询入口。
    pub fn get_task(&self, task_id: &TaskId) -> Option<Arc<Task>> {
        self.get_task_by_id(task_id)
    }

    pub fn create_task_with_id(
        &self,
        task_id: String,
        artifact: &Arc<Artifact>,
        spec: super::task::TaskSpec,
    ) -> ExecutionResult<Arc<Task>> {
        if artifact.task_count() >= self.config.max_tasks_per_artifact {
            return Err(ExecutionError::ResourceExhausted {
                message: format!(
                    "Maximum tasks per artifact limit reached: {}",
                    self.config.max_tasks_per_artifact
                ),
            });
        }
        let task = Arc::new(Task::new_with_id(
            task_id.clone(),
            artifact.id().to_string(),
            spec,
        ));
        self.tasks.insert(task_id.clone(), task.clone());
        artifact.add_task(task.clone())?;
        {
            let mut stats = self.statistics.write();
            stats.active_tasks = self.tasks.len() as u64;
        }
        Ok(task)
    }

    pub fn ensure_task_with_id(
        &self,
        task_id: String,
        artifact: &Arc<Artifact>,
        spec: super::task::TaskSpec,
    ) -> ExecutionResult<Arc<Task>> {
        // Fast path: task already exists locally.
        // 快速路径：本地已存在 task 直接返回。
        if let Some(existing) = self.get_task_by_id(&task_id) {
            return Ok(existing);
        }
        // Slow path: create task and attach it under the artifact.
        // 慢路径：创建 task 并挂到 artifact 下。
        self.create_task_with_id(task_id, artifact, spec)
    }

    /// Sync local runtime state from an SMS task snapshot.
    /// 使用 SMS task 快照同步本地运行态 task。
    pub async fn materialize_local_task_from_sms_snapshot(
        &self,
        sms_task: &crate::proto::sms::Task,
    ) -> ExecutionResult<Arc<Task>> {
        materialize_sms_task(self, sms_task)
    }

    pub async fn materialize_local_artifact_from_sms_snapshot(
        &self,
        sms_task: &crate::proto::sms::Task,
    ) -> ExecutionResult<Arc<Artifact>> {
        materialize_local_artifact_from_sms_task(self, sms_task)
    }

    pub async fn materialize_local_task_from_sms_snapshot_with_artifact(
        &self,
        sms_task: &crate::proto::sms::Task,
        artifact: &Arc<Artifact>,
    ) -> ExecutionResult<Arc<Task>> {
        materialize_local_task_from_sms_task(self, sms_task, artifact)
    }

    /// Fetch an SMS task by ID and sync it into local runtime state.
    /// 根据 task_id 从 SMS 拉取 task 并同步到本地运行态。
    pub async fn fetch_and_materialize_local_task_by_id(
        &self,
        task_id: &str,
    ) -> ExecutionResult<Arc<Task>> {
        let sms_task =
            fetch_sms_task(self.sms_channel.clone(), &self.spearlet_config, task_id).await?;
        self.materialize_local_task_from_sms_snapshot(&sms_task)
            .await
    }

    fn task_status_to_sms(&self, task: &Task) -> crate::proto::sms::TaskStatus {
        local_task_status_to_sms(&task.status(), task.instance_count())
    }

    /// Extract error message from RuntimeExecutionError enum / 从RuntimeExecutionError枚举中提取错误消息
    fn extract_error_message(error: &super::runtime::RuntimeExecutionError) -> String {
        use super::runtime::RuntimeExecutionError;
        match error {
            RuntimeExecutionError::InstanceNotFound { instance_id } => {
                format!("Instance not found: {}", instance_id)
            }
            RuntimeExecutionError::InstanceNotReady { instance_id } => {
                format!("Instance not ready: {}", instance_id)
            }
            RuntimeExecutionError::ExecutionTimeout { timeout_ms } => {
                format!("Execution timeout after {} ms", timeout_ms)
            }
            RuntimeExecutionError::ResourceLimitExceeded { resource, limit } => {
                format!("Resource limit exceeded: {} (limit: {})", resource, limit)
            }
            RuntimeExecutionError::ConfigurationError { message } => message.clone(),
            RuntimeExecutionError::RuntimeError { message } => message.clone(),
            RuntimeExecutionError::IoError { message } => message.clone(),
            RuntimeExecutionError::SerializationError { message } => message.clone(),
            RuntimeExecutionError::UnsupportedOperation {
                operation,
                runtime_type,
            } => format!(
                "Unsupported operation: {} for runtime: {}",
                operation, runtime_type
            ),
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod assignment_sync_tests;

mod task_sync;

#[cfg(test)]
pub(crate) mod task_sync_tests;
