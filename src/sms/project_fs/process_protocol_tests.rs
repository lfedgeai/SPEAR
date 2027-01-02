//! Bound the test-only process protocol without changing its commands or replies.
//! 限制测试专用进程协议，不改变既有命令或回复。
use super::process_support::{read_message, Operation, Reply, MAX_CONTROL_FRAME_BYTES};
use std::{io::ErrorKind, time::Duration};
use tokio::io::{AsyncWriteExt, BufReader};

#[tokio::test]
async fn command_frames_preserve_binary_data_and_order() {
    let mut reader =
        BufReader::new(&b"{\"Write\":[\"id\",7,[0,255,13,10]]}\n\"Cancel\"\n\"Exit\"\n"[..]);
    assert_eq!(
        read_message(&mut reader).await.unwrap(),
        Some(Operation::Write("id".into(), 7, vec![0, 255, 13, 10]))
    );
    assert_eq!(
        read_message(&mut reader).await.unwrap(),
        Some(Operation::Cancel)
    );
    assert_eq!(
        read_message(&mut reader).await.unwrap(),
        Some(Operation::Exit)
    );
    assert_eq!(read_message::<Operation>(&mut reader).await.unwrap(), None);
}

#[tokio::test]
async fn reply_frames_preserve_success_and_error_values() {
    let mut reader = BufReader::new(
        &b"{\"value\":{\"next_offset\":9},\"code\":null}\n{\"value\":null,\"code\":3}\n"[..],
    );
    assert_eq!(
        read_message(&mut reader).await.unwrap(),
        Some(Reply {
            value: Some(serde_json::json!({"next_offset": 9})),
            code: None,
        })
    );
    assert_eq!(
        read_message(&mut reader).await.unwrap(),
        Some(Reply {
            value: None,
            code: Some(3),
        })
    );
}

// Derive payload length from the full wire format, including its trailing newline.
// 从完整线协议推导负载长度，包含结尾换行。
fn close_frame(size: usize) -> (Vec<u8>, String) {
    let prefix = b"{\"Close\":\"";
    let suffix = b"\"}\n";
    let id = "x".repeat(size - prefix.len() - suffix.len());
    let mut frame = prefix.to_vec();
    frame.extend_from_slice(id.as_bytes());
    frame.extend_from_slice(suffix);
    assert_eq!(frame.len(), size);
    (frame, id)
}

#[tokio::test]
async fn frame_accepts_exact_byte_limit() {
    let (frame, id) = close_frame(MAX_CONTROL_FRAME_BYTES);
    let mut reader = BufReader::new(frame.as_slice());
    assert_eq!(
        read_message(&mut reader).await.unwrap(),
        Some(Operation::Close(id))
    );
}

#[tokio::test]
async fn frame_rejects_one_byte_over_limit() {
    let (frame, _) = close_frame(MAX_CONTROL_FRAME_BYTES + 1);
    let mut reader = BufReader::new(frame.as_slice());
    assert_eq!(
        read_message::<Operation>(&mut reader)
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidData
    );
}

#[tokio::test]
async fn frame_rejects_oversize_without_waiting_for_delimiter() {
    let (mut sender, receiver) = tokio::io::duplex(MAX_CONTROL_FRAME_BYTES + 1);
    sender
        .write_all(&vec![b'x'; MAX_CONTROL_FRAME_BYTES + 1])
        .await
        .unwrap();
    let mut reader = BufReader::new(receiver);
    let result = tokio::time::timeout(
        Duration::from_secs(1),
        read_message::<Operation>(&mut reader),
    )
    .await
    .expect("Oversized input must be rejected while its sender stays open");
    assert_eq!(result.unwrap_err().kind(), ErrorKind::InvalidData);
    drop(sender);
}

#[tokio::test]
async fn frame_rejects_truncated_messages() {
    for input in [&b"\"Cancel\""[..], &b"{\"Close\":\"id\""[..]] {
        let mut reader = BufReader::new(input);
        assert_eq!(
            read_message::<Operation>(&mut reader)
                .await
                .unwrap_err()
                .kind(),
            ErrorKind::UnexpectedEof
        );
    }
}

#[tokio::test]
async fn schema_rejects_malformed_commands_and_unknown_reply_fields() {
    let commands: &[&[u8]] = &[
        b"not-json\n",
        b"\"Unknown\"\n",
        b"{\"Write\":[\"id\",0,\"text\"]}\n",
        b"{\"Write\":[\"id\",0,[-1]]}\n",
        b"\"\xff\"\n",
    ];
    for input in commands {
        let mut reader = BufReader::new(*input);
        assert_eq!(
            read_message::<Operation>(&mut reader)
                .await
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidData
        );
    }
    let mut reader = BufReader::new(&b"{\"value\":true,\"code\":null,\"extra\":1}\n"[..]);
    assert_eq!(
        read_message::<Reply>(&mut reader).await.unwrap_err().kind(),
        ErrorKind::InvalidData
    );
}

#[tokio::test]
async fn frame_keeps_json_recursion_limit() {
    let frame = format!(
        "{{\"value\":{}null{},\"code\":null}}\n",
        "[".repeat(256),
        "]".repeat(256)
    );
    assert!(frame.len() < MAX_CONTROL_FRAME_BYTES);
    let mut reader = BufReader::new(frame.as_bytes());
    assert_eq!(
        read_message::<Reply>(&mut reader).await.unwrap_err().kind(),
        ErrorKind::InvalidData
    );
}
