//! Cancellation belongs to the waiter; completion and draining belong to the VM worker.
//! 等待方负责取消，VM worker 负责完成与等待清理。

use crate::spearlet::execution::host_api::{
    termination::{clear_execution_termination_request, register_execution_termination_request},
    DefaultHostApi,
};
use parking_lot::Mutex;
use std::sync::Arc;

pub(super) struct Invocation {
    host: DefaultHostApi,
    execution_id: String,
    finished: Mutex<bool>,
}

impl Invocation {
    pub fn new(host: DefaultHostApi, execution_id: &str) -> Arc<Self> {
        Arc::new(Self {
            host,
            execution_id: execution_id.into(),
            finished: Mutex::new(false),
        })
    }

    pub fn cancel(&self) {
        // Serialize the signal with completion so a late Drop cannot recreate cleared state.
        // 信号与完成操作串行化，避免迟到的 Drop 重新创建已清理的终止状态。
        let finished = self.finished.lock();
        if !*finished {
            register_execution_termination_request(
                &self.execution_id,
                -libc::ECANCELED,
                Some("wasmi invocation waiter cancelled".into()),
            );
            self.host.cancel();
        }
    }

    pub async fn drain(&self) {
        self.host.shutdown().await;
    }

    pub fn finish(&self) {
        // Only called by the blocking worker, after unwinding any borrowed guest callback.
        // 仅由阻塞 worker 在借用的 guest 回调已退出后调用。
        tokio::runtime::Handle::current().block_on(self.drain());
        let mut finished = self.finished.lock();
        *finished = true;
        clear_execution_termination_request(&self.execution_id);
    }
}

pub(super) struct InvocationWaiter(pub Arc<Invocation>);

impl Drop for InvocationWaiter {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
