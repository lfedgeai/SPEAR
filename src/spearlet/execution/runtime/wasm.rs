//! WASM Runtime Implementation
//! WASM 运行时实现
//!
//! This module provides WebAssembly-based execution runtimes.
//! 该模块提供基于 WebAssembly 的执行运行时。

#[cfg(all(feature = "wasmedge", feature = "wasmi"))]
compile_error!("Enable only one WASM backend feature at a time: `wasmedge` or `wasmi`");

#[cfg(not(any(feature = "wasmedge", feature = "wasmi")))]
compile_error!("Enable one WASM backend feature: `wasmedge` or `wasmi`");

mod backends;
#[cfg(any(feature = "wasmedge", feature = "wasmi"))]
pub(crate) mod host_abi_surface;
#[cfg(any(feature = "wasmedge", feature = "wasmi"))]
pub(crate) mod hostcall_registry;
pub(crate) mod shared_file_abi;
pub(crate) mod shared_host_abi;
#[cfg(feature = "wasmedge")]
pub mod wasmedge;

use super::{
    ExecutionContext, InstanceLifecycleEvent, InstanceLifecycleState, Runtime, RuntimeCapabilities,
    RuntimeConfig, RuntimeExecutionResponse, RuntimeType,
};
use crate::spearlet::execution::artifact_fetch;
use crate::spearlet::execution::{
    archive::{ArchiveLogLine, ExecutionArchiveWriter},
    instance::{InstanceConfig, InstanceResourceLimits, TaskInstance},
    ExecutionError, ExecutionResult, DEFAULT_ENTRY_FUNCTION_NAME,
};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use tracing::debug;

// Note: The current runtime supports one backend selected at compile time.
// 注意：当前运行时一次只支持一个通过编译期 feature 选择的 backend。

/// WASM runtime configuration / WASM 运行时配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmConfig {
    /// WASM module cache directory / WASM 模块缓存目录
    pub cache_directory: String,
    /// Maximum WASM module size in bytes / WASM 模块最大大小（字节）
    pub max_module_size_bytes: u64,
    /// WASM execution configuration / WASM 执行配置
    pub execution_config: WasmExecutionConfig,
    /// WASM security configuration / WASM 安全配置
    pub security_config: WasmSecurityConfig,
    /// WASM optimization configuration / WASM 优化配置
    pub optimization_config: WasmOptimizationConfig,
}

/// WASM execution configuration / WASM 执行配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmExecutionConfig {
    /// Maximum stack size / 最大栈大小
    pub max_stack_size: u32,
    /// Maximum heap size / 最大堆大小
    pub max_heap_size: u32,
    /// Enable WASI (WebAssembly System Interface) / 启用 WASI（WebAssembly 系统接口）
    pub enable_wasi: bool,
    /// WASI allowed directories / WASI 允许的目录
    pub wasi_allowed_dirs: Vec<String>,
    /// WASI environment variables / WASI 环境变量
    pub wasi_env_vars: HashMap<String, String>,
    /// WASI stdout/stderr policy / WASI stdout/stderr 策略
    #[serde(default)]
    pub wasi_stdio_mode: WasmWasiStdioMode,
    /// Enable multi-threading / 启用多线程
    pub enable_threads: bool,
    /// Maximum number of threads / 最大线程数
    pub max_threads: u32,
}

/// WASI stdout/stderr policy / WASI stdout/stderr 策略
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WasmWasiStdioMode {
    /// Inherit the host process stdio / 继承宿主进程 stdio
    Inherit,
    /// Capture output into the runtime log pipeline / 将输出捕获到运行时日志链路
    Capture,
    /// Discard guest stdio output / 丢弃 guest stdio 输出
    Discard,
}

impl Default for WasmWasiStdioMode {
    fn default() -> Self {
        Self::Inherit
    }
}

/// WASM security configuration / WASM 安全配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmSecurityConfig {
    /// Enable sandbox mode / 启用沙箱模式
    pub enable_sandbox: bool,
    /// Allowed host functions / 允许的主机函数
    pub allowed_host_functions: Vec<String>,
    /// Maximum execution time per call / 每次调用的最大执行时间
    pub max_execution_time_ms: u64,
    /// Maximum memory allocation / 最大内存分配
    pub max_memory_allocation: u64,
    /// Enable fuel (execution limits) / 启用燃料（执行限制）
    pub enable_fuel: bool,
    /// Fuel limit per execution / 每次执行的燃料限制
    pub fuel_limit: u64,
    /// Maximum resumable slice count per execution; `0` means unlimited.
    /// 每次执行允许的最大可恢复分片次数；`0` 表示不限制。
    #[serde(default = "default_wasm_max_resume_steps")]
    pub max_resume_steps: u32,
}

fn default_wasm_max_resume_steps() -> u32 {
    0
}

/// WASM optimization configuration / WASM 优化配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmOptimizationConfig {
    /// Enable JIT compilation / 启用 JIT 编译
    pub enable_jit: bool,
    /// Optimization level (0-3) / 优化级别（0-3）
    pub optimization_level: u8,
    /// Enable module caching / 启用模块缓存
    pub enable_caching: bool,
    /// Cache TTL in seconds / 缓存 TTL（秒）
    pub cache_ttl_seconds: u64,
    /// Enable parallel compilation / 启用并行编译
    pub enable_parallel_compilation: bool,
}

impl Default for WasmConfig {
    fn default() -> Self {
        Self {
            cache_directory: "/tmp/spearlet/wasm_cache".to_string(),
            max_module_size_bytes: 100 * 1024 * 1024, // 100MB
            execution_config: WasmExecutionConfig {
                max_stack_size: 1024 * 1024,     // 1MB
                max_heap_size: 64 * 1024 * 1024, // 64MB
                enable_wasi: true,
                wasi_allowed_dirs: vec!["/tmp".to_string()],
                wasi_env_vars: HashMap::new(),
                wasi_stdio_mode: WasmWasiStdioMode::Inherit,
                enable_threads: false,
                max_threads: 1,
            },
            security_config: WasmSecurityConfig {
                enable_sandbox: true,
                allowed_host_functions: vec![],
                max_execution_time_ms: 30000,             // 30 seconds
                max_memory_allocation: 128 * 1024 * 1024, // 128MB
                enable_fuel: true,
                fuel_limit: 0,
                max_resume_steps: default_wasm_max_resume_steps(),
            },
            optimization_config: WasmOptimizationConfig {
                enable_jit: true,
                optimization_level: 2,
                enable_caching: true,
                cache_ttl_seconds: 3600, // 1 hour
                enable_parallel_compilation: true,
            },
        }
    }
}

/// Mock WASM module handle / 模拟 WASM 模块句柄
#[derive(Debug, Clone)]
pub struct WasmModuleHandle {
    /// Module ID / 模块 ID
    pub module_id: String,
    /// Module name / 模块名称
    pub module_name: String,
    /// Module size in bytes / 模块大小（字节）
    pub module_size: u64,
    /// Module hash / 模块哈希
    pub module_hash: String,
    /// Compilation time / 编译时间
    pub compilation_time: std::time::SystemTime,
    /// Exported functions / 导出的函数
    pub exported_functions: Vec<String>,
    /// Memory usage / 内存使用
    pub memory_usage: u64,
    pub module_bytes: Vec<u8>,
}

