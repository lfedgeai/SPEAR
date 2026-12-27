//! Gateway trigger submission / 网关触发提交。
use super::*;

// A slow lookup and a missing execution share one deadline.
// 缓慢查询与迟迟不可见的 execution 共用同一截止时间。
#[tokio::test(start_paused = true)]
async fn execution_visibility_deadline_covers_stalled_rpc() {
    let start = tokio::time::Instant::now();
    let result = wait_visible(EXECUTION_START_TIMEOUT, std::future::pending).await;
    assert_eq!(result.unwrap_err(), "execution not visible in time");
    assert_eq!(start.elapsed(), EXECUTION_START_TIMEOUT);
}

#[tokio::test(start_paused = true)]
async fn cold_start_visibility_retries_without_resubmitting() {
    let mut attempts = 0;
    wait_visible(EXECUTION_START_TIMEOUT, || {
        attempts += 1;
        std::future::ready(Ok(attempts == 3))
    })
    .await
    .unwrap();
    assert_eq!(attempts, 3);
}
#[test]
fn gateway_trigger_strategy_accepts_supported_shapes() {
    assert!(validate_gateway_trigger_strategy(
        TriggerSourceKind::Session,
        Some("session-1"),
        GatewayTriggerCallKind::DefaultEntry,
    )
    .is_ok());
    assert!(validate_gateway_trigger_strategy(
        TriggerSourceKind::Webhook,
        None,
        GatewayTriggerCallKind::RemoteFunction,
    )
    .is_ok());
}

#[test]
fn gateway_trigger_strategy_rejects_invalid_source_session_binding() {
    let session_missing = validate_gateway_trigger_strategy(
        TriggerSourceKind::Session,
        None,
        GatewayTriggerCallKind::DefaultEntry,
    )
    .unwrap_err();
    assert_eq!(session_missing.code(), "INVALID_TRIGGER_SHAPE");

    let detached_with_session = validate_gateway_trigger_strategy(
        TriggerSourceKind::Schedule,
        Some("session-1"),
        GatewayTriggerCallKind::DefaultEntry,
    )
    .unwrap_err();
    assert_eq!(detached_with_session.code(), "INVALID_TRIGGER_SHAPE");
}

#[test]
fn gateway_trigger_strategy_rejects_remote_function_for_session() {
    let error = validate_gateway_trigger_strategy(
        TriggerSourceKind::Session,
        Some("session-1"),
        GatewayTriggerCallKind::RemoteFunction,
    )
    .unwrap_err();
    assert_eq!(error.code(), "UNSUPPORTED_TRIGGER_CALL_KIND");
    assert_eq!(
        error.message(),
        "session trigger currently supports default_entry only"
    );
}
