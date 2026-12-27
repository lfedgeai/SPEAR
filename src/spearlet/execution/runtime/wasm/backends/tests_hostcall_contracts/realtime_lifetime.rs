//! Realtime survives invocation boundaries but never outlives a stopped instance.
//! 实时会话跨调用保留，但不能超出已停止实例的生命周期。

use super::*;
use crate::spearlet::config::{AiBackendConfig, SpearletConfig};
use futures::{SinkExt, StreamExt};
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::task::AbortOnDropHandle;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn realtime_survives_two_invocations_then_stop_joins_its_owner() {
    assert_realtime_owner_cleanup(true).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropping_instance_closes_worker_channel_and_drains_realtime() {
    assert_realtime_owner_cleanup(false).await;
}

async fn assert_realtime_owner_cleanup(explicit_stop: bool) {
    let _noise = ContractBackendNoiseGuard::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (ready_tx, ready_rx) = oneshot::channel();
    let (closed_tx, mut closed_rx) = oneshot::channel();
    let server = AbortOnDropHandle::new(tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let update = socket.next().await.unwrap().unwrap().into_text().unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&update).unwrap()["type"],
            "session.update"
        );
        socket
            .send(Message::Text(r#"{"type":"session.updated"}"#.into()))
            .await
            .unwrap();
        ready_tx.send(()).unwrap();
        assert!(!matches!(socket.next().await, Some(Ok(Message::Text(_)))));
        closed_tx.send(()).unwrap();
    }));
    let mut cfg = SpearletConfig::default();
    cfg.ai.backends = vec![AiBackendConfig {
        name: "lifetime-asr".into(),
        api_profile: "rt_asr_qwen_ws".into(),
        provider_name: Some("test".into()),
        hosting: Some("remote".into()),
        base_url: format!("http://{address}"),
        model: Some("test-model".into()),
        ops: vec!["speech_to_text".into()],
        transports: vec!["websocket".into()],
        ..Default::default()
    }];
    let mut config = rt_cfg();
    config.spearlet_config = Some(cfg);
    let runtime = WasmRuntime::new(&config).unwrap();
    let param = br#"{"key":"transport","value":"websocket"}"#;
    let wat = format!(
        r#"(module
        (import "spear" "rtasr_create" (func $create (result i32)))
        (import "spear" "rtasr_ctl" (func $ctl (param i32 i32 i32 i32) (result i32)))
        (memory (export "memory") 1)
        (global $fd (mut i32) (i32.const -1))
        (data (i32.const 128) "{param}")
        (func (export "main")
            (global.set $fd (call $create))
            (i32.store (i32.const 100) (i32.const {len}))
            (if (call $ctl (global.get $fd) (i32.const 1) (i32.const 128) (i32.const 100)) (then unreachable))
            (if (call $ctl (global.get $fd) (i32.const 2) (i32.const 0) (i32.const 0)) (then unreachable)))
        (func (export "check") (local $written i32)
            (i32.store (i32.const 100) (i32.const 4096))
            (local.set $written (call $ctl (global.get $fd) (i32.const 3) (i32.const 1024) (i32.const 100)))
            (if (i32.le_s (local.get $written) (i32.const 0)) (then unreachable))
            (if (i32.ne (local.get $written) (i32.load (i32.const 100))) (then unreachable))
            (if (i32.ne (i32.load8_u (i32.const 1024)) (i32.const 123)) (then unreachable)))
    )"#,
        param = wat_data_bytes(param),
        len = param.len()
    );
    let instance_config = dummy_instance_config();
    let module = runtime
        .load_wasm_module(&compile_wat_bytes(&wat))
        .await
        .unwrap();
    let handle = Arc::new(
        runtime
            .create_wasm_instance(module, &instance_config)
            .await
            .unwrap(),
    );
    let instance = Arc::new(TaskInstance::new(
        instance_config.task_id.clone(),
        instance_config,
    ));
    instance.set_runtime_handle(handle.clone());
    runtime.start_instance(&instance).await.unwrap();
    let first = ExecutionContractGuard::new("realtime-first");
    let second = ExecutionContractGuard::new("realtime-second");
    runtime
        .execute_wasm_function(
            &instance,
            &handle,
            first.execution_id(),
            "main",
            Some(2000),
            &HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), ready_rx)
        .await
        .unwrap()
        .unwrap();
    runtime
        .execute_wasm_function(
            &instance,
            &handle,
            second.execution_id(),
            "check",
            Some(2000),
            &HashMap::new(),
            &[],
        )
        .await
        .unwrap();
    assert_eq!(
        closed_rx.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    );
    if explicit_stop {
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            runtime.stop_instance(&instance),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(handle.worker_task.lock().await.is_none());
        crate::spearlet::execution::host_api::termination::clear_instance_destruction_request(
            instance.id(),
        );
    } else {
        // Keep only the join handle: the worker must not retain its own request sender.
        // 只保留 join handle：worker 不能间接持有自己的请求发送端。
        let worker = handle.worker_task.lock().await.take().unwrap();
        drop(instance);
        drop(handle);
        tokio::time::timeout(std::time::Duration::from_secs(2), worker)
            .await
            .unwrap()
            .unwrap();
    }
    tokio::time::timeout(std::time::Duration::from_secs(1), closed_rx)
        .await
        .unwrap()
        .unwrap();
    server.await.unwrap();
}
