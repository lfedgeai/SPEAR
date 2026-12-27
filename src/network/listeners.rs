//! Process-owned HTTP and gRPC listeners / 由进程持有的 HTTP 和 gRPC 监听器。
use std::{fmt, future::Future, io};
use tokio::task::JoinSet;
use tokio::time::{timeout_at, Instant};
use tokio_util::sync::{CancellationToken, WaitForCancellationFutureOwned};

#[derive(Default)]
struct Listeners {
    stop: CancellationToken,
    tasks: JoinSet<io::Result<()>>,
}

impl Listeners {
    fn spawn<F, E>(
        &mut self,
        name: &'static str,
        serve: impl FnOnce(WaitForCancellationFutureOwned) -> F,
    ) where
        F: Future<Output = Result<(), E>> + Send + 'static,
        E: fmt::Display,
    {
        let stop = self.stop.clone();
        let server = serve(stop.clone().cancelled_owned());
        self.tasks.spawn(async move {
            match server.await {
                Err(error) => Err(io::Error::other(format!("{name}: {error}"))),
                Ok(()) if !stop.is_cancelled() => {
                    Err(io::Error::other(format!("{name} stopped unexpectedly")))
                }
                Ok(()) => Ok(()),
            }
        });
    }

    async fn drain(&mut self, deadline: Instant, stage: &'static str) -> io::Result<()> {
        self.stop.cancel();
        let mut first_error = None;
        while !self.tasks.is_empty() {
            let exit = timeout_at(deadline, self.tasks.join_next())
                .await
                .map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!(
                            "{stage} drain timed out ({} listener tasks outstanding)",
                            self.tasks.len()
                        ),
                    )
                })?;
            if let Some(Err(error)) = exit.map(|r| r.map_err(io::Error::other).and_then(|r| r)) {
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

/// Both binaries keep their internal RPC server available until the last HTTP listener exits.
/// 两个进程都在最后一个 HTTP 监听器退出后才关闭内部 RPC。
pub struct ProcessListeners {
    http: Listeners,
    grpc: Listeners,
}

impl ProcessListeners {
    pub fn with_grpc<F, E>(serve: impl FnOnce(WaitForCancellationFutureOwned) -> F) -> Self
    where
        F: Future<Output = Result<(), E>> + Send + 'static,
        E: fmt::Display,
    {
        let mut listeners = Self {
            grpc: Listeners::default(),
            http: Listeners::default(),
        };
        listeners.grpc.spawn("gRPC", serve);
        listeners
    }

    pub fn add_http<F, E>(
        &mut self,
        name: &'static str,
        serve: impl FnOnce(WaitForCancellationFutureOwned) -> F,
    ) where
        F: Future<Output = Result<(), E>> + Send + 'static,
        E: fmt::Display,
    {
        self.http.spawn(name, serve);
    }

    pub async fn unexpected_exit(&mut self) -> io::Error {
        let exit = tokio::select! {
            Some(exit) = self.http.tasks.join_next() => exit,
            Some(exit) = self.grpc.tasks.join_next() => exit,
        };
        exit.map_err(io::Error::other)
            .and_then(|r| r)
            .expect_err("listener stop has not been requested")
    }

    pub async fn shutdown(mut self, deadline: Instant) -> io::Result<()> {
        let http = self.http.drain(deadline, "HTTP").await;
        // Even on HTTP failure signal gRPC, without resetting its remaining budget.
        // HTTP 出错也通知 gRPC 关闭，不重置剩余时间。
        let grpc = self.grpc.drain(deadline, "gRPC").await;
        http.and(grpc)
    }
}
