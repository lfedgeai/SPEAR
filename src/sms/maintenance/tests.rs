//! A failed worker does not strand peers or skip pending writes.
//! 单个 worker 失败不应遗留同伴或跳过待完成的写入。
use super::*;

#[tokio::test]
async fn maintenance_panic_is_observed_and_peers_finish() {
    let mut owner = SmsMaintenance {
        stop: CancellationToken::new(),
        workers: JoinSet::new(),
        mutation_tracker: Default::default(),
    };
    let finish = CancellationToken::new();
    let release = finish.clone();
    let stop = owner.stop.clone();
    owner.workers.spawn(async move {
        stop.cancelled().await;
        release.cancelled().await;
    });
    owner.workers.spawn(async { panic!("maintenance fixture") });
    let failure = owner.unexpected_exit().await;
    assert!(failure
        .get_ref()
        .and_then(|e| e.downcast_ref::<JoinError>())
        .unwrap()
        .is_panic());
    let mut shutdown = Box::pin(owner.shutdown());
    assert!(futures::poll!(&mut shutdown).is_pending());
    finish.cancel();
    shutdown.await.unwrap();
}