/// Mock WASM instance handle / 模拟 WASM 实例句柄
#[derive(Debug)]
pub struct WasmInstanceHandle {
    /// Instance ID / 实例 ID
    pub instance_id: String,
    /// Module handle / 模块句柄
    pub module_handle: WasmModuleHandle,
    /// Instance state / 实例状态
    pub state: Arc<Mutex<WasmInstanceState>>,
    /// Execution statistics / 执行统计
    pub execution_stats: Arc<Mutex<WasmExecutionStats>>,
    pub req_tx: std::sync::mpsc::Sender<WasmWorkerRequest>,
    pub req_rx: Arc<Mutex<Option<std::sync::mpsc::Receiver<WasmWorkerRequest>>>>,
    pub exec_lock: Arc<tokio::sync::Mutex<()>>,
    /// Retain the WasmEdge instance worker so stop can join after normal or abnormal exit.
    /// 保留 WasmEdge 实例 worker，让 stop 在正常或异常退出后都能等待完成。
    #[cfg(feature = "wasmedge")]
    pub worker_task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

#[derive(Debug)]
pub enum WasmWorkerRequest {
    Invoke {
        execution_id: String,
        function_name: String,
        timeout_ms: Option<u64>,
        context_data: std::collections::HashMap<String, serde_json::Value>,
        completion_tx: Option<
            tokio::sync::mpsc::UnboundedSender<
                crate::spearlet::execution::runtime::ExecutionCompletionEvent,
            >,
        >,
        reply_tx: std::sync::mpsc::Sender<ExecutionResult<Vec<u8>>>,
    },
    Stop {
        reply_tx: std::sync::mpsc::Sender<ExecutionResult<Vec<u8>>>,
    },
}

/// WASM instance state / WASM 实例状态
#[derive(Debug, Clone)]
pub struct WasmInstanceState {
    /// Is instance initialized / 实例是否已初始化
    pub initialized: bool,
    /// Current memory usage / 当前内存使用
    pub memory_usage: u64,
    /// Current fuel remaining for facade metrics / 门面指标里展示的当前剩余燃料
    pub fuel_remaining: u64,
    /// Last execution time / 上次执行时间
    pub last_execution_time: Option<std::time::SystemTime>,
    /// Whether instance is currently running / 是否正在运行
    pub is_running: bool,
    /// Current function name / 当前函数名
    pub current_function: Option<String>,
}

/// WASM execution statistics / WASM 执行统计
#[derive(Debug, Clone)]
pub struct WasmExecutionStats {
    /// Total executions / 总执行次数
    pub total_executions: u64,
    /// Total execution time / 总执行时间
    pub total_execution_time_ms: u64,
    /// Average execution time / 平均执行时间
    pub average_execution_time_ms: f64,
    /// Memory peak usage / 内存峰值使用
    pub memory_peak_usage: u64,
    /// Fuel consumed / 消耗的燃料
    pub fuel_consumed: u64,
}

impl Default for WasmExecutionStats {
    fn default() -> Self {
        Self {
            total_executions: 0,
            total_execution_time_ms: 0,
            average_execution_time_ms: 0.0,
            memory_peak_usage: 0,
            fuel_consumed: 0,
        }
    }
}

/// WASM runtime implementation / WASM 运行时实现
#[derive(Clone)]
pub struct WasmRuntime {
    /// WASM configuration / WASM 配置
    config: WasmConfig,
    /// Runtime configuration / 运行时配置
    runtime_config: RuntimeConfig,
    /// Module cache / 模块缓存
    module_cache: Arc<Mutex<HashMap<String, WasmModuleHandle>>>,
    /// Instance lifecycle event sender owned by the manager.
    /// 由 manager 持有的实例生命周期事件发送端。
    instance_lifecycle_sender: Arc<
        parking_lot::RwLock<Option<tokio::sync::mpsc::UnboundedSender<InstanceLifecycleEvent>>>,
    >,
    /// Shared execution archive writer injected by the manager.
    /// 由 manager 注入的共享 execution archive writer。
    archive_writer: Arc<parking_lot::RwLock<Option<Arc<dyn ExecutionArchiveWriter>>>>,
}

impl WasmRuntime {
    /// Create a new WASM runtime / 创建新的 WASM 运行时
    pub fn new(runtime_config: &RuntimeConfig) -> ExecutionResult<Self> {
        let wasm_config = if let Some(wasm_settings) = runtime_config.settings.get("wasm") {
            serde_json::from_value(wasm_settings.clone()).map_err(|e| {
                ExecutionError::InvalidConfiguration {
                    message: format!("Invalid WASM configuration: {}", e),
                }
            })?
        } else {
            WasmConfig::default()
        };

        // Create cache directory if it doesn't exist / 如果缓存目录不存在则创建
        if let Err(e) = std::fs::create_dir_all(&wasm_config.cache_directory) {
            tracing::warn!("Failed to create WASM cache directory: {}", e);
        }

        let runtime = Self {
            config: wasm_config,
            runtime_config: runtime_config.clone(),
            module_cache: Arc::new(Mutex::new(HashMap::new())),
            instance_lifecycle_sender: Arc::new(parking_lot::RwLock::new(None)),
            archive_writer: Arc::new(parking_lot::RwLock::new(None)),
        };
        debug!(
            backend = runtime.backend_name(),
            "initialized wasm runtime backend"
        );
        Ok(runtime)
    }

    /// Clone the bound lifecycle sender if one is available.
    /// 若存在已绑定的生命周期发送端，则克隆一份。
    fn lifecycle_sender(
        &self,
    ) -> Option<tokio::sync::mpsc::UnboundedSender<InstanceLifecycleEvent>> {
        self.instance_lifecycle_sender.read().clone()
    }

    /// Emit one lifecycle event on a best-effort basis.
    /// 以尽力而为的方式发出一条生命周期事件。
    fn emit_instance_lifecycle_event(
        sender: Option<&tokio::sync::mpsc::UnboundedSender<InstanceLifecycleEvent>>,
        instance: &Arc<TaskInstance>,
        state: InstanceLifecycleState,
        reason: Option<String>,
        phase: Option<&str>,
        runtime_metadata: HashMap<String, serde_json::Value>,
    ) {
        let Some(sender) = sender else {
            return;
        };
        let _ = sender.send(InstanceLifecycleEvent {
            instance: instance.clone(),
            state,
            occurred_at_ms: chrono::Utc::now().timestamp_millis(),
            reason,
            phase: phase.map(str::to_string),
            runtime_metadata,
        });
    }

    /// Parse a supported task artifact URI into an SMS download path.
    /// 将受支持的任务产物 URI 解析为 SMS 下载路径。
    fn parse_artifact_sms_path(uri: &str) -> Option<(Option<String>, String, String)> {
        if let Some(rest) = uri.strip_prefix("object://") {
            let (override_host_port, key_part) = match rest.find('/') {
                Some(pos) => (Some(rest[..pos].to_string()), rest[pos + 1..].to_string()),
                None => (None, rest.to_string()),
            };
            let key = key_part.trim_start_matches('/').to_string();
            if key.is_empty() {
                return None;
            }
            return Some((
                override_host_port,
                format!("/api/v1/objects/{}/content", key),
                key,
            ));
        }

        None
    }

    /// Return the compile-time selected backend name.
    /// 返回当前编译期选中的 backend 名称。
    fn backend_name(&self) -> &'static str {
        backends::selected_backend_name()
    }

    /// Preflight the artifact against the compile-time selected backend host ABI surface.
    /// 根据编译期选中的 backend host ABI 能力对制品做预检。
    fn precheck_selected_backend_host_abi(&self, module_bytes: &[u8]) -> ExecutionResult<()> {
        backends::precheck_host_abi(self, module_bytes)
    }

