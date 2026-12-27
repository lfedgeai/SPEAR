//! Cleanup deadlines must drop owned work and wait for its resource destructors.
//! 清理截止时间必须丢弃所属工作，并等待其资源析构完成。

use super::*;
use tokio::sync::oneshot;

struct DropSignal(Option<oneshot::Sender<()>>);

impl Drop for DropSignal {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}

#[tokio::test]
async fn cleanup_grace_aborts_stalled_runner_and_waits_for_drop() {
    let scope = HostTaskScope::default();
    let (started_tx, started_rx) = oneshot::channel();
    let (dropped_tx, mut dropped_rx) = oneshot::channel();
    assert!(scope.spawn_with_context(
        &Handle::current(),
        std::future::pending(),
        None,
        move |context| async move {
            let _resource = DropSignal(Some(dropped_tx));
            started_tx.send(()).unwrap();
            assert_eq!(
                context.run(std::future::pending::<()>()).await,
                Err(TaskFailure::Cancelled)
            );
            std::future::pending::<()>().await;
        },
    ));
    started_rx.await.unwrap();
    tokio::time::timeout(
        Duration::from_secs(1),
        scope.shutdown_with_grace(Duration::from_millis(20)),
    )
    .await
    .unwrap();
    assert_eq!(dropped_rx.try_recv(), Ok(()));
    assert!(scope.is_closed());
}

#[tokio::test]
async fn graceful_cleanup_finishes_before_shutdown_returns() {
    let scope = HostTaskScope::default();
    let (started_tx, started_rx) = oneshot::channel();
    let (cleanup_tx, mut cleanup_rx) = oneshot::channel();
    scope.spawn_with_context(
        &Handle::current(),
        std::future::pending(),
        None,
        move |context| async move {
            started_tx.send(()).unwrap();
            let _ = context.run(std::future::pending::<()>()).await;
            tokio::task::yield_now().await;
            cleanup_tx.send(()).unwrap();
        },
    );
    started_rx.await.unwrap();
    scope.shutdown().await;
    assert_eq!(cleanup_rx.try_recv(), Ok(()));
    assert!(!scope.0.abort.is_cancelled());
}
