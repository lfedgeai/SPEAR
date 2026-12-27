use std::sync::Arc;

use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const DEFAULT_MAX_SESSIONS_PER_TASK: usize = 256;
const DEFAULT_MAX_TRIGGERS_PER_TASK: usize = 1024;
const DEFAULT_MAX_SESSIONS_TOTAL: usize = 4096;
const DEFAULT_MAX_TRIGGERS_TOTAL: usize = 16384;

/// One paginated slice returned by the in-memory gateway runtime read model.
/// gateway runtime 内存读模型返回的一页分页结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayReadPage<T> {
    pub records: Vec<T>,
    pub next_page_token: Option<String>,
    pub has_more: bool,
    pub retention: GatewayRetentionSnapshot,
}

/// Retention visibility metadata for one gateway runtime query result.
/// 单次 gateway runtime 查询结果的保留期可见性元数据。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GatewayRetentionSnapshot {
    pub retention_limited: bool,
    pub evicted_before_created_at_ms: i64,
    pub retention_limit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GatewayReadCursor {
    created_at_ms: i64,
    record_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayReadPageTokenError {
    InvalidFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RetentionMarker {
    evicted_before_created_at_ms: i64,
    last_evicted_at_ms: i64,
}

impl GatewayReadCursor {
    /// Encode the stable descending pagination cursor as an opaque token.
    /// 将稳定的降序分页游标编码为一个不透明 token。
    fn encode(&self) -> String {
        format!("{}:{}", self.created_at_ms, self.record_id)
    }

    /// Decode a previously emitted pagination token back into its sort cursor.
    /// 将之前发出的分页 token 还原成排序游标。
    fn decode(token: &str) -> Result<Self, GatewayReadPageTokenError> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return Err(GatewayReadPageTokenError::InvalidFormat);
        }
        let (created_at_ms, record_id) = trimmed
            .split_once(':')
            .ok_or(GatewayReadPageTokenError::InvalidFormat)?;
        if record_id.is_empty() {
            return Err(GatewayReadPageTokenError::InvalidFormat);
        }
        let created_at_ms = created_at_ms
            .parse::<i64>()
            .map_err(|_| GatewayReadPageTokenError::InvalidFormat)?;
        Ok(Self {
            created_at_ms,
            record_id: record_id.to_string(),
        })
    }
}

/// Trigger source kinds currently recognized by the gateway control plane.
/// gateway 控制面当前识别的 Trigger 来源类型。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum TriggerSourceKind {
    Session,
    Schedule,
    Webhook,
    System,
}

impl TriggerSourceKind {
    /// Return the stable string form used by metadata and logs.
    /// 返回用于 metadata 和日志的稳定字符串形式。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Schedule => "schedule",
            Self::Webhook => "webhook",
            Self::System => "system",
        }
    }
}

/// Session lifecycle states recorded by the gateway.
/// gateway 记录的 session 生命周期状态。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum GatewaySessionStatus {
    Open,
    Closed,
}

impl GatewaySessionStatus {
    /// Stable string form used by read APIs and logs.
    /// 用于读接口和日志的稳定字符串形式。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }
}

/// Trigger lifecycle states recorded by the gateway.
/// gateway 记录的 trigger 生命周期状态。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum GatewayTriggerStatus {
    Pending,
    Submitted,
    Failed,
}

impl GatewayTriggerStatus {
    /// Stable string form used by read APIs and logs.
    /// 用于读接口和日志的稳定字符串形式。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Submitted => "submitted",
            Self::Failed => "failed",
        }
    }
}

/// Logical call kinds currently recognized by the gateway trigger model.
/// gateway trigger 模型当前识别的调用类型。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum GatewayTriggerCallKind {
    DefaultEntry,
    RemoteFunction,
}

impl GatewayTriggerCallKind {
    /// Stable string form used by read APIs, metadata, and logs.
    /// 用于读接口、metadata 与日志的稳定字符串形式。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DefaultEntry => "default_entry",
            Self::RemoteFunction => "remote_function",
        }
    }

    /// Infer the call kind from the effective function name.
    /// 根据最终生效的函数名推断调用类型。
    pub fn from_function_name(function_name: &str) -> Self {
        if function_name == crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME {
            Self::DefaultEntry
        } else {
            Self::RemoteFunction
        }
    }

    /// Whether this call kind requires an instance that has already completed boot/default entry.
    /// 该调用类型是否要求目标实例已经完成过 boot/默认入口。
    pub fn requires_bootstrapped_instance(self) -> bool {
        match self {
            Self::DefaultEntry => false,
            Self::RemoteFunction => true,
        }
    }
}

/// Shared failure classes surfaced by session admission, session close, and trigger outcomes.
/// session admission、session 关闭与 trigger outcome 共用的失败分类。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum GatewayFailureClass {
    ExecutionIndexError,
    NodeLookupError,
    NoIdleInstance,
    NoBootstrappedIdleInstance,
    NoReadyNode,
    InvokeFailed,
    ExecutionStartFailed,
    UpstreamUnavailable,
}