    /// Load WASM module from bytes / 从字节加载 WASM 模块
    async fn load_wasm_module(&self, module_bytes: &[u8]) -> ExecutionResult<WasmModuleHandle> {
        if module_bytes.len() > self.config.max_module_size_bytes as usize {
            return Err(ExecutionError::InvalidConfiguration {
                message: format!(
                    "WASM module size {} exceeds maximum {}",
                    module_bytes.len(),
                    self.config.max_module_size_bytes
                ),
            });
        }

        // Calculate module hash / 计算模块哈希
        let module_hash = format!("{:x}", md5::compute(module_bytes));

        // Check cache first / 首先检查缓存
        {
            let cache = self.module_cache.lock().await;
            if let Some(cached_module) = cache.get(&module_hash) {
                return Ok(cached_module.clone());
            }
        }

        // Mock module compilation / 模拟模块编译
        tokio::time::sleep(Duration::from_millis(100)).await; // Simulate compilation time / 模拟编译时间

        let module_handle = WasmModuleHandle {
            module_id: uuid::Uuid::new_v4().to_string(),
            module_name: "user_module".to_string(),
            module_size: module_bytes.len() as u64,
            module_hash: module_hash.clone(),
            compilation_time: std::time::SystemTime::now(),
            exported_functions: vec!["main".to_string(), "_start".to_string()], // Mock exports / 模拟导出
            memory_usage: self.config.execution_config.max_heap_size as u64,
            module_bytes: module_bytes.to_vec(),
        };

        // Cache the module / 缓存模块
        {
            let mut cache = self.module_cache.lock().await;
            cache.insert(module_hash, module_handle.clone());
        }

        Ok(module_handle)
    }

    /// Create WASM instance from module / 从模块创建 WASM 实例
    async fn create_wasm_instance(
        &self,
        module_handle: WasmModuleHandle,
        _instance_config: &InstanceConfig,
    ) -> ExecutionResult<WasmInstanceHandle> {
        let instance_id = uuid::Uuid::new_v4().to_string();

        let state = WasmInstanceState {
            initialized: true,
            memory_usage: module_handle.memory_usage,
            fuel_remaining: self.config.security_config.fuel_limit,
            last_execution_time: None,
            is_running: false,
            current_function: None,
        };

        let (req_tx, req_rx) = std::sync::mpsc::channel::<WasmWorkerRequest>();

        let instance_handle = WasmInstanceHandle {
            instance_id,
            module_handle,
            state: Arc::new(Mutex::new(state)),
            execution_stats: Arc::new(Mutex::new(WasmExecutionStats::default())),
            req_tx,
            req_rx: Arc::new(Mutex::new(Some(req_rx))),
            exec_lock: Arc::new(tokio::sync::Mutex::new(())),
            #[cfg(feature = "wasmedge")]
            worker_task: Arc::new(Mutex::new(None)),
        };

        Ok(instance_handle)
    }

    /// Execute one export through the compile-time selected backend.
    /// 通过编译期选中的 backend 执行一个导出函数。
    async fn execute_selected_backend_function(
        &self,
        instance: &Arc<TaskInstance>,
        instance_handle: &WasmInstanceHandle,
        execution_id: &str,
        function_name: &str,
        timeout_ms: Option<u64>,
        context_data: &std::collections::HashMap<String, serde_json::Value>,
    ) -> ExecutionResult<Vec<u8>> {
        backends::execute_function(
            self,
            instance,
            instance_handle,
            execution_id,
            function_name,
            timeout_ms,
            context_data,
        )
        .await
    }

    /// Execute WASM function / 执行 WASM 函数
    async fn execute_wasm_function(
        &self,
        instance: &Arc<TaskInstance>,
        instance_handle: &WasmInstanceHandle,
        execution_id: &str,
        function_name: &str,
        timeout_ms: Option<u64>,
        context_data: &std::collections::HashMap<String, serde_json::Value>,
        input_data: &[u8],
    ) -> ExecutionResult<Vec<u8>> {
        let start_time = Instant::now();

        let _ = input_data;
        let output = self
            .execute_selected_backend_function(
                instance,
                instance_handle,
                execution_id,
                function_name,
                timeout_ms,
                context_data,
            )
            .await?;

        let execution_time = start_time.elapsed();
        let execution_time_ms = execution_time.as_millis() as u64;

        // Update execution statistics / 更新执行统计
        {
            let mut stats = instance_handle.execution_stats.lock().await;
            stats.total_executions += 1;
            stats.total_execution_time_ms += execution_time_ms;
            stats.average_execution_time_ms =
                stats.total_execution_time_ms as f64 / stats.total_executions as f64;
            stats.fuel_consumed += 1000; // Mock fuel consumption / 模拟燃料消耗
        }

        Ok(output)
    }

    /// Get WASM instance metrics / 获取 WASM 实例指标
    async fn get_wasm_metrics(
        &self,
        instance_handle: &WasmInstanceHandle,
    ) -> ExecutionResult<HashMap<String, serde_json::Value>> {
        let mut metrics = HashMap::new();

        // Get state metrics / 获取状态指标
        {
            let state = instance_handle.state.lock().await;
            metrics.insert(
                "memory_usage_bytes".to_string(),
                serde_json::Value::Number(serde_json::Number::from(state.memory_usage)),
            );
            metrics.insert(
                "fuel_remaining".to_string(),
                if self.config.security_config.fuel_limit == 0 {
                    serde_json::Value::Null
                } else {
                    serde_json::Value::Number(serde_json::Number::from(state.fuel_remaining))
                },
            );
            metrics.insert(
                "fuel_budget_unlimited".to_string(),
                serde_json::Value::Bool(self.config.security_config.fuel_limit == 0),
            );
            metrics.insert(
                "initialized".to_string(),
                serde_json::Value::Bool(state.initialized),
            );
        }

        // Get execution statistics / 获取执行统计
        {
            let stats = instance_handle.execution_stats.lock().await;
            metrics.insert(
                "total_executions".to_string(),
                serde_json::Value::Number(serde_json::Number::from(stats.total_executions)),
            );
            metrics.insert(
                "total_execution_time_ms".to_string(),
                serde_json::Value::Number(serde_json::Number::from(stats.total_execution_time_ms)),
            );
            metrics.insert(
                "average_execution_time_ms".to_string(),
                serde_json::Value::Number(
                    serde_json::Number::from_f64(stats.average_execution_time_ms)
                        .unwrap_or(serde_json::Number::from(0)),
                ),
            );
            metrics.insert(
                "memory_peak_usage_bytes".to_string(),
                serde_json::Value::Number(serde_json::Number::from(stats.memory_peak_usage)),
            );
            metrics.insert(
                "fuel_consumed".to_string(),
                serde_json::Value::Number(serde_json::Number::from(stats.fuel_consumed)),
            );
        }

        // Module information / 模块信息
        metrics.insert(
            "module_id".to_string(),
            serde_json::Value::String(instance_handle.module_handle.module_id.clone()),
        );
        metrics.insert(
            "module_size_bytes".to_string(),
            serde_json::Value::Number(serde_json::Number::from(
                instance_handle.module_handle.module_size,
            )),
        );
        metrics.insert(
            "exported_functions".to_string(),
            serde_json::Value::Array(
                instance_handle
                    .module_handle
                    .exported_functions
                    .iter()
                    .map(|f| serde_json::Value::String(f.clone()))
                    .collect(),
            ),
        );

        Ok(metrics)
    }
}

#[async_trait]
impl Runtime for WasmRuntime {
    fn runtime_type(&self) -> RuntimeType {
        RuntimeType::Wasm
    }

    fn bind_instance_lifecycle_sender(
        &mut self,
        sender: tokio::sync::mpsc::UnboundedSender<InstanceLifecycleEvent>,
    ) {
        *self.instance_lifecycle_sender.write() = Some(sender);
    }

    /// Bind the shared archive writer so host-side cchat calls can persist execution artifacts.
    /// 绑定共享 archive writer，使 host 侧 cchat 调用能够持久化 execution artifacts。
    fn bind_archive_writer(&mut self, archive_writer: Arc<dyn ExecutionArchiveWriter>) {
        *self.archive_writer.write() = Some(archive_writer);
    }

    /// Reset the host-side per-execution WASM log ring before a new execution starts.
    /// 在新的 execution 开始前重置 host 侧按 execution 维度维护的 WASM 日志 ring。
    async fn prepare_execution_logs(
        &self,
        _instance: &Arc<TaskInstance>,
        execution_id: &str,
    ) -> ExecutionResult<()> {
        crate::spearlet::execution::host_api::clear_wasm_logs_by_execution(execution_id);
        Ok(())
    }

