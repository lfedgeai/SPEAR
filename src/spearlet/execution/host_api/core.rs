#[cfg(not(test))]
use crate::spearlet::execution::ai::engine_holder::global as global_engine_holder;
use crate::spearlet::execution::ai::engine_holder::EngineHolder;
use crate::spearlet::execution::ai::router::Router;
use crate::spearlet::execution::ai::AiEngine;
use crate::spearlet::execution::archive::ExecutionArchiveWriter;
use crate::spearlet::execution::host_api::iface::{HttpCallResult, SpearHostApi};
use crate::spearlet::execution::hostcall::fd_table::FdTable;
use crate::spearlet::execution::ExecutionError;
use crate::spearlet::mcp::builtin::provider::{BuiltinMcpRegistry, BuiltinToolContext};
use crate::spearlet::mcp::registry_sync::{global_registry_cache, McpRegistryCache};
use crate::spearlet::mcp::task_subset::McpTaskPolicy;
use dashmap::DashMap;
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{debug, info, warn};

/// Shared mutable execution scope used by long-lived host API instances.
/// 供长生命周期 host API 实例复用的共享可变 execution scope。
#[derive(Clone, Debug, Default)]
pub struct HostExecutionScope {
    /// Execution id currently bound to this host API scope. / 当前绑定到该 host API scope 的 execution id。
    pub execution_id: Option<String>,
    /// Invocation resources are registered by ownership, not by descriptor kind.
    /// 调用资源按归属登记，而不是根据描述符种类推断。
    fd_table: Option<std::sync::Weak<FdTable>>,
    owned_fds: Vec<i32>,
    pub(super) tasks: crate::spearlet::execution::runtime::task_scope::HostTaskScope,
    /// Retain trusted ownership through cancellation / 取消后仍保留可信会话归属。
    pub(super) files: Option<crate::spearlet::task_files::TaskFilesClient>,
}

/// Drain local work before bounded remote abort; never publish during cleanup.
/// 排空本地任务后执行有界远端取消；清理绝不发布内容。
pub struct HostExecutionDrain {
    tasks: crate::spearlet::execution::runtime::task_scope::HostTaskScope,
    files: Option<crate::spearlet::task_files::TaskFilesClient>,
}

impl HostExecutionDrain {
    pub async fn shutdown(&self) {
        self.tasks.shutdown().await;
        if let Some(client) = &self.files {
            match tokio::time::timeout(std::time::Duration::from_secs(2), client.abort_owner())
                .await
            {
                Ok(Ok(())) => {}
                result => tracing::warn!(
                    ?result,
                    "ProjectFS owner cleanup incomplete; session expiry remains active"
                ),
            }
        }
    }
}

impl HostExecutionScope {
    /// Return cancelled work for draining after releasing the scope lock.
    /// 返回已取消的任务作用域，供释放 scope 锁后等待退出。
    pub fn finish(&mut self) -> HostExecutionDrain {
        let tasks = self.tasks.clone();
        tasks.cancel();
        if let Some(table) = self.fd_table.as_ref().and_then(std::sync::Weak::upgrade) {
            for fd in self.owned_fds.drain(..) {
                let _ = table.close(fd);
            }
        }
        self.execution_id = None;
        HostExecutionDrain {
            tasks,
            files: self.files.clone(),
        }
    }

    /// Reopening is explicit: teardown must not admit work from a late hostcall.
    /// 显式开启下一次调用，避免清理后接收迟到的 hostcall 工作。
    pub fn begin(&mut self, execution_id: Option<String>) {
        self.finish();
        self.tasks = Default::default();
        self.files = None;
        self.execution_id = execution_id;
    }
}

/// Shared handle for mutating one host execution scope across runtime and hostcalls.
/// 在运行时与 hostcall 之间共享同一份 host execution scope 的句柄。
pub type HostExecutionScopeHandle = Arc<RwLock<HostExecutionScope>>;

