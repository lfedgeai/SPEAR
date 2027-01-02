//! In-flight reads outlive session pins, but never their owning future.
//! 在途读取可晚于会话 pin 结束，但绝不超过所属 future 的生命周期。
use std::sync::{Arc, Mutex, Weak};
use tonic::Status;

pub(super) struct ReadPin {
    project: String,
    content: String,
}

pub(super) struct ReadPins {
    entries: Mutex<Vec<Weak<ReadPin>>>,
    limit: usize,
}

impl ReadPins {
    pub fn new(limit: usize) -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
            limit,
        }
    }

    /// Caller holds the content guard through validation and registration.
    /// 调用方在校验和登记期间持有内容守卫。
    pub fn acquire(&self, project: &str, content: &str) -> Result<Arc<ReadPin>, Status> {
        let mut entries = self.entries.lock().unwrap();
        entries.retain(|pin| pin.strong_count() > 0);
        if entries.len() >= self.limit {
            return Err(Status::resource_exhausted(
                "Filesystem active read limit exceeded",
            ));
        }
        let pin = Arc::new(ReadPin {
            project: project.into(),
            content: content.into(),
        });
        entries.push(Arc::downgrade(&pin));
        Ok(pin)
    }

    /// GC checks under the same content guard; weak entries cannot extend IO ownership.
    /// GC 持有同一内容守卫检查；弱引用项不会延长 IO 所有权。
    pub fn protects(&self, project: &str, content: &str) -> bool {
        self.entries.lock().unwrap().iter().any(|pin| {
            pin.upgrade()
                .is_some_and(|pin| pin.project == project && pin.content == content)
        })
    }
}

#[cfg(test)]
#[path = "read_pin_tests.rs"]
mod tests;
