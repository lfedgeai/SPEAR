use std::io;
use std::sync::Arc;
use tokio::task::JoinSet;

/// A controller runs on the process runtime; it never spawns its own loop.
/// 控制器在进程运行时执行，不自行派生循环任务。
#[async_trait::async_trait]
pub trait Controller: Send + Sync {
    fn name(&self) -> &'static str;
    async fn serve(&self) -> io::Result<()>;
    fn shutdown(&self);
}

#[derive(Default)]
pub struct ControllerGroup {
    controllers: Vec<Arc<dyn Controller>>,
}

impl ControllerGroup {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, controller: Arc<dyn Controller>) {
        self.controllers.push(controller);
    }

    pub fn start(self) -> RunningControllers {
        let mut workers = JoinSet::new();
        for controller in &self.controllers {
            let worker = controller.clone();
            workers.spawn(async move { (worker.name(), worker.serve().await) });
        }
        RunningControllers {
            group: self,
            workers,
        }
    }
}

/// Dropping the owner aborts remaining tasks; only shutdown confirms a drain.
/// 丢弃所有者会中止剩余任务；只有等待 shutdown 才能确认排空。
#[must_use]
pub struct RunningControllers {
    group: ControllerGroup,
    workers: JoinSet<(&'static str, io::Result<()>)>,
}

impl RunningControllers {
    /// During normal service any controller exit is unexpected.
    /// 服务运行期间任何控制器提前退出都属于异常。
    pub async fn unexpected_exit(&mut self) -> io::Error {
        match self.workers.join_next().await {
            Some(Ok((name, Ok(())))) => io::Error::other(format!("{name} stopped unexpectedly")),
            Some(Ok((name, Err(error)))) => {
                io::Error::new(error.kind(), format!("{name}: {error}"))
            }
            Some(Err(error)) => io::Error::other(error),
            None => std::future::pending().await,
        }
    }

    pub async fn shutdown(mut self) -> io::Result<()> {
        for c in &self.group.controllers {
            c.shutdown();
        }
        let mut failure = None;
        while let Some(exit) = self.workers.join_next().await {
            let result = exit
                .map_err(io::Error::other)
                .and_then(|(_, result)| result);
            if let Err(error) = result {
                failure.get_or_insert(error);
            }
        }
        failure.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests;
