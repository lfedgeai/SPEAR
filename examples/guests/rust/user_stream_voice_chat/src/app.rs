//! Application state machine for the Rust voice chat sample.
//! Rust 版语音对话 sample 的应用状态机。

use std::collections::HashSet;

use spear_wasm::{
    constants, eprintln, user_stream_close, user_stream_ctl_open, user_stream_read_alloc, warnln,
    Fd, SpearError,
};
use spear_wasm_helper::{
    app_event::{classify_app_event, AppEvent},
    ctl_pump::{drain_control_events, ControlEvent},
    event_loop::{EpollDriver, ReadyEvent},
    rtasr_protocol::TranscriptEvent,
    stream::{BufferedTextOutput, StreamEndpoint, StreamModality},
    time_format::current_hms_prefix,
    transcript_draft::RealtimeTranscriptDraft,
    user_stream_protocol::{
        is_audio_utterance_begin, is_open_handshake, parse_stream_message, IncomingStreamMessage,
        StreamMessageError,
    },
};

use crate::{
    chat_session::send_chat_completion,
    config::{
        EPOLL_READY_CAPACITY, EPOLL_TIMEOUT_MS, MIN_BYTES_BEFORE_COMMIT, STREAM_TEXT, STREAM_VOICE,
    },
    rtasr_session::VoiceTranscriptionSession,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VoiceState {
    Idle,
    Recording,
    Committing,
}

pub fn run() -> Result<(), String> {
    let mut app = VoiceChatApp::new()?;
    let result = app.run_loop();
    app.close_all();
    result
}

struct VoiceChatApp {
    epoll: EpollDriver,
    ctl_fd: Fd,
    text_stream: StreamEndpoint,
    voice_stream: StreamEndpoint,
    text_output: BufferedTextOutput,
    text_write_interest_enabled: bool,
    rtasr: Option<VoiceTranscriptionSession>,
    voice_state: VoiceState,
    // Shared transcript draft helper that keeps provider-specific transcript
    // semantics out of the sample-level state machine.
    // 共享 transcript 草稿 helper，把 provider 特有的转写语义从 sample 层
    // 状态机里收敛出去。
    transcript_draft: RealtimeTranscriptDraft,
    warned: HashSet<&'static str>,
    session_closed: bool,
}

impl VoiceChatApp {
    fn new() -> Result<Self, String> {
        let epoll = EpollDriver::new().map_err(render_error)?;
        let ctl_fd = user_stream_ctl_open().map_err(render_error)?;
        let app = Self {
            epoll,
            ctl_fd,
            text_stream: StreamEndpoint::new(STREAM_TEXT, StreamModality::Text),
            voice_stream: StreamEndpoint::new(STREAM_VOICE, StreamModality::Audio),
            text_output: BufferedTextOutput::new(crate::config::META_V1_JSON),
            text_write_interest_enabled: false,
            rtasr: None,
            voice_state: VoiceState::Idle,
            transcript_draft: RealtimeTranscriptDraft::default(),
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
        match classify_app_event(
            event,
            self.ctl_fd.raw(),
            &[&self.text_stream, &self.voice_stream],
            self.rtasr.as_ref().map(|session| session.fd().raw()),
        ) {
            AppEvent::Control(ready) => self.handle_ctl_ready(ready),
            AppEvent::Stream {
                stream_id, ready, ..
            } if stream_id == self.text_stream.stream_id() => self.handle_text_stream_ready(ready),
            AppEvent::Stream {
                stream_id, ready, ..
            } if stream_id == self.voice_stream.stream_id() => {
                self.handle_voice_stream_ready(ready)
            }
            AppEvent::Rtasr(ready) => self.handle_rtasr_ready(ready),
            AppEvent::Unknown(_) | AppEvent::Stream { .. } => Ok(()),
        }
    }

    fn handle_ctl_ready(&mut self, event: ReadyEvent) -> Result<(), String> {
        if event.has_any_hup_or_err() {
            self.session_closed = true;
            return Ok(());
        }

        for control_event in drain_control_events(self.ctl_fd).map_err(render_error)? {
            match control_event {
                ControlEvent::StreamConnected(stream_id) => {
                    self.handle_stream_connected(stream_id)?
                }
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
        } else if stream_id == self.voice_stream.stream_id() && !self.voice_stream.is_connected() {
            let _ = self
                .voice_stream
                .attach_runtime_fd(&self.epoll, false)
                .map_err(render_error)?;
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
                match self.text_stream.fd() {
                    Some(fd) => match user_stream_read_alloc(fd) {
                        Ok(Some(frame)) => {
                            if let Ok(IncomingStreamMessage::Ctrl(ctrl)) =
                                parse_stream_message(&frame)
                            {
                                if is_open_handshake(&ctrl, self.text_stream.modality()) {
                                    self.text_stream.mark_protocol_opened();
                                }
                            }
                        }
                        Ok(None) => break,
                        Err(err) => return Err(render_error(err)),
                    },
                    None => break,
                }
            }
        }

        if event.has_flag(constants::SPEAR_EPOLLOUT) {
            self.flush_text_output()?;
        }
        Ok(())
    }

    fn handle_voice_stream_ready(&mut self, event: ReadyEvent) -> Result<(), String> {
        if event.has_flag(constants::SPEAR_EPOLLHUP) {
            self.close_voice_stream();
            return Ok(());
        }
        if !event.has_flag(constants::SPEAR_EPOLLIN) {
            return Ok(());
        }

        loop {
            let Some(fd) = self.voice_stream.fd() else {
                return Ok(());
            };
            match user_stream_read_alloc(fd) {
                Ok(Some(frame)) => self.handle_voice_frame(&frame)?,
                Ok(None) => return Ok(()),
                Err(err) => return Err(render_error(err)),
            }
        }
    }

    fn handle_voice_frame(&mut self, frame: &[u8]) -> Result<(), String> {
        let message = match parse_stream_message(frame) {
            Ok(message) => message,
            Err(StreamMessageError::InvalidDataMeta) => {
                self.warn_once(
                    "voice_bad_data_meta",
                    "protocol: voice DATA meta invalid; dropping frame",
                )?;
                return Ok(());
            }
            Err(StreamMessageError::InvalidCommitMeta) => {
                self.warn_once(
                    "voice_bad_commit_meta",
                    "protocol: voice COMMIT meta invalid; dropping frame",
                )?;
                return Ok(());
            }
            Err(
                StreamMessageError::InvalidFrame
                | StreamMessageError::InvalidCtrlMeta
                | StreamMessageError::UnsupportedType,
            ) => {
                return Ok(());
            }
        };

        if !self.voice_stream.can_write_data() {
            match &message {
                IncomingStreamMessage::Ctrl(ctrl)
                    if is_open_handshake(ctrl, self.voice_stream.modality()) =>
                {
                    self.voice_stream.mark_protocol_opened();
                }
                _ => {
                    self.warn_once(
                        "voice_missing_open",
                        "protocol: voice stream missing CTRL(open); dropping frame",
                    )?;
                }
            }
            return Ok(());
        }

        match message {
            IncomingStreamMessage::Ctrl(ctrl) => {
                if is_open_handshake(&ctrl, self.voice_stream.modality()) {
                    return Ok(());
                }
                if is_audio_utterance_begin(&ctrl) {
                    self.begin_utterance()?;
                }
            }
            IncomingStreamMessage::Data { meta, data } => {
                let _ = meta;
                if self.voice_state == VoiceState::Recording {
                    if let Some(session) = self.rtasr.as_mut() {
                        session.append_audio(&data).map_err(render_error)?;
                    }
                }
            }
            IncomingStreamMessage::Commit { meta } => {
                let _ = meta;
                if self.voice_state == VoiceState::Recording {
                    let Some(session) = self.rtasr.as_mut() else {
                        self.voice_state = VoiceState::Idle;
                        return Ok(());
                    };
                    if session.written_bytes() < MIN_BYTES_BEFORE_COMMIT {
                        self.voice_state = VoiceState::Idle;
                        return Ok(());
                    }
                    session.flush().map_err(render_error)?;
                    self.voice_state = VoiceState::Committing;
                }
            }
        }
        Ok(())
    }

    fn handle_rtasr_ready(&mut self, event: ReadyEvent) -> Result<(), String> {
        if event.has_any_hup_or_err() {
            if let Some(session) = self.rtasr.as_ref() {
                // Keep transport diagnostics in debug logs instead of the user
                // text stream so replies stay readable. / 把传输层诊断保留在 debug 日志，而不是用户文本流中，避免回复输出被诊断信息打断。
                session.log_disconnect_reason("transport closed");
            }
            self.close_rtasr();
            return Ok(());
        }
        if !event.has_flag(constants::SPEAR_EPOLLIN) {
            return Ok(());
        }

        let Some(session) = self.rtasr.as_mut() else {
            return Ok(());
        };
        let transcript_events = session.drain_events().map_err(render_error)?;
        for event in transcript_events {
            let update = self.transcript_draft.apply(&event);
            match event {
                TranscriptEvent::SpeechStarted => {}
                TranscriptEvent::Delta(_) | TranscriptEvent::Preview { .. } => {}
                TranscriptEvent::Completed(_) => {
                    if self.voice_state == VoiceState::Committing {
                        let final_transcript = update.completed_transcript.or_else(|| {
                            let draft = self.transcript_draft.current_draft().to_string();
                            if draft.is_empty() {
                                None
                            } else {
                                Some(draft)
                            }
                        });
                        if let Some(final_transcript) =
                            final_transcript.filter(|value| !value.is_empty())
                        {
                            self.text_output
                                .write(&current_hms_prefix().map_err(render_error)?);
                            self.text_output.write(&final_transcript);
                            self.text_output.write("\n");
                            self.commit_text_output()?;
                            self.flush_text_output()?;
                            self.send_chat_reply(&final_transcript)?;
                        }
                        self.transcript_draft.reset();
                        self.voice_state = VoiceState::Idle;
                    }
                }
            }
        }
        Ok(())
    }

    fn begin_utterance(&mut self) -> Result<(), String> {
        self.voice_state = VoiceState::Recording;
        self.transcript_draft.reset();
        if let Some(session) = self.rtasr.as_mut() {
            return session.prepare_for_new_utterance().map_err(render_error);
        }
        let session = VoiceTranscriptionSession::connect().map_err(render_error)?;
        let fd = session.fd().raw();
        self.epoll
            .add(
                fd,
                constants::SPEAR_EPOLLIN | constants::SPEAR_EPOLLERR | constants::SPEAR_EPOLLHUP,
            )
            .map_err(render_error)?;
        self.rtasr = Some(session);
        Ok(())
    }

    fn send_chat_reply(&mut self, prompt: &str) -> Result<(), String> {
        match send_chat_completion(prompt) {
            Ok(Some(reply)) => {
                self.text_output.write(reply);
                self.text_output.write("\n");
                self.commit_text_output()?;
                self.flush_text_output()
            }
            Ok(None) => {
                // Keep empty downstream assistant replies out of the user-facing
                // text stream so the console does not show a misleading blank turn.
                // 空的下游 assistant 回复不应进入面向用户的文本流，避免 console
                // 出现误导性的空 turn。
                eprintln!("[voice_chat] chat completion returned empty assistant content");
                Ok(())
            }
            Err(err) => {
                eprintln!(
                    "[voice_chat] chat completion failed: {}",
                    render_error(err.clone())
                );
                self.text_output
                    .write(format!("chat completion failed: {}\n", render_error(err)));
                self.commit_text_output()?;
                self.flush_text_output()
            }
        }
    }

    fn warn_once(&mut self, key: &'static str, message: &'static str) -> Result<(), String> {
        if self.warned.insert(key) {
            // Keep protocol warnings in diagnostics instead of the user-facing
            // text stream so sample output stays focused on transcript/reply
            // content. / 把协议警告保留在诊断日志里，而不是写入面向用户的文本流，避免 sample 输出被转写/回复之外的信息淹没。
            warnln!("[voice_chat] {message}");
        }
        Ok(())
    }

    fn flush_text_output(&mut self) -> Result<(), String> {
        self.text_output
            .flush(self.text_stream.as_stream())
            .map_err(render_error)?;
        self.sync_text_write_interest()
    }

    fn commit_text_output(&mut self) -> Result<(), String> {
        self.text_output.commit();
        self.sync_text_write_interest()
    }

    fn sync_text_write_interest(&mut self) -> Result<(), String> {
        let desired = should_enable_text_write_interest(
            self.text_stream.can_write_data(),
            self.text_output.has_pending(),
        );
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

    fn close_voice_stream(&mut self) {
        let _ = self.voice_stream.close_with_epoll(&self.epoll);
    }

    fn close_rtasr(&mut self) {
        if let Some(session) = self.rtasr.take() {
            self.epoll.remove(session.fd().raw());
            let _ = session.close();
        }
    }

    fn close_all(&mut self) {
        self.close_rtasr();
        self.close_text_stream();
        self.close_voice_stream();
        let _ = user_stream_close(self.ctl_fd);
        let _ = self.epoll.close();
    }
}

fn render_error(err: SpearError) -> String {
    err.to_string()
}

fn should_enable_text_write_interest(can_write_data: bool, has_pending_output: bool) -> bool {
    can_write_data && has_pending_output
}

#[cfg(test)]
mod tests {
    use super::should_enable_text_write_interest;

    #[test]
    fn text_write_interest_only_stays_enabled_when_stream_can_flush_pending_output() {
        assert!(should_enable_text_write_interest(true, true));
        assert!(!should_enable_text_write_interest(false, true));
        assert!(!should_enable_text_write_interest(true, false));
        assert!(!should_enable_text_write_interest(false, false));
    }
}
