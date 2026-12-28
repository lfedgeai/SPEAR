use std::{
    collections::HashMap,
    future::Future,
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use tokio::time::timeout;
use tonic::transport::Channel;

use crate::proto::sms::{
    execution_artifact_service_client::ExecutionArtifactServiceClient,
    execution_log_ingest_service_client::ExecutionLogIngestServiceClient,
    execution_registry_service_client::ExecutionRegistryServiceClient,
    global_settings_service_client::GlobalSettingsServiceClient,
    instance_registry_service_client::InstanceRegistryServiceClient,
    task_service_client::TaskServiceClient, CompleteTaskDeletionRequest, Execution,
    ExecutionLogLine, FinalizeExecutionLogsRequest, GetGlobalExecutionArchiveSettingsRequest,
    Instance, PutExecutionArtifactRequest, RetireInstanceRequest, TaskStatus,
    UpdateTaskResultRequest, UpdateTaskStatusRequest,
};
use crate::spearlet::config::SpearletConfig;

use super::{
    archive::{
        ArchiveAppendResult, ArchiveArtifact, ArchiveError, ArchiveLogLine, ExecutionArchiveWriter,
    },
    ExecutionError, ExecutionResult,
};

/// Bridge local runtime state to SMS control plane.
/// 将本地运行态桥接上报到 SMS 控制面。
#[derive(Debug, Clone)]
pub(super) struct SmsReporter {
    config: Arc<SpearletConfig>,
    channel: Option<Channel>,
    pending_stops: Arc<dashmap::DashMap<String, String>>,
    sequence: Arc<std::sync::atomic::AtomicU64>,
}

/// Execution archive writer backed by the existing SMS log ingest service.
/// 基于现有 SMS 日志摄取服务的 execution archive writer。
#[derive(Debug, Clone)]
pub(super) struct SmsExecutionArchiveWriter {
    config: Arc<SpearletConfig>,
    channel: Option<Channel>,
    execution_archive_settings_cache: Arc<tokio::sync::Mutex<ExecutionArchiveSettingsCache>>,
}

/// Cache for the global execution archive settings / 全局 execution archive 设置缓存
#[derive(Debug, Clone)]
struct ExecutionArchiveSettingsCache {
    /// Last known artifact upload switch / 最近一次已知的 artifact 上传开关
    execution_artifacts_enabled: bool,
    /// Last refresh instant used for TTL checks / 用于 TTL 判断的最近刷新时间
    refreshed_at: Option<Instant>,
}

impl Default for ExecutionArchiveSettingsCache {
    fn default() -> Self {
        Self {
            execution_artifacts_enabled: true,
            refreshed_at: None,
        }
    }
}

impl SmsReporter {
    /// Create a reporter from spearlet config and channel.
    /// 根据 spearlet 配置与 channel 创建上报器。
    pub(super) fn new(config: Arc<SpearletConfig>, channel: Option<Channel>) -> Self {
        Self {
            config,
            channel,
            pending_stops: Default::default(),
            sequence: Default::default(),
        }
    }

    fn channel(&self) -> Option<Channel> {
        self.channel.clone()
    }

    fn timeout_window(&self) -> Duration {
        Duration::from_millis(self.config.sms_connect_timeout_ms)
            .min(Duration::from_secs(5))
            .max(Duration::from_millis(1))
    }

    fn node_uuid(&self) -> String {
        self.config.compute_node_uuid()
    }

    /// Spawn a background SMS RPC if the control-plane channel is available.
    /// 如果控制面 channel 可用，则异步启动一个后台 SMS RPC。
    fn spawn_background_call<F, Fut>(&self, operation: F)
    where
        F: FnOnce(Channel, Duration) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let Some(channel) = self.channel() else {
            return;
        };
        let per_attempt = self.timeout_window();
        tokio::spawn(operation(channel, per_attempt));
    }

    /// Build an instance report payload for SMS.
    /// 为 SMS 构造实例上报载荷。
    fn build_instance_report(
        &self,
        task_id: String,
        instance_id: String,
        current_execution_id: String,
        ts_ms: i64,
        status: i32,
        bootstrapped: bool,
    ) -> Instance {
        Instance {
            instance_id,
            task_id,
            node_uuid: self.node_uuid(),
            status,
            created_at_ms: ts_ms,
            updated_at_ms: ts_ms,
            last_seen_ms: ts_ms,
            current_execution_id,
            metadata: HashMap::new(),
            bootstrapped,
        }
    }

    /// Build an execution report payload for SMS.
    /// 为 SMS 构造执行上报载荷。
    fn build_execution_report(
        &self,
        invocation_id: String,
        task_id: String,
        function_name: String,
        instance_id: String,
        execution_id: String,
        status: i32,
        started_at_ms: i64,
        completed_at_ms: i64,
        metadata: HashMap<String, String>,
    ) -> Execution {
        let updated_at_ms = if completed_at_ms > 0 {
            completed_at_ms
        } else {
            started_at_ms
        };
        Execution {
            execution_id,
            invocation_id,
            task_id,
            function_name,
            node_uuid: self.node_uuid(),
            instance_id,
            status,
            started_at_ms,
            completed_at_ms,
            log_ref: None,
            metadata,
            updated_at_ms,
        }
    }

    /// Build a task status update request for SMS.
    /// 为 SMS 构造 task 状态更新请求。
    fn build_update_task_status_request(
        &self,
        task_id: &str,
        status: TaskStatus,
        reason: Option<String>,
    ) -> UpdateTaskStatusRequest {
        UpdateTaskStatusRequest {
            task_id: task_id.to_string(),
            status: status as i32,
            node_uuid: self.node_uuid(),
            status_version: 0,
            updated_at: chrono::Utc::now().timestamp(),
            reason: reason.unwrap_or_default(),
        }
    }

    /// Build a task result update request for SMS.
    /// 为 SMS 构造 task 结果更新请求。
    fn build_update_task_result_request(
        &self,
        task_id: &str,
        result_uri: String,
        result_status: String,
        completed_at: i64,
        result_metadata: HashMap<String, String>,
    ) -> UpdateTaskResultRequest {
        UpdateTaskResultRequest {
            task_id: task_id.to_string(),
            result_uri,
            result_status,
            completed_at,
            result_metadata,
        }
    }

    /// Build a deletion-complete acknowledgement request for SMS.
    /// 为 SMS 构造删除完成确认请求。
    fn build_complete_task_deletion_request(&self, task_id: String) -> CompleteTaskDeletionRequest {
        CompleteTaskDeletionRequest { task_id }
    }

    /// Report instance state to SMS asynchronously.
    /// 异步向 SMS 上报实例状态。
    pub(super) fn report_instance(&self, source: &super::TaskInstance) {
        let sequence = self
            .sequence
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1;
        let current = source.current_execution_id();
        let status = super::sms_status_adapter::observed_instance_status_to_sms(
            &source.status(),
            current.is_some(),
        );
        if status == crate::proto::sms::InstanceStatus::Terminated {
            return;
        }
        let instance = self.build_instance_report(
            source.task_id().into(),
            source.id().into(),
            current.unwrap_or_default(),
            chrono::Utc::now().timestamp_millis(),
            status as i32,
            source.is_bootstrapped(),
        );
        self.spawn_background_call(move |channel, per_attempt| async move {
            let mut client = InstanceRegistryServiceClient::new(channel);
            let _ = timeout(
                per_attempt,
                client.report_instance(crate::proto::sms::InstanceObservation {
                    snapshot: Some(instance),
                    sequence,
                }),
            )
            .await;
        });
    }

    // Retry lost acknowledgements from the health loop, without holding runtime locks.
    // 由健康循环重试丢失的确认，不持有运行时锁。
    pub(super) fn remember_stop(&self, task: &str, id: &str) {
        self.pending_stops.insert(id.into(), task.into());
    }

    pub(super) async fn retry_stops(&self) {
        let pending: Vec<_> = self
            .pending_stops
            .iter()
            .map(|e| (e.key().clone(), e.value().clone()))
            .collect();
        for (id, task) in pending {
            self.confirm_stop(&task, &id).await;
        }
    }

    pub(super) async fn confirm_stop(&self, task: &str, id: &str) {
        use crate::proto::sms::RetirementOutcome::*;
        match self.send_stop(task, id).await {
            Ok(Applied | AlreadyRetired) => {
                self.pending_stops.remove(id);
            }
            Ok(OwnerConflict) => {
                tracing::error!(
                    instance_id = id,
                    task_id = task,
                    "retirement rejected: owner conflict; not retrying"
                );
                self.pending_stops.remove(id);
            }
            Ok(Unknown) => tracing::warn!(instance_id = id, "unrecognized retirement outcome"),
            Err(error) => {
                tracing::warn!(instance_id=id, %error, "retirement acknowledgement pending")
            }
        }
    }

    async fn send_stop(
        &self,
        task_id: &str,
        instance_id: &str,
    ) -> ExecutionResult<crate::proto::sms::RetirementOutcome> {
        let Some(channel) = self.channel() else {
            return Ok(crate::proto::sms::RetirementOutcome::Applied);
        };
        let req = RetireInstanceRequest {
            instance_id: instance_id.to_string(),
            task_id: task_id.to_string(),
            node_uuid: self.node_uuid(),
        };
        let per_attempt = self.timeout_window();
        let mut client = InstanceRegistryServiceClient::new(channel);
        let response = timeout(per_attempt, client.retire_instance(req))
            .await
            .map_err(|_| ExecutionError::RuntimeError {
                message: format!("RetireInstance timed out for instance {}", instance_id),
            })?
            .map_err(|e| ExecutionError::RuntimeError {
                message: format!(
                    "RetireInstance RPC failed for instance {}: {}",
                    instance_id, e
                ),
            })?;
        Ok(response.into_inner().outcome())
    }

    /// Report execution state to SMS asynchronously.
    /// 异步向 SMS 上报执行状态。
    pub(super) fn report_execution(
        &self,
        invocation_id: String,
        task_id: String,
        function_name: String,
        instance_id: String,
        execution_id: String,
        status: i32,
        started_at_ms: i64,
        completed_at_ms: i64,
        metadata: HashMap<String, String>,
    ) {
        let execution = self.build_execution_report(
            invocation_id,
            task_id,
            function_name,
            instance_id,
            execution_id,
            status,
            started_at_ms,
            completed_at_ms,
            metadata,
        );
        self.spawn_background_call(move |channel, per_attempt| async move {
            let mut client = ExecutionRegistryServiceClient::new(channel);
            let _ = timeout(per_attempt, client.report_execution(execution)).await;
        });
    }

    /// Publish task lifecycle status to SMS.
    /// 向 SMS 发布任务生命周期状态。
    pub(super) fn update_task_status(
        &self,
        task_id: &str,
        status: TaskStatus,
        reason: Option<String>,
    ) {
        let request = self.build_update_task_status_request(task_id, status, reason);
        self.spawn_background_call(move |channel, per_attempt| async move {
            let mut client = TaskServiceClient::new(channel);
            let _ = timeout(per_attempt, client.update_task_status(request)).await;
        });
    }

    /// Publish task result summary to SMS.
    /// 向 SMS 发布任务结果摘要。
    pub(super) fn update_task_result(
        &self,
        task_id: &str,
        result_uri: String,
        result_status: String,
        completed_at: i64,
        result_metadata: HashMap<String, String>,
    ) {
        let request = self.build_update_task_result_request(
            task_id,
            result_uri,
            result_status,
            completed_at,
            result_metadata,
        );
        self.spawn_background_call(move |channel, per_attempt| async move {
            let mut client = TaskServiceClient::new(channel);
            let _ = timeout(per_attempt, client.update_task_result(request)).await;
        });
    }

    /// Notify SMS that runtime cleanup for a task has completed.
    /// 通知 SMS 某个任务的运行态清理已经完成。
    pub(super) fn acknowledge_task_deletion(&self, task_id: String) {
        let request = self.build_complete_task_deletion_request(task_id);
        self.spawn_background_call(move |channel, per_attempt| async move {
            let mut client = TaskServiceClient::new(channel);
            let _ = timeout(per_attempt, client.complete_task_deletion(request)).await;
        });
    }
}

