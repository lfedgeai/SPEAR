//! Pure state contracts use explicit time and complete session values, without IO.
//! 纯状态契约使用显式时间与完整会话值，不依赖 IO。
use super::*;
use tonic::Code;

pub(super) fn upload(size: u64) -> FrozenUpload {
    FrozenUpload {
        size,
        sha256: [7; 32],
        content_type: "application/octet-stream".into(),
    }
}

pub(super) fn session(mode: WriteMode) -> WriteSession {
    WriteSession {
        schema_version: 1,
        id: "write".into(),
        access: FsAccessContext {
            project: "project".into(),
            owner: "owner".into(),
            task: Some("task".into()),
        },
        mode,
        opened_path: "/file".into(),
        expected_content_revision: (mode != WriteMode::Create).then_some(7),
        node: Node {
            schema_version: 1,
            id: "node".into(),
            parent_id: String::new(),
            name: "file".into(),
            revision: 2,
            created_at_ms: 1,
            updated_at_ms: 2,
            entry: Entry::File {
                content_key: if mode == WriteMode::Create {
                    "write"
                } else {
                    "base"
                }
                .into(),
                size: if mode == WriteMode::Create { 0 } else { 4 },
                content_type: "application/octet-stream".into(),
                content_revision: 7,
            },
            last_commit_id: String::new(),
        },
        base_content_revision: (mode != WriteMode::Create).then_some(7),
        write_epoch: 9,
        expires_at_ms: 2000,
        max_expires_at_ms: 5000,
        state: WriteState::Open,
    }
}

pub(super) fn states() -> [WriteState; 6] {
    [
        WriteState::Open,
        WriteState::Prepared { upload: upload(4) },
        WriteState::Committed {
            node: session(WriteMode::Append).node,
            path: "/published".into(),
        },
        WriteState::Conflict,
        WriteState::Aborted,
        WriteState::Expired,
    ]
}

fn error(result: Result<WriteSession, Status>, code: Code, message: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.code(), code);
    assert_eq!(error.message(), message);
}

#[test]
fn prepare_freezes_complete_specification_and_only_extends_the_lease() {
    for mode in [WriteMode::Create, WriteMode::Replace, WriteMode::Append] {
        let original = session(mode);
        let mut expected = original.clone();
        expected.state = WriteState::Prepared { upload: upload(4) };
        expected.expires_at_ms = 3000;
        let prepared = original.prepare(upload(4), 1000, 9, 8, 2).unwrap();
        assert_eq!(prepared, expected);
        expected.expires_at_ms = 3500;
        assert_eq!(
            prepared.prepare(upload(4), 1500, 9, 8, 2).unwrap(),
            expected
        );
        assert_eq!(original, session(mode));
    }
}

#[test]
fn prepare_preserves_validation_order_and_every_frozen_field() {
    let mut original = session(WriteMode::Append);
    original.state = WriteState::Prepared { upload: upload(4) };
    let before = original.clone();
    let mut wrong_checksum = upload(4);
    wrong_checksum.sha256[31] = 8;
    let mut wrong_type = upload(4);
    wrong_type.content_type = "text/plain".into();
    let mut injected_type = upload(4);
    injected_type.content_type = "text/plain\r\nInjected: yes".into();
    for (input, code, message) in [
        (
            upload(9),
            Code::ResourceExhausted,
            "File exceeds upload limit",
        ),
        (
            upload(3),
            Code::InvalidArgument,
            "Append upload is shorter than its base",
        ),
        (
            injected_type,
            Code::InvalidArgument,
            "Invalid upload content type",
        ),
        (
            upload(5),
            Code::FailedPrecondition,
            "Prepared upload is immutable",
        ),
        (
            wrong_checksum,
            Code::FailedPrecondition,
            "Prepared upload is immutable",
        ),
        (
            wrong_type,
            Code::FailedPrecondition,
            "Prepared upload is immutable",
        ),
    ] {
        error(original.prepare(input, 1000, 9, 8, 2), code, message);
        assert_eq!(original, before);
    }
}

