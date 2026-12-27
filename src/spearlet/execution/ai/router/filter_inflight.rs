use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crate::proto::spearlet::FilterResponse;
use crate::spearlet::execution::ai::ir::{CanonicalError, Operation};

type FilterResult = Result<FilterResponse, CanonicalError>;

/// Process-local registry for inflight router-filter waiters.
/// 进程内 router-filter inflight waiter 注册表。
pub struct InflightRegistry {
    waiters: Arc<parking_lot::Mutex<HashMap<String, tokio::sync::oneshot::Sender<FilterResult>>>>,
}

/// Async waiter removes its registration on completion, timeout or cancellation.
/// 异步 waiter 在完成、超时或取消时移除注册。
pub struct WaitHandle {
    correlation_id: String,
    rx: tokio::sync::oneshot::Receiver<FilterResult>,
    waiters: Arc<parking_lot::Mutex<HashMap<String, tokio::sync::oneshot::Sender<FilterResult>>>>,
}

impl InflightRegistry {
    pub fn new() -> Self {
        Self {
            waiters: Default::default(),
        }
    }

    pub fn register(&self, correlation_id: String) -> WaitHandle {
        let (tx, rx) = tokio::sync::oneshot::channel::<FilterResult>();
        self.waiters.lock().insert(correlation_id.clone(), tx);
        WaitHandle {
            correlation_id,
            rx,
            waiters: self.waiters.clone(),
        }
    }

    pub fn finish_with_response(&self, resp: FilterResponse) {
        let cid = resp.correlation_id.clone();
        let tx = self.waiters.lock().remove(&cid);
        if let Some(tx) = tx {
            let _ = tx.send(Ok(resp));
        }
    }

    pub fn finish_with_error(&self, correlation_id: &str, err: CanonicalError) {
        let tx = self.waiters.lock().remove(correlation_id);
        if let Some(tx) = tx {
            let _ = tx.send(Err(err));
        }
    }

    pub fn cancel(&self, correlation_id: &str) {
        self.waiters.lock().remove(correlation_id);
    }
}

impl WaitHandle {
    pub fn correlation_id(&self) -> &str {
        &self.correlation_id
    }

    pub async fn wait(
        mut self,
        timeout: Duration,
        operation: &Operation,
    ) -> Result<FilterResponse, CanonicalError> {
        tokio::time::timeout(timeout, &mut self.rx)
            .await
            .map_err(|_| CanonicalError {
                code: "router_filter_timeout".to_string(),
                message: "router filter decision timed out".to_string(),
                retryable: true,
                operation: Some(operation.clone()),
            })?
            .map_err(|_| CanonicalError {
                code: "router_filter_unavailable".into(),
                message: "router filter response channel closed".into(),
                retryable: true,
                operation: Some(operation.clone()),
            })?
    }
}

impl Drop for WaitHandle {
    fn drop(&mut self) {
        self.waiters.lock().remove(&self.correlation_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn wait_handle_receives_completed_response() {
        let registry = InflightRegistry::new();
        let handle = registry.register("cid-1".to_string());
        registry.finish_with_response(FilterResponse {
            correlation_id: "cid-1".to_string(),
            decision_id: "d1".to_string(),
            decisions: vec![],
            final_action: None,
            debug: HashMap::new(),
        });
        let resp = handle
            .wait(Duration::from_millis(10), &Operation::ChatCompletions)
            .await
            .expect("response should be delivered");
        assert_eq!(resp.correlation_id, "cid-1");
    }

    // Dropping or timing out a waiter must release its sender registration.
    // 丢弃或超时的 waiter 必须释放其 sender 注册。
    #[tokio::test]
    async fn cancelled_and_expired_waiters_are_removed() {
        let registry = InflightRegistry::new();
        let handle = registry.register("drop".into());
        assert_eq!(registry.waiters.lock().len(), 1);
        drop(handle);
        assert!(registry.waiters.lock().is_empty());

        let handle = registry.register("timeout".into());
        let error = handle
            .wait(Duration::from_millis(1), &Operation::SpeechToText)
            .await
            .unwrap_err();
        assert_eq!(error.code, "router_filter_timeout");
        assert!(registry.waiters.lock().is_empty());
    }
}
