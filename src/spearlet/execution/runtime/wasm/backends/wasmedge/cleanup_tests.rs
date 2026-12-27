//! Abnormal worker exits must release live host connections before reporting failure.
//! worker 异常退出必须在报告失败前释放活跃的宿主连接。

use super::*;
use crate::spearlet::config::{AiBackendConfig, SpearletConfig};
use futures::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;
use tokio_util::task::AbortOnDropHandle;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn worker_error_and_panic_drain_live_realtime_connections() {
    for panic in [false, true] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let server = AbortOnDropHandle::new(tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            assert!(socket.next().await.unwrap().is_ok());
            socket
                .send(Message::Text(r#"{"type":"session.updated"}"#.into()))
                .await
                .unwrap();
            ready_tx.send(()).unwrap();
            assert!(!matches!(socket.next().await, Some(Ok(Message::Text(_)))));
        }));
        let mut cfg = SpearletConfig::default();
        cfg.ai.backends = vec![AiBackendConfig {
            name: "worker-cleanup".into(),
            api_profile: "rt_asr_qwen_ws".into(),
            provider_name: Some("test".into()),
            hosting: Some("remote".into()),
            base_url: format!("http://{address}"),
            model: Some("test-model".into()),
            ops: vec!["speech_to_text".into()],
            transports: vec!["websocket".into()],
            ..Default::default()
        }];
        let mut config = super::super::super::test_rt_cfg_with_wasm_settings(serde_json::json!({}));
        config.spearlet_config = Some(cfg);
        let host = DefaultHostApi::new(config);
        let fd = host.rtasr_create();
        host.rtasr_ctl(fd, 1, Some(br#"{"key":"transport","value":"websocket"}"#))
            .unwrap();
        host.rtasr_ctl(fd, 2, None).unwrap();
        tokio::time::timeout(Duration::from_secs(2), ready_rx)
            .await
            .unwrap()
            .unwrap();
        let worker_host = host.clone();
        let result = tokio::task::spawn_blocking(move || {
            catch_and_drain_host(&worker_host, || {
                assert!(!panic, "synthetic worker panic");
                Err::<(), _>("synthetic worker error")
            })
        })
        .await
        .unwrap();
        if panic {
            assert!(result.is_err());
        } else {
            assert_eq!(result.unwrap(), Err("synthetic worker error"));
        }
        assert_eq!(host.rtasr_ctl(fd, 3, None), Err(-libc::EBADF));
        tokio::time::timeout(Duration::from_secs(1), server)
            .await
            .unwrap()
            .unwrap();
    }
}
