//! Cursor pages use the same ordered range contract on every backend.
//! 游标分页在各后端使用同一有序范围契约。

use super::{KvError, RangeOptions};

/// Largest metadata page; callers must iterate to read more / 元数据单页上限；更多数据须迭代读取。
pub const MAX_PAGE_SIZE: usize = 1024;

/// Translate an exclusive cursor without assuming ASCII keys.
/// 转换排他游标，不假设键仅包含 ASCII 字符。
pub(super) fn options(
    prefix: &str,
    after: Option<&str>,
    limit: usize,
    reverse: bool,
) -> Result<RangeOptions, KvError> {
    if limit > MAX_PAGE_SIZE {
        return Err(KvError::InvalidArgument(
            "KV page exceeds 1024 entries".into(),
        ));
    }
    if after.is_some_and(|key| !key.starts_with(prefix)) {
        return Err(KvError::InvalidArgument(
            "KV cursor is outside its prefix".into(),
        ));
    }
    let start_key = if reverse {
        prefix.to_owned()
    } else {
        after.map_or_else(|| prefix.to_owned(), |key| format!("{key}\0"))
    };
    let end_key = if reverse && after.is_some() {
        after.map(str::to_owned)
    } else {
        prefix_end(prefix)
    };
    Ok(RangeOptions {
        start_key: Some(start_key),
        end_key,
        limit: Some(limit),
        reverse,
    })
}

/// UTF-8 preserves scalar ordering; skip the surrogate gap.
/// UTF-8 保持标量顺序；递增时跳过代理码点区间。
fn prefix_end(prefix: &str) -> Option<String> {
    for (offset, ch) in prefix.char_indices().rev() {
        let next = match ch as u32 {
            0x10ffff => continue,
            0xd7ff => 0xe000,
            value => value + 1,
        };
        let mut end = prefix[..offset].to_owned();
        end.push(char::from_u32(next).expect("valid Unicode successor"));
        return Some(end);
    }
    None
}

impl RangeOptions {
    /// Empty ranges must not reach BTreeMap's panicking bounds / 空范围不得传给会 panic 的 BTreeMap 边界。
    pub(super) fn is_empty(&self) -> bool {
        self.limit == Some(0)
            || matches!((&self.start_key, &self.end_key), (Some(start), Some(end)) if start >= end)
    }
}