/// Allocate one fresh shared execution scope handle.
/// 分配一份新的共享 execution scope 句柄。
pub fn create_host_execution_scope_handle() -> HostExecutionScopeHandle {
    Arc::new(RwLock::new(HostExecutionScope::default()))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WasmLogEntry {
    pub seq: u64,
    pub ts_ms: u64,
    pub level: String,
    pub execution_id: Option<String>,
    pub task_id: Option<String>,
    pub instance_id: Option<String>,
    pub message: String,
}

#[derive(Debug)]
struct WasmLogRing {
    cap: usize,
    inner: Mutex<WasmLogRingInner>,
}

#[derive(Debug)]
struct WasmLogRingInner {
    next_seq: u64,
    buf: VecDeque<WasmLogEntry>,
}

impl WasmLogRing {
    fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            inner: Mutex::new(WasmLogRingInner {
                next_seq: 1,
                buf: VecDeque::new(),
            }),
        }
    }

    fn push(
        &self,
        ts_ms: u64,
        level: String,
        execution_id: Option<String>,
        task_id: Option<String>,
        instance_id: Option<String>,
        message: String,
    ) -> u64 {
        let msg_preview = if message.chars().count() > 200 {
            let mut s = message.chars().take(200).collect::<String>();
            s.push_str("...");
            s
        } else {
            message.clone()
        };

        let mut st = self.inner.lock();
        let seq = st.next_seq;
        st.next_seq = st.next_seq.wrapping_add(1);
        st.buf.push_back(WasmLogEntry {
            seq,
            ts_ms,
            level: level.clone(),
            execution_id: execution_id.clone(),
            task_id: task_id.clone(),
            instance_id: instance_id.clone(),
            message,
        });
        while st.buf.len() > self.cap {
            st.buf.pop_front();
        }
        debug!(
            seq = seq,
            ts_ms = ts_ms,
            level = %level,
            execution_id = execution_id.as_deref().unwrap_or(""),
            task_id = task_id.as_deref().unwrap_or(""),
            instance_id = instance_id.as_deref().unwrap_or(""),
            msg = %msg_preview,
            buf_len = st.buf.len(),
            cap = self.cap,
            next_seq = st.next_seq,
            "wasm_log_ring.push"
        );
        seq
    }

    fn read(&self, since_seq: Option<u64>, limit: usize) -> Vec<WasmLogEntry> {
        let st = self.inner.lock();
        let mut out = Vec::new();
        let limit = limit.max(1).min(self.cap);
        for e in st.buf.iter() {
            if since_seq.is_some_and(|s| e.seq <= s) {
                continue;
            }
            out.push(e.clone());
            if out.len() >= limit {
                break;
            }
        }
        let preview = out
            .iter()
            .take(10)
            .map(|e| {
                let msg = if e.message.chars().count() > 200 {
                    let mut s = e.message.chars().take(200).collect::<String>();
                    s.push_str("...");
                    s
                } else {
                    e.message.clone()
                };
                format!(
                    "seq={} exec={} level={} msg={}",
                    e.seq,
                    e.execution_id.as_deref().unwrap_or(""),
                    e.level,
                    msg
                )
            })
            .collect::<Vec<_>>();
        debug!(
            since_seq = since_seq.unwrap_or(0),
            limit = limit,
            out_len = out.len(),
            first_seq = out.first().map(|e| e.seq).unwrap_or(0),
            last_seq = out.last().map(|e| e.seq).unwrap_or(0),
            buf_len = st.buf.len(),
            cap = self.cap,
            next_seq = st.next_seq,
            preview = ?preview,
            "wasm_log_ring.read"
        );
        out
    }
}

static WASM_LOG_RINGS: OnceLock<DashMap<String, Arc<WasmLogRing>>> = OnceLock::new();

fn wasm_log_rings() -> &'static DashMap<String, Arc<WasmLogRing>> {
    WASM_LOG_RINGS.get_or_init(DashMap::new)
}

fn wasm_logs_key_for_execution(execution_id: &str) -> String {
    format!("exec:{}", execution_id)
}

pub fn get_wasm_logs_by_execution(
    execution_id: &str,
    since_seq: Option<u64>,
    limit: usize,
) -> Vec<WasmLogEntry> {
    let out = wasm_log_rings()
        .get(&wasm_logs_key_for_execution(execution_id))
        .map(|r| r.read(since_seq, limit))
        .unwrap_or_default();
    debug!(
        execution_id = %execution_id,
        since_seq = since_seq.unwrap_or(0),
        limit = limit,
        count = out.len(),
        logs = ?out,
        "get_wasm_logs_by_execution"
    );
    out
}

pub fn clear_wasm_logs_by_execution(execution_id: &str) {
    wasm_log_rings().remove(&wasm_logs_key_for_execution(execution_id));
}