impl SmsExecutionArchiveWriter {
    /// Refresh TTL for the global archive settings / 全局 archive 设置的刷新 TTL
    const EXECUTION_ARCHIVE_SETTINGS_TTL: Duration = Duration::from_secs(5);

    /// Create an execution archive writer using the SMS log ingest backend.
    /// 使用 SMS 日志摄取后端创建 execution archive writer。
    pub(super) fn new(config: Arc<SpearletConfig>, channel: Option<Channel>) -> Self {
        Self {
            config,
            channel,
            execution_archive_settings_cache: Arc::new(tokio::sync::Mutex::new(
                ExecutionArchiveSettingsCache::default(),
            )),
        }
    }

    fn channel(&self) -> Option<Channel> {
        self.channel.clone()
    }

    fn timeout_window(&self) -> Duration {
        Duration::from_millis(self.config.sms_connect_timeout_ms)
            .min(Duration::from_secs(5))
            .max(Duration::from_millis(1))
    }

    /// Return whether execution artifacts are currently enabled globally.
    /// 返回当前全局 execution artifacts 是否启用。
    async fn execution_artifacts_enabled(&self) -> bool {
        let Some(channel) = self.channel() else {
            return true;
        };

        let mut cache = self.execution_archive_settings_cache.lock().await;
        let now = Instant::now();
        if cache
            .refreshed_at
            .map(|refreshed_at| {
                now.duration_since(refreshed_at) < Self::EXECUTION_ARCHIVE_SETTINGS_TTL
            })
            .unwrap_or(false)
        {
            return cache.execution_artifacts_enabled;
        }

        let mut client = GlobalSettingsServiceClient::new(channel);
        let request = tonic::Request::new(GetGlobalExecutionArchiveSettingsRequest {});
        match timeout(
            self.timeout_window(),
            client.get_global_execution_archive_settings(request),
        )
        .await
        {
            Ok(Ok(response)) => {
                if let Some(settings) = response.into_inner().settings {
                    cache.execution_artifacts_enabled = settings.execution_artifacts_enabled;
                }
            }
            Ok(Err(error)) => {
                tracing::warn!(
                    error = %error,
                    "failed to fetch global execution archive settings"
                );
            }
            Err(_) => {
                tracing::warn!("fetch global execution archive settings timed out");
            }
        }
        cache.refreshed_at = Some(now);
        cache.execution_artifacts_enabled
    }

