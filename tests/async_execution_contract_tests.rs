//! Contracts for scheduling, cancellation, cached responses and realtime ownership.
//! 调度、取消、缓存响应与实时连接归属的契约测试。

use futures::{SinkExt, StreamExt};
use spear_next::spearlet::execution::{
    ai::{
        realtime::{OutboundMessage, RealtimeIo, RealtimeSession},
        router::filter_inflight::InflightRegistry,
        streaming::{StreamingWebsocketPlan, WebsocketPlan},
    },
    hostcall::{
        fd_table::FdTable,
        response::{ResponsePublisher, ResponseState},
        types::{FdEntry, FdFlags, FdInner, FdKind, PollEvents},
    },
    runtime::task_scope::{HostTaskScope, TaskFailure},
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

struct DropFlag(Arc<AtomicBool>);
impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn inline_work_can_borrow_non_send_state_and_shutdown_waits_for_cleanup() {
    use std::{cell::Cell, rc::Rc};
    let scope = HostTaskScope::default();
    let state = Rc::new(Cell::new(0));
    let (started_tx, started_rx) = oneshot::channel();
    let (cleanup_tx, cleanup_rx) = oneshot::channel();
    let cleanup_gate = tokio::sync::Notify::new();
    let running = scope.run_inline(std::future::pending(), None, |context| async {
        let result = context
            .run(async {
                state.set(1);
                started_tx.send(()).unwrap();
                std::future::pending::<()>().await;
            })
            .await;
        assert_eq!(result, Err(TaskFailure::Cancelled));
        cleanup_tx.send(()).unwrap();
        cleanup_gate.notified().await;
        state.set(2);
    });
    let shutdown = async {
        started_rx.await.unwrap();
        scope.cancel();
        cleanup_rx.await.unwrap();
        let waiting = scope.shutdown();
        tokio::pin!(waiting);
        // Cleanup belongs to the same tracked operation, not a detached follow-up.
        // 清理属于同一被跟踪操作，而非分离的后续任务。
        assert!(futures::poll!(waiting.as_mut()).is_pending());
        cleanup_gate.notify_one();
        waiting.await;
    };
    let (result, ()) = tokio::time::timeout(Duration::from_secs(1), async {
        tokio::join!(running, shutdown)
    })
    .await
    .unwrap();
    assert_eq!(result, Ok(()));
    assert_eq!(state.get(), 2);
    assert_eq!(
        scope
            .run_inline(std::future::pending(), None, |_| async {
                panic!("closed scope accepted borrowed work");
            })
            .await,
        Err(TaskFailure::Cancelled)
    );
}

#[tokio::test]
async fn scope_shutdown_drops_work_and_rejects_new_tasks() {
    let scope = HostTaskScope::default();
    let dropped = Arc::new(AtomicBool::new(false));
    let guard = DropFlag(dropped.clone());
    let (tx, rx) = oneshot::channel();
    assert!(scope.spawn(
        &tokio::runtime::Handle::current(),
        std::future::pending(),
        None,
        async move {
            let _guard = guard;
            std::future::pending::<()>().await;
        },
        move |result| {
            let _ = tx.send(result);
        },
    ));
    tokio::time::timeout(Duration::from_secs(1), scope.shutdown())
        .await
        .unwrap();
    assert_eq!(rx.await.unwrap(), Err(TaskFailure::Cancelled));
    assert!(dropped.load(Ordering::SeqCst));
    assert!(!scope.spawn(
        &tokio::runtime::Handle::current(),
        std::future::pending(),
        None,
        async {},
        |_| {}
    ));
}

#[tokio::test]
async fn scope_reports_deadline_and_panic_as_terminal_outcomes() {
    for panic in [false, true] {
        let scope = HostTaskScope::default();
        let (tx, rx) = oneshot::channel();
        scope.spawn(
            &tokio::runtime::Handle::current(),
            std::future::pending(),
            Some(Duration::from_millis(20)),
            async move {
                if panic {
                    panic!("test worker failure");
                }
                std::future::pending::<()>().await;
            },
            move |result| {
                let _ = tx.send(result);
            },
        );
        let result = tokio::time::timeout(Duration::from_secs(1), rx)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            result,
            Err(if panic {
                TaskFailure::Panicked
            } else {
                TaskFailure::Timeout
            })
        );
        scope.shutdown().await;
    }
}

#[test]
fn response_publication_is_cached_and_close_wins_over_late_results() {
    for close_first in [false, true] {
        let table = Arc::new(FdTable::new(100));
        let state = Arc::new(ResponseState::<Vec<u8>>::default());
        let fd = table.alloc(FdEntry {
            kind: FdKind::AsrResponse,
            flags: FdFlags::EMPTY,
            poll_mask: PollEvents::EMPTY,
            watchers: Default::default(),
            closed: false,
            inner: FdInner::AsrResponse(state.clone()),
        });
        let completion = ResponsePublisher::new(&table, fd, state.clone());
        assert_eq!(state.recv(true, || None), Err(-libc::EAGAIN));
        if close_first {
            assert_eq!(table.close(fd), 0);
        }
        completion.complete(b"result".to_vec(), false);
        if close_first {
            assert_eq!(state.recv(true, || None), Err(-libc::EBADF));
            assert!(state.result.lock().unwrap().is_none());
        } else {
            assert_eq!(state.recv(true, || None).unwrap(), b"result");
            assert_eq!(state.recv(true, || None).unwrap(), b"result");
            assert!(table
                .get(fd)
                .unwrap()
                .lock()
                .unwrap()
                .poll_mask
                .intersects(PollEvents::IN));
        }
    }
}

