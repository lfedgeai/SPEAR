//! Divide one SMS read-cache budget before opening either database.
//! 在打开任一数据库之前分配 SMS 统一读缓存预算。
use crate::storage::kv::KvStoreConfig;

const CACHE_PARAM: &str = "max_cache_size_mb";

/// Memory is volatile data, not an evictable database cache.
/// Memory 存放易失数据，不属于可淘汰的数据库缓存。
fn uses_cache(config: &KvStoreConfig) -> Result<bool, String> {
    match config.backend.as_str() {
        "rocksdb" => Ok(true),
        "memory" => Ok(false),
        _ => Err(format!(
            "Unsupported SMS cache backend '{}'",
            config.backend
        )),
    }
}

pub(super) fn allocate(
    total_mb: u64,
    metadata: &mut KvStoreConfig,
    index: &mut KvStoreConfig,
) -> Result<(), String> {
    let total = usize::try_from(total_mb)
        .ok()
        .filter(|value| *value > 0 && value.checked_mul(1024 * 1024).is_some())
        .ok_or("SMS database max_cache_size_mb must be positive and fit usize bytes")?;
    let metadata_cached = uses_cache(metadata)?;
    let index_cached = uses_cache(index)?;
    let explicit = index
        .get_param(CACHE_PARAM)
        .map(|value| value.parse::<usize>())
        .transpose()
        .map_err(|_| "Invalid index_kv max_cache_size_mb")?;
    if explicit.is_some() && !index_cached {
        return Err("index_kv max_cache_size_mb requires rocksdb".into());
    }
    let index_mb = if index_cached {
        explicit.unwrap_or(if metadata_cached { total / 2 } else { total })
    } else {
        0
    };
    let metadata_mb = total
        .checked_sub(index_mb)
        .ok_or("index_kv cache exceeds the SMS database cache budget")?;
    if (index_cached && index_mb == 0) || (metadata_cached && metadata_mb == 0) {
        return Err("SMS cache budget must provide at least 1 MiB per persistent database".into());
    }

    // Validate first so a rejected split leaves both configurations unchanged.
    // 先验证再赋值，确保拒绝分配时两份配置均保持不变。
    if metadata_cached {
        metadata
            .params
            .insert(CACHE_PARAM.into(), metadata_mb.to_string());
    }
    if index_cached {
        index
            .params
            .insert(CACHE_PARAM.into(), index_mb.to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