    /// Flush WASM guest logs captured in the host-side ring into the shared archive.
    /// 将 host 侧 ring 中缓存的 WASM guest 日志刷新到共享 archive。
    async fn flush_execution_logs(
        &self,
        _instance: &Arc<TaskInstance>,
        execution_id: &str,
        runtime_log_cursor: &mut u64,
        archive_next_seq: &mut u64,
        archive_writer: &dyn ExecutionArchiveWriter,
    ) -> ExecutionResult<()> {
        let logs = crate::spearlet::execution::host_api::get_wasm_logs_by_execution(
            execution_id,
            Some(*runtime_log_cursor),
            4096,
        );
        debug!(
            execution_id = %execution_id,
            count = logs.len(),
            "wasm_runtime.flush_execution_logs.called"
        );
        if logs.is_empty() {
            return Ok(());
        }

        if let Some(last) = logs.last() {
            *runtime_log_cursor = (*runtime_log_cursor).max(last.seq);
        }

        debug!(
            execution_id = %execution_id,
            count = logs.len(),
            logs = ?logs,
            "wasm_runtime.flush_execution_logs"
        );

        let mut batch = Vec::new();
        for entry in logs {
            batch.push(ArchiveLogLine {
                ts_ms: Some(entry.ts_ms),
                stream: Some("wasm".to_string()),
                level: Some(entry.level),
                message: entry.message,
            });
            if batch.len() >= 200 {
                let result = archive_writer
                    .append_logs(execution_id, *archive_next_seq, std::mem::take(&mut batch))
                    .await
                    .map_err(ExecutionError::from)?;
                if result.next_seq > 0 {
                    *archive_next_seq = (*archive_next_seq).max(result.next_seq);
                }
            }
        }
        if !batch.is_empty() {
            let result = archive_writer
                .append_logs(execution_id, *archive_next_seq, batch)
                .await
                .map_err(ExecutionError::from)?;
            if result.next_seq > 0 {
                *archive_next_seq = (*archive_next_seq).max(result.next_seq);
            }
        }
        Ok(())
    }

    async fn create_instance(&self, config: &InstanceConfig) -> ExecutionResult<Arc<TaskInstance>> {
        debug!("WasmRuntime::create_instance task_id={}", config.task_id);
        let instance = Arc::new(TaskInstance::new(config.task_id.clone(), config.clone()));

        let module_bytes_vec: Vec<u8> = if let Some(snapshot) = &config.artifact {
            if let Some(uri) = &snapshot.location {
                let (override_host_port, path, object_key) = Self::parse_artifact_sms_path(uri)
                    .ok_or_else(|| ExecutionError::InvalidConfiguration {
                        message: format!("Unsupported artifact URI scheme: {}", uri),
                    })?;

                let cfg = self
                    .runtime_config
                    .spearlet_config
                    .as_ref()
                    .ok_or_else(|| ExecutionError::InvalidConfiguration {
                        message: "Missing SpearletConfig".to_string(),
                    })?;

                let sms_http_addr = override_host_port.unwrap_or_else(|| cfg.sms_http_addr.clone());

                debug!(
                    task_id = %config.task_id,
                    artifact_id = %config.artifact_id,
                    sms_http_addr = %sms_http_addr,
                    object_key = %object_key,
                    "Fetching WASM module from SMS"
                );

                match artifact_fetch::fetch_sms_artifact(&sms_http_addr, &path).await {
                    Ok(b) => b,
                    Err(e) => {
                        debug!(error = %e.to_string(), url = format!("http://{}{}", sms_http_addr, path), "Failed to fetch SMS artifact");
                        return Err(e);
                    }
                }
            } else {
                return Err(ExecutionError::InvalidConfiguration {
                    message: "Missing artifact location for WASM module".to_string(),
                });
            }
        } else {
            debug!(
                "WasmRuntime::create_instance missing artifact snapshot task_id={} artifact_id={}",
                config.task_id, config.artifact_id
            );
            return Err(ExecutionError::InvalidConfiguration {
                message: "Missing artifact snapshot for WASM module".to_string(),
            });
        };

        // Validate WASM magic header / 校验 WASM 魔数
        if !module_bytes_vec.starts_with(&[0x00, 0x61, 0x73, 0x6d]) {
            return Err(ExecutionError::InvalidConfiguration {
                message: "Invalid WASM module: missing magic header".to_string(),
            });
        }

        // Preflight the artifact against the current host ABI before instance creation succeeds.
        // 在实例创建成功前，先对当前 host ABI 做一次 artifact 预检。
        self.precheck_selected_backend_host_abi(&module_bytes_vec)?;

        // Load WASM module / 加载 WASM 模块
        let module_handle = self.load_wasm_module(&module_bytes_vec).await?;

        // Create WASM instance / 创建 WASM 实例
        let wasm_instance = self.create_wasm_instance(module_handle, config).await?;

        instance.set_runtime_handle(Arc::new(wasm_instance));

        Ok(instance)
    }

    async fn start_instance(&self, instance: &Arc<TaskInstance>) -> ExecutionResult<()> {
        debug!("WasmRuntime::start_instance instance_id={}", instance.id());
        // WASM instance is ready to execute when created / WASM 实例在创建时就准备好执行
        let wasm_handle = instance
            .get_runtime_handle::<WasmInstanceHandle>()
            .ok_or_else(|| ExecutionError::RuntimeError {
                message: "No WASM instance handle found".to_string(),
            })?;
        backends::ensure_instance_started(self, instance, &wasm_handle).await?;
        Ok(())
    }

    async fn stop_instance(&self, instance: &Arc<TaskInstance>) -> ExecutionResult<()> {
        debug!("WasmRuntime::stop_instance instance_id={}", instance.id());
        // Signal before waiting for the worker lock so blocked hostcalls can exit.
        // 等待 worker 锁前先发送信号，让阻塞的 hostcall 能够退出。
        crate::spearlet::execution::host_api::termination::register_instance_destruction_request(
            instance.id(),
            -libc::ECANCELED,
            Some("wasm instance stopping".into()),
        );
        Self::emit_instance_lifecycle_event(
            self.lifecycle_sender().as_ref(),
            instance,
            InstanceLifecycleState::Stopping,
            None,
            Some("stop"),
            HashMap::new(),
        );

        let wasm_handle = instance
            .get_runtime_handle::<WasmInstanceHandle>()
            .ok_or_else(|| ExecutionError::RuntimeError {
                message: "No WASM instance handle found".to_string(),
            })?;
        backends::stop_instance(instance, &wasm_handle).await?;
        Self::emit_instance_lifecycle_event(
            self.lifecycle_sender().as_ref(),
            instance,
            InstanceLifecycleState::Stopped,
            None,
            Some("stop"),
            HashMap::new(),
        );
        Ok(())
    }

