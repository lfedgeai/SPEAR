//! Event-driven application state machine for the Rust user-stream chat sample.
//! Rust 版 user-stream chat 示例的事件驱动应用状态机。

use std::{collections::HashSet, mem};

use spear_wasm_helper::{
    app_event::{classify_app_event, AppEvent},
    ctl_pump::{drain_control_events, ControlEvent},
    event_loop::{EpollDriver, ReadyEvent},
    stream::{BufferedTextOutput, StreamEndpoint, StreamModality},
    user_stream_protocol::{
        is_open_handshake, parse_stream_message, IncomingStreamMessage, StreamMessageError,
    },
};
use spear_wasm::{
    constants, eprintln, user_stream_close, user_stream_ctl_open, user_stream_read_alloc, warnln,
    Fd, SpearError,
};

use crate::{
    chat_session::send_chat_completion,
    config::{EPOLL_READY_CAPACITY, EPOLL_TIMEOUT_MS, MAX_HISTORY_MESSAGES, STREAM_TEXT},
    transcript::ChatTranscript,
};

pub fn run() -> Result<(), String> {
    let mut app = ChatCompletionApp::new()?;
    let result = app.run_loop();
    app.close_all();
    result
}

struct ChatCompletionApp {
    epoll: EpollDriver,
    ctl_fd: Fd,
    text_stream: StreamEndpoint,
    text_output: BufferedTextOutput,
    text_write_interest_enabled: bool,
    pending_input: String,
    current_model: Option<String>,
    transcript: ChatTranscript,
    greeted: bool,
    warned: HashSet<&'static str>,
    session_closed: bool,
}

impl ChatCompletionApp {
    fn new() -> Result<Self, String> {
        let epoll = EpollDriver::new().map_err(render_error)?;
        let ctl_fd = user_stream_ctl_open().map_err(render_error)?;
        let app = Self {
            epoll,
            ctl_fd,
            text_stream: StreamEndpoint::new(STREAM_TEXT, StreamModality::Text),
            text_output: BufferedTextOutput::new(crate::config::META_V1_JSON),
            text_write_interest_enabled: false,
            pending_input: String::new(),
            current_model: None,
            transcript: ChatTranscript::new(MAX_HISTORY_MESSAGES),
            greeted: false,
            warned: HashSet::new(),
            session_closed: false,
        };
        app.epoll
            .add(
                ctl_fd.raw(),
                constants::SPEAR_EPOLLIN | constants::SPEAR_EPOLLERR | constants::SPEAR_EPOLLHUP,
            )
            .map_err(render_error)?;
        Ok(app)
    }

    fn run_loop(&mut self) -> Result<(), String> {
        while !self.session_closed {
            let events = self
                .epoll
                .wait(EPOLL_TIMEOUT_MS, EPOLL_READY_CAPACITY)
                .map_err(render_error)?;
            for event in events {
                self.dispatch_event(event)?;
                if self.session_closed {
                    break;
                }
            }
        }
        Ok(())
    }

    fn dispatch_event(&mut self, event: ReadyEvent) -> Result<(), String> {
        match classify_app_event(event, self.ctl_fd.raw(), &[&self.text_stream], None) {
            AppEvent::Control(ready) => self.handle_ctl_ready(ready),
            AppEvent::Stream {
                stream_id, ready, ..
            } if stream_id == self.text_stream.stream_id() => self.handle_text_stream_ready(ready),
            AppEvent::Unknown(_) | AppEvent::Rtasr(_) | AppEvent::Stream { .. } => Ok(()),
        }
    }