impl GatewayFailureClass {
    /// Stable string form used by logs, JSON payloads, and future read models.
    /// 用于日志、JSON 载荷与未来读模型的稳定字符串形式。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExecutionIndexError => "execution_index_error",
            Self::NodeLookupError => "node_lookup_error",
            Self::NoIdleInstance => "no_idle_instance",
            Self::NoBootstrappedIdleInstance => "no_bootstrapped_idle_instance",
            Self::NoReadyNode => "no_ready_node",
            Self::InvokeFailed => "invoke_failed",
            Self::ExecutionStartFailed => "execution_start_failed",
            Self::UpstreamUnavailable => "upstream_unavailable",
        }
    }
}

/// Explicit session record for the gateway-facing control plane.
/// 面向 gateway 控制面的显式 session 记录。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GatewaySessionRecord {
    pub session_id: String,
    pub task_id: String,
    pub endpoint: String,
    pub source: TriggerSourceKind,
    pub status: GatewaySessionStatus,
    pub failure_class: Option<GatewayFailureClass>,
    pub close_code: u16,
    pub close_reason: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub disconnected_at_ms: i64,
}

/// Explicit trigger record for the gateway-facing control plane.
/// 面向 gateway 控制面的显式 trigger 记录。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GatewayTriggerRecord {
    pub trigger_id: String,
    pub session_id: Option<String>,
    pub task_id: String,
    pub source: TriggerSourceKind,
    pub call_kind: GatewayTriggerCallKind,
    pub function_name: String,
    pub timeout_ms: i64,
    pub status: GatewayTriggerStatus,
    pub failure_class: Option<GatewayFailureClass>,
    pub execution_id: String,
    pub error_message: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

/// Minimal in-process Session/Trigger store for the HTTP gateway.
/// HTTP gateway 侧最小可用的进程内 Session/Trigger 存储。
/// Explicit retention limits for the bounded gateway Session/Trigger read model.
/// gateway Session/Trigger 有界读模型的显式保留上界。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SessionTriggerStoreLimits {
    pub max_sessions_per_task: usize,
    pub max_triggers_per_task: usize,
    pub max_sessions_total: usize,
    pub max_triggers_total: usize,
}

impl Default for SessionTriggerStoreLimits {
    fn default() -> Self {
        Self {
            max_sessions_per_task: DEFAULT_MAX_SESSIONS_PER_TASK,
            max_triggers_per_task: DEFAULT_MAX_TRIGGERS_PER_TASK,
            max_sessions_total: DEFAULT_MAX_SESSIONS_TOTAL,
            max_triggers_total: DEFAULT_MAX_TRIGGERS_TOTAL,
        }
    }
}

