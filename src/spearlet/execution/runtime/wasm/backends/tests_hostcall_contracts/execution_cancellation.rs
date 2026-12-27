//! Cancel real execution waiters and stop instances while ASR receive is blocked.
//! 在 ASR 接收阻塞时取消真实执行等待方并停止实例。

use super::*;
use crate::spearlet::{
    config::{AiBackendConfig, SpearletConfig},
    execution::host_api::termination::execution_termination_registry,
};
use tokio::io::AsyncReadExt;

#[cfg(feature = "wasmi")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropped_wasmi_waiter_cancels_io_and_worker_drains_before_unlocking() {
    assert_cancelled_worker_cleanup(Exit::Drop).await;
}

#[cfg(feature = "wasmi")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn timed_out_wasmi_waiter_cancels_io_and_worker_drains_before_unlocking() {
    assert_cancelled_worker_cleanup(Exit::Timeout).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_instance_cancels_pending_io_and_joins_worker() {
    assert_cancelled_worker_cleanup(Exit::Stop).await;
}

enum Exit {
    #[cfg(feature = "wasmi")]
    Drop,
    #[cfg(feature = "wasmi")]
    Timeout,
    Stop,
}

/// Exercise lifecycle exits against the same real guest and blocked I/O.
/// 用相同的真实 guest 和阻塞 I/O 验证生命周期退出路径。
async fn assert_cancelled_worker_cleanup(exit: Exit) {
    let _noise = ContractBackendNoiseGuard::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = [0; 4096];
        assert!(socket.read(&mut bytes).await.unwrap() > 0);
        started_tx.send(()).unwrap();
        loop {
            match socket.read(&mut bytes).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    });
    let mut cfg = SpearletConfig::default();
    cfg.ai.backends = vec![AiBackendConfig {
        name: "cancel-asr".into(),
        api_profile: "asr_openai_http".into(),
        provider_name: Some("test".into()),
        hosting: Some("remote".into()),
        base_url: format!("http://{address}/v1"),
        model: Some("test-model".into()),
        ops: vec!["speech_to_text".into()],
        transports: vec!["http".into()],
        ..Default::default()
    }];
    let mut config = rt_cfg();
    config.spearlet_config = Some(cfg);
    let runtime = WasmRuntime::new(&config).unwrap();
    let id = ExecutionContractGuard::new("cancel-waiter");
    let audio = b"RIFF\x26\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x80\x3e\x00\x00\x00\x7d\x00\x00\x02\x00\x10\x00data\x02\x00\x00\x00\x00\x00";
    let options = br#"{"format":"wav","timeout_ms":60000}"#;
    let wat = format!(
        r#"(module
        (import "spear" "asr_create" (func $create (result i32)))
        (import "spear" "asr_ctl" (func $ctl (param i32 i32 i32 i32) (result i32)))
        (import "spear" "asr_write" (func $write (param i32 i32 i32) (result i32)))
        (import "spear" "asr_send" (func $send (param i32 i32) (result i32)))
        (import "spear" "asr_recv" (func $recv (param i32 i32 i32) (result i32)))
        (memory (export "memory") 1)
        (data (i32.const 128) "{audio}")
        (data (i32.const 256) "{options}")
        (func (export "main") (local $fd i32) (local $response i32)
            (local.set $fd (call $create))
            (i32.store (i32.const 1000) (i32.const {options_len}))
            (if (call $ctl (local.get $fd) (i32.const 1) (i32.const 256) (i32.const 1000)) (then unreachable))
            (drop (call $write (local.get $fd) (i32.const 128) (i32.const {audio_len})))
            (local.set $response (call $send (local.get $fd) (i32.const 0)))
            (i32.store (i32.const 1000) (i32.const 4096))
            (drop (call $recv (local.get $response) (i32.const 2048) (i32.const 1000)))
            {after_recv})
    )"#,
        audio = wat_data_bytes(audio),
        options = wat_data_bytes(options),
        audio_len = audio.len(),
        options_len = options.len(),
        after_recv = if cfg!(feature = "wasmi") {
            "(loop $running (br $running))"
        } else {
            ""
        },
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
    let context = HashMap::new();
    // A fallback deadline prevents a broken cancellation path from hanging the test runtime.
    // 兜底截止时间避免取消路径回归时阻塞整个测试运行时。
    let mut running = Box::pin(runtime.execute_wasm_function(
        &instance,
        &handle,
        id.execution_id(),
        "main",
        Some(match exit {
            #[cfg(feature = "wasmi")]
            Exit::Timeout => 1_000,
            _ => 10_000,
        }),
        &context,
        &[],
    ));
    tokio::select! {
        result = &mut running => panic!("execution returned before cancellation: {result:?}"),
        started = tokio::time::timeout(std::time::Duration::from_secs(3), started_rx) => {
            started.unwrap().unwrap();
        }
    }
    assert!(handle.exec_lock.try_lock().is_err());
    match exit {
        #[cfg(feature = "wasmi")]
        Exit::Timeout => assert!(matches!(
            running.await,
            Err(ExecutionError::ExecutionTimeout { .. })
        )),
        #[cfg(feature = "wasmi")]
        Exit::Drop => drop(running),
        Exit::Stop => {
            let (result, stopped) =
                tokio::time::timeout(std::time::Duration::from_secs(2), async {
                    tokio::join!(running, runtime.stop_instance(&instance))
                })
                .await
                .unwrap();
            stopped.unwrap();
            assert!(
                result.is_ok()
                    || matches!(
                        result,
                        Err(ExecutionError::InstanceDestroyed { .. }
                            | ExecutionError::ExecutionTerminated { .. })
                    )
            );
            #[cfg(feature = "wasmedge")]
            assert!(handle.worker_task.lock().await.is_none());
        }
    }
    tokio::time::timeout(std::time::Duration::from_secs(2), server)
        .await
        .unwrap()
        .unwrap();
    // Acquiring the same lock proves the worker, not just its waiter, has finished cleanup.
    // 获得同一把锁证明 worker 已完成清理，而非仅等待方退出。
    let released = tokio::time::timeout(std::time::Duration::from_secs(2), handle.exec_lock.lock())
        .await
        .unwrap();
    assert!(execution_termination_registry()
        .read_termination_request(id.execution_id())
        .is_none());
    let state = handle.state.lock().await;
    assert!(!state.is_running);
    assert!(state.current_function.is_none());
    drop(state);
    drop(released);
    runtime.stop_instance(&instance).await.unwrap();
    crate::spearlet::execution::host_api::termination::clear_instance_destruction_request(
        instance.id(),
    );
}
