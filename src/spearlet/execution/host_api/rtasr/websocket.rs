//! Bridge guest queues/readiness to the independent realtime driver.
//! 将 guest 队列和就绪状态桥接到独立的实时驱动。

use super::{
    readiness::rtasr_poll_mask,
    segmentation::{maybe_enqueue_autoflush_locked, next_autoflush_deadline},
};
use super::{RtAsrResolvedTransportPlan, RtAsrResolvedWebsocketPlan, RtAsrWebsocketConnectSpec};
use crate::spearlet::execution::{
    ai::realtime::{OutboundMessage, RealtimeIo, RealtimeSession},
    host_api::DefaultHostApi,
    hostcall::{
        fd_table::FdTable,
        types::{FdInner, PollEvents, RtAsrConnState, RtAsrSendItem},
    },
};
use std::sync::{Arc, Weak};

#[cfg(test)]
mod tests;

struct RealtimeFd {
    table: Weak<FdTable>,
    fd: i32,
    outbound: Arc<tokio::sync::Notify>,
    cancel: tokio_util::sync::CancellationToken,
}

impl RealtimeFd {
    fn update(
        &self,
        update: impl FnOnce(&mut crate::spearlet::execution::hostcall::types::RtAsrState),
    ) {
        let Some(table) = self.table.upgrade() else {
            return;
        };
        let Some(entry) = table.get(self.fd) else {
            return;
        };
        {
            let Ok(mut entry) = entry.lock() else {
                return;
            };
            if entry.closed {
                return;
            }
            let FdInner::RtAsr(state) = &mut entry.inner else {
                return;
            };
            update(state);
            entry.poll_mask = rtasr_poll_mask(state, false);
        }
        table.notify_watchers(self.fd);
    }

    fn finish(&self, result: Result<(), String>) {
        self.update(|state| match result {
            Ok(()) => state.state = RtAsrConnState::Closed,
            Err(message) => {
                state.state = RtAsrConnState::Error;
                state.last_error = Some(message);
            }
        });
        if let Some(table) = self.table.upgrade() {
            if let Some(entry) = table.get(self.fd) {
                entry.lock().unwrap().poll_mask.insert(PollEvents::HUP);
            }
            table.notify_watchers(self.fd);
        }
    }
}

#[async_trait::async_trait]
impl RealtimeIo for RealtimeFd {
    async fn next_message(&self) -> Result<Option<OutboundMessage>, String> {
        loop {
            // Register before inspecting the queue so a concurrent enqueue cannot be lost.
            // 检查队列前登记通知，避免并发入队丢失唤醒。
            let changed = self.outbound.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let (item, deadline) = {
                let Some(table) = self.table.upgrade() else {
                    return Ok(None);
                };
                let Some(entry) = table.get(self.fd) else {
                    return Ok(None);
                };
                let (item, deadline) = {
                    let mut entry = entry.lock().map_err(|_| "FD lock poisoned")?;
                    if entry.closed {
                        return Ok(None);
                    }
                    let FdInner::RtAsr(state) = &mut entry.inner else {
                        return Err("FD kind mismatch".into());
                    };
                    if matches!(state.state, RtAsrConnState::Closed | RtAsrConnState::Error) {
                        return Ok(None);
                    }
                    maybe_enqueue_autoflush_locked(state, std::time::Instant::now());
                    let item = state.send_queue.pop_front();
                    if let Some(item) = &item {
                        state.send_queue_bytes =
                            state.send_queue_bytes.saturating_sub(item.byte_len());
                    }
                    let deadline = next_autoflush_deadline(state);
                    entry.poll_mask = rtasr_poll_mask(state, false);
                    (item, deadline)
                };
                if item.is_some() {
                    table.notify_watchers(self.fd);
                }
                (item, deadline)
            };
            if let Some(item) = item {
                return Ok(Some(match item {
                    RtAsrSendItem::Audio(bytes) => OutboundMessage::Audio(bytes),
                    RtAsrSendItem::WsText(text) => OutboundMessage::Control(text),
                }));
            }
            // Idle/manual sessions have no timer; only a real segmentation deadline wakes us.
            // 空闲/手动分段会话不启动计时器，只有实际分段截止时间才会定时唤醒。
            let due = async {
                match deadline {
                    Some(at) => tokio::time::sleep_until(at.into()).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = self.cancel.cancelled() => return Ok(None),
                _ = &mut changed => {}
                _ = due => {}
            }
        }
    }

    fn on_control_sent(&self) {
        self.update(|state| state.pending_flush = false);
    }

    fn on_ready(&self) {
        self.update(|state| state.state = RtAsrConnState::Connected);
    }

    fn on_event(&self, payload: Vec<u8>) {
        self.update(|state| {
            state.recv_queue_bytes = state.recv_queue_bytes.saturating_add(payload.len());
            state.recv_queue.push_back(payload);
            while state.recv_queue_bytes > state.max_recv_queue_bytes {
                let Some(oldest) = state.recv_queue.pop_front() else {
                    break;
                };
                state.recv_queue_bytes = state.recv_queue_bytes.saturating_sub(oldest.len());
                state.dropped_events = state.dropped_events.wrapping_add(1);
            }
        });
    }
}

impl DefaultHostApi {
    pub(super) fn start_realtime_session(&self, fd: i32, spec: RtAsrWebsocketConnectSpec) {
        let Some(entry) = self.fd_table.get(fd) else {
            return;
        };
        let (cancel, outbound) = {
            let entry = entry.lock().unwrap();
            let FdInner::RtAsr(state) = &entry.inner else {
                return;
            };
            (state.cancel.clone(), state.notify_outbound.clone())
        };
        let io = Arc::new(RealtimeFd {
            table: Arc::downgrade(&self.fd_table),
            fd,
            outbound,
            cancel: cancel.clone(),
        });
        let completion = io.clone();
        let environment = self.runtime_config.global_environment.clone();
        let engine = self.ai_engine_holder.get();
        // Realtime sessions keep their existing instance lifetime, independent of invocation FDs.
        // 实时会话保留现有实例生命周期，独立于单次调用 FD。
        self.instance_tasks.spawn(
            &self.task_runtime, self.instance_cancellation(cancel), None,
            async move {
                let invocation = engine.prepare_streaming(&spec.request).await.map_err(|error| {
                    format!("rtasr websocket transport requested, but no speech_to_text websocket backend available: {error}")
                })?;
                let crate::spearlet::execution::ai::streaming::StreamingPlan::Websocket(plan) = invocation.plan;
                let RtAsrResolvedTransportPlan::Websocket(RtAsrResolvedWebsocketPlan {
                    plan, ws_url_override, client_secret_override,
                }) = spec.resolve_plan(plan);
                RealtimeSession { plan, ws_url_override, client_secret_override, environment }
                    .run(io.as_ref()).await
            },
            move |result| completion.finish(result.unwrap_or_else(|failure| Err(format!("realtime task {failure:?}")))),
        );
    }
}
