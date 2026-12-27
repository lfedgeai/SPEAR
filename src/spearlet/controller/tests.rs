//! Exercise exit supervision and draining independently / 分别验证退出监督与排空。
use super::*;
use tokio_util::sync::CancellationToken;

struct Failure;

#[async_trait::async_trait]
impl Controller for Failure {
    fn name(&self) -> &'static str {
        "registration"
    }
    async fn serve(&self) -> io::Result<()> {
        Err(io::ErrorKind::TimedOut.into())
    }
    fn shutdown(&self) {}
}

#[derive(Default)]
struct Peer {
    stop: CancellationToken,
    finish: CancellationToken,
}

#[async_trait::async_trait]
impl Controller for Peer {
    fn name(&self) -> &'static str {
        "peer"
    }
    async fn serve(&self) -> io::Result<()> {
        self.stop.cancelled().await;
        self.finish.cancelled().await;
        Ok(())
    }
    fn shutdown(&self) {
        self.stop.cancel();
    }
}

#[tokio::test]
async fn controller_failure_is_observed_before_peer_drain() {
    let peer = Arc::new(Peer::default());
    let mut group = ControllerGroup::new();
    group.register(peer.clone());
    group.register(Arc::new(Failure));
    let mut owner = group.start();
    assert_eq!(
        owner.unexpected_exit().await.kind(),
        io::ErrorKind::TimedOut
    );
    let mut drain = Box::pin(owner.shutdown());
    assert!(futures::poll!(&mut drain).is_pending());
    assert!(peer.stop.is_cancelled());
    peer.finish.cancel();
    drain.await.unwrap();
}

#[tokio::test]
async fn empty_group_waits_for_external_shutdown() {
    let mut owner = ControllerGroup::new().start();
    assert!(futures::poll!(Box::pin(owner.unexpected_exit())).is_pending());
    owner.shutdown().await.unwrap();
}
