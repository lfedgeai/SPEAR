//! Verify notification-driven queue waits and deterministic segmentation deadlines.
//! 验证通知驱动的队列等待及确定性的分段截止时间。

use super::super::segmentation::next_autoflush_deadline;
use super::*;
use crate::spearlet::execution::{
    hostcall::types::{RtAsrClientCommitConfig, RtAsrSegmentationStrategy, RtAsrState},
    runtime::{ResourcePoolConfig, RuntimeConfig, RuntimeType},
};
use futures::{
    task::{waker, ArcWake},
    Future,
};
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    task::{Context, Poll},
    time::{Duration, Instant},
};

#[derive(Default)]
struct WakeCount(AtomicUsize);
impl ArcWake for WakeCount {
    fn wake_by_ref(this: &Arc<Self>) {
        this.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn bridge() -> (DefaultHostApi, i32, RealtimeFd) {
    let host = DefaultHostApi::new(RuntimeConfig {
        runtime_type: RuntimeType::Wasm,
        settings: Default::default(),
        global_environment: Default::default(),
        spearlet_config: None,
        project_files: Default::default(),
        resource_pool: ResourcePoolConfig::default(),
    });
    let fd = host.rtasr_create();
    let entry = host.fd_table.get(fd).unwrap();
    let entry = entry.lock().unwrap();
    let FdInner::RtAsr(state) = &entry.inner else {
        unreachable!()
    };
    let io = RealtimeFd {
        table: Arc::downgrade(&host.fd_table),
        fd,
        outbound: state.notify_outbound.clone(),
        cancel: state.cancel.clone(),
    };
    (host, fd, io)
}

#[tokio::test]
async fn idle_writer_has_no_periodic_wakeups_and_audio_enqueue_wakes_it() {
    let (host, fd, io) = bridge();
    let count = Arc::new(WakeCount::default());
    let waker = waker(count.clone());
    let mut cx = Context::from_waker(&waker);
    let mut next = Box::pin(io.next_message());
    assert!(next.as_mut().poll(&mut cx).is_pending());
    count.0.store(0, Ordering::SeqCst);
    // A legacy 5ms poll would wake this future while no work is available.
    // 旧的 5ms 轮询会在没有工作时唤醒此 future。
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(count.0.load(Ordering::SeqCst), 0);
    assert_eq!(host.rtasr_write(fd, &[1, 2]), 2);
    assert!(count.0.load(Ordering::SeqCst) > 0);
    assert!(
        matches!(next.as_mut().poll(&mut cx), Poll::Ready(Ok(Some(OutboundMessage::Audio(bytes)))) if bytes == [1, 2])
    );
    host.shutdown().await;
}

#[tokio::test]
async fn controls_and_close_wake_an_already_waiting_consumer() {
    for command in [4, 5, 6] {
        let (host, fd, io) = bridge();
        assert_eq!(host.rtasr_write(fd, &[1, 2]), 2);
        io.next_message().await.unwrap().unwrap();
        let mut next = Box::pin(io.next_message());
        assert!(futures::poll!(next.as_mut()).is_pending());
        let payload = if command == 4 {
            Some(br#"{"type":"session.update"}"#.as_slice())
        } else {
            None
        };
        host.rtasr_ctl(fd, command, payload).unwrap();
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(1), next)
                .await
                .unwrap()
                .unwrap(),
            Some(OutboundMessage::Control(_))
        ));
        let mut next = Box::pin(io.next_message());
        assert!(futures::poll!(next.as_mut()).is_pending());
        host.rtasr_close(fd);
        assert!(tokio::time::timeout(Duration::from_secs(1), next)
            .await
            .unwrap()
            .unwrap()
            .is_none());
        host.shutdown().await;
    }
}

#[test]
fn segmentation_deadline_combines_triggers_gap_capacity_and_pending_state() {
    let now = Instant::now();
    let mut state = RtAsrState::default();
    state.segmentation.strategy = RtAsrSegmentationStrategy::ClientCommit;
    state.segmentation.client_commit = Some(RtAsrClientCommitConfig {
        flush_interval_ms: Some(200),
        silence_ms: Some(50),
        min_flush_gap_ms: 100,
        ..Default::default()
    });
    state.last_flush_at = now;
    state.last_audio_at = now + Duration::from_millis(30);
    state.buffered_audio_bytes_since_flush = 4;
    assert_eq!(
        next_autoflush_deadline(&state),
        Some(now + Duration::from_millis(100))
    );
    maybe_enqueue_autoflush_locked(&mut state, now + Duration::from_millis(99));
    assert!(state.send_queue.is_empty());
    maybe_enqueue_autoflush_locked(&mut state, now + Duration::from_millis(100));
    assert_eq!(state.send_queue.len(), 1);
    assert!(state.pending_flush);
    assert_eq!(next_autoflush_deadline(&state), None);
    state.pending_flush = false;
    state.buffered_audio_bytes_since_flush = 1;
    state.max_send_queue_bytes = 0;
    assert_eq!(next_autoflush_deadline(&state), None);
    state.max_send_queue_bytes = 4096;
    state.segmentation.strategy = RtAsrSegmentationStrategy::Manual;
    assert_eq!(next_autoflush_deadline(&state), None);
}

#[tokio::test]
async fn byte_trigger_waits_for_gap_then_flushes_without_more_audio() {
    let (host, fd, io) = bridge();
    host.rtasr_ctl(fd, 7, Some(br#"{"strategy":"client_commit","client_commit":{"max_buffer_bytes":2,"min_flush_gap_ms":60}}"#)).unwrap();
    host.rtasr_write(fd, &[1, 2]);
    assert!(matches!(
        io.next_message().await.unwrap(),
        Some(OutboundMessage::Audio(_))
    ));
    let next = tokio::time::timeout(Duration::from_secs(1), io.next_message())
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(next, Some(OutboundMessage::Control(text)) if text.contains("input_audio_buffer.commit"))
    );
    host.shutdown().await;
}