    async fn execute(
        &self,
        instance: &Arc<TaskInstance>,
        context: ExecutionContext,
    ) -> ExecutionResult<RuntimeExecutionResponse> {
        debug!(
            "WasmRuntime::execute instance_id={} execution_id={}",
            instance.id(),
            context.execution_id
        );
        let start_time = Instant::now();
        instance.record_request_start();

        let wasm_handle = instance
            .get_runtime_handle::<WasmInstanceHandle>()
            .ok_or_else(|| ExecutionError::RuntimeError {
                message: "No WASM instance handle found".to_string(),
            })?;

        backends::ensure_instance_started(self, instance, &wasm_handle).await?;

        let function_name = if context.function_name.is_empty()
            || context.function_name == DEFAULT_ENTRY_FUNCTION_NAME
        {
            // Runtime-default entrypoint selection.
            // 运行时默认入口选择。
            //
            // For WASM/WASI modules, `_start` is the conventional entrypoint.
            // If the module doesn't export `_start`, we fall back to `main`.
            // 对于 WASM/WASI 模块，惯例入口是 `_start`；若未导出 `_start`，则回退到 `main`。
            let has_start = wasm_handle
                .module_handle
                .exported_functions
                .iter()
                .any(|f| f == "_start");
            if has_start { "_start" } else { "main" }.to_string()
        } else {
            context.function_name.clone()
        };

        let no_wait = !context.wait
            || matches!(
                context.execution_mode,
                crate::spearlet::execution::runtime::ExecutionMode::Async
            );

        debug!(
            instance_id = %instance.id(),
            execution_id = %context.execution_id,
            wait = context.wait,
            execution_mode = ?context.execution_mode,
            no_wait = no_wait,
            function_name = %function_name,
            "wasm.execute.plan"
        );

        if no_wait {
            {
                let state = wasm_handle.state.lock().await;
                if state.is_running {
                    return Err(ExecutionError::InvalidRequest {
                        message: "another execution already in progress".to_string(),
                    });
                }
            }

            {
                let mut state = wasm_handle.state.lock().await;
                state.last_execution_time = Some(std::time::SystemTime::now());
                state.is_running = true;
                state.current_function = Some(function_name.clone());
            }

            backends::dispatch_async_execution(
                self,
                instance,
                &wasm_handle,
                &context,
                &function_name,
            )?;

            let duration = start_time.elapsed();
            let duration_ms = duration.as_millis() as u64;
            debug!(
                instance_id = %instance.id(),
                execution_id = %context.execution_id,
                function_name = %function_name,
                duration_ms = duration_ms,
                "wasm.no_wait.dispatched"
            );

            return Ok(RuntimeExecutionResponse {
                data: Vec::new(),
                duration_ms,
                metadata: std::collections::HashMap::new(),
                execution_mode: crate::spearlet::execution::runtime::ExecutionMode::Async,
                execution_status: crate::spearlet::execution::runtime::ExecutionStatus::Running,
                execution_id: context.execution_id,
                task_id: Some(instance.task_id.clone()),
                status_endpoint: None,
                estimated_completion_ms: None,
                error: None,
            });
        }

        let result = self
            .execute_wasm_function(
                instance,
                &wasm_handle,
                &context.execution_id,
                &function_name,
                Some(context.timeout_ms),
                &context.context_data,
                &context.payload,
            )
            .await;

        let duration = start_time.elapsed();
        let duration_ms = duration.as_millis() as u64;

        match result {
            Ok(output) => {
                instance.record_request_completion(true, duration_ms as f64);
                debug!(
                    instance_id = %instance.id(),
                    execution_id = %context.execution_id,
                    duration_ms = duration_ms,
                    output_len = output.len(),
                    "WASM execution completed"
                );
                Ok(RuntimeExecutionResponse::new_sync(
                    context.execution_id,
                    output,
                    duration_ms,
                ))
            }
            Err(e) => {
                instance.record_request_completion(false, duration_ms as f64);
                debug!(
                    instance_id = %instance.id(),
                    execution_id = %context.execution_id,
                    duration_ms = duration_ms,
                    error = %e.to_string(),
                    "WASM execution failed"
                );
                Err(e)
            }
        }
    }

    async fn health_check(&self, instance: &Arc<TaskInstance>) -> ExecutionResult<bool> {
        debug!("WasmRuntime::health_check instance_id={}", instance.id());
        let wasm_handle = instance
            .get_runtime_handle::<WasmInstanceHandle>()
            .ok_or_else(|| ExecutionError::RuntimeError {
                message: "No WASM instance handle found".to_string(),
            })?;

        // Check if WASM instance is initialized / 检查 WASM 实例是否已初始化
        let state = wasm_handle.state.lock().await;
        let has_available_fuel_budget =
            self.config.security_config.fuel_limit == 0 || state.fuel_remaining > 0;
        let is_healthy = state.initialized && has_available_fuel_budget;

        instance.record_health_check(is_healthy);
        Ok(is_healthy)
    }

    async fn get_metrics(
        &self,
        instance: &Arc<TaskInstance>,
    ) -> ExecutionResult<HashMap<String, serde_json::Value>> {
        debug!("WasmRuntime::get_metrics instance_id={}", instance.id());
        let wasm_handle = instance
            .get_runtime_handle::<WasmInstanceHandle>()
            .ok_or_else(|| ExecutionError::RuntimeError {
                message: "No WASM instance handle found".to_string(),
            })?;

        self.get_wasm_metrics(&wasm_handle).await
    }

    async fn scale_instance(
        &self,
        instance: &Arc<TaskInstance>,
        new_limits: &InstanceResourceLimits,
    ) -> ExecutionResult<()> {
        debug!("WasmRuntime::scale_instance instance_id={}", instance.id());
        let wasm_handle = instance
            .get_runtime_handle::<WasmInstanceHandle>()
            .ok_or_else(|| ExecutionError::RuntimeError {
                message: "No WASM instance handle found".to_string(),
            })?;

        // Update fuel limit based on new resource limits / 根据新的资源限制更新燃料限制
        let new_fuel_limit = (new_limits.max_cpu_cores * 1_000_000.0) as u64;

        {
            let mut state = wasm_handle.state.lock().await;
            state.fuel_remaining = new_fuel_limit;
        }

        Ok(())
    }

    async fn cleanup_instance(&self, _instance: &Arc<TaskInstance>) -> ExecutionResult<()> {
        debug!(
            "WasmRuntime::cleanup_instance instance_id={}",
            _instance.id()
        );
        // WASM instances are automatically cleaned up when dropped / WASM 实例在丢弃时自动清理
        // No explicit cleanup needed / 不需要显式清理
        Ok(())
    }

    async fn get_running_function(
        &self,
        instance: &Arc<TaskInstance>,
    ) -> ExecutionResult<Option<String>> {
        let wasm_handle = instance
            .get_runtime_handle::<WasmInstanceHandle>()
            .ok_or_else(|| ExecutionError::RuntimeError {
                message: "No WASM instance handle found".to_string(),
            })?;
        let state = wasm_handle.state.lock().await;
        Ok(if state.is_running {
            state.current_function.clone()
        } else {
            None
        })
    }

    fn validate_config(&self, config: &InstanceConfig) -> ExecutionResult<()> {
        debug!("WasmRuntime::validate_config task_id={}", config.task_id);
        if config.runtime_type != RuntimeType::Wasm {
            return Err(ExecutionError::InvalidConfiguration {
                message: "Runtime type must be WASM".to_string(),
            });
        }

        // Validate resource limits / 验证资源限制
        let limits = &config.resource_limits;
        if limits.max_cpu_cores <= 0.0 {
            return Err(ExecutionError::InvalidConfiguration {
                message: "CPU cores must be greater than 0".to_string(),
            });
        }

        if limits.max_memory_bytes == 0 {
            return Err(ExecutionError::InvalidConfiguration {
                message: "Memory limit must be greater than 0".to_string(),
            });
        }

        // Validate WASM-specific limits / 验证 WASM 特定限制
        if limits.max_memory_bytes > self.config.security_config.max_memory_allocation {
            return Err(ExecutionError::InvalidConfiguration {
                message: format!(
                    "Memory limit {} exceeds maximum allowed {}",
                    limits.max_memory_bytes, self.config.security_config.max_memory_allocation
                ),
            });
        }

        Ok(())
    }

    fn get_capabilities(&self) -> RuntimeCapabilities {
        RuntimeCapabilities {
            supports_scaling: true, // WASM supports dynamic resource scaling / WASM 支持动态资源扩缩容
            supports_health_checks: true,
            supports_metrics: true,
            supports_hot_reload: true, // WASM modules can be reloaded / WASM 模块可以重新加载
            supports_persistent_storage: false, // WASM is stateless by default / WASM 默认是无状态的
            supports_network_isolation: true,   // WASM provides strong isolation / WASM 提供强隔离
            max_concurrent_instances: self.runtime_config.resource_pool.max_concurrent_instances,
            supported_protocols: vec!["HTTP".to_string(), "gRPC".to_string(), "Custom".to_string()],
        }
    }
}

