use crate::spearlet::execution::host_api::DefaultHostApi;
use std::future::Future;
use std::sync::OnceLock;

/// Process-wide configuration for the fallback host I/O runtime used only when no external
/// Tokio runtime is active.
/// 仅在外部 Tokio runtime 不存在时生效的进程级 fallback host I/O runtime 配置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HostRuntimeConfig {
    /// Worker thread count for the shared fallback runtime.
    /// 共享 fallback runtime 的 worker 线程数。
    pub worker_threads: usize,
}

impl Default for HostRuntimeConfig {
    fn default() -> Self {
        Self { worker_threads: 2 }
    }
}

impl HostRuntimeConfig {
    /// Reject unusable zero values while preserving the existing default.
    /// 拒绝不可用的 0 值，同时保留现有默认值。
    fn normalized(self) -> Self {
        if self.worker_threads == 0 {
            Self::default()
        } else {
            self
        }
    }
}

static HOST_RUNTIME_CONFIG: OnceLock<HostRuntimeConfig> = OnceLock::new();
static HOST_RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

/// Run one async host-side operation from a synchronous host API entrypoint.
/// 从同步 host API 入口执行一次异步 host 侧操作。
fn block_on_host_future<F>(fut: F) -> F::Output
where
    F: Future,
{
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        // Host calls can execute on a Tokio worker thread after the runtime is already active.
        // Re-enter the runtime through `block_in_place` so MCP/tool helpers do not panic with
        // "Cannot start a runtime from within a runtime".
        // host call 可能运行在已经进入 Tokio runtime 的 worker 线程上，因此需要先通过
        // `block_in_place` 让出当前 worker，再重新进入 runtime，避免 MCP/tool 辅助逻辑触发
        // “Cannot start a runtime from within a runtime” 这类嵌套 runtime panic。
        return tokio::task::block_in_place(|| handle.block_on(fut));
    }

    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(fut)
}

impl DefaultHostApi {
    pub(super) fn block_on<F>(&self, fut: F) -> F::Output
    where
        F: Future,
    {
        block_on_host_future(fut)
    }

    pub(super) fn spawn_background<F>(&self, fut: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.task_runtime.spawn(fut);
    }
}

/// Install the process-wide fallback host runtime configuration once before first runtime
/// initialization. Later calls keep the first successful configuration.
/// 在首次初始化 runtime 之前安装一次进程级 fallback host runtime 配置；
/// 后续调用保持第一次成功安装的配置。
pub(super) fn configure_host_runtime(config: HostRuntimeConfig) {
    let _ = install_host_runtime_config(&HOST_RUNTIME_CONFIG, config);
}

/// Capture the embedding runtime once; synchronous embedders share one I/O runtime.
/// 一次性获取宿主 runtime；同步嵌入方共享一个 I/O runtime。
pub(super) fn host_runtime() -> tokio::runtime::Handle {
    host_runtime_with_slots(&HOST_RUNTIME_CONFIG, &HOST_RUNTIME)
}

fn install_host_runtime_config(
    config_slot: &OnceLock<HostRuntimeConfig>,
    config: HostRuntimeConfig,
) -> HostRuntimeConfig {
    let config = config.normalized();
    if let Some(current) = config_slot.get().copied() {
        return current;
    }
    let _ = config_slot.set(config);
    config_slot.get().copied().unwrap_or(config)
}

fn effective_host_runtime_config(config_slot: &OnceLock<HostRuntimeConfig>) -> HostRuntimeConfig {
    config_slot.get().copied().unwrap_or_default().normalized()
}

fn host_runtime_with_slots(
    config_slot: &OnceLock<HostRuntimeConfig>,
    runtime_slot: &OnceLock<tokio::runtime::Runtime>,
) -> tokio::runtime::Handle {
    tokio::runtime::Handle::try_current().unwrap_or_else(|_| {
        let config = effective_host_runtime_config(config_slot);
        runtime_slot
            .get_or_init(|| {
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(config.worker_threads)
                    .enable_all()
                    .build()
                    .expect("host I/O runtime")
            })
            .handle()
            .clone()
    })
}

#[cfg(test)]
mod tests {
    use super::{
        block_on_host_future, effective_host_runtime_config, host_runtime_with_slots,
        install_host_runtime_config, HostRuntimeConfig,
    };
    use std::sync::OnceLock;

    #[test]
    fn block_on_host_future_runs_without_runtime() {
        assert_eq!(block_on_host_future(async { 7 }), 7);
    }

    #[test]
    fn block_on_host_future_reenters_multithread_runtime() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();

        let value = runtime.block_on(async {
            tokio::spawn(async { block_on_host_future(async { 40 + 2 }) })
                .await
                .unwrap()
        });

        assert_eq!(value, 42);
    }

    #[test]
    fn host_runtime_config_defaults_to_two_workers() {
        let config_slot = OnceLock::new();

        assert_eq!(
            effective_host_runtime_config(&config_slot),
            HostRuntimeConfig { worker_threads: 2 }
        );
    }

    #[test]
    fn host_runtime_config_first_successful_install_wins() {
        let config_slot = OnceLock::new();

        assert_eq!(
            install_host_runtime_config(&config_slot, HostRuntimeConfig { worker_threads: 4 }),
            HostRuntimeConfig { worker_threads: 4 }
        );
        assert_eq!(
            install_host_runtime_config(&config_slot, HostRuntimeConfig { worker_threads: 8 }),
            HostRuntimeConfig { worker_threads: 4 }
        );
        assert_eq!(
            effective_host_runtime_config(&config_slot),
            HostRuntimeConfig { worker_threads: 4 }
        );
    }

    #[test]
    fn host_runtime_config_rejects_zero_and_keeps_default() {
        let config_slot = OnceLock::new();

        assert_eq!(
            install_host_runtime_config(&config_slot, HostRuntimeConfig { worker_threads: 0 }),
            HostRuntimeConfig { worker_threads: 2 }
        );
        assert_eq!(
            effective_host_runtime_config(&config_slot),
            HostRuntimeConfig { worker_threads: 2 }
        );
    }

    #[test]
    fn host_runtime_uses_configured_worker_count_for_fallback_runtime() {
        let config_slot = OnceLock::new();
        let runtime_slot = OnceLock::new();
        install_host_runtime_config(&config_slot, HostRuntimeConfig { worker_threads: 3 });

        let handle = host_runtime_with_slots(&config_slot, &runtime_slot);
        let value = handle.block_on(async { 42 });

        assert_eq!(value, 42);
        assert!(runtime_slot.get().is_some());
        assert_eq!(
            effective_host_runtime_config(&config_slot),
            HostRuntimeConfig { worker_threads: 3 }
        );
    }
}