impl SessionTriggerStoreLimits {
    /// Normalize limits so the store always stays bounded and global caps never become
    /// smaller than the corresponding per-task caps.
    /// 规范化上界，保证存储始终有界，并且全局上界不会小于对应的任务级上界。
    pub fn normalized(self) -> Self {
        let max_sessions_per_task = self.max_sessions_per_task.max(1);
        let max_triggers_per_task = self.max_triggers_per_task.max(1);
        let max_sessions_total = self.max_sessions_total.max(max_sessions_per_task);
        let max_triggers_total = self.max_triggers_total.max(max_triggers_per_task);

        Self {
            max_sessions_per_task,
            max_triggers_per_task,
            max_sessions_total,
            max_triggers_total,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SessionTriggerStore {
    sessions: Arc<DashMap<String, GatewaySessionRecord>>,
    triggers: Arc<DashMap<String, GatewayTriggerRecord>>,
    session_retention_markers: Arc<DashMap<String, RetentionMarker>>,
    trigger_retention_markers: Arc<DashMap<String, RetentionMarker>>,
    limits: SessionTriggerStoreLimits,
}

impl Default for SessionTriggerStore {
    fn default() -> Self {
        Self::with_limits(SessionTriggerStoreLimits::default())
    }
}

impl SessionTriggerStore {
    /// Create a bounded in-process store with explicit retention limits.
    /// 创建一个带显式保留上界的进程内存储。
    pub fn with_limits(limits: SessionTriggerStoreLimits) -> Self {
        Self {
            sessions: Arc::new(DashMap::new()),
            triggers: Arc::new(DashMap::new()),
            session_retention_markers: Arc::new(DashMap::new()),
            trigger_retention_markers: Arc::new(DashMap::new()),
            limits: limits.normalized(),
        }
    }

    /// Return the effective normalized limits currently enforced by the store.
    /// 返回当前存储实际生效的规范化上界。
    pub fn limits(&self) -> SessionTriggerStoreLimits {
        self.limits
    }

    /// Create and register a new open session record.
    /// 创建并注册一个新的打开态 session 记录。
    pub fn create_session(
        &self,
        task_id: &str,
        endpoint: &str,
        source: TriggerSourceKind,
    ) -> GatewaySessionRecord {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let record = GatewaySessionRecord {
            session_id: Uuid::new_v4().to_string(),
            task_id: task_id.to_string(),
            endpoint: endpoint.to_string(),
            source,
            status: GatewaySessionStatus::Open,
            failure_class: None,
            close_code: 0,
            close_reason: String::new(),
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            disconnected_at_ms: 0,
        };
        self.sessions
            .insert(record.session_id.clone(), record.clone());
        self.prune_sessions_for_task(task_id);
        self.prune_sessions_global();
        record
    }

    /// Mark an existing session as closed and refresh timestamps.
    /// 将已有 session 标记为关闭，并刷新时间戳。
    pub fn close_session(&self, session_id: &str) {
        let now_ms = chrono::Utc::now().timestamp_millis();
        if let Some(mut record) = self.sessions.get_mut(session_id) {
            record.status = GatewaySessionStatus::Closed;
            record.updated_at_ms = now_ms;
            record.disconnected_at_ms = now_ms;
        }
    }

    /// Close an existing session with a structured failure class and WebSocket close details.
    /// 使用结构化失败分类和 WebSocket 关闭细节关闭已有 session。
    pub fn close_session_with_failure(
        &self,
        session_id: &str,
        failure_class: GatewayFailureClass,
        close_code: u16,
        close_reason: &str,
    ) {
        let now_ms = chrono::Utc::now().timestamp_millis();
        if let Some(mut record) = self.sessions.get_mut(session_id) {
            record.status = GatewaySessionStatus::Closed;
            record.failure_class = Some(failure_class);
            record.close_code = close_code;
            record.close_reason = close_reason.to_string();
            record.updated_at_ms = now_ms;
            record.disconnected_at_ms = now_ms;
        }
    }

    /// Create a pending trigger, optionally attached to an existing session.
    /// 创建一个待提交的 trigger，并可选绑定到已有 session。
    pub fn create_trigger(
        &self,
        session_id: Option<&str>,
        task_id: &str,
        source: TriggerSourceKind,
        call_kind: GatewayTriggerCallKind,
        function_name: &str,
        timeout_ms: i64,
    ) -> GatewayTriggerRecord {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let record = GatewayTriggerRecord {
            trigger_id: Uuid::new_v4().to_string(),
            session_id: session_id.map(str::to_string),
            task_id: task_id.to_string(),
            source,
            call_kind,
            function_name: function_name.to_string(),
            timeout_ms,
            status: GatewayTriggerStatus::Pending,
            failure_class: None,
            execution_id: String::new(),
            error_message: String::new(),
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        };
        self.triggers
            .insert(record.trigger_id.clone(), record.clone());
        if let Some(session_id) = session_id {
            if let Some(mut session) = self.sessions.get_mut(session_id) {
                session.updated_at_ms = now_ms;
            }
        }
        self.prune_triggers_for_task(task_id);
        self.prune_triggers_global();
        record
    }

    /// Bind a submitted trigger to the execution that now carries the Run.
    /// 将已提交 trigger 绑定到当前承载 Run 的 execution。
    pub fn mark_trigger_submitted(&self, trigger_id: &str, execution_id: &str) {
        let now_ms = chrono::Utc::now().timestamp_millis();
        if let Some(mut record) = self.triggers.get_mut(trigger_id) {
            record.status = GatewayTriggerStatus::Submitted;
            record.failure_class = None;
            record.execution_id = execution_id.to_string();
            record.error_message.clear();
            record.updated_at_ms = now_ms;
        }
    }

    /// Mark a trigger as failed with a shared failure class and the last surfaced error message.
    /// 使用共享失败分类和最后一次暴露出的错误信息将 trigger 标记为失败。
    pub fn mark_trigger_failed(
        &self,
        trigger_id: &str,
        failure_class: GatewayFailureClass,
        error_message: &str,
    ) {
        let now_ms = chrono::Utc::now().timestamp_millis();
        if let Some(mut record) = self.triggers.get_mut(trigger_id) {
            record.status = GatewayTriggerStatus::Failed;
            record.failure_class = Some(failure_class);
            record.error_message = error_message.to_string();
            record.updated_at_ms = now_ms;
        }
    }

    /// Load a session snapshot for tests or future read APIs.
    /// 读取 session 快照，供测试或未来读接口使用。
    pub fn get_session(&self, session_id: &str) -> Option<GatewaySessionRecord> {
        self.sessions.get(session_id).map(|record| record.clone())
    }

    /// Load a trigger snapshot for tests or future read APIs.
    /// 读取 trigger 快照，供测试或未来读接口使用。
    pub fn get_trigger(&self, trigger_id: &str) -> Option<GatewayTriggerRecord> {
        self.triggers.get(trigger_id).map(|record| record.clone())
    }

    /// List session snapshots for one task, newest first, with optional endpoint/status filters.
    /// 列出某个任务的 session 快照，按新到旧排序，并支持 endpoint/status 可选过滤。
    pub fn list_sessions_for_task(
        &self,
        task_id: &str,
        endpoint: Option<&str>,
        status: Option<GatewaySessionStatus>,
        limit: usize,
        page_token: Option<&str>,
    ) -> Result<GatewayReadPage<GatewaySessionRecord>, GatewayReadPageTokenError> {
        let mut records: Vec<_> = self
            .sessions
            .iter()
            .filter_map(|entry| {
                let record = entry.value();
                if record.task_id != task_id {
                    return None;
                }
                if let Some(expected_endpoint) = endpoint {
                    if record.endpoint != expected_endpoint {
                        return None;
                    }
                }
                if let Some(expected_status) = status {
                    if record.status != expected_status {
                        return None;
                    }
                }
                Some(record.clone())
            })
            .collect();
        records.sort_by(compare_session_records_desc);
        let retention = self.session_retention_snapshot(task_id);
        paginate_gateway_records(
            records,
            limit,
            page_token,
            session_cursor_from_record,
            session_record_is_after_cursor,
            retention,
        )
    }

    /// List trigger snapshots for one task, newest first, with optional session/status filters.
    /// 列出某个任务的 trigger 快照，按新到旧排序，并支持 session/status 可选过滤。
    pub fn list_triggers_for_task(
        &self,
        task_id: &str,
        session_id: Option<&str>,
        status: Option<GatewayTriggerStatus>,
        limit: usize,
        page_token: Option<&str>,
    ) -> Result<GatewayReadPage<GatewayTriggerRecord>, GatewayReadPageTokenError> {
        let mut records: Vec<_> = self
            .triggers
            .iter()
            .filter_map(|entry| {
                let record = entry.value();
                if record.task_id != task_id {
                    return None;
                }
                if let Some(expected_session_id) = session_id {
                    if record.session_id.as_deref() != Some(expected_session_id) {
                        return None;
                    }
                }
                if let Some(expected_status) = status {
                    if record.status != expected_status {
                        return None;
                    }
                }
                Some(record.clone())
            })
            .collect();
        records.sort_by(compare_trigger_records_desc);
        let retention = self.trigger_retention_snapshot(task_id);
        paginate_gateway_records(
            records,
            limit,
            page_token,
            trigger_cursor_from_record,
            trigger_record_is_after_cursor,
            retention,
        )
    }

    /// Prefer evicting closed sessions first so open sessions remain readable while bounding
    /// memory growth.
    /// 为了限制内存增长，优先淘汰已关闭 session，尽量保留仍然打开的 session 供查询。
    fn prune_sessions_for_task(&self, task_id: &str) {
        self.prune_sessions_matching(Some(task_id), self.limits.max_sessions_per_task);
    }

    /// Keep the total in-memory session read model bounded even across many tasks.
    /// 即使跨很多任务，也保持内存中的 session 读模型总量有上界。
    fn prune_sessions_global(&self) {
        self.prune_sessions_matching(None, self.limits.max_sessions_total);
    }

    fn prune_sessions_matching(&self, task_id: Option<&str>, max_records: usize) {
        let mut candidates: Vec<_> = self
            .sessions
            .iter()
            .filter_map(|entry| {
                let record = entry.value();
                if task_id.is_some() && record.task_id != task_id.unwrap() {
                    return None;
                }
                Some((
                    record.session_id.clone(),
                    session_eviction_rank(record),
                    record.created_at_ms,
                ))
            })
            .collect();
        if candidates.len() <= max_records {
            return;
        }
        let remove_count = candidates.len() - max_records;
        candidates.sort_by(|left, right| {
            left.1
                .cmp(&right.1)
                .then_with(|| left.2.cmp(&right.2))
                .then_with(|| left.0.cmp(&right.0))
        });
        let now_ms = chrono::Utc::now().timestamp_millis();
        for (session_id, _, _) in candidates.into_iter().take(remove_count) {
            if let Some((_, removed)) = self.sessions.remove(&session_id) {
                self.record_session_retention(&removed.task_id, removed.created_at_ms, now_ms);
            }
        }
    }

    /// Prefer evicting terminal trigger records first so active/pending triggers remain visible
    /// while the in-memory store stays bounded.
    /// 为了让内存存储保持有界，优先淘汰终态 trigger，尽量保留活跃/待提交 trigger。
    fn prune_triggers_for_task(&self, task_id: &str) {
        self.prune_triggers_matching(Some(task_id), self.limits.max_triggers_per_task);
    }

    /// Keep the total in-memory trigger read model bounded across the whole process.
    /// 在整个进程范围内保持 trigger 读模型总量有上界。
    fn prune_triggers_global(&self) {
        self.prune_triggers_matching(None, self.limits.max_triggers_total);
    }

    fn prune_triggers_matching(&self, task_id: Option<&str>, max_records: usize) {
        let mut candidates: Vec<_> = self
            .triggers
            .iter()
            .filter_map(|entry| {
                let record = entry.value();
                if task_id.is_some() && record.task_id != task_id.unwrap() {
                    return None;
                }
                Some((
                    record.trigger_id.clone(),
                    trigger_eviction_rank(record),
                    record.created_at_ms,
                ))
            })
            .collect();
        if candidates.len() <= max_records {
            return;
        }
        let remove_count = candidates.len() - max_records;
        candidates.sort_by(|left, right| {
            left.1
                .cmp(&right.1)
                .then_with(|| left.2.cmp(&right.2))
                .then_with(|| left.0.cmp(&right.0))
        });
        let now_ms = chrono::Utc::now().timestamp_millis();
        for (trigger_id, _, _) in candidates.into_iter().take(remove_count) {
            if let Some((_, removed)) = self.triggers.remove(&trigger_id) {
                self.record_trigger_retention(&removed.task_id, removed.created_at_ms, now_ms);
            }
        }
    }

    fn session_retention_snapshot(&self, task_id: &str) -> GatewayRetentionSnapshot {
        let marker = self
            .session_retention_markers
            .get(task_id)
            .map(|entry| *entry.value());
        GatewayRetentionSnapshot {
            retention_limited: marker.is_some(),
            evicted_before_created_at_ms: marker
                .map(|value| value.evicted_before_created_at_ms)
                .unwrap_or(0),
            retention_limit: self.limits.max_sessions_per_task,
        }
    }

    fn trigger_retention_snapshot(&self, task_id: &str) -> GatewayRetentionSnapshot {
        let marker = self
            .trigger_retention_markers
            .get(task_id)
            .map(|entry| *entry.value());
        GatewayRetentionSnapshot {
            retention_limited: marker.is_some(),
            evicted_before_created_at_ms: marker
                .map(|value| value.evicted_before_created_at_ms)
                .unwrap_or(0),
            retention_limit: self.limits.max_triggers_per_task,
        }
    }

    fn record_session_retention(&self, task_id: &str, created_at_ms: i64, now_ms: i64) {
        record_retention_marker(
            &self.session_retention_markers,
            task_id,
            created_at_ms,
            now_ms,
            self.limits.max_sessions_total,
        );
    }

    fn record_trigger_retention(&self, task_id: &str, created_at_ms: i64, now_ms: i64) {
        record_retention_marker(
            &self.trigger_retention_markers,
            task_id,
            created_at_ms,
            now_ms,
            self.limits.max_triggers_total,
        );
    }
}

fn session_eviction_rank(record: &GatewaySessionRecord) -> u8 {
    match record.status {
        GatewaySessionStatus::Closed => 0,
        GatewaySessionStatus::Open => 1,
    }
}

fn trigger_eviction_rank(record: &GatewayTriggerRecord) -> u8 {
    match record.status {
        GatewayTriggerStatus::Failed | GatewayTriggerStatus::Submitted => 0,
        GatewayTriggerStatus::Pending => 1,
    }
}

fn compare_session_records_desc(
    left: &GatewaySessionRecord,
    right: &GatewaySessionRecord,
) -> std::cmp::Ordering {
    right
        .created_at_ms
        .cmp(&left.created_at_ms)
        .then_with(|| right.session_id.cmp(&left.session_id))
}

fn compare_trigger_records_desc(
    left: &GatewayTriggerRecord,
    right: &GatewayTriggerRecord,
) -> std::cmp::Ordering {
    right
        .created_at_ms
        .cmp(&left.created_at_ms)
        .then_with(|| right.trigger_id.cmp(&left.trigger_id))
}

fn session_cursor_from_record(record: &GatewaySessionRecord) -> GatewayReadCursor {
    GatewayReadCursor {
        created_at_ms: record.created_at_ms,
        record_id: record.session_id.clone(),
    }
}

fn trigger_cursor_from_record(record: &GatewayTriggerRecord) -> GatewayReadCursor {
    GatewayReadCursor {
        created_at_ms: record.created_at_ms,
        record_id: record.trigger_id.clone(),
    }
}

fn session_record_is_after_cursor(
    record: &GatewaySessionRecord,
    cursor: &GatewayReadCursor,
) -> bool {
    record.created_at_ms < cursor.created_at_ms
        || (record.created_at_ms == cursor.created_at_ms && record.session_id < cursor.record_id)
}

fn trigger_record_is_after_cursor(
    record: &GatewayTriggerRecord,
    cursor: &GatewayReadCursor,
) -> bool {
    record.created_at_ms < cursor.created_at_ms
        || (record.created_at_ms == cursor.created_at_ms && record.trigger_id < cursor.record_id)
}

/// Apply stable descending cursor pagination on an already sorted gateway runtime record slice.
/// 对已经排好序的 gateway runtime 记录切片应用稳定的降序游标分页。
fn paginate_gateway_records<T>(
    records: Vec<T>,
    limit: usize,
    page_token: Option<&str>,
    cursor_from_record: impl Fn(&T) -> GatewayReadCursor,
    record_is_after_cursor: impl Fn(&T, &GatewayReadCursor) -> bool,
    retention: GatewayRetentionSnapshot,
) -> Result<GatewayReadPage<T>, GatewayReadPageTokenError> {
    let cursor = match page_token {
        Some(token) => Some(GatewayReadCursor::decode(token)?),
        None => None,
    };

    let mut paged_records = Vec::with_capacity(limit.min(records.len()));
    for record in records.into_iter() {
        if let Some(cursor) = &cursor {
            if !record_is_after_cursor(&record, cursor) {
                continue;
            }
        }
        paged_records.push(record);
    }

    let has_more = paged_records.len() > limit;
    if has_more {
        paged_records.truncate(limit);
    }
    let next_page_token = if has_more {
        paged_records
            .last()
            .map(|record| cursor_from_record(record).encode())
    } else {
        None
    };

    Ok(GatewayReadPage {
        records: paged_records,
        next_page_token,
        has_more,
        retention,
    })
}

/// Record one task-scoped retention watermark while keeping the watermark map itself bounded.
/// 记录任务级 retention watermark，并同时保证这张 watermark 表自身仍然有界。
fn record_retention_marker(
    markers: &DashMap<String, RetentionMarker>,
    task_id: &str,
    created_at_ms: i64,
    now_ms: i64,
    max_markers: usize,
) {
    markers
        .entry(task_id.to_string())
        .and_modify(|marker| {
            marker.evicted_before_created_at_ms =
                marker.evicted_before_created_at_ms.max(created_at_ms);
            marker.last_evicted_at_ms = now_ms;
        })
        .or_insert(RetentionMarker {
            evicted_before_created_at_ms: created_at_ms,
            last_evicted_at_ms: now_ms,
        });

    if markers.len() <= max_markers {
        return;
    }

    let mut candidates: Vec<_> = markers
        .iter()
        .map(|entry| (entry.key().clone(), entry.value().last_evicted_at_ms))
        .collect();
    candidates.sort_by_key(|(_, last_evicted_at_ms)| *last_evicted_at_ms);
    let remove_count = markers.len() - max_markers;
    for (task_id, _) in candidates.into_iter().take(remove_count) {
        markers.remove(&task_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_lifecycle_is_recorded_explicitly() {
        let store = SessionTriggerStore::default();
        let session = store.create_session("task-1", "demo-agent", TriggerSourceKind::Session);
        assert_eq!(session.status, GatewaySessionStatus::Open);
        assert_eq!(session.disconnected_at_ms, 0);
        assert_eq!(session.failure_class, None);

        store.close_session(&session.session_id);
        let stored = store
            .get_session(&session.session_id)
            .expect("session must exist");
        assert_eq!(stored.status, GatewaySessionStatus::Closed);
        assert!(stored.disconnected_at_ms > 0);
        assert_eq!(stored.failure_class, None);
    }

    #[test]
    fn session_failure_outcome_is_recorded_explicitly() {
        let store = SessionTriggerStore::default();
        let session = store.create_session("task-1", "demo-agent", TriggerSourceKind::Session);

        store.close_session_with_failure(
            &session.session_id,
            GatewayFailureClass::UpstreamUnavailable,
            1013,
            "upstream unavailable",
        );
        let stored = store
            .get_session(&session.session_id)
            .expect("session must exist");
        assert_eq!(stored.status, GatewaySessionStatus::Closed);
        assert_eq!(
            stored.failure_class,
            Some(GatewayFailureClass::UpstreamUnavailable)
        );
        assert_eq!(stored.close_code, 1013);
        assert_eq!(stored.close_reason, "upstream unavailable");
    }

    #[test]
    fn trigger_lifecycle_records_submission_and_failure() {
        let store = SessionTriggerStore::default();
        let session = store.create_session("task-1", "demo-agent", TriggerSourceKind::Session);
        let trigger = store.create_trigger(
            Some(&session.session_id),
            "task-1",
            TriggerSourceKind::Session,
            GatewayTriggerCallKind::DefaultEntry,
            crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME,
            0,
        );
        assert_eq!(trigger.status, GatewayTriggerStatus::Pending);
        assert_eq!(trigger.call_kind, GatewayTriggerCallKind::DefaultEntry);

        store.mark_trigger_submitted(&trigger.trigger_id, "exe-1");
        let submitted = store
            .get_trigger(&trigger.trigger_id)
            .expect("trigger must exist");
        assert_eq!(submitted.status, GatewayTriggerStatus::Submitted);
        assert_eq!(submitted.execution_id, "exe-1");

        store.mark_trigger_failed(
            &trigger.trigger_id,
            GatewayFailureClass::UpstreamUnavailable,
            "upstream failed",
        );
        let failed = store
            .get_trigger(&trigger.trigger_id)
            .expect("trigger must exist");
        assert_eq!(failed.status, GatewayTriggerStatus::Failed);
        assert_eq!(
            failed.failure_class,
            Some(GatewayFailureClass::UpstreamUnavailable)
        );
        assert_eq!(failed.error_message, "upstream failed");
    }

    #[test]
    fn list_sessions_for_task_applies_filters_and_limit() {
        let store = SessionTriggerStore::default();
        let session_a = store.create_session("task-1", "demo-a", TriggerSourceKind::Session);
        let _session_b = store.create_session("task-1", "demo-b", TriggerSourceKind::Session);
        let _session_c = store.create_session("task-2", "demo-a", TriggerSourceKind::Session);
        store.close_session(&session_a.session_id);

        let closed = store
            .list_sessions_for_task(
                "task-1",
                Some("demo-a"),
                Some(GatewaySessionStatus::Closed),
                10,
                None,
            )
            .expect("filtered list should succeed");
        assert_eq!(closed.records.len(), 1);
        assert_eq!(closed.records[0].session_id, session_a.session_id);
        assert!(!closed.has_more);
        assert!(!closed.retention.retention_limited);

        let limited = store
            .list_sessions_for_task("task-1", None, None, 1, None)
            .expect("limited list should succeed");
        assert_eq!(limited.records.len(), 1);
        assert_eq!(limited.records[0].task_id, "task-1");
        assert!(limited.has_more);
        assert!(limited.next_page_token.is_some());
        assert_eq!(
            limited.retention.retention_limit,
            DEFAULT_MAX_SESSIONS_PER_TASK
        );
    }

    #[test]
    fn list_triggers_for_task_applies_filters_and_limit() {
        let store = SessionTriggerStore::default();
        let session_a = store.create_session("task-1", "demo-a", TriggerSourceKind::Session);
        let session_b = store.create_session("task-1", "demo-b", TriggerSourceKind::Session);
        let trigger_a = store.create_trigger(
            Some(&session_a.session_id),
            "task-1",
            TriggerSourceKind::Session,
            GatewayTriggerCallKind::DefaultEntry,
            crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME,
            0,
        );
        let trigger_b = store.create_trigger(
            Some(&session_b.session_id),
            "task-1",
            TriggerSourceKind::Session,
            GatewayTriggerCallKind::DefaultEntry,
            crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME,
            0,
        );
        let _trigger_c = store.create_trigger(
            Some(&session_b.session_id),
            "task-2",
            TriggerSourceKind::Session,
            GatewayTriggerCallKind::DefaultEntry,
            crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME,
            0,
        );
        store.mark_trigger_failed(
            &trigger_a.trigger_id,
            GatewayFailureClass::NoIdleInstance,
            "no idle instance",
        );
        store.mark_trigger_submitted(&trigger_b.trigger_id, "exe-2");

        let failed = store
            .list_triggers_for_task(
                "task-1",
                Some(&session_a.session_id),
                Some(GatewayTriggerStatus::Failed),
                10,
                None,
            )
            .expect("filtered trigger list should succeed");
        assert_eq!(failed.records.len(), 1);
        assert_eq!(failed.records[0].trigger_id, trigger_a.trigger_id);
        assert!(!failed.has_more);
        assert!(!failed.retention.retention_limited);

        let limited = store
            .list_triggers_for_task("task-1", None, None, 1, None)
            .expect("limited trigger list should succeed");
        assert_eq!(limited.records.len(), 1);
        assert_eq!(limited.records[0].task_id, "task-1");
        assert!(limited.has_more);
        assert!(limited.next_page_token.is_some());
        assert_eq!(
            limited.retention.retention_limit,
            DEFAULT_MAX_TRIGGERS_PER_TASK
        );
    }

    #[test]
    fn detached_trigger_can_exist_without_session() {
        let store = SessionTriggerStore::default();
        let trigger = store.create_trigger(
            None,
            "task-1",
            TriggerSourceKind::Schedule,
            GatewayTriggerCallKind::RemoteFunction,
            "handle_event",
            0,
        );
        let stored = store
            .get_trigger(&trigger.trigger_id)
            .expect("trigger must exist");
        assert_eq!(stored.session_id, None);
        assert_eq!(stored.source, TriggerSourceKind::Schedule);
        assert_eq!(stored.call_kind, GatewayTriggerCallKind::RemoteFunction);
        assert_eq!(stored.function_name, "handle_event");

        let listed = store
            .list_triggers_for_task("task-1", None, None, 10, None)
            .expect("detached trigger list should succeed");
        assert_eq!(listed.records.len(), 1);
        assert_eq!(listed.records[0].trigger_id, trigger.trigger_id);
    }

    #[test]
    fn session_list_pagination_uses_stable_descending_cursor() {
        let store = SessionTriggerStore::default();
        let first = store.create_session("task-1", "demo-a", TriggerSourceKind::Session);
        std::thread::sleep(std::time::Duration::from_millis(1));
        let second = store.create_session("task-1", "demo-a", TriggerSourceKind::Session);

        let first_page = store
            .list_sessions_for_task("task-1", Some("demo-a"), None, 1, None)
            .expect("first page should succeed");
        assert_eq!(first_page.records.len(), 1);
        assert_eq!(first_page.records[0].session_id, second.session_id);
        assert!(first_page.has_more);

        let second_page = store
            .list_sessions_for_task(
                "task-1",
                Some("demo-a"),
                None,
                1,
                first_page.next_page_token.as_deref(),
            )
            .expect("second page should succeed");
        assert_eq!(second_page.records.len(), 1);
        assert_eq!(second_page.records[0].session_id, first.session_id);
        assert!(!second_page.has_more);
        assert!(second_page.next_page_token.is_none());
    }

    #[test]
    fn trigger_list_rejects_invalid_page_token() {
        let store = SessionTriggerStore::default();
        let error = store
            .list_triggers_for_task("task-1", None, None, 10, Some("bad-token"))
            .expect_err("invalid token should fail");
        assert_eq!(error, GatewayReadPageTokenError::InvalidFormat);
    }

    #[test]
    fn session_retention_watermark_becomes_visible_after_eviction() {
        let store = SessionTriggerStore::with_limits(SessionTriggerStoreLimits {
            max_sessions_per_task: 1,
            max_triggers_per_task: DEFAULT_MAX_TRIGGERS_PER_TASK,
            max_sessions_total: DEFAULT_MAX_SESSIONS_TOTAL,
            max_triggers_total: DEFAULT_MAX_TRIGGERS_TOTAL,
        });
        let first = store.create_session("task-1", "demo-a", TriggerSourceKind::Session);
        std::thread::sleep(std::time::Duration::from_millis(1));
        let second = store.create_session("task-1", "demo-a", TriggerSourceKind::Session);

        let page = store
            .list_sessions_for_task("task-1", None, None, 10, None)
            .expect("list should succeed");
        assert_eq!(page.records.len(), 1);
        assert_eq!(page.records[0].session_id, second.session_id);
        assert!(page.retention.retention_limited);
        assert_eq!(
            page.retention.evicted_before_created_at_ms,
            first.created_at_ms
        );
        assert_eq!(page.retention.retention_limit, 1);
    }

    #[test]
    fn trigger_retention_watermark_becomes_visible_after_eviction() {
        let store = SessionTriggerStore::with_limits(SessionTriggerStoreLimits {
            max_sessions_per_task: DEFAULT_MAX_SESSIONS_PER_TASK,
            max_triggers_per_task: 1,
            max_sessions_total: DEFAULT_MAX_SESSIONS_TOTAL,
            max_triggers_total: DEFAULT_MAX_TRIGGERS_TOTAL,
        });
        let first = store.create_trigger(
            None,
            "task-1",
            TriggerSourceKind::Webhook,
            GatewayTriggerCallKind::RemoteFunction,
            "handle_event",
            0,
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
        let second = store.create_trigger(
            None,
            "task-1",
            TriggerSourceKind::Webhook,
            GatewayTriggerCallKind::RemoteFunction,
            "handle_event",
            0,
        );

        let page = store
            .list_triggers_for_task("task-1", None, None, 10, None)
            .expect("list should succeed");
        assert_eq!(page.records.len(), 1);
        assert_eq!(page.records[0].trigger_id, second.trigger_id);
        assert!(page.retention.retention_limited);
        assert_eq!(
            page.retention.evicted_before_created_at_ms,
            first.created_at_ms
        );
        assert_eq!(page.retention.retention_limit, 1);
    }

    #[test]
    fn remote_function_requires_bootstrapped_instance() {
        assert!(!GatewayTriggerCallKind::DefaultEntry.requires_bootstrapped_instance());
        assert!(GatewayTriggerCallKind::RemoteFunction.requires_bootstrapped_instance());
    }

    #[test]
    fn store_prunes_closed_sessions_before_open_ones() {
        let store = SessionTriggerStore::with_limits(SessionTriggerStoreLimits {
            max_sessions_per_task: 2,
            max_triggers_per_task: DEFAULT_MAX_TRIGGERS_PER_TASK,
            max_sessions_total: DEFAULT_MAX_SESSIONS_TOTAL,
            max_triggers_total: DEFAULT_MAX_TRIGGERS_TOTAL,
        });
        let session_a = store.create_session("task-1", "demo-a", TriggerSourceKind::Session);
        let session_b = store.create_session("task-1", "demo-b", TriggerSourceKind::Session);
        store.close_session(&session_a.session_id);
        let session_c = store.create_session("task-1", "demo-c", TriggerSourceKind::Session);

        assert!(store.get_session(&session_a.session_id).is_none());
        assert!(store.get_session(&session_b.session_id).is_some());
        assert!(store.get_session(&session_c.session_id).is_some());
    }

    #[test]
    fn store_prunes_terminal_triggers_before_pending_ones() {
        let store = SessionTriggerStore::with_limits(SessionTriggerStoreLimits {
            max_sessions_per_task: DEFAULT_MAX_SESSIONS_PER_TASK,
            max_triggers_per_task: 2,
            max_sessions_total: DEFAULT_MAX_SESSIONS_TOTAL,
            max_triggers_total: DEFAULT_MAX_TRIGGERS_TOTAL,
        });
        let first = store.create_trigger(
            None,
            "task-1",
            TriggerSourceKind::Webhook,
            GatewayTriggerCallKind::RemoteFunction,
            "handle_event",
            0,
        );
        store.mark_trigger_submitted(&first.trigger_id, "exe-1");
        let second = store.create_trigger(
            None,
            "task-1",
            TriggerSourceKind::Webhook,
            GatewayTriggerCallKind::RemoteFunction,
            "handle_event",
            0,
        );
        let third = store.create_trigger(
            None,
            "task-1",
            TriggerSourceKind::Webhook,
            GatewayTriggerCallKind::RemoteFunction,
            "handle_event",
            0,
        );

        assert!(store.get_trigger(&first.trigger_id).is_none());
        assert!(store.get_trigger(&second.trigger_id).is_some());
        assert!(store.get_trigger(&third.trigger_id).is_some());
    }

    #[test]
    fn store_normalizes_invalid_limits_before_enforcing_them() {
        let store = SessionTriggerStore::with_limits(SessionTriggerStoreLimits {
            max_sessions_per_task: 0,
            max_triggers_per_task: 0,
            max_sessions_total: 0,
            max_triggers_total: 0,
        });

        assert_eq!(
            store.limits(),
            SessionTriggerStoreLimits {
                max_sessions_per_task: 1,
                max_triggers_per_task: 1,
                max_sessions_total: 1,
                max_triggers_total: 1,
            }
        );
    }

    #[test]
    fn store_raises_global_limits_to_match_per_task_caps() {
        let store = SessionTriggerStore::with_limits(SessionTriggerStoreLimits {
            max_sessions_per_task: 8,
            max_triggers_per_task: 16,
            max_sessions_total: 2,
            max_triggers_total: 4,
        });

        assert_eq!(
            store.limits(),
            SessionTriggerStoreLimits {
                max_sessions_per_task: 8,
                max_triggers_per_task: 16,
                max_sessions_total: 8,
                max_triggers_total: 16,
            }
        );
    }
}