#[cfg(test)]
fn test_merge_json_object(target: &mut serde_json::Value, patch: &serde_json::Value) {
    match (target, patch) {
        (serde_json::Value::Object(target_map), serde_json::Value::Object(patch_map)) => {
            for (key, value) in patch_map {
                test_merge_json_object(
                    target_map
                        .entry(key.clone())
                        .or_insert(serde_json::Value::Null),
                    value,
                );
            }
        }
        (target_slot, patch_value) => {
            *target_slot = patch_value.clone();
        }
    }
}

#[cfg(test)]
fn test_rt_cfg_with_wasm_settings(mut wasm_settings: serde_json::Value) -> RuntimeConfig {
    let mut default_wasm_settings = serde_json::to_value(WasmConfig::default()).unwrap();
    test_merge_json_object(&mut default_wasm_settings, &wasm_settings);
    wasm_settings = default_wasm_settings;
    let mut settings = HashMap::new();
    settings.insert("wasm".to_string(), wasm_settings);
    RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings,
        global_environment: HashMap::new(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: super::ResourcePoolConfig::default(),
    }
}

#[cfg(test)]
mod wasm_runtime_thread_tests {
    use super::*;
    use crate::spearlet::execution::instance::{
        InstanceConfig, InstanceResourceLimits, NetworkConfig,
    };

    #[test]
    fn test_wasm_config_default() {
        let config = WasmConfig::default();
        assert_eq!(config.cache_directory, "/tmp/spearlet/wasm_cache");
        assert_eq!(config.max_module_size_bytes, 100 * 1024 * 1024);
        assert!(config.execution_config.enable_wasi);
        assert_eq!(
            config.execution_config.wasi_stdio_mode,
            WasmWasiStdioMode::Inherit
        );
        assert!(config.security_config.enable_sandbox);
        assert_eq!(config.security_config.fuel_limit, 0);
        assert_eq!(config.security_config.max_resume_steps, 0);
        assert!(config.optimization_config.enable_jit);
    }

    #[test]
    fn test_wasm_execution_config_deserializes_missing_wasi_stdio_mode() {
        let value = serde_json::json!({
            "max_stack_size": 1024,
            "max_heap_size": 2048,
            "enable_wasi": true,
            "wasi_allowed_dirs": [],
            "wasi_env_vars": {},
            "enable_threads": false,
            "max_threads": 1
        });
        let config: WasmExecutionConfig = serde_json::from_value(value).expect("execution config");
        assert_eq!(config.wasi_stdio_mode, WasmWasiStdioMode::Inherit);
    }

    #[test]
    fn test_wasm_runtime_creation() {
        let runtime_config = RuntimeConfig {
            runtime_type: RuntimeType::Wasm,
            settings: HashMap::new(),
            global_environment: HashMap::new(),
            spearlet_config: None,
            project_files: Default::default(),
            resource_pool: super::super::ResourcePoolConfig::default(),
        };

        let runtime = WasmRuntime::new(&runtime_config);
        assert!(runtime.is_ok());

        let runtime = runtime.unwrap();
        assert_eq!(runtime.runtime_type(), RuntimeType::Wasm);
    }

    #[test]
    fn test_parse_artifact_sms_path_supports_object_uri() {
        let object =
            WasmRuntime::parse_artifact_sms_path("object://123e4567-e89b-12d3-a456-426614174000")
                .expect("object uri");
        assert_eq!(
            object.1,
            "/api/v1/objects/123e4567-e89b-12d3-a456-426614174000/content"
        );
        assert_eq!(object.2, "123e4567-e89b-12d3-a456-426614174000");
    }

    #[tokio::test]
    async fn test_load_wasm_module() {
        let runtime_config = RuntimeConfig {
            runtime_type: RuntimeType::Wasm,
            settings: HashMap::new(),
            global_environment: HashMap::new(),
            spearlet_config: None,
            project_files: Default::default(),
            resource_pool: super::super::ResourcePoolConfig::default(),
        };

        let runtime = WasmRuntime::new(&runtime_config).unwrap();

        let module_bytes = b"mock_wasm_module_bytes";
        let module_handle = runtime.load_wasm_module(module_bytes).await;

        assert!(module_handle.is_ok());
        let handle = module_handle.unwrap();
        assert_eq!(handle.module_size, module_bytes.len() as u64);
        assert!(!handle.exported_functions.is_empty());
    }

    #[test]
    fn test_validate_config() {
        let runtime_config = RuntimeConfig {
            runtime_type: RuntimeType::Wasm,
            settings: HashMap::new(),
            global_environment: HashMap::new(),
            spearlet_config: None,
            project_files: Default::default(),
            resource_pool: super::super::ResourcePoolConfig::default(),
        };

        let runtime = WasmRuntime::new(&runtime_config).unwrap();

        let valid_config = InstanceConfig {
            task_id: "task-xyz".to_string(),
            artifact_id: "artifact-xyz".to_string(),
            runtime_type: RuntimeType::Wasm,
            runtime_config: HashMap::new(),
            task_config: HashMap::new(),
            artifact: None,
            environment: HashMap::new(),
            resource_limits: InstanceResourceLimits {
                max_cpu_cores: 0.5,
                max_memory_bytes: 64 * 1024 * 1024, // 64MB, less than WASM max_memory_allocation (128MB)
                max_disk_bytes: 512 * 1024 * 1024,  // 512MB
                max_network_bps: 50 * 1024 * 1024,  // 50MB/s
            },
            network_config: NetworkConfig::default(),
            max_concurrent_requests: 100,
            request_timeout_ms: 30000,
        };

        assert!(runtime.validate_config(&valid_config).is_ok());

        let invalid_config = InstanceConfig {
            task_id: "task-xyz".to_string(),
            artifact_id: "artifact-xyz".to_string(),
            runtime_type: RuntimeType::Process, // Different runtime type for testing / 用于测试的不同运行时类型
            runtime_config: HashMap::new(),
            task_config: HashMap::new(),
            artifact: None,
            environment: HashMap::new(),
            resource_limits: InstanceResourceLimits::default(),
            network_config: NetworkConfig::default(),
            max_concurrent_requests: 100,
            request_timeout_ms: 30000,
        };

        assert!(runtime.validate_config(&invalid_config).is_err());
    }

    #[test]
    fn test_wasm_execution_stats() {
        let mut stats = WasmExecutionStats::default();
        assert_eq!(stats.total_executions, 0);
        assert_eq!(stats.average_execution_time_ms, 0.0);

        // Simulate execution / 模拟执行
        stats.total_executions = 5;
        stats.total_execution_time_ms = 1000;
        stats.average_execution_time_ms =
            stats.total_execution_time_ms as f64 / stats.total_executions as f64;

        assert_eq!(stats.average_execution_time_ms, 200.0);
    }

    #[tokio::test]
    async fn test_default_entry_prefers_start() {
        let runtime_config = RuntimeConfig {
            runtime_type: RuntimeType::Wasm,
            settings: HashMap::new(),
            global_environment: HashMap::new(),
            spearlet_config: None,
            project_files: Default::default(),
            resource_pool: super::super::ResourcePoolConfig::default(),
        };

        let runtime = WasmRuntime::new(&runtime_config).unwrap();

        let valid_config = InstanceConfig {
            task_id: "task-xyz".to_string(),
            artifact_id: "artifact-xyz".to_string(),
            runtime_type: RuntimeType::Wasm,
            runtime_config: HashMap::new(),
            task_config: HashMap::new(),
            artifact: None,
            environment: HashMap::new(),
            resource_limits: InstanceResourceLimits {
                max_cpu_cores: 0.5,
                max_memory_bytes: 64 * 1024 * 1024,
                max_disk_bytes: 512 * 1024 * 1024,
                max_network_bps: 50 * 1024 * 1024,
            },
            network_config: NetworkConfig::default(),
            max_concurrent_requests: 100,
            request_timeout_ms: 30000,
        };
        // According to current logic, missing valid wasm module bytes should error
        let result = runtime.create_instance(&valid_config).await;
        assert!(result.is_err());
    }

