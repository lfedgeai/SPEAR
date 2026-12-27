//! Rust user-stream chat completion sample entrypoint.
//! Rust 版 user-stream chat completion 示例入口。

mod app;
mod chat_session;
mod config;
mod transcript;

use spear_wasm::eprintln;

fn main() {
    if let Err(err) = app::run() {
        eprintln!("{err}");
        std::process::exit(1);
    }
}