#[tokio::test]
async fn external_filter_wait_yields_and_cancels_without_leaking_a_waiter() {
    let registry = Arc::new(InflightRegistry::new());
    let wait = registry.register("cancelled".into());
    let pending = tokio::spawn(async move {
        wait.wait(
            Duration::from_secs(60),
            &spear_next::spearlet::execution::ai::ir::Operation::SpeechToText,
        )
        .await
    });
    // A current-thread runtime must remain responsive while the filter is pending.
    // filter 等待期间，单线程 runtime 仍必须保持响应。
    tokio::time::timeout(Duration::from_secs(1), tokio::task::yield_now())
        .await
        .unwrap();
    pending.abort();
    assert!(pending.await.unwrap_err().is_cancelled());
    let wait = registry.register("cancelled".into());
    registry.finish_with_response(spear_next::proto::spearlet::FilterResponse {
        correlation_id: "cancelled".into(),
        decision_id: "new".into(),
        decisions: vec![],
        final_action: None,
        debug: Default::default(),
    });
    assert_eq!(
        wait.wait(
            Duration::from_secs(1),
            &spear_next::spearlet::execution::ai::ir::Operation::SpeechToText
        )
        .await
        .unwrap()
        .decision_id,
        "new"
    );
}

struct TestIo {
    ready: mpsc::UnboundedSender<()>,
    events: mpsc::UnboundedSender<Vec<u8>>,
    writer_started: mpsc::UnboundedSender<()>,
    writer_dropped: Arc<AtomicBool>,
}

#[async_trait::async_trait]
impl RealtimeIo for TestIo {
    async fn next_message(&self) -> Result<Option<OutboundMessage>, String> {
        let _guard = DropFlag(self.writer_dropped.clone());
        let _ = self.writer_started.send(());
        std::future::pending().await
    }
    fn on_control_sent(&self) {}
    fn on_event(&self, event: Vec<u8>) {
        let _ = self.events.send(event);
    }
    fn on_ready(&self) {
        let _ = self.ready.send(());
    }
}

fn session(address: std::net::SocketAddr) -> RealtimeSession {
    RealtimeSession {
        plan: StreamingWebsocketPlan {
            prepare: vec![],
            websocket: WebsocketPlan {
                url: format!("ws://{address}"),
                headers: vec![],
                client_events: vec![serde_json::json!({"type": "session.update"})],
                features: Default::default(),
            },
        },
        ws_url_override: None,
        client_secret_override: None,
        environment: Default::default(),
    }
}

#[tokio::test]
async fn realtime_waits_for_ack_and_drops_writer_when_reader_closes() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (configured_tx, configured_rx) = oneshot::channel();
    let (ack_tx, ack_rx) = oneshot::channel();
    let (close_tx, close_rx) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        assert!(socket.next().await.unwrap().unwrap().is_text());
        configured_tx.send(()).unwrap();
        ack_rx.await.unwrap();
        socket
            .send(Message::Text(r#"{"type":"session.updated"}"#.into()))
            .await
            .unwrap();
        close_rx.await.unwrap();
        socket.close(None).await.unwrap();
    });
    let (ready_tx, mut ready_rx) = mpsc::unbounded_channel();
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let (writer_tx, mut writer_rx) = mpsc::unbounded_channel();
    let dropped = Arc::new(AtomicBool::new(false));
    let io = TestIo {
        ready: ready_tx,
        events: event_tx,
        writer_started: writer_tx,
        writer_dropped: dropped.clone(),
    };
    let driver = tokio::spawn(async move { session(address).run(&io).await });
    configured_rx.await.unwrap();
    assert!(ready_rx.try_recv().is_err());
    ack_tx.send(()).unwrap();
    ready_rx.recv().await.unwrap();
    writer_rx.recv().await.unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&event_rx.recv().await.unwrap()).unwrap()
            ["type"],
        "session.updated"
    );
    close_tx.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(1), driver)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(dropped.load(Ordering::SeqCst));
    server.await.unwrap();
}

#[tokio::test]
async fn cancellation_during_session_setup_closes_the_socket() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (accepted_tx, accepted_rx) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        socket.next().await.unwrap().unwrap();
        accepted_tx.send(()).unwrap();
        let end = tokio::time::timeout(Duration::from_secs(1), socket.next())
            .await
            .unwrap();
        assert!(matches!(
            end,
            None | Some(Err(_)) | Some(Ok(Message::Close(_)))
        ));
    });
    let (tx, _) = mpsc::unbounded_channel();
    let (events, _) = mpsc::unbounded_channel();
    let io = TestIo {
        ready: tx.clone(),
        events,
        writer_started: tx,
        writer_dropped: Default::default(),
    };
    let scope = HostTaskScope::default();
    let closed = CancellationToken::new();
    let (done_tx, done_rx) = oneshot::channel();
    scope.spawn(
        &tokio::runtime::Handle::current(),
        closed.clone().cancelled_owned(),
        None,
        async move { session(address).run(&io).await },
        move |result| {
            let _ = done_tx.send(result);
        },
    );
    accepted_rx.await.unwrap();
    closed.cancel();
    assert_eq!(done_rx.await.unwrap(), Err(TaskFailure::Cancelled));
    scope.shutdown().await;
    server.await.unwrap();
}
