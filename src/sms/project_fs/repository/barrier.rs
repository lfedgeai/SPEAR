//! Healthy publications share admission; uncertain outcomes recover exclusively.
//! 健康提交共享准入；结果未知时排他恢复。
use crate::storage::kv::KvStore;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::sync::{OwnedRwLockReadGuard, RwLock};
use tonic::Status;

#[derive(Default)]
pub(super) struct PublicationBarrier {
    gate: Arc<RwLock<()>>,
    uncertain: AtomicBool,
}

impl PublicationBarrier {
    pub(super) async fn admit(&self, kv: &dyn KvStore) -> Result<OwnedRwLockReadGuard<()>, Status> {
        loop {
            let guard = self.gate.clone().read_owned().await;
            if !self.uncertain.load(Ordering::Acquire) {
                return Ok(guard);
            }
            // Never upgrade a read guard; recovery drains all in-flight publications.
            // 不升级读守卫；恢复必须等待全部在途提交退出。
            drop(guard);
            self.recover(kv, false).await?;
        }
    }

    pub(super) async fn sync(&self, kv: &dyn KvStore) -> Result<(), Status> {
        self.recover(kv, true).await
    }

    async fn recover(&self, kv: &dyn KvStore, force: bool) -> Result<(), Status> {
        let _exclusive = self.gate.write().await;
        if force || self.uncertain.load(Ordering::Acquire) {
            self.uncertain.store(true, Ordering::Release);
            kv.sync()
                .await
                .map_err(crate::sms::services::error::SmsError::from)
                .map_err(Status::from)?;
            self.uncertain.store(false, Ordering::Release);
        }
        Ok(())
    }

    pub(super) fn attempt(&self) -> PublicationAttempt<'_> {
        PublicationAttempt {
            uncertain: &self.uncertain,
            confirmed: false,
        }
    }
}

/// Only recovery clears shared uncertainty; another successful writer cannot.
/// 只有恢复能清除共享未知状态；其他写者成功不能清除它。
pub(super) struct PublicationAttempt<'a> {
    uncertain: &'a AtomicBool,
    confirmed: bool,
}

impl PublicationAttempt<'_> {
    pub(super) fn confirm(&mut self) {
        self.confirmed = true;
    }
}

impl Drop for PublicationAttempt<'_> {
    fn drop(&mut self) {
        if !self.confirmed {
            self.uncertain.store(true, Ordering::Release);
        }
    }
}
