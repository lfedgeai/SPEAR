//! Shared configuration for the Rust user-stream chat completion sample.
//! Rust 版 user-stream chat completion 示例的共享配置。

pub const STREAM_TEXT: u32 = 1;

pub const CHAT_TIMEOUT_MS: u32 = 30_000;
pub const MAX_HISTORY_MESSAGES: usize = 12;

pub const EPOLL_TIMEOUT_MS: i32 = 2_000;
pub const EPOLL_READY_CAPACITY: usize = 16;

pub const META_V1_JSON: &[u8] = br#"{"v":1}"#;