    #[test]
    fn test_blocking_pool_saturation_does_not_starve_async() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Condvar, Mutex};
        use std::time::Duration;

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .max_blocking_threads(2)
            .build()
            .unwrap();

        runtime.block_on(async {
            let gate = Arc::new((Mutex::new(false), Condvar::new()));
            let mut joins = Vec::new();
            for _ in 0..64 {
                let gate = gate.clone();
                joins.push(tokio::task::spawn_blocking(move || {
                    let (mu, cv) = &*gate;
                    let mut open = mu.lock().unwrap();
                    while !*open {
                        open = cv.wait(open).unwrap();
                    }
                }));
            }

            let ticks = Arc::new(AtomicUsize::new(0));
            let ticks2 = ticks.clone();
            let handle = tokio::spawn(async move {
                for _ in 0..50 {
                    ticks2.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            });

            let res = tokio::time::timeout(Duration::from_secs(2), handle).await;
            assert!(res.is_ok());
            assert_eq!(ticks.load(Ordering::SeqCst), 50);

            {
                let (mu, cv) = &*gate;
                let mut open = mu.lock().unwrap();
                *open = true;
                cv.notify_all();
            }
            for j in joins {
                let _ = j.await;
            }
        });
    }
}

#[cfg(test)]
mod wasm_runtime_tests {
    use super::*;
    use crate::spearlet::execution::archive::{
        ArchiveAppendResult, ArchiveArtifact, ArchiveError, ArchiveLogLine, ExecutionArchiveWriter,
    };
    use crate::spearlet::execution::host_api::{clear_wasm_logs_by_execution, DefaultHostApi};
    use crate::spearlet::execution::instance::{
        InstanceConfig, InstanceResourceLimits, NetworkConfig, TaskInstance,
    };
    use crate::spearlet::execution::runtime::{RuntimeConfig, RuntimeType};
    use std::collections::HashMap;
    use std::sync::Arc;

    fn rt_cfg() -> RuntimeConfig {
        RuntimeConfig {
            runtime_type: RuntimeType::Wasm,
            settings: HashMap::new(),
            global_environment: HashMap::new(),
            spearlet_config: None,
            project_files: Default::default(),
            resource_pool: super::super::ResourcePoolConfig::default(),
        }
    }

    fn dummy_instance_config() -> InstanceConfig {
        InstanceConfig {
            task_id: "task-1".to_string(),
            artifact_id: "art-1".to_string(),
            runtime_type: RuntimeType::Wasm,
            runtime_config: HashMap::new(),
            task_config: HashMap::new(),
            artifact: None,
            environment: HashMap::new(),
            resource_limits: InstanceResourceLimits::default(),
            network_config: NetworkConfig::default(),
            max_concurrent_requests: 1,
            request_timeout_ms: 1000,
        }
    }

    fn test_module_bytes_returning_zero() -> Vec<u8> {
        wat::parse_str(
            r#"
            (module
                (func (export "main") (result i32)
                    i32.const 0
                )
            )
            "#,
        )
        .expect("valid wat")
    }

    #[derive(Debug, Default)]
    struct RecordingArchiveWriter {
        lines: parking_lot::Mutex<Vec<ArchiveLogLine>>,
    }

    #[async_trait::async_trait]
    impl ExecutionArchiveWriter for RecordingArchiveWriter {
        async fn append_logs(
            &self,
            _execution_id: &str,
            next_seq: u64,
            lines: Vec<ArchiveLogLine>,
        ) -> Result<ArchiveAppendResult, ArchiveError> {
            let accepted = lines.len() as u64;
            self.lines.lock().extend(lines);
            Ok(ArchiveAppendResult {
                acked_seq: next_seq.saturating_add(accepted).saturating_sub(1),
                next_seq: next_seq.saturating_add(accepted),
                truncated: false,
                accepted,
            })
        }

        async fn put_artifact(
            &self,
            _execution_id: &str,
            _artifact: ArchiveArtifact,
        ) -> Result<(), ArchiveError> {
            Ok(())
        }

        async fn finalize(&self, _execution_id: &str) -> Result<(), ArchiveError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn test_flush_execution_logs_delegates_wasm_buffer_through_runtime_trait() {
        let runtime = WasmRuntime::new(&rt_cfg()).unwrap();
        let instance = Arc::new(TaskInstance::new(
            "task-1".to_string(),
            dummy_instance_config(),
        ));
        let writer = RecordingArchiveWriter::default();
        let execution_id = "exec-flush-runtime-trait";
        clear_wasm_logs_by_execution(execution_id);

        let api = DefaultHostApi::new(rt_cfg()).with_instance_id("inst-1".to_string());
        api.set_scoped_execution_id(Some(execution_id.to_string()));
        api.wasm_log_write("info", "hello-from-wasm");
        api.set_scoped_execution_id(None);

        let mut runtime_log_cursor = 0;
        let mut archive_next_seq = 1;
        runtime
            .flush_execution_logs(
                &instance,
                execution_id,
                &mut runtime_log_cursor,
                &mut archive_next_seq,
                &writer,
            )
            .await
            .unwrap();

        let lines = writer.lines.lock().clone();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].stream.as_deref(), Some("wasm"));
        assert_eq!(lines[0].message, "hello-from-wasm");
        assert!(runtime_log_cursor >= 1);
        assert_eq!(archive_next_seq, 2);