    /// Convert archive log lines into the SMS RPC payload while allocating monotonic sequences.
    /// 将 archive 日志行转换为 SMS RPC 载荷，并分配单调递增序号。
    fn build_sms_log_lines(
        &self,
        next_seq: u64,
        lines: Vec<ArchiveLogLine>,
    ) -> (Vec<ExecutionLogLine>, u64) {
        let mut output_lines = Vec::with_capacity(lines.len());
        let mut next_seq_out = next_seq.max(1);
        for line in lines {
            let seq = next_seq_out;
            next_seq_out = next_seq_out.saturating_add(1);
            output_lines.push(ExecutionLogLine {
                ts_ms: line
                    .ts_ms
                    .unwrap_or_else(|| chrono::Utc::now().timestamp_millis() as u64),
                seq,
                stream: line.stream.unwrap_or_else(|| "stdout".to_string()),
                level: line.level.unwrap_or_else(|| "info".to_string()),
                message: line.message,
            });
        }
        (output_lines, next_seq_out)
    }
}

#[async_trait]
impl ExecutionArchiveWriter for SmsExecutionArchiveWriter {
    async fn append_logs(
        &self,
        execution_id: &str,
        next_seq: u64,
        lines: Vec<ArchiveLogLine>,
    ) -> Result<ArchiveAppendResult, ArchiveError> {
        if execution_id.trim().is_empty() || lines.is_empty() {
            return Ok(ArchiveAppendResult {
                acked_seq: next_seq.saturating_sub(1),
                next_seq: next_seq.max(1),
                truncated: false,
                accepted: 0,
            });
        }
        let Some(channel) = self.channel() else {
            return Ok(ArchiveAppendResult {
                acked_seq: next_seq.saturating_sub(1),
                next_seq: next_seq.max(1),
                truncated: false,
                accepted: 0,
            });
        };
        let mut client = ExecutionLogIngestServiceClient::new(channel);
        let (output_lines, local_next_seq) = self.build_sms_log_lines(next_seq, lines);
        let request = tonic::Request::new(crate::proto::sms::AppendExecutionLogsRequest {
            execution_id: execution_id.to_string(),
            lines: output_lines,
        });
        let response = timeout(self.timeout_window(), client.append_execution_logs(request))
            .await
            .map_err(|_| ArchiveError::Unavailable {
                message: "sms append_execution_logs timeout".to_string(),
            })?
            .map_err(|error| ArchiveError::Unavailable {
                message: error.to_string(),
            })?
            .into_inner();
        Ok(ArchiveAppendResult {
            acked_seq: response.acked_seq,
            next_seq: local_next_seq.max(response.next_seq),
            truncated: response.truncated,
            accepted: response.accepted,
        })
    }