#[derive(Clone, Debug)]
pub struct DefaultHostApi {
    pub(super) task_runtime: tokio::runtime::Handle,
    pub(super) instance_tasks: crate::spearlet::execution::runtime::task_scope::HostTaskScope,
    pub(super) runtime_config: super::super::runtime::RuntimeConfig,
    pub(super) fd_table: Arc<FdTable>,
    pub(super) ai_engine_holder: Arc<EngineHolder>,
    pub(super) mcp_registry: Option<Arc<McpRegistryCache>>,
    pub(super) builtin_mcp_registry: Arc<BuiltinMcpRegistry>,
    pub(super) task_id: Option<String>,
    pub(super) mcp_task_policy: Option<Arc<McpTaskPolicy>>,
    pub(super) instance_id: Option<String>,
    pub(super) execution_id: Option<String>,
    /// Shared dynamic execution scope for long-lived host API instances such as WasmEdge imports.
    /// 供 WasmEdge 这类长生命周期 import 复用的动态 execution scope。
    pub(super) execution_scope: HostExecutionScopeHandle,
    pub(super) archive_writer: Option<Arc<dyn ExecutionArchiveWriter>>,
    /// Execution-local artifact capture sequence allocator shared by cloned host APIs.
    /// 在克隆的 host API 之间共享的 execution 内 artifact capture 序号分配器。
    pub(super) artifact_capture_state: Arc<Mutex<ArtifactCaptureState>>,
    pub(super) execution_termination_requests: Arc<super::termination::TerminationRequestRegistry>,
    pub(super) instance_termination_requests: Arc<super::termination::TerminationRequestRegistry>,
}

/// Mutable capture-sequence state scoped to the current execution.
/// 绑定到当前 execution 的可变 capture 序号状态。
#[derive(Debug, Default)]
pub(super) struct ArtifactCaptureState {
    /// Execution id currently owning the sequence window. / 当前占用该序号窗口的 execution id。
    pub execution_id: Option<String>,
    /// Next capture sequence to allocate for that execution. / 为该 execution 分配的下一个 capture 序号。
    pub next_seq: u64,
}

impl DefaultHostApi {
    pub fn new(runtime_config: super::super::runtime::RuntimeConfig) -> Self {
        #[cfg(test)]
        let ai_engine_holder = {
            let (registry, policy) =
                crate::spearlet::execution::ai::router::builder::build_registry_from_runtime_config(
                    &runtime_config,
                );
            let grpc_filter_stream = runtime_config
                .spearlet_config
                .as_ref()
                .and_then(|cfg| {
                    cfg.ai.router_grpc_filter_stream.clone().map(|mut f| {
                        if f.enabled && f.addr.trim().is_empty() {
                            f.addr = cfg.sms_grpc_addr.clone();
                        }
                        f
                    })
                })
                .map(
                    crate::spearlet::execution::ai::router::grpc_filter_stream::RouterFilterStreamHub::init_global,
                )
                .or_else(crate::spearlet::execution::ai::router::grpc_filter_stream::RouterFilterStreamHub::global)
                .filter(|h| h.config.enabled);
            let router = Router::new_with_filter(registry, policy, grpc_filter_stream);
            let engine = Arc::new(AiEngine::new(router));
            Arc::new(EngineHolder::new(engine, 0))
        };

        #[cfg(not(test))]
        let ai_engine_holder = global_engine_holder().unwrap_or_else(|| {
            let (registry, policy) =
                crate::spearlet::execution::ai::router::builder::build_registry_from_runtime_config(
                    &runtime_config,
                );
            let grpc_filter_stream = runtime_config
                .spearlet_config
                .as_ref()
                .and_then(|cfg| {
                    cfg.ai.router_grpc_filter_stream.clone().map(|mut f| {
                        if f.enabled && f.addr.trim().is_empty() {
                            f.addr = cfg.sms_grpc_addr.clone();
                        }
                        f
                    })
                })
                .map(
                    crate::spearlet::execution::ai::router::grpc_filter_stream::RouterFilterStreamHub::init_global,
                )
                .or_else(crate::spearlet::execution::ai::router::grpc_filter_stream::RouterFilterStreamHub::global)
                .filter(|h| h.config.enabled);
            let router = Router::new_with_filter(registry, policy, grpc_filter_stream);
            let engine = Arc::new(AiEngine::new(router));
            Arc::new(EngineHolder::new(engine, 0))
        });

        let mcp_registry = runtime_config
            .spearlet_config
            .as_ref()
            .map(|_| global_registry_cache());
        let builtin_mcp_registry =
            Arc::new(BuiltinMcpRegistry::from_runtime_config(&runtime_config));
        let fd_table = Arc::new(FdTable::new(1000));
        let execution_scope = create_host_execution_scope_handle();
        execution_scope.write().fd_table = Some(Arc::downgrade(&fd_table));
        super::util::configure_host_runtime(super::util::HostRuntimeConfig {
            worker_threads: runtime_config
                .spearlet_config
                .as_ref()
                .map(|config| config.host_runtime_worker_threads)
                .unwrap_or_default(),
        });
        Self {
            task_runtime: super::util::host_runtime(),
            instance_tasks: Default::default(),
            runtime_config,
            fd_table,
            ai_engine_holder,
            mcp_registry,
            builtin_mcp_registry,
            task_id: None,
            mcp_task_policy: None,
            instance_id: None,
            execution_id: None,
            execution_scope,
            archive_writer: None,
            artifact_capture_state: Arc::new(Mutex::new(ArtifactCaptureState::default())),
            execution_termination_requests: super::termination::execution_termination_registry(),
            instance_termination_requests: super::termination::instance_termination_registry(),
        }
    }

