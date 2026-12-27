//! Isolated Rust allocation measurements, not RSS or native C allocation.
//! 隔离测量 Rust 分配，不代表 RSS 或原生 C 分配。
use super::RocksDbKvStore;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Meter;
thread_local! {
    // Exclude harness/background threads from the measured caller.
    // 排除测试框架和后台线程，只测量当前调用线程。
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

fn record(size: usize) {
    if ACTIVE.try_with(Cell::get).unwrap_or(false) {
        let _ = BYTES.try_with(|bytes| bytes.set(bytes.get() + size));
    }
}

#[global_allocator]
static ALLOCATOR: Meter = Meter;

/// Measure one current-thread future, excluding input preparation.
/// 测量单线程 future 的分配，不计入输入准备。
pub(crate) async fn measure<F: std::future::Future>(future: F) -> (F::Output, usize) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.set(false);
        }
    }
    assert!(!ACTIVE.get(), "allocation measurements cannot nest");
    BYTES.set(0);
    ACTIVE.set(true);
    let reset = Reset;
    let output = future.await;
    drop(reset);
    (output, BYTES.get())
}

#[tokio::test]
async fn memory_page_allocation_follows_page_not_dataset() {
    use super::{KvStore, MemoryKvStore};
    let mut measurements = Vec::new();
    for (variant, count) in [("control", 2), ("stress", 64)] {
        let store = MemoryKvStore::new();
        for index in 0..count {
            store
                .put(&format!("row:{index:04}"), &vec![7; 32])
                .await
                .unwrap();
        }
        let demand = 1;
        let sizing = store.count().await.unwrap();
        store
            .scan_prefix_page("row:", None, demand, false)
            .await
            .unwrap();
        let (page, observed) = measure(store.scan_prefix_page("row:", None, demand, false)).await;
        let page = page.unwrap();
        assert_eq!(page.len(), demand);
        assert_eq!(page[0].key, "row:0000");
        assert_eq!(page[0].value, vec![7; 32]);
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id": "allocation-1153", "variant": variant,
                "test": "memory_page_allocation_follows_page_not_dataset",
                "demand": demand, "sizing": sizing, "metric": "bytes",
                "observed": observed, "status": "completed"
            })
        );
        measurements.push(observed);
    }
    // The page contract bounds cloned records; unrelated rows must not be copied.
    // 分页契约限定克隆记录数，不应复制无关记录。
    assert!(measurements[0] > 0);
    assert_eq!(measurements[0], measurements[1]);
}

// Delegate every allocation unchanged; count only inside the child measurement.
// 原样委托所有分配，仅在子进程测量区间内计数。
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            record(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            record(layout.size());
        }
        ptr
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let ptr = unsafe { System.realloc(ptr, layout, size) };
        if !ptr.is_null() {
            record(size);
        }
        ptr
    }
}

#[test]
fn rocksdb_startup_allocation_is_not_preallocated_cache_capacity() {
    const CHILD: &str = "SPEAR_ROCKSDB_ALLOCATION_BYTES";
    if let Ok(bytes) = std::env::var(CHILD) {
        let bytes: usize = bytes.parse().unwrap();
        let root = tempfile::tempdir().unwrap();
        // Paths and harness initialization stay outside the measurement.
        // 路径准备和测试框架初始化不计入测量。
        BYTES.set(0);
        ACTIVE.set(true);
        let store = RocksDbKvStore::with_cache(root.path(), bytes).unwrap();
        ACTIVE.set(false);
        let observed = BYTES.get();
        assert_eq!(store.db.iterator(::rocksdb::IteratorMode::Start).count(), 0);
        println!("\nROCKSDB_STARTUP_BYTES={observed}");
        return;
    }

    let budgets = [1024 * 1024usize, 64 * 1024 * 1024];
    let mut measured = Vec::new();
    for (variant, budget) in ["control", "stress"].into_iter().zip(budgets) {
        let name = concat!(
            module_path!(),
            "::rocksdb_startup_allocation_is_not_preallocated_cache_capacity"
        );
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture"])
            .env(CHILD, budget.to_string())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let output = String::from_utf8(output.stdout).unwrap();
        let observed: usize = output
            .lines()
            .find_map(|line| line.strip_prefix("ROCKSDB_STARTUP_BYTES="))
            .expect("Child must report measured allocation bytes")
            .parse()
            .unwrap();
        println!(
            "\nUT_ALLOCATION {}",
            serde_json::json!({
                "id":"allocation-1060", "variant":variant,
                "test":"rocksdb_startup_allocation_is_not_preallocated_cache_capacity",
                "demand":1, "sizing":budget, "metric":"bytes",
                "observed":observed, "status":"completed"
            })
        );
        assert!(observed > 0);
        measured.push(observed);
    }
    // This measures the Rust wrapper only; native cache usage is tested separately.
    // 此处仅测量 Rust 包装层；原生缓存使用量单独验证。
    // Reject budget-sized preallocation while allowing cold-start noise.
    // 拒绝按预算预分配，同时允许冷启动噪声。
    assert!(measured[1].abs_diff(measured[0]) < (budgets[1] - budgets[0]) / 4);
}