    async fn put_artifact(
        &self,
        execution_id: &str,
        artifact: ArchiveArtifact,
    ) -> Result<(), ArchiveError> {
        if execution_id.trim().is_empty() || artifact.path.trim().is_empty() {
            return Ok(());
        }
        if !self.execution_artifacts_enabled().await {
            return Ok(());
        }
        let Some(channel) = self.channel() else {
            return Ok(());
        };
        let mut client = ExecutionArtifactServiceClient::new(channel);
        let request = tonic::Request::new(PutExecutionArtifactRequest {
            execution_id: execution_id.to_string(),
            path: artifact.path,
            content_type: artifact.content_type.unwrap_or_default(),
            content_encoding: artifact.content_encoding.unwrap_or_default(),
            metadata: artifact.metadata,
            body: artifact.body,
        });
        let _ = timeout(
            self.timeout_window(),
            client.put_execution_artifact(request),
        )
        .await
        .map_err(|_| ArchiveError::Unavailable {
            message: "sms put_execution_artifact timeout".to_string(),
        })?
        .map_err(|error| ArchiveError::Unavailable {
            message: error.to_string(),
        })?;
        Ok(())
    }

    async fn finalize(&self, execution_id: &str) -> Result<(), ArchiveError> {
        if execution_id.trim().is_empty() {
            return Ok(());
        }
        let Some(channel) = self.channel() else {
            return Ok(());
        };
        let mut client = ExecutionLogIngestServiceClient::new(channel);
        let request = tonic::Request::new(FinalizeExecutionLogsRequest {
            execution_id: execution_id.to_string(),
        });
        let _ = timeout(
            self.timeout_window(),
            client.finalize_execution_logs(request),
        )
        .await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    use super::*;
    use crate::proto::sms::{
        execution_artifact_service_server::ExecutionArtifactService as ExecutionArtifactServiceTrait,
        execution_artifact_service_server::ExecutionArtifactServiceServer,
        global_settings_service_server::GlobalSettingsService as GlobalSettingsServiceTrait,
        global_settings_service_server::GlobalSettingsServiceServer,
        DownloadExecutionArtifactRequest, DownloadExecutionArtifactResponse,
        GetExecutionArtifactRequest, GetExecutionArtifactResponse,
        GetGlobalExecutionArchiveSettingsRequest, GetGlobalExecutionArchiveSettingsResponse,
        GlobalExecutionArchiveSettings, ListExecutionArtifactsRequest,
        ListExecutionArtifactsResponse, PutExecutionArtifactResponse,
        UpdateGlobalExecutionArchiveSettingsRequest, UpdateGlobalExecutionArchiveSettingsResponse,
    };
    use tokio::net::TcpListener;
    use tokio_stream::wrappers::TcpListenerStream;
    use tokio_util::sync::CancellationToken;
    use tonic::transport::{Channel, Server};
    use tonic::{Request, Response, Status};

    fn reporter() -> SmsReporter {
        SmsReporter::new(Arc::new(SpearletConfig::default()), None)
    }

    fn archive_writer() -> SmsExecutionArchiveWriter {
        SmsExecutionArchiveWriter::new(Arc::new(SpearletConfig::default()), None)
    }

    // Lose the first ACK after committing the stop; retries must preserve the exact owner.
    // 模拟停机已提交但首次确认丢失；重试必须携带相同的所有者。
    #[tokio::test]
    async fn lost_retirement_ack_retries_the_same_owner_once() {
        use crate::proto::sms::{
            instance_registry_service_server::{
                InstanceRegistryService, InstanceRegistryServiceServer,
            },
            InstanceObservation, ReportInstanceResponse, RetireInstanceResponse, RetirementOutcome,
        };
        #[derive(Clone, Default)]
        struct Registry(Arc<parking_lot::Mutex<Vec<RetireInstanceRequest>>>);
        #[tonic::async_trait]
        impl InstanceRegistryService for Registry {
            async fn report_instance(
                &self,
                _: Request<InstanceObservation>,
            ) -> Result<Response<ReportInstanceResponse>, Status> {
                Err(Status::unimplemented("not used"))
            }
            async fn retire_instance(
                &self,
                request: Request<RetireInstanceRequest>,
            ) -> Result<Response<RetireInstanceResponse>, Status> {
                let mut calls = self.0.lock();
                calls.push(request.into_inner());
                if calls.len() == 1 {
                    return Err(Status::unavailable("ack lost"));
                }
                Ok(Response::new(RetireInstanceResponse {
                    outcome: RetirementOutcome::AlreadyRetired as i32,
                }))
            }
        }
        let registry = Registry::default();
        let service = InstanceRegistryServiceServer::new(registry.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(
            Server::builder()
                .add_service(service)
                .serve_with_incoming(TcpListenerStream::new(listener)),
        );
        let channel = Channel::from_shared(format!("http://{addr}"))
            .unwrap()
            .connect()
            .await
            .unwrap();
        let reporter = SmsReporter::new(Arc::new(SpearletConfig::default()), Some(channel));
        reporter.remember_stop("task", "instance");
        reporter.confirm_stop("task", "instance").await;
        assert!(reporter.pending_stops.contains_key("instance"));
        reporter.retry_stops().await;
        reporter.retry_stops().await;
        let expected = RetireInstanceRequest {
            task_id: "task".into(),
            instance_id: "instance".into(),
            node_uuid: reporter.node_uuid(),
        };
        assert_eq!(*registry.0.lock(), vec![expected.clone(), expected]);
        assert!(reporter.pending_stops.is_empty());
        server.abort();
    }

    #[test]
    fn build_execution_report_prefers_completion_time_for_updated_at() {
        let report = reporter().build_execution_report(
            "inv-1".to_string(),
            "task-1".to_string(),
            "main".to_string(),
            "inst-1".to_string(),
            "exec-1".to_string(),
            3,
            100,
            250,
            HashMap::new(),
        );

        assert_eq!(report.updated_at_ms, 250);
        assert_eq!(report.completed_at_ms, 250);
        assert_eq!(report.started_at_ms, 100);
    }

    #[test]
    fn build_task_status_request_includes_reason_and_node_uuid() {
        let request = reporter().build_update_task_status_request(
            "task-1",
            TaskStatus::Active,
            Some("instance initialized".to_string()),
        );

        assert_eq!(request.task_id, "task-1");
        assert_eq!(request.status, TaskStatus::Active as i32);
        assert_eq!(request.reason, "instance initialized");
        assert!(!request.node_uuid.is_empty());
    }

    #[test]
    fn build_complete_task_deletion_request_uses_task_only() {
        let request = reporter().build_complete_task_deletion_request("task-1".to_string());

        assert_eq!(request.task_id, "task-1");
    }

    #[test]
    fn build_sms_log_lines_allocates_monotonic_sequences() {
        let writer = archive_writer();
        let (lines, next_seq) = writer.build_sms_log_lines(
            4,
            vec![
                ArchiveLogLine {
                    ts_ms: Some(10),
                    stream: Some("system".to_string()),
                    level: Some("info".to_string()),
                    message: "a".to_string(),
                },
                ArchiveLogLine {
                    ts_ms: Some(11),
                    stream: Some("wasm".to_string()),
                    level: Some("warn".to_string()),
                    message: "b".to_string(),
                },
            ],
        );

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].seq, 4);
        assert_eq!(lines[1].seq, 5);
        assert_eq!(next_seq, 6);
    }

