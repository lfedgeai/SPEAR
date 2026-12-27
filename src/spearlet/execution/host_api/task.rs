//! Translate host termination into a cancellation future without retaining the host.
//! 将宿主终止信号转为取消 future，不持有 host。

use super::DefaultHostApi;
use tokio_util::sync::CancellationToken;

impl DefaultHostApi {
    pub(super) fn execution_cancellation(
        &self,
        closed: CancellationToken,
    ) -> impl std::future::Future<Output = ()> + Send + 'static {
        let execution_id = self.resolved_execution_id();
        let executions = self.execution_termination_requests.clone();
        let instance = self.instance_cancellation(closed);
        async move {
            let execution = async {
                match execution_id {
                    Some(id) => executions.wait_for_termination(&id).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = instance => {}
                _ = execution => {}
            }
        }
    }

    pub(super) fn instance_cancellation(
        &self,
        closed: CancellationToken,
    ) -> impl std::future::Future<Output = ()> + Send + 'static {
        let id = self.instance_id.clone();
        let instances = self.instance_termination_requests.clone();
        async move {
            let terminated = async {
                match id {
                    Some(id) => instances.wait_for_termination(&id).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = closed.cancelled() => {}
                _ = terminated => {}
            }
        }
    }
}