        clear_wasm_logs_by_execution(execution_id);
    }

    #[tokio::test]
    async fn test_prepare_execution_logs_clears_previous_wasm_buffer() {
        let runtime = WasmRuntime::new(&rt_cfg()).unwrap();
        let instance = Arc::new(TaskInstance::new(
            "task-1".to_string(),
            dummy_instance_config(),
        ));
        let execution_id = "exec-prepare-runtime-trait";
        clear_wasm_logs_by_execution(execution_id);

        let api = DefaultHostApi::new(rt_cfg()).with_instance_id("inst-1".to_string());
        api.set_scoped_execution_id(Some(execution_id.to_string()));
        api.wasm_log_write("info", "stale-log");
        api.set_scoped_execution_id(None);
        assert!(
            !crate::spearlet::execution::host_api::get_wasm_logs_by_execution(
                execution_id,
                None,
                10
            )
            .is_empty()
        );

        runtime
            .prepare_execution_logs(&instance, execution_id)
            .await
            .unwrap();

        assert!(
            crate::spearlet::execution::host_api::get_wasm_logs_by_execution(
                execution_id,
                None,
                10
            )
            .is_empty()
        );
    }

    #[tokio::test]
    async fn test_execute_updates_state_and_stats() {
        let rt = WasmRuntime::new(&rt_cfg()).unwrap();
        let mh = WasmModuleHandle {
            module_id: uuid::Uuid::new_v4().to_string(),
            module_name: "user_module".to_string(),
            module_size: 0,
            module_hash: "h".to_string(),
            compilation_time: std::time::SystemTime::now(),
            exported_functions: vec!["main".to_string()],
            memory_usage: 0,
            module_bytes: test_module_bytes_returning_zero(),
        };

        let state = WasmInstanceState {
            initialized: true,
            memory_usage: 0,
            fuel_remaining: 1000,
            last_execution_time: None,
            is_running: false,
            current_function: None,
        };

        let (tx, rx) = std::sync::mpsc::channel::<WasmWorkerRequest>();
        std::thread::spawn(move || {
            while let Ok(r) = rx.recv() {
                match r {
                    WasmWorkerRequest::Stop { reply_tx } => {
                        let _ = reply_tx.send(Ok(Vec::new()));
                        break;
                    }
                    WasmWorkerRequest::Invoke { reply_tx, .. } => {
                        let _ = reply_tx.send(Ok(b"[0]".to_vec()));
                    }
                }
            }
        });

        let handle = WasmInstanceHandle {
            instance_id: uuid::Uuid::new_v4().to_string(),
            module_handle: mh,
            state: Arc::new(Mutex::new(state)),
            execution_stats: Arc::new(Mutex::new(WasmExecutionStats::default())),
            req_tx: tx,
            req_rx: Arc::new(Mutex::new(None)),
            exec_lock: Arc::new(tokio::sync::Mutex::new(())),
            #[cfg(feature = "wasmedge")]
            worker_task: Arc::new(Mutex::new(None)),
        };
        let instance = Arc::new(TaskInstance::new(
            "task-1".to_string(),
            dummy_instance_config(),
        ));

        let out = rt
            .execute_wasm_function(
                &instance,
                &handle,
                "exec-test",
                "main",
                Some(30_000),
                &std::collections::HashMap::new(),
                &[],
            )
            .await
            .unwrap();
        assert_eq!(out, b"[0]");
        let s = handle.state.lock().await.clone();
        assert!(!s.is_running);
        assert!(s.current_function.is_none());
        let stats = handle.execution_stats.lock().await.clone();
        assert_eq!(stats.total_executions, 1);
    }

    #[tokio::test]
    async fn test_execute_returns_error_when_already_running() {
        use std::time::Duration;
        let rt = WasmRuntime::new(&rt_cfg()).unwrap();
        let mh = WasmModuleHandle {
            module_id: uuid::Uuid::new_v4().to_string(),
            module_name: "user_module".to_string(),
            module_size: 0,
            module_hash: "h".to_string(),
            compilation_time: std::time::SystemTime::now(),
            exported_functions: vec!["main".to_string()],
            memory_usage: 0,
            module_bytes: test_module_bytes_returning_zero(),
        };

        let state = WasmInstanceState {
            initialized: true,
            memory_usage: 0,
            fuel_remaining: 1000,
            last_execution_time: None,
            is_running: false,
            current_function: None,
        };

        let (tx, rx) = std::sync::mpsc::channel::<WasmWorkerRequest>();
        std::thread::spawn(move || {
            while let Ok(r) = rx.recv() {
                match r {
                    WasmWorkerRequest::Stop { reply_tx } => {
                        let _ = reply_tx.send(Ok(Vec::new()));
                        break;
                    }
                    WasmWorkerRequest::Invoke { reply_tx, .. } => {
                        std::thread::sleep(Duration::from_millis(150));
                        let _ = reply_tx.send(Ok(Vec::new()));
                    }
                }
            }
        });

        let handle = WasmInstanceHandle {
            instance_id: uuid::Uuid::new_v4().to_string(),
            module_handle: mh,
            state: Arc::new(Mutex::new(state)),
            execution_stats: Arc::new(Mutex::new(WasmExecutionStats::default())),
            req_tx: tx,
            req_rx: Arc::new(Mutex::new(None)),
            exec_lock: Arc::new(tokio::sync::Mutex::new(())),
            #[cfg(feature = "wasmedge")]
            worker_task: Arc::new(Mutex::new(None)),
        };
        let instance = Arc::new(TaskInstance::new(
            "task-1".to_string(),
            dummy_instance_config(),
        ));

        let _hold = handle.exec_lock.lock().await;
        // Attempt an execution while lock is held; should fail fast
        let h2 = rt
            .execute_wasm_function(
                &instance,
                &handle,
                "exec-test",
                "main",
                Some(30_000),
                &std::collections::HashMap::new(),
                &[],
            )
            .await;
        assert!(h2.is_err());
        if let Err(ExecutionError::InvalidRequest { message }) = h2 {
            assert!(message.contains("already in progress"));
        } else {
            panic!("expected InvalidRequest error");
        }
        drop(_hold);
    }

    #[tokio::test]
    async fn test_stop_instance_emits_native_stop_facts() {
        let mut rt = WasmRuntime::new(&rt_cfg()).unwrap();
        let inst_cfg = dummy_instance_config();
        let instance = Arc::new(TaskInstance::new(
            inst_cfg.task_id.clone(),
            inst_cfg.clone(),
        ));

        let mh = WasmModuleHandle {
            module_id: uuid::Uuid::new_v4().to_string(),
            module_name: "user_module".to_string(),
            module_size: 0,
            module_hash: "h".to_string(),
            compilation_time: std::time::SystemTime::now(),
            exported_functions: vec!["main".to_string()],
            memory_usage: 0,
            module_bytes: vec![],
        };

        let state = WasmInstanceState {
            initialized: true,
            memory_usage: 0,
            fuel_remaining: 1000,
            last_execution_time: None,
            is_running: false,
            current_function: None,
        };
        let (tx, rx) = std::sync::mpsc::channel::<WasmWorkerRequest>();
        std::thread::spawn(move || {
            while let Ok(r) = rx.recv() {
                match r {
                    WasmWorkerRequest::Stop { reply_tx } => {
                        let _ = reply_tx.send(Ok(Vec::new()));
                        break;
                    }
                    WasmWorkerRequest::Invoke { reply_tx, .. } => {
                        let _ = reply_tx.send(Ok(Vec::new()));
                    }
                }
            }
        });
        let handle = WasmInstanceHandle {
            instance_id: uuid::Uuid::new_v4().to_string(),
            module_handle: mh,
            state: Arc::new(Mutex::new(state)),
            execution_stats: Arc::new(Mutex::new(WasmExecutionStats::default())),
            req_tx: tx,
            req_rx: Arc::new(Mutex::new(None)),
            exec_lock: Arc::new(tokio::sync::Mutex::new(())),
            #[cfg(feature = "wasmedge")]
            worker_task: Arc::new(Mutex::new(None)),
        };
        instance.set_runtime_handle(Arc::new(handle));

        rt.start_instance(&instance).await.unwrap();
        let (events, mut observed) = tokio::sync::mpsc::unbounded_channel();
        rt.bind_instance_lifecycle_sender(events);
        rt.stop_instance(&instance).await.unwrap();
        assert_eq!(
            observed.try_recv().unwrap().state,
            InstanceLifecycleState::Stopping
        );
        assert_eq!(
            observed.try_recv().unwrap().state,
            InstanceLifecycleState::Stopped
        );
    }

    #[tokio::test]
    async fn test_unlimited_fuel_budget_keeps_instance_healthy_and_reports_unlimited_metric() {
        let rt = WasmRuntime::new(&test_rt_cfg_with_wasm_settings(serde_json::json!({
            "security_config": {
                "fuel_limit": 0
            }
        })))
        .unwrap();
        let inst_cfg = dummy_instance_config();
        let instance = Arc::new(TaskInstance::new(
            inst_cfg.task_id.clone(),
            inst_cfg.clone(),
        ));
        let handle = rt
            .create_wasm_instance(
                WasmModuleHandle {
                    module_id: uuid::Uuid::new_v4().to_string(),
                    module_name: "user_module".to_string(),
                    module_size: 0,
                    module_hash: "h".to_string(),
                    compilation_time: std::time::SystemTime::now(),
                    exported_functions: vec!["main".to_string()],
                    memory_usage: 0,
                    module_bytes: test_module_bytes_returning_zero(),
                },
                &inst_cfg,
            )
            .await
            .expect("instance handle");
        instance.set_runtime_handle(Arc::new(handle));

        assert!(rt.health_check(&instance).await.expect("health check"));

        let metrics = rt.get_metrics(&instance).await.expect("metrics");
        assert_eq!(
            metrics.get("fuel_remaining"),
            Some(&serde_json::Value::Null)
        );
        assert_eq!(
            metrics.get("fuel_budget_unlimited"),
            Some(&serde_json::Value::Bool(true))
        );
    }
}