    pub fn set_execution_id(&mut self, execution_id: Option<String>) {
        if self.execution_id != execution_id {
            let mut state = self.artifact_capture_state.lock();
            state.execution_id = execution_id.clone();
            state.next_seq = 1;
        }
        self.execution_id = execution_id;
    }

    /// Replace the shared execution scope used by cloned host APIs.
    /// 替换克隆 host API 之间共享的 execution scope。
    pub fn with_execution_scope(mut self, execution_scope: HostExecutionScopeHandle) -> Self {
        execution_scope.write().fd_table = Some(Arc::downgrade(&self.fd_table));
        self.execution_scope = execution_scope;
        self
    }

    /// Return the best available explicit execution id.
    /// 返回当前可见的显式 execution id。
    pub fn resolved_execution_id(&self) -> Option<String> {
        self.execution_id
            .clone()
            .or_else(|| self.execution_scope.read().execution_id.clone())
    }

    /// Update the shared execution scope used by long-lived host API instances.
    /// 更新长生命周期 host API 实例所使用的共享 execution scope。
    pub fn set_scoped_execution_id(&self, execution_id: Option<String>) {
        let mut scope = self.execution_scope.write();
        if scope.execution_id != execution_id || scope.tasks.is_closed() {
            scope.begin(execution_id);
        }
    }

    /// Return a cloneable handle to the shared execution scope.
    /// 返回可克隆的共享 execution scope 句柄。
    pub fn execution_scope_handle(&self) -> HostExecutionScopeHandle {
        self.execution_scope.clone()
    }

    /// Signal closure synchronously, including from a cancelled runtime waiter's Drop.
    /// 同步发出关闭信号，也可用于运行时等待方被取消时的 Drop。
    pub fn cancel(&self) {
        self.execution_scope.write().finish();
        self.fd_table.close_all();
        self.instance_tasks.cancel();
    }

    /// Used by per-invocation runtimes after VM return, trap or timeout.
    /// 单次调用运行时在 VM 返回、trap 或超时后调用。
    pub async fn shutdown(&self) {
        self.cancel();
        let drain = self.execution_scope.write().finish();
        drain.shutdown().await;
        self.instance_tasks.shutdown().await;
    }

    /// Allocate under the scope lock so cleanup cannot miss a newly owned descriptor.
    /// 在 scope 锁内分配，确保清理不会遗漏新归属的描述符。
    pub(super) fn alloc_execution_fd(
        &self,
        entry: crate::spearlet::execution::hostcall::types::FdEntry,
    ) -> Result<i32, i32> {
        let mut scope = self.execution_scope.write();
        if scope.tasks.is_closed() {
            return Err(-libc::ECANCELED);
        }
        // Bound live file handles per execution without a second descriptor table.
        // 无需第二套描述符表即可限制 execution 的活跃文件句柄。
        if entry.kind == crate::spearlet::execution::hostcall::types::FdKind::File
            && self.fd_table.count_kind(entry.kind) >= 128
        {
            return Err(-libc::EMFILE);
        }
        let fd = self.fd_table.alloc(entry);
        scope.owned_fds.push(fd);
        Ok(fd)
    }

    pub fn with_task_policy(mut self, task_id: String, policy: Arc<McpTaskPolicy>) -> Self {
        self.task_id = Some(task_id);
        self.mcp_task_policy = Some(policy);
        self
    }

    pub fn with_instance_id(mut self, instance_id: String) -> Self {
        self.instance_id = Some(instance_id);
        self
    }

    /// Build one trusted builtin-tool context from host-api state.
    /// 基于 host-api 状态构建一个可信的 builtin-tool 上下文。
    pub(super) fn builtin_tool_context(&self) -> BuiltinToolContext {
        BuiltinToolContext {
            instance_id: self.instance_id.clone(),
            task_id: self.task_id.clone(),
            execution_id: self.resolved_execution_id(),
        }
    }

    /// Attach an execution archive writer for future execution-scoped persistence hooks.
    /// 挂载 execution archive writer，供后续 execution 作用域持久化钩子使用。
    pub fn with_archive_writer(mut self, archive_writer: Arc<dyn ExecutionArchiveWriter>) -> Self {
        self.archive_writer = Some(archive_writer);
        self
    }

