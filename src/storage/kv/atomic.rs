//! Bounded atomic writes; an unknown commit is not a rollback.
//! 有界原子写入；提交结果未知不等同于回滚。

/// One mutation in an ordered batch / 有序批次中的单个修改。
#[derive(Debug, Clone)]
pub enum KvMutation {
    Put(String, Vec<u8>),
    Delete(String),
}

/// Callers may retry rejection only after correcting its cause.
/// 调用方只能在修正原因后重试明确拒绝；未知结果需要权威重读。
#[derive(Debug, thiserror::Error)]
pub enum AtomicWriteError {
    #[error("Atomic write rejected: {0}")]
    Rejected(String),
    #[error("Atomic write outcome unknown: {0}")]
    Unknown(String),
}

/// Bound temporary batch allocations before cloning inputs / 克隆输入前限制临时批次内存。
pub(super) fn validate(mutations: &[KvMutation]) -> Result<(), AtomicWriteError> {
    const MAX_OPERATIONS: usize = 1024;
    const MAX_BYTES: usize = 16 * 1024 * 1024;
    if mutations.len() > MAX_OPERATIONS {
        return Err(AtomicWriteError::Rejected(
            "batch exceeds 1024 operations".into(),
        ));
    }
    let bytes = mutations.iter().try_fold(0usize, |total, item| {
        let (key, value_len) = match item {
            KvMutation::Put(key, value) => (key, value.len()),
            KvMutation::Delete(key) => (key, 0),
        };
        total.checked_add(key.len())?.checked_add(value_len)
    });
    if bytes.is_none_or(|bytes| bytes > MAX_BYTES) {
        return Err(AtomicWriteError::Rejected("batch exceeds 16 MiB".into()));
    }
    Ok(())
}
