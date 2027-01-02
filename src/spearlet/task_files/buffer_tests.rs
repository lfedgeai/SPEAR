//! Resource and retry invariants use actual buffer capacity, not configured maxima.
//! 使用实际缓冲容量验证资源与重试不变量，而不是只检查配置上限。
use super::*;
use tonic::Code;

#[test]
fn capacity_tracks_payload_not_file_limit() {
    for limit in [4, 4096] {
        let budget = Budget::new(limit);
        let mut buffer = Buffer::new(budget.clone(), limit);
        assert_eq!(buffer.bytes.capacity(), 0);
        buffer.write(0, b"data").unwrap();
        println!(
            "buffer demand=4 sizing={limit} capacity={}",
            buffer.bytes.capacity()
        );
        assert_eq!(buffer.bytes.capacity(), 4);
        assert_eq!(budget.used.load(Ordering::Acquire), 4);
        drop(buffer);
        assert_eq!(budget.used.load(Ordering::Acquire), 0);
    }
}

#[test]
fn quota_survives_detached_body_clones_and_rolls_back_rejections() {
    let budget = Budget::new(4);
    let mut buffer = Buffer::new(budget.clone(), 8);
    buffer.write(0, b"data").unwrap();
    assert_eq!(
        buffer.write(4, b"x").unwrap_err().code(),
        Code::ResourceExhausted
    );
    assert_eq!(buffer.bytes, b"data");
    let frozen = buffer.freeze();
    let body = frozen.bytes.clone();
    drop(frozen);
    assert_eq!(budget.used.load(Ordering::Acquire), 4);
    let mut next = Buffer::new(budget.clone(), 8);
    assert_eq!(
        next.write(0, b"x").unwrap_err().code(),
        Code::ResourceExhausted
    );
    assert_eq!(body.as_ref(), b"data");
    drop(body);
    assert_eq!(budget.used.load(Ordering::Acquire), 0);
    assert_eq!(next.write(0, b"next").unwrap(), 4);
}

#[test]
fn retries_require_identical_bytes_and_do_not_charge_twice() {
    let budget = Budget::new(4);
    let mut buffer = Buffer::new(budget.clone(), 4);
    assert_eq!(buffer.write(0, b"a\0\xff\n").unwrap(), 4);
    assert_eq!(buffer.write(0, b"a\0\xff\n").unwrap(), 4);
    assert_eq!(budget.used.load(Ordering::Acquire), 4);
    assert_eq!(buffer.write(1, b"x").unwrap_err().code(), Code::Aborted);
    assert_eq!(
        buffer.write(u64::MAX, b"x").unwrap_err().code(),
        Code::OutOfRange
    );
    assert_eq!(buffer.write(4, b"x").unwrap_err().code(), Code::OutOfRange);
    assert_eq!(buffer.freeze().bytes.as_ref(), b"a\0\xff\n");
}