    #[tokio::test]
    async fn sms_archive_writer_accepts_noop_artifact_upload_without_channel() {
        archive_writer()
            .put_artifact(
                "exec-1",
                ArchiveArtifact {
                    path: "backend_calls/capture-1/semantic.json".to_string(),
                    content_type: Some("application/json".to_string()),
                    content_encoding: None,
                    metadata: HashMap::new(),
                    body: b"{}".to_vec(),
                },
            )
            .await
            .expect("artifact upload should be a no-op when SMS is disabled");
    }

    #[derive(Debug)]
    struct CountingArtifactService {
        uploads: Arc<AtomicUsize>,
    }

    #[tonic::async_trait]
    impl ExecutionArtifactServiceTrait for CountingArtifactService {
        async fn put_execution_artifact(
            &self,
            _request: Request<crate::proto::sms::PutExecutionArtifactRequest>,
        ) -> Result<Response<PutExecutionArtifactResponse>, Status> {
            self.uploads.fetch_add(1, Ordering::SeqCst);
            Ok(Response::new(PutExecutionArtifactResponse {
                accepted: true,
                artifact: None,
            }))
        }

        async fn list_execution_artifacts(
            &self,
            _request: Request<ListExecutionArtifactsRequest>,
        ) -> Result<Response<ListExecutionArtifactsResponse>, Status> {
            Err(Status::unimplemented("list not needed in test"))
        }

