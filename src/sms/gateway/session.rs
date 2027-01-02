//! Exclusive binding between one endpoint connection and its new execution.
//! 一条 endpoint 连接与其新建 execution 的独占绑定。
use super::{
    trigger::submit_gateway_trigger_for_task, ExecutionStreamHub, ExecutionStreamRegistry,
    GatewayState,
};
use crate::{proto::sms::Task, sms::session_trigger_store::TriggerSourceKind};
use axum::extract::ws::Message;
use dashmap::mapref::entry::Entry;
use std::{
    collections::HashSet,
    sync::{atomic::Ordering, Arc},
};
use tokio::sync::mpsc::UnboundedSender;
use uuid::Uuid;

/// Close the observable session even if the connection future is cancelled.
/// 即使连接 future 被取消，也会关闭可观测的会话记录。
pub(crate) struct OpenSession<'a> {
    store: &'a crate::sms::session_trigger_store::SessionTriggerStore,
    id: String,
    closed: bool,
}

impl<'a> OpenSession<'a> {
    pub(crate) fn new(
        store: &'a crate::sms::session_trigger_store::SessionTriggerStore,
        task: &Task,
        endpoint: &str,
    ) -> Self {
        let session = store.create_session(&task.task_id, endpoint, TriggerSourceKind::Session);
        Self {
            store,
            id: session.session_id,
            closed: false,
        }
    }
    pub(crate) fn id(&self) -> &str {
        &self.id
    }
    pub(crate) fn upstream_unavailable(&mut self) {
        self.store.close_session_with_failure(
            &self.id,
            crate::sms::session_trigger_store::GatewayFailureClass::UpstreamUnavailable,
            1013,
            "upstream unavailable",
        );
        self.closed = true;
    }
}

impl Drop for OpenSession<'_> {
    fn drop(&mut self) {
        if !self.closed {
            self.store.close_session(&self.id);
        }
    }
}

pub(crate) struct SessionBinding {
    registry: ExecutionStreamRegistry,
    hub: Arc<ExecutionStreamHub>,
    client_id: String,
    streams: HashSet<u32>,
}

impl SessionBinding {
    pub(crate) async fn connect(
        state: &GatewayState,
        task: &Task,
        session_id: &str,
        out: UnboundedSender<Message>,
    ) -> Result<Self, String> {
        let trigger = submit_gateway_trigger_for_task(
            state,
            task,
            TriggerSourceKind::Session,
            Some(session_id),
            crate::spearlet::execution::DEFAULT_ENTRY_FUNCTION_NAME,
        )
        .await
        .map_err(|err| err.message())?;
        let binding = Self::reserve(&state.execution_stream_registry, &trigger.execution_id, out)?;
        // Bound address resolution and the upstream WebSocket handshake together.
        // 地址解析与上游 WebSocket 握手共用连接超时。
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            binding.hub.ensure_started(state),
        )
        .await
        .map_err(|_| "upstream connect timeout".to_owned())??;
        Ok(binding)
    }

    fn reserve(
        registry: &ExecutionStreamRegistry,
        execution_id: &str,
        out: UnboundedSender<Message>,
    ) -> Result<Self, String> {
        let Entry::Vacant(slot) = registry.hubs.entry(execution_id.to_owned()) else {
            return Err("execution already bound to a session".into());
        };
        let hub = Arc::new(ExecutionStreamHub {
            execution_id: execution_id.to_owned(),
            router: crate::sms::stream_mux::ExecutionStreamRouter::new(),
            clients: Default::default(),
            started: Default::default(),
            healthy: true.into(),
            cancel: Default::default(),
        });
        let client_id = Uuid::new_v4().to_string();
        hub.clients.insert(client_id.clone(), out);
        slot.insert(hub.clone());
        Ok(Self {
            registry: registry.clone(),
            hub,
            client_id,
            streams: HashSet::new(),
        })
    }

    pub(crate) fn execution_id(&self) -> &str {
        &self.hub.execution_id
    }

    pub(crate) fn admit_stream(&mut self, id: u32, limit: usize) -> bool {
        if self.streams.contains(&id) {
            return true;
        }
        self.streams.len() < limit && self.streams.insert(id)
    }
    pub(crate) fn end_stream(&mut self, id: u32) -> bool {
        self.streams.remove(&id)
    }

    pub(crate) async fn forward(&self, frame: &[u8]) -> Result<(), String> {
        if !self.hub.healthy.load(Ordering::Relaxed) {
            return Err("session upstream execution is unhealthy".into());
        }
        let result = self.hub.forward_client_binary(&self.client_id, frame).await;
        if result.is_err() {
            self.hub.healthy.store(false, Ordering::Relaxed);
        }
        result
    }
}

impl Drop for SessionBinding {
    fn drop(&mut self) {
        // Also runs on cancelled startup; no await or replacement hub lookup.
        // 启动被取消时同样执行；不需等待，也不会重新查找替代 hub。
        self.hub.clients.remove(&self.client_id);
        self.hub.cancel.cancel();
        self.registry.hubs.remove(self.execution_id());
    }
}

#[cfg(test)]
mod tests;