    pub fn read_wasm_termination_request(&self) -> Option<super::termination::TerminationSnapshot> {
        let exec_id = self.resolved_execution_id();
        if let Some(execution_id) = exec_id.as_deref() {
            if let Some(s) = self
                .execution_termination_requests
                .read_termination_request(execution_id)
            {
                return Some(s);
            }
        }
        if let Some(instance_id) = self.instance_id.as_deref() {
            if let Some(s) = self
                .instance_termination_requests
                .read_termination_request(instance_id)
            {
                return Some(s);
            }
        }
        None
    }

    pub fn wasm_log_write(&self, level: &str, message: &str) {
        let Some(instance_id) = self.instance_id.as_ref() else {
            self.log(level, message);
            return;
        };

        let ts_ms = self.time_now_ms();
        let task_id = self.task_id.clone();
        let execution_id_for_entry = self.resolved_execution_id();
        let instance_id_for_entry = Some(instance_id.clone());
        let ring_exec = execution_id_for_entry.as_ref().map(|execution_id| {
            wasm_log_rings()
                .entry(wasm_logs_key_for_execution(execution_id))
                .or_insert_with(|| Arc::new(WasmLogRing::new(2048)))
                .clone()
        });
        if let Some(r) = ring_exec {
            let _ = r.push(
                ts_ms,
                level.to_string(),
                execution_id_for_entry.clone(),
                task_id.clone(),
                instance_id_for_entry.clone(),
                message.to_string(),
            );
        }

        match level {
            "trace" => tracing::trace!(
                task_id = task_id,
                execution_id = execution_id_for_entry,
                instance_id = instance_id_for_entry,
                "{message}"
            ),
            "debug" => tracing::debug!(
                task_id = task_id,
                execution_id = execution_id_for_entry,
                instance_id = instance_id_for_entry,
                "{message}"
            ),
            "info" => tracing::info!(
                task_id = task_id,
                execution_id = execution_id_for_entry,
                instance_id = instance_id_for_entry,
                "{message}"
            ),
            "warn" => tracing::warn!(
                task_id = task_id,
                execution_id = execution_id_for_entry,
                instance_id = instance_id_for_entry,
                "{message}"
            ),
            "error" => tracing::error!(
                task_id = task_id,
                execution_id = execution_id_for_entry,
                instance_id = instance_id_for_entry,
                "{message}"
            ),
            _ => tracing::info!(
                task_id = task_id,
                execution_id = execution_id_for_entry,
                instance_id = instance_id_for_entry,
                "{message}"
            ),
        }
    }
}

impl Drop for DefaultHostApi {
    fn drop(&mut self) {
        if Arc::strong_count(&self.fd_table) == 1 {
            self.fd_table.close_all();
        }
    }
}

impl SpearHostApi for DefaultHostApi {
    fn log(&self, level: &str, message: &str) {
        match level {
            "trace" => debug!("{message}"),
            "debug" => debug!("{message}"),
            "info" => info!("{message}"),
            "warn" => warn!("{message}"),
            "error" => tracing::error!("{message}"),
            _ => info!("{message}"),
        }
    }

    fn time_now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    }

    fn random_bytes(&self, len: usize) -> Vec<u8> {
        use rand::RngCore;
        let mut out = vec![0u8; len];
        rand::thread_rng().fill_bytes(&mut out);
        out
    }

    fn get_env(&self, key: &str) -> Option<String> {
        self.runtime_config.global_environment.get(key).cloned()
    }

    fn http_call(
        &self,
        _method: &str,
        _url: &str,
        _headers: HashMap<String, String>,
        _body: Vec<u8>,
    ) -> Result<HttpCallResult, ExecutionError> {
        Err(ExecutionError::NotSupported {
            operation: "http_call".to_string(),
        })
    }

    fn put_result(
        &self,
        task_id: &str,
        data: Vec<u8>,
        metadata: HashMap<String, String>,
    ) -> Result<String, ExecutionError> {
        let _ = (task_id, data, metadata);
        Err(ExecutionError::NotSupported {
            operation: "put_result".to_string(),
        })
    }

    fn get_object(&self, id: &str) -> Result<Vec<u8>, ExecutionError> {
        let _ = id;
        Err(ExecutionError::NotSupported {
            operation: "get_object".to_string(),
        })
    }

    fn put_object(&self, name: &str, bytes: Vec<u8>) -> Result<String, ExecutionError> {
        let _ = (name, bytes);
        Err(ExecutionError::NotSupported {
            operation: "put_object".to_string(),
        })
    }
}