        async fn get_execution_artifact(
            &self,
            _request: Request<GetExecutionArtifactRequest>,
        ) -> Result<Response<GetExecutionArtifactResponse>, Status> {
            Err(Status::unimplemented("get not needed in test"))
        }

        async fn download_execution_artifact(
            &self,
            _request: Request<DownloadExecutionArtifactRequest>,
        ) -> Result<Response<DownloadExecutionArtifactResponse>, Status> {
            Err(Status::unimplemented("download not needed in test"))
        }
    }

    #[derive(Debug)]
    struct StaticGlobalSettingsService {
        execution_artifacts_enabled: bool,
    }

    #[tonic::async_trait]
    impl GlobalSettingsServiceTrait for StaticGlobalSettingsService {
        async fn get_global_execution_archive_settings(
            &self,
            _request: Request<GetGlobalExecutionArchiveSettingsRequest>,
        ) -> Result<Response<GetGlobalExecutionArchiveSettingsResponse>, Status> {
            Ok(Response::new(GetGlobalExecutionArchiveSettingsResponse {
                settings: Some(GlobalExecutionArchiveSettings {
                    execution_artifacts_enabled: self.execution_artifacts_enabled,
                    updated_at_ms: 1,
                }),
            }))
        }

        async fn update_global_execution_archive_settings(
            &self,
            _request: Request<UpdateGlobalExecutionArchiveSettingsRequest>,
        ) -> Result<Response<UpdateGlobalExecutionArchiveSettingsResponse>, Status> {
            Err(Status::unimplemented("update not needed in test"))
        }
    }