#[test]
fn terminal_states_reject_prepare_and_renew_but_abort_preserves_history() {
    for state in states().into_iter().filter(|state| !state.active()) {
        let mut original = session(WriteMode::Append);
        original.state = state;
        let before = original.clone();
        for result in [
            original.prepare(upload(9), 1000, 8, 8, 0),
            original.renew(1000, 8, 0),
        ] {
            error(
                result,
                Code::FailedPrecondition,
                "Write session is terminal or expired",
            );
        }
        // Even an overflowing retention request must not rewrite terminal history.
        // 即使保留期请求会溢出，也不得重写终态历史。
        assert_eq!(original.abort(i64::MAX, u64::MAX).unwrap(), before);
        assert_eq!(original, before);
    }
}

#[test]
fn expiry_and_epoch_checks_precede_upload_or_deadline_validation() {
    for state in states().into_iter().filter(WriteState::active) {
        let mut original = session(WriteMode::Append);
        original.state = state;
        for result in [
            original.prepare(upload(9), 2000, 8, 8, 0),
            original.renew(2000, 8, 0),
        ] {
            error(
                result,
                Code::FailedPrecondition,
                "Write session is terminal or expired",
            );
        }
        for result in [
            original.prepare(upload(9), 1999, 8, 8, 0),
            original.renew(1999, 8, 0),
        ] {
            error(
                result,
                Code::PermissionDenied,
                "Write permission epoch changed",
            );
        }
        original.access.task = None;
        assert!(original.prepare(upload(4), 1999, 8, 8, 1).is_ok());
        assert!(original.renew(1999, 8, 1).is_ok());
    }
}

#[test]
fn renewal_is_monotonic_capped_and_preserves_open_or_prepared_state() {
    for state in states().into_iter().filter(WriteState::active) {
        let mut original = session(WriteMode::Append);
        original.state = state;
        for (now, seconds, expected_deadline) in [(0, 1, 2000), (1500, 1, 2500), (1999, 9, 5000)] {
            let mut expected = original.clone();
            expected.expires_at_ms = expected_deadline;
            assert_eq!(original.renew(now, 9, seconds).unwrap(), expected);
        }
        original.expires_at_ms = 5000;
        assert_eq!(original.renew(4999, 9, 1).unwrap(), original);
        error(
            original.renew(5000, 9, 1),
            Code::FailedPrecondition,
            "Write session is terminal or expired",
        );
    }
}

#[test]
fn abort_cleans_expired_active_sessions_without_an_epoch_check() {
    for state in states().into_iter().filter(WriteState::active) {
        let mut original = session(WriteMode::Append);
        original.state = state;
        let mut expected = original.clone();
        expected.state = WriteState::Aborted;
        expected.expires_at_ms = 10000;
        let aborted = original.abort(6000, 4).unwrap();
        assert_eq!(aborted, expected);
        assert_eq!(aborted.abort(9000, 4).unwrap(), expected);
        assert_eq!(original.expires_at_ms, 2000);
    }
}

#[test]
fn deadline_errors_do_not_partially_change_the_source() {
    for state in states().into_iter().filter(WriteState::active) {
        let mut original = session(WriteMode::Append);
        original.state = state;
        for (now, seconds) in [(1000, 0), (1000, u64::MAX), (i64::MAX - 500, 1)] {
            original.expires_at_ms = i64::MAX;
            original.max_expires_at_ms = i64::MAX;
            let before = original.clone();
            for result in [
                original.prepare(upload(4), now, 9, 8, seconds),
                original.renew(now, 9, seconds),
                original.abort(now, seconds),
            ] {
                error(result, Code::OutOfRange, "Write session deadline exhausted");
                assert_eq!(original, before);
            }
        }
    }
}

#[test]
fn transition_results_preserve_upload_and_append_pin_identities() {
    for mode in [WriteMode::Create, WriteMode::Replace, WriteMode::Append] {
        let original = session(mode);
        let expected = if mode == WriteMode::Append {
            vec!["write", "base"]
        } else {
            vec!["write"]
        };
        for value in [
            original.prepare(upload(4), 1000, 9, 8, 2).unwrap(),
            original.renew(1000, 9, 2).unwrap(),
            original.abort(1000, 2).unwrap(),
        ] {
            assert_eq!(value.pinned_content().collect::<Vec<_>>(), expected);
        }
    }
}
