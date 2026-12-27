//! Application state machine for the Rust live caption sample.
//! Rust 版实时字幕 sample 的应用状态机。

use std::collections::HashSet;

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
use spear_wasm::{
    constants, debugln, errorln, user_stream_ctl_open, user_stream_read_alloc, warnln, Fd,
    SpearError,
};

use crate::{
    config::{EPOLL_READY_CAPACITY, EPOLL_TIMEOUT_MS, STREAM_TEXT, STREAM_VOICE},
    rtasr_session::LiveCaptionRtasr,
};

pub fn run() -> Result<(), String> {
    let mut app = LiveCaptionApp::new()?;
    let result = app.run_loop();
    if let Err(err) = result.as_ref() {
        errorln!(
            "[live_caption] app run loop failed: err={err}; {}",
            app.diagnostic_state()
        );
    }
    app.close_all();
    result
}

struct LiveCaptionApp {
    epoll: EpollDriver,
    ctl_fd: Fd,
    text_stream: StreamEndpoint,
    voice_stream: StreamEndpoint,
    text_output: BufferedTextOutput,
    text_write_interest_enabled: bool,
    rtasr: Option<LiveCaptionRtasr>,
    caption_open: bool,
    // Shared transcript draft helper that normalizes OpenAI/Qwen transcript
    // events into append-only suffix updates for the caption stream.
    // 共享的 transcript 草稿 helper，会把 OpenAI/Qwen 事件归一化为适合
    // 字幕追加式输出的尾部更新。
    transcript_draft: RealtimeTranscriptDraft,
    warned: HashSet<&'static str>,
    session_closed: bool,
}

