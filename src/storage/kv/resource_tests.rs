//! Native-cache and process-memory workload, isolated from other library tests.
//! 原生缓存与进程内存负载，与其他库测试隔离。
use super::{KvMutation, KvStore, RocksDbKvStore};
use std::sync::Arc;

const MIB: u64 = 1024 * 1024;

fn property(store: &RocksDbKvStore, name: &str) -> u64 {
    store
        .db
        .property_int_value(name)
        .unwrap()
        .expect("RocksDB property")
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rss_bytes() -> u64 {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .unwrap()
        .trim()
        .parse::<u64>()
        .unwrap()
        * 1024
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn peak_rss_bytes() -> u64 {
    // getrusage reports bytes on Darwin and KiB on Linux.
    // getrusage 在 Darwin 返回字节，在 Linux 返回 KiB。
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    assert_eq!(
        unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) },
        0
    );
    let peak = unsafe { usage.assume_init() }.ru_maxrss as u64;
    if cfg!(target_os = "macos") {
        peak
    } else {
        peak * 1024
    }
}

async fn load_and_read(store: Arc<RocksDbKvStore>, count: usize) -> u64 {
    let mut max_memtable = 0;
    for start in (0..count).step_by(128) {
        let batch: Vec<_> = (start..(start + 128).min(count))
            .map(|i| KvMutation::Put(format!("row:{i:08}"), vec![(i % 251) as u8; 1024]))
            .collect();
        store.apply_atomic(&batch).await.unwrap();
        max_memtable = max_memtable.max(property(&store, "rocksdb.cur-size-all-mem-tables"));
    }
    // Force SST reads so a passing test cannot measure only memtable hits.
    // 强制落入 SST，避免测试仅测到 memtable 命中。
    store.db.flush().unwrap();
    let mut readers = tokio::task::JoinSet::new();
    for lane in 0..16 {
        let store = store.clone();
        readers.spawn(async move {
            for step in 0..256 {
                let i = (lane * 4093 + step * 127) % count;
                assert_eq!(
                    store.get(&format!("row:{i:08}")).await.unwrap(),
                    Some(vec![(i % 251) as u8; 1024])
                );
                let page = store
                    .scan_prefix_page("row:", Some(&format!("row:{i:08}")), 4, true)
                    .await
                    .unwrap();
                assert!(page.len() <= 4 && page.capacity() <= 8);
            }
        });
    }
    while let Some(result) = readers.join_next().await {
        result.unwrap();
    }
    max_memtable
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
async fn rocksdb_native_cache_and_rss_under_concurrent_load() {
    const CHILD: &str = "SPEAR_NATIVE_CACHE_ROWS";
    if let Ok(count) = std::env::var(CHILD) {
        let count: usize = count.parse().unwrap();
        let root = tempfile::tempdir().unwrap();
        let baseline = rss_bytes();
        let store = Arc::new(RocksDbKvStore::with_cache(root.path(), MIB as usize).unwrap());
        let memtable = load_and_read(store.clone(), count).await;
        let rss_before_settle = rss_bytes();
        let compactions_before_settle = property(&store, "rocksdb.num-running-compactions");
        // flush() waits for flushes, not compactions. Compare retained memory at the
        // same idle phase, while keeping the peak and pre-settle observations.
        // flush() 只等待刷盘、不等待压缩；在相同空闲阶段比较驻留内存，并保留峰值及等待前观测。
        let mut wait = rocksdb::WaitForCompactOptions::default();
        wait.set_timeout(5_000_000);
        store.db.wait_for_compact(&wait).unwrap();
        assert_eq!(property(&store, "rocksdb.num-running-compactions"), 0);
        assert_eq!(property(&store, "rocksdb.num-running-flushes"), 0);
        let capacity = property(&store, "rocksdb.block-cache-capacity");
        let usage = property(&store, "rocksdb.block-cache-usage");
        let pinned = property(&store, "rocksdb.block-cache-pinned-usage");
        let rss = rss_bytes();
        let peak = peak_rss_bytes();
        println!(
            "\nNATIVE_RESOURCE {}",
            serde_json::json!({
                "rows":count,"dataset_bytes":count * 1024,"cache_capacity":capacity,
                "cache_usage":usage,"cache_pinned":pinned,"max_memtable":memtable,
                "rss_baseline":baseline,"rss_after":rss,"peak_rss":peak,
                "rss_before_settle":rss_before_settle,
                "compactions_before_settle":compactions_before_settle
            })
        );
        assert_eq!(capacity, MIB);
        assert!(usage > 0 && usage <= capacity + pinned + 64 * 1024);
        // Two 16 MiB write buffers plus block/accounting rounding.
        // 两个 16 MiB 写缓冲，加上块与记账舍入余量。
        assert!(memtable > 0 && memtable <= 34 * MIB);
        assert!(peak > 0 && rss > 0);
        return;
    }
    let mut measurements = Vec::new();
    for count in [8192usize, 65536] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "storage::kv::resource_tests::rocksdb_native_cache_and_rss_under_concurrent_load",
                "--nocapture",
            ])
            .env(CHILD, count.to_string())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        print!("{text}");
        let measurement: serde_json::Value = serde_json::from_str(
            text.lines()
                .find_map(|line| line.strip_prefix("NATIVE_RESOURCE "))
                .unwrap(),
        )
        .unwrap();
        measurements.push(measurement);
    }
    // Dataset grows by 56 MiB; reject equivalent growth in retained process memory.
    // 数据集增长 56 MiB；拒绝驻留进程内存同规模增长。
    let growth = measurements[1]["rss_after"]
        .as_u64()
        .unwrap()
        .saturating_sub(measurements[0]["rss_after"].as_u64().unwrap());
    assert!(growth < 56 * MIB, "RSS grew by {growth} bytes");
}