    fn handle_ctl_ready(&mut self, event: ReadyEvent) -> Result<(), String> {
        if event.has_any_hup_or_err() {
            self.session_closed = true;
            return Ok(());
        }
        for control_event in drain_control_events(self.ctl_fd).map_err(render_error)? {
            match control_event {
                ControlEvent::StreamConnected(stream_id) => self.handle_stream_connected(stream_id)?,
                ControlEvent::SessionClosed => {
                    self.session_closed = true;
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    fn handle_stream_connected(&mut self, stream_id: u32) -> Result<(), String> {
        if stream_id == self.text_stream.stream_id() && !self.text_stream.is_connected() {
            let _ = self
                .text_stream
                .attach_runtime_fd(&self.epoll, false)
                .map_err(render_error)?;
            self.sync_text_write_interest()?;
        }
        Ok(())
    }

    fn handle_text_stream_ready(&mut self, event: ReadyEvent) -> Result<(), String> {
        if event.has_flag(constants::SPEAR_EPOLLHUP) {
            self.close_text_stream();
            return Ok(());
        }

        if event.has_flag(constants::SPEAR_EPOLLIN) {
            loop {
                let Some(fd) = self.text_stream.fd() else {
                    break;
                };
                match user_stream_read_alloc(fd) {
                    Ok(Some(frame)) => self.handle_text_frame(&frame)?,
                    Ok(None) => break,
                    Err(err) => return Err(render_error(err)),
                }
            }
        }

        if event.has_flag(constants::SPEAR_EPOLLOUT) {
            self.flush_text_output()?;
        }
        Ok(())
    }

    fn handle_text_frame(&mut self, frame: &[u8]) -> Result<(), String> {
        let message = match parse_stream_message(frame) {
            Ok(message) => message,
            Err(StreamMessageError::InvalidDataMeta) => {
                return self.fail_protocol("protocol error: invalid DATA meta");
            }
            Err(StreamMessageError::InvalidCommitMeta) => {
                return self.fail_protocol("protocol error: invalid COMMIT meta");
            }
            Err(StreamMessageError::InvalidFrame) => {
                self.warn_once(
                    "text_invalid_frame",
                    "protocol: invalid text frame; dropping frame",
                )?;
                return Ok(());
            }
            Err(StreamMessageError::InvalidCtrlMeta | StreamMessageError::UnsupportedType) => {
                self.warn_once(
                    "text_unsupported_frame",
                    "protocol: unsupported text frame; dropping frame",
                )?;
                return Ok(());
            }
        };

        match message {
            IncomingStreamMessage::Ctrl(ctrl) => {
                if is_open_handshake(&ctrl, self.text_stream.modality()) {
                    self.text_stream.mark_protocol_opened();
                    if !self.greeted {
                        self.greeted = true;
                        self.queue_output(&format_help(self.current_model.as_deref()))?;
                    }
                }
            }
            IncomingStreamMessage::Data { meta, data } => {
                let _ = meta;
                if !self.text_stream.can_write_data() {
                    return self.fail_protocol("protocol error: missing CTRL(open)");
                }
                self.pending_input.push_str(&String::from_utf8_lossy(&data));
            }
            IncomingStreamMessage::Commit { meta } => {
                let _ = meta;
                if !self.text_stream.can_write_data() {
                    return self.fail_protocol("protocol error: missing CTRL(open)");
                }
                self.process_pending_prompt()?;
            }
        }
        Ok(())
    }

    fn process_pending_prompt(&mut self) -> Result<(), String> {
        let raw_input = mem::take(&mut self.pending_input);
        let normalized = normalize_input(&raw_input);
        if normalized.is_empty() {
            return Ok(());
        }

        match parse_user_command(&normalized) {
            UserCommand::Exit => {
                self.session_closed = true;
            }
            UserCommand::ShowModel => {
                self.queue_output(&format!(
                    "current model: {}",
                    current_model_label(self.current_model.as_deref())
                ))?;
            }
            UserCommand::SetModel(model) => {
                self.current_model = model;
                self.queue_output(&format!(
                    "model set to: {}",
                    current_model_label(self.current_model.as_deref())
                ))?;
            }
            UserCommand::Prompt(prompt) => self.send_chat_reply(&prompt)?,
        }
        Ok(())
    }

    fn send_chat_reply(&mut self, prompt: &str) -> Result<(), String> {
        match send_chat_completion(&self.transcript, prompt, self.current_model.as_deref()) {
            Ok(Some(reply)) => {
                self.transcript.record_turn(prompt, &reply);
                self.queue_output(&reply)?;
                Ok(())
            }
            Ok(None) => {
                // Keep empty downstream assistant replies out of the user-facing
                // text stream so the console does not show a misleading blank turn.
                // 空的下游 assistant 回复不应进入面向用户的文本流，避免 console
                // 出现误导性的空 turn。
                eprintln!("[user_stream_chat_completion] chat completion returned empty assistant content");
                Ok(())
            }
            Err(err) => {
                eprintln!(
                    "[user_stream_chat_completion] chat completion failed: {}",
                    render_error(err.clone())
                );
                self.queue_output(&format!("error: {}", render_error(err)))?;
                Ok(())
            }
        }
    }

    fn queue_output(&mut self, text: &str) -> Result<(), String> {
        self.text_output.write(text);
        if !text.ends_with('\n') {
            self.text_output.write("\n");
        }
        self.text_output.commit();
        self.sync_text_write_interest()
    }

    fn fail_protocol(&mut self, message: &str) -> Result<(), String> {
        // Flush the final protocol message before exiting when the text stream is
        // already open. / 当文本流已经完成 open 握手时，先把最后一条协议错误写回去，再退出。
        if self.text_stream.can_write_data() {
            self.queue_output(message)?;
            self.flush_text_output()?;
        }
        Err(message.to_string())
    }

    fn warn_once(&mut self, key: &'static str, message: &'static str) -> Result<(), String> {
        if self.warned.insert(key) {
            // Keep transport/protocol diagnostics in logs instead of mixing them
            // into the user-facing transcript. / 把传输层与协议层诊断保留在日志里，避免污染面向用户的文本输出。
            warnln!("[user_stream_chat_completion] {message}");
        }
        Ok(())
    }

    fn flush_text_output(&mut self) -> Result<(), String> {
        self.text_output
            .flush(self.text_stream.as_stream())
            .map_err(render_error)?;
        self.sync_text_write_interest()
    }

    fn sync_text_write_interest(&mut self) -> Result<(), String> {
        let desired =
            should_enable_text_write_interest(self.text_stream.can_write_data(), self.text_output.has_pending());
        if desired == self.text_write_interest_enabled {
            return Ok(());
        }
        self.text_stream
            .set_runtime_writable_interest(&self.epoll, desired)
            .map_err(render_error)?;
        self.text_write_interest_enabled = desired;
        Ok(())
    }

    fn close_text_stream(&mut self) {
        self.text_write_interest_enabled = false;
        let _ = self.text_stream.close_with_epoll(&self.epoll);
    }

    fn close_all(&mut self) {
        self.close_text_stream();
        let _ = user_stream_close(self.ctl_fd);
        let _ = self.epoll.close();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum UserCommand {
    Exit,
    ShowModel,
    SetModel(Option<String>),
    Prompt(String),
}

fn format_help(current_model: Option<&str>) -> String {
    [
        "Connected.".to_string(),
        "Commands:".to_string(),
        format!(
            "  /model <name>  Set model (current: {})",
            current_model_label(current_model)
        ),
        "  /model         Show current model".to_string(),
        "  /exit          Quit".to_string(),
        "Send:".to_string(),
        "  Type your prompt and press Send/Enter.".to_string(),
        String::new(),
    ]
    .join("\n")
}

fn normalize_input(text: &str) -> String {
    text.replace('\r', "").trim().to_string()
}

fn parse_user_command(prompt: &str) -> UserCommand {
    if prompt == "/exit" {
        return UserCommand::Exit;
    }
    if prompt == "/model" {
        return UserCommand::ShowModel;
    }
    if let Some(next) = prompt.strip_prefix("/model ") {
        let trimmed = next.trim();
        return UserCommand::SetModel(if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        });
    }
    UserCommand::Prompt(prompt.to_string())
}

fn current_model_label(model: Option<&str>) -> &str {
    model.filter(|value| !value.trim().is_empty()).unwrap_or("(default)")
}

fn should_enable_text_write_interest(can_write_data: bool, has_pending_output: bool) -> bool {
    can_write_data && has_pending_output
}

fn render_error(err: SpearError) -> String {
    err.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_input_removes_carriage_returns_and_outer_whitespace() {
        assert_eq!(normalize_input(" \r\nhello\r "), "hello");
    }

    #[test]
    fn parse_user_command_supports_model_switch_and_default_reset() {
        assert_eq!(
            parse_user_command("/model deepseek-v4-pro"),
            UserCommand::SetModel(Some("deepseek-v4-pro".to_string()))
        );
        assert_eq!(
            parse_user_command("/model "),
            UserCommand::SetModel(None)
        );
    }

    #[test]
    fn format_help_mentions_current_model_label() {
        let help = format_help(Some("deepseek-v4-pro"));
        assert!(help.contains("deepseek-v4-pro"));
        assert!(help.contains("/exit"));
    }

    #[test]
    fn text_write_interest_only_stays_enabled_when_stream_can_flush_pending_output() {
        assert!(should_enable_text_write_interest(true, true));
        assert!(!should_enable_text_write_interest(false, true));
        assert!(!should_enable_text_write_interest(true, false));
        assert!(!should_enable_text_write_interest(false, false));
    }
}