impl LiveCaptionApp {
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
            caption_open: false,
            transcript_draft: RealtimeTranscriptDraft::default(),
            warned: HashSet::new(),
            session_closed: false,
        };
        app.epoll
            .add(ctl_fd.raw(), constants::SPEAR_EPOLLIN | constants::SPEAR_EPOLLERR | constants::SPEAR_EPOLLHUP)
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
            } if stream_id == self.voice_stream.stream_id() => self.handle_voice_stream_ready(ready),
            AppEvent::Rtasr(ready) => self.handle_rtasr_ready(ready),
            AppEvent::Unknown(_) | AppEvent::Stream { .. } => Ok(()),
        }
    }

    fn handle_ctl_ready(&mut self, event: ReadyEvent) -> Result<(), String> {
        if event.has_any_hup_or_err() {
            warnln!(
                "[live_caption] control stream closed unexpectedly; {}",
                self.diagnostic_state()
            );
            self.session_closed = true;
            return Ok(());
        }

        for control_event in drain_control_events(self.ctl_fd).map_err(render_error)? {
            match control_event {
                ControlEvent::StreamConnected(stream_id) => self.handle_stream_connected(stream_id)?,
                ControlEvent::SessionClosed => {
                    debugln!(
                        "[live_caption] session closed by runtime; {}",
                        self.diagnostic_state()
                    );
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
            debugln!("[live_caption] text stream connected stream_id={stream_id}");
        } else if stream_id == self.voice_stream.stream_id() && !self.voice_stream.is_connected() {
            let _ = self
                .voice_stream
                .attach_runtime_fd(&self.epoll, false)
                .map_err(render_error)?;
            debugln!("[live_caption] voice stream connected stream_id={stream_id}");
        }
        Ok(())
    }

    fn handle_text_stream_ready(&mut self, event: ReadyEvent) -> Result<(), String> {
        if event.has_flag(constants::SPEAR_EPOLLHUP) {
            warnln!(
                "[live_caption] text stream hung up; {}",
                self.diagnostic_state()
            );
            self.close_text_stream();
            return Ok(());
        }

        if event.has_flag(constants::SPEAR_EPOLLIN) {
            // Drain every queued control frame before returning to epoll.
            // 在返回 epoll 前，尽量清空当前已排队的控制帧。
            while let Some(fd) = self.text_stream.fd() {
                match user_stream_read_alloc(fd) {
                    Ok(Some(frame)) => {
                        if let Ok(IncomingStreamMessage::Ctrl(ctrl)) = parse_stream_message(&frame) {
                            if is_open_handshake(&ctrl, self.text_stream.modality()) {
                                self.text_stream.mark_protocol_opened();
                            }
                        }
                    }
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

    fn handle_voice_stream_ready(&mut self, event: ReadyEvent) -> Result<(), String> {
        if event.has_flag(constants::SPEAR_EPOLLHUP) {
            warnln!(
                "[live_caption] voice stream hung up; {}",
                self.diagnostic_state()
            );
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
            Err(err) => {
                if let Some((key, message)) = describe_stream_message_error(&err) {
                    self.warn_once(key, message)?;
                }
                return Ok(());
            }
        };

        if !self.voice_stream.can_write_data() {
            match &message {
                IncomingStreamMessage::Ctrl(ctrl) if is_open_handshake(ctrl, self.voice_stream.modality()) => {
                    self.voice_stream.mark_protocol_opened();
                }
                _ => self.warn_once("voice_missing_open", "protocol: voice stream missing CTRL(open); dropping frame")?,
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
                let _meta = meta;
                if let Some(session) = self.rtasr.as_mut() {
                    session.append_audio(&data).map_err(render_error)?;
                } else {
                    self.warn_once(
                        "voice_data_without_session",
                        "protocol: voice DATA received before utterance_begin/RTASR connect; dropping frame",
                    )?;
                }
            }
            IncomingStreamMessage::Commit { meta } => {
                let _meta = meta;
                if let Some(session) = self.rtasr.as_mut() {
                    session.flush_commit().map_err(render_error)?;
                } else {
                    self.warn_once(
                        "voice_commit_without_session",
                        "protocol: voice COMMIT received before utterance_begin/RTASR connect; ignoring commit",
                    )?;
                }
            }
        }
        Ok(())
    }

    fn handle_rtasr_ready(&mut self, event: ReadyEvent) -> Result<(), String> {
        if event.has_any_hup_or_err() {
            if let Some(session) = self.rtasr.as_ref() {
                // Mirror transport-level shutdown into guest logs so execution archives
                // keep the last RTASR/OpenAI failure context. / 把传输层关闭镜像到 guest 日志，便于 execution archive 保留最近一次 RTASR/OpenAI 失败上下文。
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
                TranscriptEvent::SpeechStarted => {
                    self.open_caption_if_needed()?;
                }
                TranscriptEvent::Delta(_) | TranscriptEvent::Preview { .. } => {
                    if !update.newly_confirmed_suffix.is_empty() {
                        self.open_caption_if_needed()?;
                        self.text_output.write(&update.newly_confirmed_suffix);
                    }
                }
                TranscriptEvent::Completed(_) => {
                    if !update.newly_confirmed_suffix.is_empty() {
                        self.open_caption_if_needed()?;
                        self.text_output.write(&update.newly_confirmed_suffix);
                    }
                    if self.caption_open {
                        self.text_output.write("\n");
                        self.text_output.commit();
                        self.caption_open = false;
                    }
                    self.transcript_draft.reset();
                }
            }
            self.flush_text_output()?;
        }
        Ok(())
    }

    fn open_caption_if_needed(&mut self) -> Result<(), String> {
        if self.caption_open {
            return Ok(());
        }
        self.caption_open = true;
        self.text_output
            .write(&current_hms_prefix().map_err(render_error)?);
        Ok(())
    }

    fn begin_utterance(&mut self) -> Result<(), String> {
        if let Some(session) = self.rtasr.as_mut() {
            self.transcript_draft.reset();
            return session.prepare_for_new_utterance().map_err(render_error);
        }

        let session = LiveCaptionRtasr::connect().map_err(render_error)?;
        let fd = session.fd().raw();
        self.epoll
            .add(fd, constants::SPEAR_EPOLLIN | constants::SPEAR_EPOLLERR | constants::SPEAR_EPOLLHUP)
            .map_err(render_error)?;
        debugln!("[live_caption] rtasr session connected fd={fd}");
        self.rtasr = Some(session);
        Ok(())
    }

    fn warn_once(&mut self, key: &'static str, message: &'static str) -> Result<(), String> {
        if self.warned.insert(key) {
            // Keep protocol warnings in diagnostics instead of the user-facing
            // text stream so sample output stays focused on captions. / 把协议警告保留在诊断日志里，而不是写入面向用户的文本流，避免 sample 输出被非业务信息淹没。
            warnln!("[live_caption] {message}");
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
        let _ = spear_wasm::user_stream_close(self.ctl_fd);
        let _ = self.epoll.close();
    }

    fn diagnostic_state(&self) -> String {
        format!(
            "text_connected={} voice_connected={} caption_open={} rtasr_active={} session_closed={}",
            self.text_stream.is_connected(),
            self.voice_stream.is_connected(),
            self.caption_open,
            self.rtasr.is_some(),
            self.session_closed,
        )
    }
}

fn render_error(err: SpearError) -> String {
    err.to_string()
}

fn should_enable_text_write_interest(can_write_data: bool, has_pending_output: bool) -> bool {
    can_write_data && has_pending_output
}

fn describe_stream_message_error(
    err: &StreamMessageError,
) -> Option<(&'static str, &'static str)> {
    match err {
        StreamMessageError::InvalidDataMeta => Some((
            "voice_bad_meta",
            "protocol: voice DATA meta invalid; dropping frame",
        )),
        StreamMessageError::InvalidCommitMeta => Some((
            "voice_bad_commit_meta",
            "protocol: voice COMMIT meta invalid; dropping frame",
        )),
        StreamMessageError::InvalidCtrlMeta => Some((
            "voice_bad_ctrl_meta",
            "protocol: voice CTRL meta invalid; dropping frame",
        )),
        StreamMessageError::InvalidFrame => Some((
            "voice_invalid_frame",
            "protocol: voice frame invalid; dropping frame",
        )),
        StreamMessageError::UnsupportedType => Some((
            "voice_unsupported_type",
            "protocol: voice frame type unsupported; dropping frame",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::{describe_stream_message_error, should_enable_text_write_interest};
    use spear_wasm_helper::user_stream_protocol::StreamMessageError;

    #[test]
    fn describe_stream_message_error_maps_known_protocol_failures() {
        assert_eq!(
            describe_stream_message_error(&StreamMessageError::InvalidDataMeta),
            Some((
                "voice_bad_meta",
                "protocol: voice DATA meta invalid; dropping frame",
            ))
        );
        assert_eq!(
            describe_stream_message_error(&StreamMessageError::InvalidCtrlMeta),
            Some((
                "voice_bad_ctrl_meta",
                "protocol: voice CTRL meta invalid; dropping frame",
            ))
        );
        assert_eq!(
            describe_stream_message_error(&StreamMessageError::UnsupportedType),
            Some((
                "voice_unsupported_type",
                "protocol: voice frame type unsupported; dropping frame",
            ))
        );
    }

    #[test]
    fn text_write_interest_only_stays_enabled_when_stream_can_flush_pending_output() {
        assert!(should_enable_text_write_interest(true, true));
        assert!(!should_enable_text_write_interest(false, true));
        assert!(!should_enable_text_write_interest(true, false));
        assert!(!should_enable_text_write_interest(false, false));
    }
}
