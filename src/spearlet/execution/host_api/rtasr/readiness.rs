use crate::spearlet::execution::host_api::DefaultHostApi;
use crate::spearlet::execution::hostcall::types::{
    FdEntry, FdInner, PollEvents, RtAsrConnState, RtAsrState,
};

/// Compute the canonical poll mask for one RTASR fd state.
/// 计算单个 RTASR fd 状态对应的标准 poll mask。
pub(super) fn rtasr_poll_mask(st: &RtAsrState, is_closed: bool) -> PollEvents {
    let mut mask = PollEvents::EMPTY;
    if !st.recv_queue.is_empty() {
        mask.insert(PollEvents::IN);
    }

    let writable = st.send_queue_bytes < st.max_send_queue_bytes
        && st.state != RtAsrConnState::Draining
        && st.state != RtAsrConnState::Closed
        && st.state != RtAsrConnState::Error
        && !is_closed;
    if writable {
        mask.insert(PollEvents::OUT);
    }

    if st.state == RtAsrConnState::Error {
        mask.insert(PollEvents::ERR);
    }

    if is_closed || st.state == RtAsrConnState::Closed {
        mask.insert(PollEvents::HUP);
    }

    mask
}

impl DefaultHostApi {
    pub(super) fn recompute_rtasr_readiness_locked(&self, e: &mut FdEntry) {
        let FdInner::RtAsr(st) = &e.inner else {
            return;
        };
        e.poll_mask = rtasr_poll_mask(st, e.closed);
    }
}