    #[tokio::test]
    async fn sms_archive_writer_skips_artifact_upload_when_globally_disabled() {
        let uploads = Arc::new(AtomicUsize::new(0));
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test grpc listener");
        let addr = listener.local_addr().expect("test grpc addr");
        let cancel = CancellationToken::new();
        let cancel_clone = cancel.clone();
        let artifact_service = CountingArtifactService {
            uploads: uploads.clone(),
        };
        let settings_service = StaticGlobalSettingsService {
            execution_artifacts_enabled: false,
        };
        tokio::spawn(async move {
            let _ = Server::builder()
                .add_service(ExecutionArtifactServiceServer::new(artifact_service))
                .add_service(GlobalSettingsServiceServer::new(settings_service))
                .serve_with_incoming_shutdown(
                    TcpListenerStream::new(listener),
                    cancel_clone.cancelled(),
                )
                .await;
        });

        let channel = Channel::from_shared(format!("http://{}", addr))
            .expect("grpc url")
            .connect()
            .await
            .expect("connect test grpc");
        let writer =
            SmsExecutionArchiveWriter::new(Arc::new(SpearletConfig::default()), Some(channel));
        writer
            .put_artifact(
                "exec-1",
                ArchiveArtifact {
                    path: "backend_calls/capture-1/semantic.json".to_string(),
                    content_type: Some("application/json".to_string()),
                    content_encoding: None,
                    metadata: HashMap::new(),
                    body: b"{}".to_vec(),
                },
            )
            .await
            .expect("artifact upload should skip cleanly");

        assert_eq!(uploads.load(Ordering::SeqCst), 0);
        cancel.cancel();
    }
}
